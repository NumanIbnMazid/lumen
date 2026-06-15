//! Blocking HTTP client for the Lumen control plane (`apps/api`).

use std::path::Path;

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::json;

use crate::sync::supabase_auth;

use super::entitlements::{store_config, store_entitlement};
use super::types::{CloudStatusPayload, SessionTokenResponse, SignedConfig, SignedEntitlement};

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const LLM_TIMEOUT_SECS: u64 = 300;

pub fn api_base_url() -> Option<String> {
    if let Some(url) = option_env!("LUMEN_API_URL") {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    std::env::var("LUMEN_API_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Release builds set `LUMEN_MANAGED_RELEASE=1` at compile time to disable BYOK paths.
pub fn managed_release_build() -> bool {
    matches!(
        option_env!("LUMEN_MANAGED_RELEASE"),
        Some("1") | Some("true") | Some("TRUE")
    )
}

pub fn cloud_platform_configured() -> bool {
    api_base_url().is_some()
}

pub fn is_managed_mode() -> bool {
    cloud_platform_configured() && supabase_auth::has_usable_access_token()
}

pub fn managed_sign_in_required_message() -> String {
    "Sign in under Settings → Cloud & sync to use transcription and AI with your Lumen plan."
        .to_string()
}

fn bearer_token() -> Option<String> {
    supabase_auth::current_access_token_for_turso()
}

fn client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTokenResponse {
    pub token: String,
    pub expires_at_ms: i64,
    pub region: String,
}

pub fn fetch_entitlements() -> Result<SignedEntitlement, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token().ok_or_else(|| "sign in required".to_string())?;
    let url = format!("{}/me/entitlements", base.trim_end_matches('/'));
    let resp = client(DEFAULT_TIMEOUT_SECS)?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .map_err(|e| format!("entitlements request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("entitlements http {}", resp.status()));
    }
    let signed: SignedEntitlement = resp.json().map_err(|e| format!("entitlements json: {e}"))?;
    store_entitlement(signed.clone())?;
    Ok(signed)
}

pub fn fetch_config() -> Result<SignedConfig, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token().ok_or_else(|| "sign in required".to_string())?;
    let url = format!("{}/me/config", base.trim_end_matches('/'));
    let resp = client(DEFAULT_TIMEOUT_SECS)?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .map_err(|e| format!("config request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("config http {}", resp.status()));
    }
    let signed: SignedConfig = resp.json().map_err(|e| format!("config json: {e}"))?;
    store_config(signed.clone())?;
    Ok(signed)
}

pub fn refresh_platform_cache() -> Result<(), String> {
    fetch_entitlements()?;
    fetch_config()?;
    Ok(())
}

pub fn mint_session_token(session_id: &str) -> Result<SessionTokenResponse, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token().ok_or_else(|| "sign in required".to_string())?;
    let url = format!("{}/session/token", base.trim_end_matches('/'));
    let resp = client(DEFAULT_TIMEOUT_SECS)?
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&json!({ "sessionId": session_id }))
        .send()
        .map_err(|e| format!("session token request failed: {e}"))?;
    if resp.status() == 402 || resp.status() == 429 {
        let body = resp.text().unwrap_or_default();
        return Err(format!("quota_blocked: {body}"));
    }
    if !resp.status().is_success() {
        return Err(format!("session token http {}", resp.status()));
    }
    resp.json().map_err(|e| format!("session token json: {e}"))
}

pub fn close_session(session_id: &str) {
    if let (Some(base), Some(token)) = (api_base_url(), bearer_token()) {
        let url = format!("{}/session/close", base.trim_end_matches('/'));
        if let Ok(c) = client(DEFAULT_TIMEOUT_SECS) {
            let _ = c
                .post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .json(&json!({ "sessionId": session_id }))
                .send();
        }
    }
}

/// Gate batch STT on quota, then mint a short-lived Speechmatics batch API key.
pub fn gate_and_mint_batch_token(
    meeting_id: &str,
    duration_seconds: u64,
    language: &str,
) -> Result<BatchTokenResponse, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token().ok_or_else(|| managed_sign_in_required_message())?;
    let base = base.trim_end_matches('/');

    let gate_url = format!("{}/transcribe/batch", base);
    let gate_resp = client(DEFAULT_TIMEOUT_SECS)?
        .post(&gate_url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&json!({
            "meetingId": meeting_id,
            "durationSeconds": duration_seconds,
            "language": language,
        }))
        .send()
        .map_err(|e| format!("batch gate failed: {e}"))?;
    if gate_resp.status() == 402 {
        let body = gate_resp.text().unwrap_or_default();
        return Err(format!("quota_blocked: {body}"));
    }
    if !gate_resp.status().is_success() {
        return Err(format!("batch gate http {}", gate_resp.status()));
    }

    let batch_url = format!("{}/session/batch-token", base);
    let batch_resp = client(DEFAULT_TIMEOUT_SECS)?
        .post(&batch_url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&json!({}))
        .send()
        .map_err(|e| format!("batch token request failed: {e}"))?;
    if batch_resp.status() == 402 {
        let body = batch_resp.text().unwrap_or_default();
        return Err(format!("quota_blocked: {body}"));
    }
    if !batch_resp.status().is_success() {
        return Err(format!("batch token http {}", batch_resp.status()));
    }
    batch_resp
        .json()
        .map_err(|e| format!("batch token json: {e}"))
}

pub fn wav_duration_seconds(path: &Path) -> u64 {
    let reader = hound::WavReader::open(path).ok();
    reader
        .map(|r| {
            let spec = r.spec();
            if spec.sample_rate == 0 {
                return 0;
            }
            (r.len() as u64 + spec.sample_rate as u64 - 1) / spec.sample_rate as u64
        })
        .unwrap_or(0)
}

/// Proxy recap or chat through `apps/api` (server injects AssemblyAI key).
pub fn proxy_llm(
    endpoint: &str,
    meeting_id: &str,
    messages: &[(&str, &str)],
) -> Result<String, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token().ok_or_else(|| managed_sign_in_required_message())?;
    let url = format!("{}/{}", base.trim_end_matches('/'), endpoint);
    let msg_json: Vec<_> = messages
        .iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();
    let resp = client(LLM_TIMEOUT_SECS)?
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&json!({ "meetingId": meeting_id, "messages": msg_json }))
        .send()
        .map_err(|e| format!("{endpoint} request failed: {e}"))?;
    if resp.status() == 402 {
        let body = resp.text().unwrap_or_default();
        return Err(format!("quota_blocked: {body}"));
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!(
            "{endpoint} http {}: {}",
            status,
            body.chars().take(300).collect::<String>()
        ));
    }
    let parsed: serde_json::Value = resp.json().map_err(|e| format!("{endpoint} json: {e}"))?;
    parsed
        .get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("{endpoint}: missing content in response"))
}

pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
    proxy_llm("recap", meeting_id, messages)
}

pub fn proxy_chat(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
    proxy_llm("chat", meeting_id, messages)
}

pub fn build_status(now_ms: i64) -> CloudStatusPayload {
    let managed = is_managed_mode();
    let entitlement = super::entitlements::trusted_entitlement(now_ms);
    let config = super::entitlements::trusted_config();
    let snapshot_usable = entitlement.is_some();
    CloudStatusPayload {
        managed_mode: managed,
        entitlement,
        config,
        snapshot_usable,
        api_base: api_base_url(),
    }
}
