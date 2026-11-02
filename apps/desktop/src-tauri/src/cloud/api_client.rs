//! Blocking HTTP client for the Lumen control plane (`apps/api`).

use std::path::Path;

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::json;

use crate::sync::supabase_auth;

use super::entitlements::{store_config, store_entitlement};
use super::types::{
    CloudStatusPayload, SessionTokenResponse, SignedConfig, SignedEntitlement, TrialClaimPayload,
};

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const LLM_TIMEOUT_SECS: u64 = 300;
/// Batch upload + server-side Speechmatics poll can take a while for long meetings.
const BATCH_PROXY_TIMEOUT_SECS: u64 = 1800;

fn trimmed_nonempty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// A replay-specific API address must be explicit alongside every other
/// debug-replay guard. This defeats a checkout's `apps/desktop/.env` override
/// without changing the configured address of normal desktop runs.
#[cfg(debug_assertions)]
fn debug_replay_api_url_from_values(
    replay_opt_in: Option<&str>,
    data_dir: Option<&str>,
    token: Option<&str>,
    user_id: Option<&str>,
    api_url: Option<&str>,
) -> Option<String> {
    let replay_isolated = replay_opt_in.is_some_and(|value| value.trim() == "1")
        && [data_dir, token, user_id]
            .into_iter()
            .all(|value| value.is_some_and(|value| !value.trim().is_empty()));
    replay_isolated.then(|| trimmed_nonempty(api_url)).flatten()
}

pub fn api_base_url() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Some(url) = debug_replay_api_url_from_values(
        std::env::var("LUMEN_TEST_REPLAY").ok().as_deref(),
        std::env::var("LUMEN_TEST_DATA_DIR").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_TOKEN").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_USER_ID").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_URL").ok().as_deref(),
    ) {
        return Some(url);
    }
    if let Some(url) = option_env!("LUMEN_API_URL") {
        if let Some(url) = trimmed_nonempty(Some(url)) {
            return Some(url);
        }
    }
    trimmed_nonempty(std::env::var("LUMEN_API_URL").ok().as_deref())
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::debug_replay_api_url_from_values;

    #[test]
    fn isolated_replay_url_requires_every_explicit_guard() {
        assert_eq!(
            debug_replay_api_url_from_values(
                Some("1"),
                Some("/tmp/lumen-replay"),
                Some("token"),
                Some("user"),
                Some(" http://127.0.0.1:8787 ")
            ),
            Some("http://127.0.0.1:8787".to_string())
        );
        assert!(debug_replay_api_url_from_values(
            Some("1"),
            Some("/tmp/lumen-replay"),
            Some("token"),
            None,
            Some("http://127.0.0.1:8787")
        )
        .is_none());
        assert!(debug_replay_api_url_from_values(
            Some("1"),
            Some("/tmp/lumen-replay"),
            Some("token"),
            Some("user"),
            Some("  ")
        )
        .is_none());
        assert!(debug_replay_api_url_from_values(
            None,
            Some("/tmp/lumen-replay"),
            Some("token"),
            Some("user"),
            Some("http://127.0.0.1:8787")
        )
        .is_none());
    }
}

/// Release builds set `LUMEN_MANAGED_RELEASE=1` at compile time to disable BYOK paths.
#[allow(dead_code)]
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
    cloud_platform_configured() && supabase_auth::cloud_session_active()
}

pub fn managed_sign_in_required_message() -> String {
    "Sign in under Settings → Storage & backup to use transcription and AI with your Lumen plan."
        .to_string()
}

/// Ensures a usable Supabase JWT when the Lumen cloud API is configured.
pub fn require_managed_cloud_session() -> Result<(), String> {
    if !cloud_platform_configured() {
        return Ok(());
    }
    supabase_auth::cloud_api_access_token()
        .map(|_| ())
        .map_err(|e| {
            if e == "sign in required" {
                managed_sign_in_required_message()
            } else {
                e
            }
        })
}

pub(crate) fn bearer_token() -> Result<String, String> {
    supabase_auth::cloud_api_access_token().map_err(|e| {
        if e == "sign in required" {
            managed_sign_in_required_message()
        } else {
            e
        }
    })
}

pub(crate) fn client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTokenResponse {
    pub token: String,
    #[allow(dead_code)]
    pub expires_at_ms: i64,
    #[allow(dead_code)]
    pub region: String,
}

pub fn fetch_entitlements() -> Result<SignedEntitlement, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    let url = format!("{}/me/entitlements", base.trim_end_matches('/'));
    let resp = client(DEFAULT_TIMEOUT_SECS)?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .map_err(|e| format!("entitlements request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("entitlements http {}", resp.status()));
    }
    let signed: SignedEntitlement = parse_signed_cloud_response(resp, "entitlements")?;
    store_entitlement(signed.clone())?;
    Ok(signed)
}

pub fn fetch_config() -> Result<SignedConfig, String> {
    fetch_config_with_timeout(DEFAULT_TIMEOUT_SECS)
}

/// Fetch a fresh signed config on the record-start path. Keep this bounded so
/// an offline control plane never makes the recording button feel stuck; an
/// already-verified cache remains usable on a timeout.
pub fn fetch_config_for_live_start() -> Result<SignedConfig, String> {
    fetch_config_with_timeout(2)
}

fn fetch_config_with_timeout(timeout_secs: u64) -> Result<SignedConfig, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    let url = format!("{}/me/config", base.trim_end_matches('/'));
    let resp = client(timeout_secs)?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .map_err(|e| format!("config request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("config http {}", resp.status()));
    }
    let signed: SignedConfig = parse_signed_cloud_response(resp, "config")?;
    store_config(signed.clone())?;
    Ok(signed)
}

fn parse_signed_cloud_response<T: serde::de::DeserializeOwned>(
    resp: reqwest::blocking::Response,
    label: &str,
) -> Result<T, String> {
    let body = resp.text().map_err(|e| format!("{label} body: {e}"))?;
    let wire: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("{label} json: {e}"))?;
    super::entitlements::verify_signed_envelope_from_wire(&wire, label)?;
    serde_json::from_value(wire).map_err(|e| format!("{label} decode: {e}"))
}

pub fn refresh_platform_cache() -> Result<(), String> {
    fetch_entitlements()?;
    fetch_config()?;
    Ok(())
}

pub fn claim_trial(device_fingerprint: &str) -> Result<TrialClaimPayload, String> {
    let fingerprint = device_fingerprint.trim();
    if fingerprint.len() < 8 {
        return Err("device fingerprint unavailable".to_string());
    }
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    let url = format!("{}/trial/claim", base.trim_end_matches('/'));
    let resp = client(DEFAULT_TIMEOUT_SECS)?
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&json!({ "deviceFingerprint": fingerprint }))
        .send()
        .map_err(|e| format!("trial claim request failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().map_err(|e| format!("trial claim body: {e}"))?;
    if status.is_success() {
        return serde_json::from_str(&body).map_err(|e| format!("trial claim json: {e}"));
    }
    if status.as_u16() == 409 {
        let reason = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
            .unwrap_or_else(|| "conflict".to_string());
        return Ok(TrialClaimPayload {
            ok: false,
            minutes: None,
            ai_credits: None,
            reason: Some(reason),
        });
    }
    Err(format!("trial claim http {status}: {body}"))
}

fn request_session_token(
    session_id: &str,
    expected_vendor: Option<&str>,
    language: Option<&str>,
) -> Result<SessionTokenResponse, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    let url = format!("{}/session/token", base.trim_end_matches('/'));
    let payload = session_token_payload(session_id, expected_vendor, language);
    let resp = client(DEFAULT_TIMEOUT_SECS)?
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&payload)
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

fn session_token_payload(
    session_id: &str,
    expected_vendor: Option<&str>,
    language: Option<&str>,
) -> serde_json::Value {
    let mut payload = match expected_vendor {
        Some(vendor) => json!({ "sessionId": session_id, "expectedVendor": vendor }),
        None => json!({ "sessionId": session_id, "allowPrestreamFallback": true }),
    };
    if let Some(language) = language {
        payload["language"] = json!(language);
    }
    payload
}

/// First credential for a meeting: the server may try its configured vendor
/// chain because no audio has left the device yet.
pub fn mint_session_token(
    session_id: &str,
    language: Option<&str>,
) -> Result<SessionTokenResponse, String> {
    request_session_token(session_id, None, language)
}

/// Credential refresh for an active direct stream. Pin the already-selected
/// vendor so a reconnect can never become an implicit mid-meeting processor
/// switch.
pub fn remint_session_token(
    session_id: &str,
    expected_vendor: &str,
) -> Result<SessionTokenResponse, String> {
    request_session_token(session_id, Some(expected_vendor), None)
}

pub fn close_session(session_id: &str) {
    if let (Some(base), Ok(token)) = (api_base_url(), bearer_token()) {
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

/// Refresh the server-side liveness clock for an active live session. The
/// desktop calls this on a timer so a long meeting is never reaped as a stale
/// (orphaned) session; an ungraceful exit simply stops calling it and the slot
/// frees itself within the server TTL. Fire-and-forget, like `close_session`.
pub fn heartbeat_session(session_id: &str) {
    if let (Some(base), Ok(token)) = (api_base_url(), bearer_token()) {
        let url = format!("{}/session/heartbeat", base.trim_end_matches('/'));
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

pub fn cloud_vendor_unconfigured_message() -> String {
    "Cloud transcription is not configured on the Lumen API server. The operator must set LUMEN_SPEECHMATICS_API_KEY on apps/api (Speechmatics portal → API keys) and restart the API, then try again.".to_string()
}

fn parse_cloud_vendor_error(status: reqwest::StatusCode, body: &str) -> Option<String> {
    if status.as_u16() == 503 && body.contains("speechmatics_unconfigured") {
        return Some(cloud_vendor_unconfigured_message());
    }
    None
}

/// Gate batch STT on quota, then mint a short-lived Speechmatics batch API key.
///
/// Retained for the legacy client-direct batch path; managed batch now uploads through
/// [`proxy_batch_transcribe`] so the desktop never receives a vendor batch key.
#[allow(dead_code)]
pub fn gate_and_mint_batch_token(
    meeting_id: &str,
    duration_seconds: u64,
    language: &str,
    reprocess: bool,
) -> Result<BatchTokenResponse, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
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
            "reprocess": reprocess,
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
        .json(&json!({ "reprocess": reprocess, "language": language }))
        .send()
        .map_err(|e| format!("batch token request failed: {e}"))?;
    if batch_resp.status() == 402 {
        let body = batch_resp.text().unwrap_or_default();
        return Err(format!("quota_blocked: {body}"));
    }
    if !batch_resp.status().is_success() {
        let status = batch_resp.status();
        let body = batch_resp.text().unwrap_or_default();
        if let Some(msg) = parse_cloud_vendor_error(status, &body) {
            return Err(msg);
        }
        return Err(format!("batch token http {status}: {body}"));
    }
    let batch_token: BatchTokenResponse = batch_resp
        .json()
        .map_err(|e| format!("batch token json: {e}"))?;
    if batch_token.token.starts_with("fake-batch-token") {
        return Err(cloud_vendor_unconfigured_message());
    }
    Ok(batch_token)
}

/// Proxy batch transcription through `apps/api`: upload the decrypted WAV; the server submits
/// the Speechmatics job with its master key and returns the `json-v2` transcript root. The
/// desktop never sees a vendor key on this path.
pub fn proxy_batch_transcribe(
    meeting_id: &str,
    wav_path: &Path,
    duration_seconds: u64,
    language: &str,
    fallback_language: &str,
    reprocess: bool,
) -> Result<serde_json::Value, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    let url = format!("{}/transcribe/batch", base.trim_end_matches('/'));

    let audio = std::fs::read(wav_path)
        .map_err(|e| format!("failed to read decrypted audio {}: {e}", wav_path.display()))?;
    if audio.is_empty() {
        return Err(
            "Decrypted recording is empty — recording file may be missing or corrupt.".into(),
        );
    }
    let boundary = format!("LumenBatch{}", uuid::Uuid::new_v4().as_simple());
    let mut body = Vec::with_capacity(audio.len() + 1024);
    fn field(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    field(&mut body, &boundary, "meetingId", meeting_id);
    field(
        &mut body,
        &boundary,
        "durationSeconds",
        &duration_seconds.to_string(),
    );
    field(&mut body, &boundary, "language", language);
    field(&mut body, &boundary, "fallbackLanguage", fallback_language);
    field(&mut body, &boundary, "reprocess", &reprocess.to_string());
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"audio\"; filename=\"session.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(&audio);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let resp = client(BATCH_PROXY_TIMEOUT_SECS)?
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .map_err(|e| format!("batch proxy request failed: {e}"))?;
    if resp.status() == 402 || resp.status() == 429 {
        let body = resp.text().unwrap_or_default();
        return Err(format!("quota_blocked: {body}"));
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        if let Some(msg) = parse_cloud_vendor_error(status, &body) {
            return Err(msg);
        }
        return Err(format!(
            "batch proxy http {status}: {}",
            body.chars().take(400).collect::<String>()
        ));
    }
    let parsed: serde_json::Value = resp.json().map_err(|e| format!("batch proxy json: {e}"))?;
    parsed
        .get("transcript")
        .cloned()
        .ok_or_else(|| "batch proxy: missing transcript in response".to_string())
}

pub fn wav_duration_seconds(path: &Path) -> u64 {
    let reader = hound::WavReader::open(path).ok();
    reader
        .map(|r| {
            let spec = r.spec();
            if spec.sample_rate == 0 {
                return 0;
            }
            (r.len() as u64).div_ceil(spec.sample_rate as u64)
        })
        .unwrap_or(0)
}

/// One completion from the managed LLM proxy.
///
/// `finish_reason` is the provider's stop reason, forwarded verbatim by the
/// control plane as `finishReason` (`apps/api/src/app.ts`, from
/// `LlmChatResult.finishReason` in `providers/llm.ts`). It is carried here
/// rather than dropped because a completion cut off at the token ceiling and a
/// completion that simply failed to cite the transcript are **indistinguishable
/// in the reply text**: both end with an uncited trailing claim that the
/// evidence guard removes. Without this field the managed path reported a
/// length cut-off as "I couldn't verify that answer against this meeting's
/// transcript", which is both wrong and unactionable (LUM-0166).
pub struct ProxyCompletion {
    pub content: String,
    /// `Some("length")` on a token-ceiling cut-off, `Some("stop")` on a normal
    /// finish, `None` when the provider did not report one.
    pub finish_reason: Option<String>,
}

/// Proxy recap or chat through `apps/api` (server injects AssemblyAI key).
pub fn proxy_llm(
    endpoint: &str,
    meeting_id: &str,
    messages: &[(&str, &str)],
) -> Result<ProxyCompletion, String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    proxy_llm_at(&base, &token, endpoint, meeting_id, messages)
}

/// `proxy_llm` with the address and credential supplied by the caller.
///
/// Split out purely so the wire hop can be replayed against a loopback server
/// in a test without setting `LUMEN_API_URL`, which is process-global and would
/// race the rest of the parallel suite.
fn proxy_llm_at(
    base: &str,
    token: &str,
    endpoint: &str,
    meeting_id: &str,
    messages: &[(&str, &str)],
) -> Result<ProxyCompletion, String> {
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
    parse_proxy_completion(&parsed, endpoint)
}

/// Read the control plane's chat/recap response body.
///
/// The key is `finishReason` — camelCase, flat, alongside `content`. It is
/// deliberately matched exactly and not also accepted as `finish_reason`: a
/// tolerant reader would have silently kept passing `None` if the server
/// renamed the field, which is the exact failure this fix exists to end.
fn parse_proxy_completion(
    parsed: &serde_json::Value,
    endpoint: &str,
) -> Result<ProxyCompletion, String> {
    let content = parsed
        .get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("{endpoint}: missing content in response"))?;
    let finish_reason = parsed
        .get("finishReason")
        .and_then(|c| c.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok(ProxyCompletion {
        content,
        finish_reason,
    })
}

/// LUM-0166. Returns the whole completion, like `proxy_chat` already does.
///
/// This used to be `.map(|completion| completion.content)` — the provider's stop
/// reason arrived on the wire (`app.ts` serves `/recap` through the same
/// `proxyAi` handler as `/chat`), was parsed into `ProxyCompletion`, and was
/// thrown away one `.map` from its only caller. A recap cut off at the model's
/// output ceiling then reached the user as "the model returned invalid JSON,
/// try again" — a misattributed, unactionable error that costs a second paid
/// repair call against the same ceiling.
pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<ProxyCompletion, String> {
    proxy_llm("recap", meeting_id, messages)
}

pub fn proxy_chat(meeting_id: &str, messages: &[(&str, &str)]) -> Result<ProxyCompletion, String> {
    proxy_llm("chat", meeting_id, messages)
}

/// Cross-meeting ask (LUM-0059): same chat pipeline server-side, but metered as
/// `chat.cross_meeting.complete` so retrieval-heavy context is margin-visible.
pub fn proxy_chat_cross(
    meeting_id: &str,
    messages: &[(&str, &str)],
) -> Result<ProxyCompletion, String> {
    proxy_llm("chat-cross", meeting_id, messages)
}

pub fn build_status(now_ms: i64) -> CloudStatusPayload {
    let managed = is_managed_mode();
    let entitlement = super::entitlements::cached_entitlement_payload()
        .map(super::usage::overlay_entitlement_snapshot);
    let snapshot_usable = entitlement
        .as_ref()
        .map(|e| super::entitlements::is_snapshot_usable(e, now_ms))
        .unwrap_or(false);
    let config = super::entitlements::trusted_config();
    CloudStatusPayload {
        managed_mode: managed,
        entitlement,
        config,
        snapshot_usable,
        api_base: api_base_url(),
        account_portal_url: account_portal_url(),
    }
}

/// Browser URL for plan management / billing (landing account page).
pub fn account_portal_url() -> Option<String> {
    if let Some(url) = option_env!("LUMEN_ACCOUNT_URL") {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(url) = std::env::var("LUMEN_ACCOUNT_URL") {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    match api_base_url()?.as_str() {
        u if u.contains("127.0.0.1:8787") || u.contains("localhost:8787") => {
            Some("http://127.0.0.1:1450/account".to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod proxy_completion_tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::{parse_proxy_completion, proxy_llm_at, session_token_payload};

    #[test]
    fn session_token_payload_omits_absent_language_and_preserves_manual_language() {
        assert_eq!(
            session_token_payload("meeting-auto", None, None).to_string(),
            r#"{"allowPrestreamFallback":true,"sessionId":"meeting-auto"}"#
        );
        assert_eq!(
            session_token_payload("meeting-bn", None, Some("bn-BD")).to_string(),
            r#"{"allowPrestreamFallback":true,"language":"bn-BD","sessionId":"meeting-bn"}"#
        );
        assert_eq!(
            session_token_payload("meeting-refresh", Some("soniox"), None).to_string(),
            r#"{"expectedVendor":"soniox","sessionId":"meeting-refresh"}"#
        );
    }

    /// Serve exactly one HTTP request with `body`, then close. Returns the
    /// bound address.
    fn serve_once(body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("addr").to_string();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(response.as_bytes());
            let _ = sock.flush();
        });
        format!("http://{addr}")
    }

    /// Native replay of the hop that was broken: a real reqwest round trip over
    /// a real loopback socket, against the exact body shape `apps/api` emits
    /// (`{ content, usage, finishReason }` — flat, camelCase, `app.ts`). Reading
    /// the diff would not have caught a key-name mismatch; this does.
    #[test]
    fn a_length_cutoff_survives_the_managed_wire_hop() {
        let base = serve_once(
            r#"{"content":"Ship on Tuesday. [01:10] And then we","usage":{"inTokens":10,"outTokens":2048},"finishReason":"length"}"#,
        );
        let completion = proxy_llm_at(&base, "test-token", "chat", "m-1", &[("user", "hi")])
            .expect("proxy call");
        assert_eq!(completion.content, "Ship on Tuesday. [01:10] And then we");
        assert_eq!(
            completion.finish_reason.as_deref(),
            Some("length"),
            "the stop reason must survive the managed hop"
        );
    }

    /// LUM-0166. The same hop for `/recap`, which `app.ts:1101` serves through
    /// the very same `proxyAi` handler as `/chat` — so the stop reason was on
    /// the wire for recap all along and `proxy_recap` discarded it with a
    /// `.map(|c| c.content)`. This is the byte-exact body that handler emits,
    /// `usage` block included, against a real socket.
    #[test]
    fn a_length_cutoff_survives_the_recap_hop_too() {
        let base = serve_once(
            r#"{"content":"{\"title\":\"Q3 planning\",\"sections\":[{\"title\":\"Decisions\",\"content\":\"We agreed to ship on Tues","usage":{"inTokens":9000,"outTokens":16384},"finishReason":"length"}"#,
        );
        let completion = proxy_llm_at(&base, "test-token", "recap", "m-1", &[("user", "hi")])
            .expect("proxy call");
        assert_eq!(
            completion.finish_reason.as_deref(),
            Some("length"),
            "a recap cut off at the output ceiling must be reported as truncated, not as \
             invalid JSON"
        );
        assert!(
            completion.content.ends_with("ship on Tues"),
            "the partial body must reach the caller intact so the cause is unambiguous"
        );
    }

    #[test]
    fn a_normal_finish_survives_too() {
        let base = serve_once(r#"{"content":"Done. [01:10]","finishReason":"stop"}"#);
        let completion = proxy_llm_at(&base, "test-token", "chat", "m-1", &[("user", "hi")])
            .expect("proxy call");
        assert_eq!(completion.finish_reason.as_deref(), Some("stop"));
    }

    #[test]
    fn an_absent_or_blank_finish_reason_is_none_not_a_false_stop() {
        // The server omits the key entirely when the provider did not report
        // one (`...(result.finishReason ? { finishReason } : {})`). That must
        // read as "unknown", never as a confident "stop".
        for body in [
            r#"{"content":"hello"}"#,
            r#"{"content":"hello","finishReason":""}"#,
            r#"{"content":"hello","finishReason":"   "}"#,
            r#"{"content":"hello","finishReason":null}"#,
            // Guards the deliberate choice not to accept snake_case: if the
            // server ever renames the field, this must read as unknown rather
            // than keep silently working through a tolerant alias.
            r#"{"content":"hello","finish_reason":"length"}"#,
        ] {
            let parsed: serde_json::Value = serde_json::from_str(body).expect("json");
            let completion = parse_proxy_completion(&parsed, "chat").expect("parse");
            assert_eq!(completion.finish_reason, None, "body was {body}");
        }
    }

    #[test]
    fn a_missing_content_is_still_an_error() {
        let parsed: serde_json::Value =
            serde_json::from_str(r#"{"finishReason":"length"}"#).expect("json");
        assert!(parse_proxy_completion(&parsed, "chat").is_err());
    }
}
