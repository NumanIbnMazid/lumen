//! Speaker-correction + named-speaker cloud sync client (LUM-0025).
//!
//! Mirrors the `@lumen/api` `/sync/*` endpoints: push local writes with PUT
//! (per-row OCC: each write declares its `baseRevision`), pull the server set
//! with GET on startup. A 409 response is not an error — it carries the applied
//! rows plus the conflicts (server state) the caller must rebase onto.
//!
//! The client + wire types are complete and tested here; wiring the push/pull
//! into the desktop startup + correction-change flows is the follow-up UX slice.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::api_client::{api_base_url, bearer_token, client};

const SYNC_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerCorrection {
    pub id: String,
    pub meeting_id: String,
    pub segment_ref: String,
    pub from_label: String,
    pub to_label: String,
    pub named_speaker_id: Option<String>,
    pub corrected_at: i64,
    pub device_id: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerCorrectionWrite {
    pub id: String,
    pub meeting_id: String,
    pub segment_ref: String,
    pub from_label: String,
    pub to_label: String,
    pub named_speaker_id: Option<String>,
    pub corrected_at: i64,
    pub device_id: String,
    pub base_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NamedSpeaker {
    pub id: String,
    pub display_name: String,
    pub embedding_ref: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub device_id: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NamedSpeakerWrite {
    pub id: String,
    pub display_name: String,
    pub embedding_ref: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub device_id: String,
    pub base_revision: i64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict<T> {
    pub id: String,
    pub server: T,
}

/// Result of a sync push. Non-conflicting writes are always applied (partial
/// success); `conflicts` is non-empty only when the server refused a stale write.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome<T> {
    #[serde(default = "Vec::new")]
    pub applied: Vec<T>,
    #[serde(default = "Vec::new")]
    pub conflicts: Vec<SyncConflict<T>>,
}

impl<T> SyncOutcome<T> {
    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }
}

/// Parse a `/sync/*` PUT response. 200 and 409 both carry `{ applied, conflicts }`
/// (409 adds an ignored `error` field); anything else is a transport/auth failure.
fn parse_sync_outcome<T: serde::de::DeserializeOwned>(
    status: u16,
    body: &str,
) -> Result<SyncOutcome<T>, String> {
    match status {
        200 | 409 => serde_json::from_str(body).map_err(|e| format!("sync response decode: {e}")),
        401 => Err("sign in required".to_string()),
        other => Err(format!(
            "sync http {other}: {}",
            body.chars().take(300).collect::<String>()
        )),
    }
}

fn sync_base() -> Result<(String, String), String> {
    let base = api_base_url().ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let token = bearer_token()?;
    Ok((base.trim_end_matches('/').to_string(), token))
}

fn put_sync<T: serde::de::DeserializeOwned>(
    path: &str,
    body: serde_json::Value,
) -> Result<SyncOutcome<T>, String> {
    let (base, token) = sync_base()?;
    let url = format!("{base}{path}");
    let resp = client(SYNC_TIMEOUT_SECS)?
        .put(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .map_err(|e| format!("sync push failed: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp.text().map_err(|e| format!("sync body: {e}"))?;
    parse_sync_outcome(status, &text)
}

/// Push local speaker corrections. PUT /sync/speaker-corrections.
pub fn push_speaker_corrections(
    writes: &[SpeakerCorrectionWrite],
) -> Result<SyncOutcome<SpeakerCorrection>, String> {
    put_sync(
        "/sync/speaker-corrections",
        json!({ "corrections": writes }),
    )
}

/// Pull all speaker corrections for the user (optionally a single meeting).
pub fn pull_speaker_corrections(
    meeting_id: Option<&str>,
) -> Result<Vec<SpeakerCorrection>, String> {
    let (base, token) = sync_base()?;
    let query = meeting_id
        .map(|m| format!("?meetingId={}", urlencoding::encode(m)))
        .unwrap_or_default();
    let url = format!("{base}/sync/speaker-corrections{query}");
    let resp = client(SYNC_TIMEOUT_SECS)?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .map_err(|e| format!("sync pull failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("sync pull http {}", resp.status()));
    }
    #[derive(Deserialize)]
    struct ListResp {
        corrections: Vec<SpeakerCorrection>,
    }
    let parsed: ListResp = resp.json().map_err(|e| format!("sync pull json: {e}"))?;
    Ok(parsed.corrections)
}

/// Push local named-speaker profiles. PUT /sync/named-speakers.
pub fn push_named_speakers(
    writes: &[NamedSpeakerWrite],
) -> Result<SyncOutcome<NamedSpeaker>, String> {
    put_sync("/sync/named-speakers", json!({ "speakers": writes }))
}

/// Pull all named-speaker profiles for the user.
pub fn pull_named_speakers() -> Result<Vec<NamedSpeaker>, String> {
    let (base, token) = sync_base()?;
    let url = format!("{base}/sync/named-speakers");
    let resp = client(SYNC_TIMEOUT_SECS)?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .map_err(|e| format!("sync pull failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("sync pull http {}", resp.status()));
    }
    #[derive(Deserialize)]
    struct ListResp {
        speakers: Vec<NamedSpeaker>,
    }
    let parsed: ListResp = resp.json().map_err(|e| format!("sync pull json: {e}"))?;
    Ok(parsed.speakers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_200_applied_outcome_with_no_conflicts() {
        let body = r#"{"applied":[{"id":"c1","meetingId":"m1","segmentRef":"s1","fromLabel":"S2","toLabel":"Rahim","namedSpeakerId":null,"correctedAt":1,"deviceId":"d","revision":1}],"conflicts":[]}"#;
        let out: SyncOutcome<SpeakerCorrection> = parse_sync_outcome(200, body).unwrap();
        assert_eq!(out.applied.len(), 1);
        assert_eq!(out.applied[0].to_label, "Rahim");
        assert!(!out.has_conflicts());
    }

    #[test]
    fn parses_a_409_conflict_outcome_carrying_server_state() {
        let body = r#"{"error":"conflict","applied":[],"conflicts":[{"id":"c1","server":{"id":"c1","meetingId":"m1","segmentRef":"s1","fromLabel":"S2","toLabel":"Rahim","namedSpeakerId":null,"correctedAt":1,"deviceId":"d","revision":1}}]}"#;
        let out: SyncOutcome<SpeakerCorrection> = parse_sync_outcome(409, body).unwrap();
        assert!(out.has_conflicts());
        assert_eq!(out.conflicts[0].server.revision, 1);
        assert_eq!(out.conflicts[0].server.to_label, "Rahim");
    }

    #[test]
    fn parses_named_speaker_outcomes() {
        let body = r#"{"applied":[{"id":"spk1","displayName":"Rahim","embeddingRef":null,"createdAt":1,"updatedAt":1,"deviceId":"d","revision":1}],"conflicts":[]}"#;
        let out: SyncOutcome<NamedSpeaker> = parse_sync_outcome(200, body).unwrap();
        assert_eq!(out.applied[0].display_name, "Rahim");
    }

    #[test]
    fn maps_401_to_sign_in_required_and_other_status_to_error() {
        let err = parse_sync_outcome::<SpeakerCorrection>(401, "").unwrap_err();
        assert_eq!(err, "sign in required");
        let err = parse_sync_outcome::<SpeakerCorrection>(500, "boom").unwrap_err();
        assert!(err.contains("sync http 500"));
    }

    #[test]
    fn write_serialises_base_revision_and_omits_revision() {
        let w = SpeakerCorrectionWrite {
            id: "c1".into(),
            meeting_id: "m1".into(),
            segment_ref: "s1".into(),
            from_label: "S2".into(),
            to_label: "Rahim".into(),
            named_speaker_id: None,
            corrected_at: 1,
            device_id: "d".into(),
            base_revision: 0,
        };
        let v = serde_json::to_value(&w).unwrap();
        assert_eq!(v.get("baseRevision").and_then(|x| x.as_i64()), Some(0));
        assert!(v.get("revision").is_none());
    }
}
