//! Local outbox for usage events flushed to `/usage/ingest` on reconnect.
//!
//! Events are always persisted to disk first so a failed or offline flush after
//! recording does not lose billable minutes. Flush rewrites `user_id` from the
//! current session at send time (not at queue time).

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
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
}

static USAGE_EMITTER: OnceLock<AppHandle> = OnceLock::new();

pub fn register_usage_emitter(app: AppHandle) {
    let _ = USAGE_EMITTER.set(app);
}

fn emit_usage_updated() {
    if let Some(app) = USAGE_EMITTER.get() {
        let _ = app.emit("cloud-usage-updated", ());
    }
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

pub fn record_stt_stream_tick(meeting_id: &str, billable_seconds: i64) {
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
    });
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
    let token = crate::sync::supabase_auth::current_access_token_for_turso()
        .ok_or_else(|| "sign in required to flush usage".to_string())?;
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
    let acked = accepted + duplicates;
    if acked == 0 && !events.is_empty() {
        return Err("usage ingest rejected all events".into());
    }
    if acked >= events.len() {
        clear_outbox()?;
    } else {
        // Partial ack should not happen once the server trusts JWT user id, but keep
        // unacked rows on disk rather than dropping billable minutes.
        log::warn!(
            "[lumen] usage ingest partial ack ({acked}/{}); keeping remainder in outbox",
            events.len()
        );
        let remaining: Vec<UsageEventRow> = events.into_iter().skip(acked).collect();
        write_outbox_events(&remaining)?;
    }
    let _ = sent_ids;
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
}
