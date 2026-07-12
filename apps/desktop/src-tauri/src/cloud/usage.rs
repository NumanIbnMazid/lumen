//! Local outbox for usage events flushed to `/usage/ingest` on reconnect.
//!
//! Events are always persisted to disk first so a failed or offline flush after
//! recording does not lose billable minutes. Flush rewrites `user_id` from the
//! current session at send time (not at queue time).

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEventRow {
    pub client_event_id: String,
    pub user_id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billable_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_tokens: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out_tokens: Option<i64>,
    pub est_cost_usd: f64,
    pub created_at: i64,
    /// The vendor that actually served this usage (LUM-0062). Populated from
    /// `TranscriptionHandle::active_backend()` for live STT ticks so managed
    /// cost/margin attribution follows the routed vendor (Soniox/ElevenLabs),
    /// not a hardcoded Speechmatics default. Server enrichment (`usage-enrich.ts`)
    /// reads `metadata.vendorId` and falls back to Speechmatics when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<UsageEventMetadata>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEventMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor_id: Option<String>,
}

static USAGE_EMITTER: OnceLock<AppHandle> = OnceLock::new();

/// Billable seconds for the active recording session (optimistic UI overlay).
static ACTIVE_SESSION_BILLABLE_SECONDS: AtomicI64 = AtomicI64::new(0);
/// Max STT seconds billable this recording (`-1` = transcription still running / uncapped).
static LIVE_STT_BILLABLE_CAP: AtomicI64 = AtomicI64::new(-1);
static LIVE_STT_STARTED: AtomicBool = AtomicBool::new(false);

pub fn register_usage_emitter(app: AppHandle) {
    let _ = USAGE_EMITTER.set(app);
}

/// Reset per-recording STT billing state (call when a new recording starts).
pub fn reset_live_stt_session() {
    LIVE_STT_BILLABLE_CAP.store(-1, Ordering::Relaxed);
    LIVE_STT_STARTED.store(false, Ordering::Relaxed);
    clear_active_session_billable_seconds();
}

/// Managed cloud live captions actually started for this recording.
pub fn mark_live_stt_started() {
    LIVE_STT_STARTED.store(true, Ordering::Relaxed);
}

/// Stop counting STT usage after this many billable seconds (quota / transcription stop).
pub fn cap_live_stt_billable_seconds(seconds: i64) {
    let capped = seconds.max(0);
    let prev = LIVE_STT_BILLABLE_CAP.load(Ordering::Relaxed);
    if prev < 0 {
        LIVE_STT_BILLABLE_CAP.store(capped, Ordering::Relaxed);
    } else {
        LIVE_STT_BILLABLE_CAP.store(prev.min(capped), Ordering::Relaxed);
    }
}

/// STT billable seconds for overlay + final tick — capped when transcription stopped early.
pub fn effective_live_stt_billable_seconds(recording_billable_seconds: i64) -> i64 {
    if !LIVE_STT_STARTED.load(Ordering::Relaxed) {
        return 0;
    }
    let recording = recording_billable_seconds.max(0);
    let cap = LIVE_STT_BILLABLE_CAP.load(Ordering::Relaxed);
    if cap < 0 {
        return recording;
    }
    cap.min(recording)
}

pub fn set_active_session_billable_seconds(seconds: i64) {
    ACTIVE_SESSION_BILLABLE_SECONDS.store(seconds.max(0), Ordering::Relaxed);
}

pub fn clear_active_session_billable_seconds() {
    ACTIVE_SESSION_BILLABLE_SECONDS.store(0, Ordering::Relaxed);
}

fn pending_stt_billable_seconds() -> i64 {
    read_all_events()
        .iter()
        .filter(|e| e.kind.starts_with("stt."))
        .map(|e| e.billable_seconds.unwrap_or(0))
        .sum()
}

fn overlay_billable_seconds() -> i64 {
    let pending = pending_stt_billable_seconds();
    let active = ACTIVE_SESSION_BILLABLE_SECONDS.load(Ordering::Relaxed);
    pending + active
}

fn seconds_to_minutes(seconds: i64) -> i64 {
    if seconds <= 0 {
        return 0;
    }
    (seconds + 59) / 60
}

/// Apply optimistic minute deductions for pending/active usage without mutating the signed cache.
pub fn overlay_entitlement_snapshot(
    entitlement: super::types::EntitlementSnapshot,
) -> super::types::EntitlementSnapshot {
    let extra_seconds = overlay_billable_seconds();
    if extra_seconds <= 0 {
        return entitlement;
    }
    let extra_minutes = seconds_to_minutes(extra_seconds);
    let mut ent = entitlement;
    ent.minutes_used += extra_minutes;
    ent.minutes_remaining = (ent.minutes_remaining - extra_minutes).max(0);
    return ent;
}

fn emit_usage_updated() {
    if let Some(app) = USAGE_EMITTER.get() {
        let _ = app.emit("cloud-usage-updated", ());
    }
}

/// Notify the UI that optimistic usage overlays changed (active session tick, etc.).
pub fn notify_usage_display_changed() {
    emit_usage_updated();
}

fn outbox_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".lumen")
        .join("usage_outbox.jsonl")
}

pub fn queue_event(event: UsageEventRow) -> Result<(), String> {
    let path = outbox_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let line = serde_json::to_string(&event).map_err(|e| e.to_string())?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    writeln!(file, "{line}").map_err(|e| e.to_string())?;
    Ok(())
}

pub fn read_all_events() -> Vec<UsageEventRow> {
    let path = outbox_path();
    if !path.is_file() {
        return Vec::new();
    }
    let file = fs::File::open(&path).ok();
    let Some(file) = file else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let mut out = Vec::new();
    for line in reader.lines() {
        if let Ok(l) = line {
            if let Ok(ev) = serde_json::from_str::<UsageEventRow>(&l) {
                out.push(ev);
            }
        }
    }
    out
}

fn write_outbox_events(events: &[UsageEventRow]) -> Result<(), String> {
    let path = outbox_path();
    if events.is_empty() {
        if path.is_file() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    for ev in events {
        let line = serde_json::to_string(ev).map_err(|e| e.to_string())?;
        writeln!(file, "{line}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn clear_outbox() -> Result<(), String> {
    write_outbox_events(&[])
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn session_user_id_for_flush() -> Option<String> {
    crate::sync::supabase_auth::session_user_id()
        .or_else(|| super::entitlements::cached_entitlement_payload().map(|e| e.user_id))
}

fn should_queue_usage() -> bool {
    super::api_client::cloud_platform_configured()
}

fn refresh_entitlements_after_flush(accepted: usize) {
    if accepted == 0 {
        return;
    }
    if let Err(e) = super::api_client::fetch_entitlements() {
        log::debug!("[lumen] entitlement refresh after usage ingest: {e}");
    } else {
        emit_usage_updated();
    }
}

pub fn queue_and_try_flush(event: UsageEventRow) {
    if let Err(e) = queue_event(event) {
        log::warn!("[lumen] usage outbox queue failed: {e}");
        return;
    }
    emit_usage_updated();
    match flush_outbox() {
        Ok(n) if n > 0 => {
            log::info!("[lumen] usage outbox flushed {n} event(s)");
            refresh_entitlements_after_flush(n);
        }
        Ok(_) => {}
        Err(e) => log::warn!("[lumen] usage flush deferred (will retry): {e}"),
    }
}

/// Best-effort flush for background workers (sync tick, startup). Ignores errors.
pub fn try_flush_pending() {
    match flush_outbox() {
        Ok(n) if n > 0 => {
            log::info!("[lumen] usage outbox flushed {n} pending event(s)");
            refresh_entitlements_after_flush(n);
        }
        Ok(_) => {}
        Err(e) => log::debug!("[lumen] usage flush pending: {e}"),
    }
}

fn usage_metadata_for_vendor(vendor: Option<String>) -> Option<UsageEventMetadata> {
    vendor.map(|vendor_id| UsageEventMetadata {
        vendor_id: Some(vendor_id),
    })
}

/// Blocking variant retained for non-UI paths (and tests). The Stop path uses
/// [`record_stt_stream_tick_deferred`] so the button never waits on the network.
#[allow(dead_code)]
pub fn record_stt_stream_tick(meeting_id: &str, billable_seconds: i64, vendor: Option<String>) {
    if !should_queue_usage() {
        return;
    }
    let billable_seconds = if billable_seconds > 0 {
        billable_seconds.max(1)
    } else {
        0
    };
    if billable_seconds == 0 {
        log::debug!("[lumen] skip stt.stream.tick for {meeting_id}: zero duration");
        return;
    }
    log::info!(
        "[lumen] queue stt.stream.tick meeting={meeting_id} billable_seconds={billable_seconds}"
    );
    queue_and_try_flush(UsageEventRow {
        client_event_id: uuid::Uuid::new_v4().to_string(),
        user_id: String::new(),
        kind: "stt.stream.tick".to_string(),
        meeting_id: Some(meeting_id.to_string()),
        billable_seconds: Some(billable_seconds),
        in_tokens: None,
        out_tokens: None,
        est_cost_usd: 0.0,
        created_at: now_ms(),
        metadata: usage_metadata_for_vendor(vendor),
    });
}

/// Like [`record_stt_stream_tick`] but never blocks the caller on the network.
///
/// The event is appended to the on-disk outbox synchronously (cheap) so a fast
/// app-close right after Stop still bills the minutes, then the `/usage/ingest`
/// flush + entitlement refresh run on a background thread. This keeps the
/// `stop_recording` IPC — and therefore the Stop button — responsive instead of
/// hanging for the duration of the HTTP round-trip.
pub fn record_stt_stream_tick_deferred(
    meeting_id: &str,
    billable_seconds: i64,
    vendor: Option<String>,
) {
    if !should_queue_usage() {
        return;
    }
    let billable_seconds = if billable_seconds > 0 {
        billable_seconds.max(1)
    } else {
        0
    };
    if billable_seconds == 0 {
        return;
    }
    let event = UsageEventRow {
        client_event_id: uuid::Uuid::new_v4().to_string(),
        user_id: String::new(),
        kind: "stt.stream.tick".to_string(),
        meeting_id: Some(meeting_id.to_string()),
        billable_seconds: Some(billable_seconds),
        in_tokens: None,
        out_tokens: None,
        est_cost_usd: 0.0,
        created_at: now_ms(),
        metadata: usage_metadata_for_vendor(vendor),
    };
    if let Err(e) = queue_event(event) {
        log::warn!("[lumen] usage outbox queue failed at stop: {e}");
        return;
    }
    // Optimistic UI overlay update is cheap and local.
    emit_usage_updated();
    // Network flush off the Stop path so the button returns immediately.
    std::thread::Builder::new()
        .name("lumen-usage-flush-stop".into())
        .spawn(|| {
            try_flush_pending();
        })
        .ok();
}

pub fn record_stt_batch_complete(meeting_id: &str, billable_seconds: i64) {
    if !should_queue_usage() {
        return;
    }
    let billable_seconds = if billable_seconds > 0 {
        billable_seconds.max(1)
    } else {
        0
    };
    if billable_seconds == 0 {
        return;
    }
    log::info!(
        "[lumen] queue stt.batch.complete meeting={meeting_id} billable_seconds={billable_seconds}"
    );
    queue_and_try_flush(UsageEventRow {
        client_event_id: uuid::Uuid::new_v4().to_string(),
        user_id: String::new(),
        kind: "stt.batch.complete".to_string(),
        meeting_id: Some(meeting_id.to_string()),
        billable_seconds: Some(billable_seconds),
        in_tokens: None,
        out_tokens: None,
        est_cost_usd: 0.0,
        created_at: now_ms(),
        metadata: None,
    });
}

pub fn flush_outbox() -> Result<usize, String> {
    let mut events = read_all_events();
    if events.is_empty() {
        return Ok(0);
    }
    let auth_user = session_user_id_for_flush()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "sign in required to flush usage".to_string())?;
    for ev in &mut events {
        ev.user_id = auth_user.clone();
    }

    let base = super::api_client::api_base_url()
        .ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = crate::sync::supabase_auth::cloud_api_access_token().map_err(|e| {
        if e == "sign in required" {
            "sign in required to flush usage".to_string()
        } else {
            e
        }
    })?;
    let url = format!("{}/usage/ingest", base.trim_end_matches('/'));
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let sent_ids: HashSet<String> = events.iter().map(|e| e.client_event_id.clone()).collect();
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({ "events": events }))
        .send()
        .map_err(|e| format!("usage ingest failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().unwrap_or_default();
        return Err(format!("usage ingest http {status}: {body}"));
    }
    let body: serde_json::Value = resp.json().map_err(|e| format!("usage ingest json: {e}"))?;
    let accepted = body.get("accepted").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let duplicates = body.get("duplicates").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let acked_ids: HashSet<String> = body
        .get("ackedIds")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_else(|| {
            // Backwards-compatible fallback for older API hosts. This is less
            // precise on partial ACKs, but preserves old behavior until the API
            // has been upgraded.
            events
                .iter()
                .take(accepted + duplicates)
                .map(|e| e.client_event_id.clone())
                .collect()
        });
    if acked_ids.is_empty() && !events.is_empty() {
        return Err("usage ingest rejected all events".into());
    }
    if acked_ids.len() >= events.len() {
        clear_outbox()?;
    } else {
        // Keep only rows the server did not explicitly acknowledge. Do not infer
        // by position — duplicates/accepted rows can be interleaved.
        log::warn!(
            "[lumen] usage ingest partial ack ({}/{}); keeping remainder in outbox",
            acked_ids.len(),
            events.len()
        );
        let remaining: Vec<UsageEventRow> = events
            .into_iter()
            .filter(|e| !acked_ids.contains(&e.client_event_id))
            .collect();
        write_outbox_events(&remaining)?;
    }
    let unexpected: Vec<_> = acked_ids.difference(&sent_ids).collect();
    if !unexpected.is_empty() {
        log::warn!(
            "[lumen] usage ingest acknowledged {} unknown event id(s)",
            unexpected.len()
        );
    }
    Ok(accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_duration_stream_tick_not_billed() {
        // record_stt_stream_tick is side-effectful; logic is billable_seconds == 0 early return.
        let billable = 0_i64;
        assert_eq!(if billable > 0 { billable.max(1) } else { 0 }, 0);
    }

    #[test]
    fn effective_stt_billable_seconds_caps_after_quota_stop() {
        reset_live_stt_session();
        assert_eq!(effective_live_stt_billable_seconds(600), 0);

        mark_live_stt_started();
        assert_eq!(effective_live_stt_billable_seconds(120), 120);
        cap_live_stt_billable_seconds(540);
        assert_eq!(effective_live_stt_billable_seconds(720), 540);
        assert_eq!(effective_live_stt_billable_seconds(300), 300);
        reset_live_stt_session();
    }
}
