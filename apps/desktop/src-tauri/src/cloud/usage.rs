//! Local outbox for usage events flushed to `/usage/ingest` on reconnect.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEventRow {
    pub client_event_id: String,
    pub user_id: String,
    pub kind: String,
    pub meeting_id: Option<String>,
    pub billable_seconds: Option<i64>,
    pub in_tokens: Option<i64>,
    pub out_tokens: Option<i64>,
    pub est_cost_usd: f64,
    pub created_at: i64,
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

pub fn clear_outbox() -> Result<(), String> {
    let path = outbox_path();
    if path.is_file() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn managed_user_id() -> Option<String> {
    super::entitlements::trusted_entitlement(now_ms()).map(|e| e.user_id)
}

pub fn queue_and_try_flush(event: UsageEventRow) {
    if let Err(e) = queue_event(event) {
        log::warn!("[lumen] usage outbox queue failed: {e}");
    }
    if let Err(e) = flush_outbox() {
        log::debug!("[lumen] usage flush deferred: {e}");
    }
}

pub fn record_stt_stream_tick(meeting_id: &str, billable_seconds: i64) {
    if !super::api_client::is_managed_mode() {
        return;
    }
    let user_id = managed_user_id().unwrap_or_default();
    if user_id.is_empty() {
        return;
    }
    queue_and_try_flush(UsageEventRow {
        client_event_id: uuid::Uuid::new_v4().to_string(),
        user_id,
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
    if !super::api_client::is_managed_mode() {
        return;
    }
    let user_id = managed_user_id().unwrap_or_default();
    if user_id.is_empty() {
        return;
    }
    queue_and_try_flush(UsageEventRow {
        client_event_id: uuid::Uuid::new_v4().to_string(),
        user_id,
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
    let events = read_all_events();
    if events.is_empty() {
        return Ok(0);
    }
    let base = super::api_client::api_base_url()
        .ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = crate::sync::supabase_auth::current_access_token_for_turso()
        .ok_or_else(|| "sign in required".to_string())?;
    let url = format!("{}/usage/ingest", base.trim_end_matches('/'));
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({ "events": events }))
        .send()
        .map_err(|e| format!("usage ingest failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("usage ingest http {}", resp.status()));
    }
    clear_outbox()?;
    Ok(events.len())
}
