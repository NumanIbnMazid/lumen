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

// ---------------------------------------------------------------------------
// Reconciliation (owner decisions D1-D3, 2026-07-05). Pure merge logic so the
// precedence rules are testable before any DB mutation is wired.
//
// D1: last-writer-wins among Manual assertions, compared by timestamp with
//     deviceId as a deterministic tie-break. A newer un-pushed local edit wins
//     over an older remote one. (Only Manual corrections ever sync.)
// D2: on a push 409 the caller adopts the server row (last-write-wins), no modal.
// D3: whole-label renames + named-speaker profiles only; per-line detach is local.
// ---------------------------------------------------------------------------

/// What the caller should do with a row after reconciling local vs remote.
#[derive(Debug, Clone, PartialEq)]
pub enum Reconciliation<T> {
    /// Remote is newer (or local absent): update the local store to this row.
    AdoptRemote(T),
    /// Local is newer / un-pushed: keep it and enqueue it for push.
    KeepLocalAndPush(T),
    /// Already identical: nothing to do.
    Unchanged,
}

/// D1 precedence for two comparable rows: returns true when `remote` should win.
/// Higher timestamp wins; ties break on the greater `deviceId` for determinism.
fn remote_wins(local_ts: i64, local_device: &str, remote_ts: i64, remote_device: &str) -> bool {
    match remote_ts.cmp(&local_ts) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => remote_device > local_device,
    }
}

/// Reconcile one named-speaker profile (local may be absent). Compares on
/// `updated_at` (D1). Identical content → Unchanged; otherwise the newer side wins.
pub fn reconcile_named_speaker(
    local: Option<&NamedSpeaker>,
    remote: &NamedSpeaker,
) -> Reconciliation<NamedSpeaker> {
    match local {
        None => Reconciliation::AdoptRemote(remote.clone()),
        Some(l) => {
            if l.display_name == remote.display_name && l.embedding_ref == remote.embedding_ref {
                Reconciliation::Unchanged
            } else if remote_wins(
                l.updated_at,
                &l.device_id,
                remote.updated_at,
                &remote.device_id,
            ) {
                Reconciliation::AdoptRemote(remote.clone())
            } else {
                Reconciliation::KeepLocalAndPush(l.clone())
            }
        }
    }
}

/// Reconcile one speaker correction (local may be absent). Compares on
/// `corrected_at` (D1). Identical target label → Unchanged.
pub fn reconcile_speaker_correction(
    local: Option<&SpeakerCorrection>,
    remote: &SpeakerCorrection,
) -> Reconciliation<SpeakerCorrection> {
    match local {
        None => Reconciliation::AdoptRemote(remote.clone()),
        Some(l) => {
            if l.to_label == remote.to_label && l.named_speaker_id == remote.named_speaker_id {
                Reconciliation::Unchanged
            } else if remote_wins(
                l.corrected_at,
                &l.device_id,
                remote.corrected_at,
                &remote.device_id,
            ) {
                Reconciliation::AdoptRemote(remote.clone())
            } else {
                Reconciliation::KeepLocalAndPush(l.clone())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ns(id: &str, name: &str, updated_at: i64, device: &str) -> NamedSpeaker {
        NamedSpeaker {
            id: id.into(),
            display_name: name.into(),
            embedding_ref: None,
            created_at: 1,
            updated_at,
            device_id: device.into(),
            revision: 1,
        }
    }

    fn corr(to_label: &str, corrected_at: i64, device: &str) -> SpeakerCorrection {
        SpeakerCorrection {
            id: "c1".into(),
            meeting_id: "m1".into(),
            segment_ref: "s1".into(),
            from_label: "S2".into(),
            to_label: to_label.into(),
            named_speaker_id: None,
            corrected_at,
            device_id: device.into(),
            revision: 1,
        }
    }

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

    // --- reconciliation (D1) ---

    #[test]
    fn adopts_remote_when_local_is_absent() {
        let r = reconcile_named_speaker(None, &ns("s", "Rahim", 5, "b"));
        assert_eq!(r, Reconciliation::AdoptRemote(ns("s", "Rahim", 5, "b")));
    }

    #[test]
    fn identical_rows_are_unchanged() {
        let local = ns("s", "Rahim", 5, "a");
        assert_eq!(
            reconcile_named_speaker(Some(&local), &ns("s", "Rahim", 9, "b")),
            Reconciliation::Unchanged
        );
    }

    #[test]
    fn newer_remote_wins_but_a_newer_unpushed_local_is_kept() {
        let local = ns("s", "Local name", 5, "a");
        // Remote newer → adopt remote.
        assert_eq!(
            reconcile_named_speaker(Some(&local), &ns("s", "Remote name", 9, "b")),
            Reconciliation::AdoptRemote(ns("s", "Remote name", 9, "b"))
        );
        // Local newer than remote → keep local, enqueue push.
        assert_eq!(
            reconcile_named_speaker(Some(&local), &ns("s", "Remote name", 2, "b")),
            Reconciliation::KeepLocalAndPush(local.clone())
        );
    }

    #[test]
    fn equal_timestamps_break_the_tie_on_device_id_deterministically() {
        let local = ns("s", "Local", 5, "a");
        // Same ts, remote deviceId "z" > "a" → remote wins.
        assert_eq!(
            reconcile_named_speaker(Some(&local), &ns("s", "Remote", 5, "z")),
            Reconciliation::AdoptRemote(ns("s", "Remote", 5, "z"))
        );
        // Same ts, remote deviceId "a" == local "a"? use a lower one → local wins.
        assert_eq!(
            reconcile_named_speaker(Some(&ns("s", "Local", 5, "m")), &ns("s", "Remote", 5, "a")),
            Reconciliation::KeepLocalAndPush(ns("s", "Local", 5, "m"))
        );
    }

    #[test]
    fn correction_reconcile_follows_the_same_last_writer_wins_rule() {
        let local = corr("Rahim", 5, "a");
        assert_eq!(
            reconcile_speaker_correction(Some(&local), &corr("Karim", 9, "b")),
            Reconciliation::AdoptRemote(corr("Karim", 9, "b"))
        );
        assert_eq!(
            reconcile_speaker_correction(Some(&local), &corr("Karim", 1, "b")),
            Reconciliation::KeepLocalAndPush(local.clone())
        );
        assert_eq!(
            reconcile_speaker_correction(Some(&local), &corr("Rahim", 99, "b")),
            Reconciliation::Unchanged
        );
    }

    // --- privacy invariant: voiceprints/embeddings never leave the device ---

    fn json_keys(v: &serde_json::Value) -> Vec<String> {
        v.as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default()
    }

    #[test]
    fn push_payloads_never_carry_voiceprint_or_embedding_vector_data() {
        // NamedSpeaker carries only an opaque `embeddingRef` handle, never the
        // vector; the wire shape must not grow a field that could leak biometrics.
        let ns = NamedSpeakerWrite {
            id: "s".into(),
            display_name: "Rahim".into(),
            embedding_ref: Some("local-handle-1".into()),
            created_at: 1,
            updated_at: 1,
            device_id: "d".into(),
            base_revision: 0,
        };
        let v = serde_json::to_value(&ns).unwrap();
        let keys = json_keys(&v);
        // Exact allow-list of synced fields — a new field must be a deliberate change here.
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(
            sorted,
            vec![
                "baseRevision",
                "createdAt",
                "deviceId",
                "displayName",
                "embeddingRef",
                "id",
                "updatedAt",
            ]
        );
        // No key hints at raw biometric payloads.
        for k in &keys {
            let lk = k.to_lowercase();
            assert!(!lk.contains("voiceprint"), "leaks voiceprint via `{k}`");
            assert!(!lk.contains("vector"), "leaks embedding vector via `{k}`");
            assert!(!lk.contains("identifier"), "leaks identifier via `{k}`");
        }
        // embeddingRef is a short opaque handle, not vector data.
        assert_eq!(
            v.get("embeddingRef").and_then(|x| x.as_str()),
            Some("local-handle-1")
        );

        // Speaker corrections carry no embedding-shaped field at all.
        let cw = SpeakerCorrectionWrite {
            id: "c".into(),
            meeting_id: "m".into(),
            segment_ref: "s".into(),
            from_label: "S2".into(),
            to_label: "Rahim".into(),
            named_speaker_id: None,
            corrected_at: 1,
            device_id: "d".into(),
            base_revision: 0,
        };
        for k in json_keys(&serde_json::to_value(&cw).unwrap()) {
            let lk = k.to_lowercase();
            assert!(
                !lk.contains("embedding") && !lk.contains("voiceprint") && !lk.contains("vector")
            );
        }
    }
}
