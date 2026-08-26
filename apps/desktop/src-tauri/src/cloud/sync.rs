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

// ---------------------------------------------------------------------------
// Sync-plane flag (LUM-0033 phased migration, decision 9b2ff08e).
// `LUMEN_SYNC_PLANE=postgres` enables the SHADOW DUAL-WRITE of voice profiles
// to the Postgres plane alongside the primary Turso push. Default: turso only.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPlane {
    Turso,
    Postgres,
}

/// Pure parse so the flag semantics are testable: only the exact value
/// `postgres` (case-insensitive, trimmed) opts in; anything else is Turso.
pub fn parse_sync_plane(raw: Option<&str>) -> SyncPlane {
    match raw.map(|s| s.trim().to_ascii_lowercase()) {
        Some(ref v) if v == "postgres" => SyncPlane::Postgres,
        _ => SyncPlane::Turso,
    }
}

pub fn sync_plane() -> SyncPlane {
    parse_sync_plane(std::env::var("LUMEN_SYNC_PLANE").ok().as_deref())
}

/// From a push outcome, build the rebased writes for conflicted rows:
/// last-write-wins (decision D2/52ff7fd5) — re-send our content against the
/// server's current revision. Pure, so the rebase rule is testable.
pub fn rebase_conflicted_named_speakers(
    outcome: &SyncOutcome<NamedSpeaker>,
    original: &[NamedSpeakerWrite],
) -> Vec<NamedSpeakerWrite> {
    outcome
        .conflicts
        .iter()
        .filter_map(|c| {
            original
                .iter()
                .find(|w| w.id == c.id)
                .map(|w| NamedSpeakerWrite {
                    base_revision: c.server.revision,
                    ..w.clone()
                })
        })
        .collect()
}

/// Proof that a named-speaker write has been checked against the biometric
/// egress scope (LUM-0145).
///
/// The private field is the point: a `NamedSpeakerEgressScope` cannot be
/// constructed anywhere except [`NamedSpeakerEgressScope::from_egress_scope`],
/// so no future call site can reach [`push_named_speakers_lww`] without first
/// having resolved the scope through
/// `crate::crypto::voiceprint_key::voiceprint_egress_scope`.
#[derive(Debug, Clone)]
pub struct NamedSpeakerEgressScope(Option<String>);

impl NamedSpeakerEgressScope {
    /// Wrap the result of the `voiceprint_egress_scope` choke point. `None`
    /// (no consent, no self-profile marker, or the scope lookup failed) means
    /// nothing may be pushed.
    pub fn from_egress_scope(scope: Option<String>) -> Self {
        Self(scope)
    }

    /// A scope that permits nothing. Used when the scope could not be read at
    /// all — an unreadable consent record must mean "do not send", never
    /// "send everything".
    pub fn denied() -> Self {
        Self(None)
    }

    fn permits(&self, id: &str) -> bool {
        self.0.as_deref() == Some(id)
    }
}

/// Push with ONE last-write-wins rebase retry on conflicts. Returns the number
/// of rows applied across both attempts. Best-effort caller-side logging.
///
/// FAILS CLOSED (LUM-0145): `writes` is filtered to the consented self profile
/// before any HTTP call. `/sync/named-speakers` carries speaker *display names*
/// — for third-party profiles that is another person's name, personal data
/// belonging to someone who is not the account holder and has consented to
/// nothing. An empty filtered set short-circuits with zero network traffic, so
/// a device with no consent record makes no request at all.
pub fn push_named_speakers_lww(
    writes: &[NamedSpeakerWrite],
    scope: &NamedSpeakerEgressScope,
) -> Result<usize, String> {
    let permitted: Vec<NamedSpeakerWrite> = writes
        .iter()
        .filter(|w| scope.permits(&w.id))
        .cloned()
        .collect();
    let withheld = writes.len() - permitted.len();
    if withheld > 0 {
        log::debug!(
            "[named-speakers] withheld {withheld} row(s) outside the consented egress scope"
        );
    }
    if permitted.is_empty() {
        return Ok(0);
    }
    let writes = &permitted[..];
    let first = push_named_speakers(writes)?;
    let mut applied = first.applied.len();
    if first.has_conflicts() {
        let rebased = rebase_conflicted_named_speakers(&first, writes);
        if !rebased.is_empty() {
            let second = push_named_speakers(&rebased)?;
            applied += second.applied.len();
        }
    }
    Ok(applied)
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

    // --- sync-plane flag + last-write-wins rebase (LUM-0033 dual-write) ---

    #[test]
    fn sync_plane_defaults_to_turso_and_only_postgres_opts_in() {
        assert_eq!(parse_sync_plane(None), SyncPlane::Turso);
        assert_eq!(parse_sync_plane(Some("")), SyncPlane::Turso);
        assert_eq!(parse_sync_plane(Some("turso")), SyncPlane::Turso);
        assert_eq!(parse_sync_plane(Some("yes")), SyncPlane::Turso);
        assert_eq!(parse_sync_plane(Some("Postgres")), SyncPlane::Postgres);
        assert_eq!(parse_sync_plane(Some("  postgres ")), SyncPlane::Postgres);
    }

    /// Fail-closed proof for the name path (LUM-0145): with no consent the
    /// egress scope is `None`, every write is filtered out, and
    /// `push_named_speakers_lww` returns without attempting any HTTP call.
    ///
    /// This test runs with no sync base URL or token configured, so if the
    /// filter ever regressed the call would reach `sync_base()` and fail —
    /// `Ok(0)` therefore proves no request was attempted.
    #[test]
    fn no_consent_scope_pushes_no_named_speakers_and_makes_no_request() {
        let writes = vec![
            NamedSpeakerWrite {
                id: "vp-me".into(),
                display_name: "Me".into(),
                embedding_ref: None,
                created_at: 1,
                updated_at: 1,
                device_id: "dev-a".into(),
                base_revision: 0,
            },
            NamedSpeakerWrite {
                id: "vp-colleague".into(),
                display_name: "Rahim".into(),
                embedding_ref: None,
                created_at: 1,
                updated_at: 1,
                device_id: "dev-a".into(),
                base_revision: 0,
            },
        ];

        let denied = NamedSpeakerEgressScope::denied();
        assert_eq!(push_named_speakers_lww(&writes, &denied).unwrap(), 0);

        let no_consent = NamedSpeakerEgressScope::from_egress_scope(None);
        assert_eq!(push_named_speakers_lww(&writes, &no_consent).unwrap(), 0);

        // A scope naming a profile that is not in the batch also sends nothing.
        let other = NamedSpeakerEgressScope::from_egress_scope(Some("vp-someone-else".into()));
        assert_eq!(push_named_speakers_lww(&writes, &other).unwrap(), 0);
    }

    /// The scope permits exactly its own id — never a sibling in the same batch.
    #[test]
    fn named_speaker_scope_permits_only_the_consented_self_profile() {
        let scope = NamedSpeakerEgressScope::from_egress_scope(Some("vp-me".into()));
        assert!(scope.permits("vp-me"));
        assert!(!scope.permits("vp-colleague"));
        assert!(!NamedSpeakerEgressScope::denied().permits("vp-me"));
    }

    #[test]
    fn rebase_reuses_our_content_against_the_server_revision() {
        let write = NamedSpeakerWrite {
            id: "spk1".into(),
            display_name: "Local Rahim".into(),
            embedding_ref: None,
            created_at: 1,
            updated_at: 9,
            device_id: "dev-a".into(),
            base_revision: 0,
        };
        let outcome = SyncOutcome::<NamedSpeaker> {
            applied: vec![],
            conflicts: vec![SyncConflict {
                id: "spk1".into(),
                server: ns("spk1", "Server Rahim", 5, "dev-b"),
            }],
        };
        let rebased = rebase_conflicted_named_speakers(&outcome, std::slice::from_ref(&write));
        assert_eq!(rebased.len(), 1);
        // Our content wins (last-write-wins), stamped on the server's revision.
        assert_eq!(rebased[0].display_name, "Local Rahim");
        assert_eq!(rebased[0].base_revision, 1);
    }

    #[test]
    fn rebase_ignores_conflicts_for_rows_we_did_not_send() {
        let outcome = SyncOutcome::<NamedSpeaker> {
            applied: vec![],
            conflicts: vec![SyncConflict {
                id: "other".into(),
                server: ns("other", "X", 5, "d"),
            }],
        };
        assert!(rebase_conflicted_named_speakers(&outcome, &[]).is_empty());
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
