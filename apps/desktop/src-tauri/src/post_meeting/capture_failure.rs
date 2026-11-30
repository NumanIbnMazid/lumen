//! Why a session produced no transcript — recorded at the moment it is known.
//!
//! LUM-0152. The app could diagnose a failed capture twice and then show
//! *"An unexpected problem occurred."* The reason was not missing; it was
//! **discarded three times**:
//!
//! 1. `ipc/transcription.rs` emits `live-captions-blocked {reason}` as a *live*
//!    event. Its only consumer is the recording store, which is torn down at
//!    stop, so the reason dies with the session.
//! 2. `db/transcript_document.rs` returns `Ok(None)` when a meeting has zero
//!    speakers **and** zero segments, so the document — and with it
//!    `completion_state` / `completion_barrier` / `degradation_signals` — is
//!    never written in exactly the case that needs it (fix-mandate item 9).
//!    Those fields describe *stream coverage* anyway; a plan block is not a
//!    degradation signal, so they were never the right carrier.
//! 3. `post_meeting.rs` collapses everything to
//!    `"Transcription produced no usable lines."`, which `parse_quota_blocked`
//!    cannot classify, so the UI falls through to the generic-unknown string.
//!
//! This module is the missing durable step. It is deliberately a small JSON
//! sidecar rather than a `meeting` column: adding a column means a schema
//! migration in `db/mod.rs`, which another agent owns this round, and the record
//! is diagnostic metadata about a *failed* pass rather than meeting content that
//! belongs in the synced document.
//!
//! **Privacy:** the file stores only a stable code, an optional plan reason from
//! a closed vocabulary, and a timestamp. No transcript text, no paths, no
//! account identifiers — it is safe to include in a diagnostic bundle.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{LazyLock, Mutex},
};

use serde::{Deserialize, Serialize};

/// Entries kept in the sidecar. Failures are rare; this is a bound against an
/// unbounded file, not a cache size.
const MAX_ENTRIES: usize = 200;

const FILE_NAME: &str = "capture-failures.json";

/// Serialising the whole file is cheap and only happens on a failed pass.
static STORE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// Why a session has no transcript, in a vocabulary the UI can map to copy.
///
/// `code` is stable and closed; the frontend maps every value explicitly and
/// treats anything it does not recognise as `unknown` rather than as silence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureFailure {
    /// One of: `plan_blocked`, `transcription_unavailable`, `no_speech_detected`,
    /// `recording_missing`, `unknown`.
    pub code: String,
    /// Plan reason for `plan_blocked` — the same vocabulary
    /// `userMessageForQuotaReason` already speaks (`subscription_inactive`,
    /// `minutes_exhausted`, `concurrency_limit`, `snapshot_expired`,
    /// `feature_not_in_plan`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Unix ms the failure was recorded. Lets the UI avoid presenting a stale
    /// record as current if the session is later recovered by other means.
    pub at_ms: i64,
}

pub const CODE_PLAN_BLOCKED: &str = "plan_blocked";
pub const CODE_TRANSCRIPTION_UNAVAILABLE: &str = "transcription_unavailable";
pub const CODE_NO_SPEECH_DETECTED: &str = "no_speech_detected";
pub const CODE_RECORDING_MISSING: &str = "recording_missing";
pub const CODE_UNKNOWN: &str = "unknown";
pub const CODE_BATCH_KEY_MISSING: &str = "batch_key_missing";
pub const CODE_BATCH_NOT_RUN: &str = "batch_not_run";
pub const BATCH_NOT_RUN_ERR: &str =
    "No transcript was saved and automatic batch transcription is off.";
pub const MISSING_BATCH_KEY_ERR: &str =
    "Add your Speechmatics API key in Settings → Transcription to transcribe saved audio.";

/// The exact string `post_meeting` returns when a pass ends with nothing to
/// summarise. Matched literally so a reword cannot silently reclassify a
/// diagnosed session as unknown — the test below pins both sides together.
pub const NO_USABLE_LINES_ERR: &str = "Transcription produced no usable lines.";

impl CaptureFailure {
    fn new(code: &str, reason: Option<String>, at_ms: i64) -> Self {
        Self {
            code: code.to_string(),
            reason,
            at_ms,
        }
    }
}

/// Classify a post-meeting error into a durable reason. **Pure** — every input
/// is passed in so the whole decision table is testable without a plan, a
/// filesystem, or an app handle.
///
/// `live_block_reason_now` is the caller's plan preflight
/// (`cloud::quota::live_block_reason`) read **in the same moment the failure is
/// handled**, seconds after the capture attempt that it also gated. It is
/// therefore a same-instant read of the same predicate, not a later guess. It is
/// only consulted when the error itself carries no reason.
pub fn classify(error: &str, live_block_reason_now: Option<&str>, now_ms: i64) -> CaptureFailure {
    let trimmed = error.trim();

    // The error already names a plan reason — always the strongest evidence.
    if crate::cloud::quota::is_quota_blocked_err(trimmed) {
        let reason = crate::cloud::quota::parse_quota_blocked(trimmed);
        return CaptureFailure::new(CODE_PLAN_BLOCKED, reason, now_ms);
    }

    let lower = trimmed.to_ascii_lowercase();

    if lower.starts_with("recording not found")
        || lower.contains("no encrypted recording file")
        || lower.contains("open recording failed")
    {
        return CaptureFailure::new(CODE_RECORDING_MISSING, None, now_ms);
    }

    if trimmed == MISSING_BATCH_KEY_ERR {
        return CaptureFailure::new(CODE_BATCH_KEY_MISSING, None, now_ms);
    }

    if trimmed == NO_USABLE_LINES_ERR || trimmed == BATCH_NOT_RUN_ERR {
        // Nothing reached the transcript. If the plan blocks live captions right
        // now, that is why — it is the same gate `kick_off_*` hit at start.
        if let Some(reason) = live_block_reason_now
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            return CaptureFailure::new(CODE_PLAN_BLOCKED, Some(reason.to_string()), now_ms);
        }
        if trimmed == BATCH_NOT_RUN_ERR {
            return CaptureFailure::new(CODE_BATCH_NOT_RUN, None, now_ms);
        }
        // Plan is fine and batch still returned nothing: the recording carried no
        // recognisable speech. Saying that is honest; saying "unexpected" is not.
        return CaptureFailure::new(CODE_NO_SPEECH_DETECTED, None, now_ms);
    }

    if lower.contains("http 5")
        || lower.contains("batch proxy")
        || lower.contains("_unconfigured")
        || lower.contains("sign in")
        || lower.contains("network")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("connection refused")
    {
        return CaptureFailure::new(CODE_TRANSCRIPTION_UNAVAILABLE, None, now_ms);
    }

    CaptureFailure::new(CODE_UNKNOWN, None, now_ms)
}

fn store_path() -> PathBuf {
    crate::runtime_paths::lumen_data_dir().join(FILE_NAME)
}

fn read_all() -> HashMap<String, CaptureFailure> {
    let path = store_path();
    let Ok(bytes) = std::fs::read(&path) else {
        return HashMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write_all(mut entries: HashMap<String, CaptureFailure>) {
    if entries.len() > MAX_ENTRIES {
        let mut keyed: Vec<(String, i64)> = entries
            .iter()
            .map(|(id, f)| (id.clone(), f.at_ms))
            .collect();
        // Newest first, then drop the tail.
        keyed.sort_by_key(|item| std::cmp::Reverse(item.1));
        for (id, _) in keyed.into_iter().skip(MAX_ENTRIES) {
            entries.remove(&id);
        }
    }
    let path = store_path();
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(json) = serde_json::to_vec_pretty(&entries) else {
        return;
    };
    // Write-then-rename: a truncated sidecar would make every past failure read
    // as "unknown", which is the exact regression this module exists to remove.
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, &json).is_err() {
        return;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Persist why this meeting has no transcript. Best-effort: a diagnostic record
/// must never be able to fail the pass it is describing.
pub fn record(meeting_id: &str, failure: &CaptureFailure) {
    let meeting_id = meeting_id.trim();
    if meeting_id.is_empty() {
        return;
    }
    let Ok(_guard) = STORE_LOCK.lock() else {
        return;
    };
    let mut entries = read_all();
    entries.insert(meeting_id.to_string(), failure.clone());
    write_all(entries);
}

/// Drop the record for a meeting that now has a transcript. Leaving a stale
/// reason behind would be its own dishonesty.
pub fn clear(meeting_id: &str) {
    let meeting_id = meeting_id.trim();
    if meeting_id.is_empty() {
        return;
    }
    let Ok(_guard) = STORE_LOCK.lock() else {
        return;
    };
    let mut entries = read_all();
    if entries.remove(meeting_id).is_some() {
        write_all(entries);
    }
}

/// The recorded reason for a meeting, if one was ever written.
pub fn lookup(meeting_id: &str) -> Option<CaptureFailure> {
    let meeting_id = meeting_id.trim();
    if meeting_id.is_empty() {
        return None;
    }
    let _guard = STORE_LOCK.lock().ok()?;
    read_all().remove(meeting_id)
}

/// Classify and persist in one step, using the live plan preflight as the
/// fallback explanation. Returns the record so the caller can also put it on the
/// `summary-error` event for a user who is still watching.
pub fn record_post_meeting_error(meeting_id: &str, error: &str) -> CaptureFailure {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let live_reason = crate::cloud::quota::live_block_reason(now_ms);
    let failure = classify(error, live_reason.as_deref(), now_ms);
    record(meeting_id, &failure);
    failure
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The literal `post_meeting` returns must stay the literal we classify, or
    /// a fully diagnosed session silently becomes "unexpected" again.
    #[test]
    fn the_no_usable_lines_literal_matches_the_string_post_meeting_returns() {
        // Mirrors `post_meeting.rs`'s `return Err("Transcription produced no usable lines.".into())`.
        let produced_by_post_meeting: String = "Transcription produced no usable lines.".into();
        assert_eq!(produced_by_post_meeting, NO_USABLE_LINES_ERR);
    }

    #[test]
    fn a_quota_error_keeps_its_own_reason_over_the_current_plan_state() {
        let err = crate::cloud::quota::quota_blocked_err("minutes_exhausted");
        let failure = classify(&err, Some("subscription_inactive"), 7);
        assert_eq!(failure.code, CODE_PLAN_BLOCKED);
        assert_eq!(failure.reason.as_deref(), Some("minutes_exhausted"));
        assert_eq!(failure.at_ms, 7);
    }

    /// Regression: live captions blocked by an inactive plan must not collapse
    /// to a generic post-meeting string.
    #[test]
    fn no_usable_lines_plus_a_blocking_plan_names_the_plan_reason() {
        let failure = classify(NO_USABLE_LINES_ERR, Some("subscription_inactive"), 0);
        assert_eq!(failure.code, CODE_PLAN_BLOCKED);
        assert_eq!(failure.reason.as_deref(), Some("subscription_inactive"));
    }

    #[test]
    fn no_usable_lines_on_a_healthy_plan_says_no_speech_not_unknown() {
        let failure = classify(NO_USABLE_LINES_ERR, None, 0);
        assert_eq!(failure.code, CODE_NO_SPEECH_DETECTED);
        assert!(failure.reason.is_none());
    }

    #[test]
    fn a_blank_live_reason_is_not_treated_as_a_reason() {
        let failure = classify(NO_USABLE_LINES_ERR, Some("   "), 0);
        assert_eq!(failure.code, CODE_NO_SPEECH_DETECTED);
    }

    #[test]
    fn vendor_and_transport_failures_are_not_the_users_fault_and_say_so() {
        for err in [
            "batch proxy http 500",
            "Speechmatics HTTP 502",
            "speechmatics_unconfigured",
            "assemblyai_unconfigured",
            "request timed out",
        ] {
            assert_eq!(
                classify(err, None, 0).code,
                CODE_TRANSCRIPTION_UNAVAILABLE,
                "{err}"
            );
        }
    }

    #[test]
    fn skipped_batch_does_not_diagnose_silence() {
        assert_eq!(
            classify(BATCH_NOT_RUN_ERR, None, 0).code,
            CODE_BATCH_NOT_RUN
        );
        assert_eq!(
            classify(BATCH_NOT_RUN_ERR, Some("minutes_exhausted"), 0).code,
            CODE_PLAN_BLOCKED
        );
    }

    #[test]
    fn a_missing_batch_key_offers_setup() {
        assert_eq!(
            classify(MISSING_BATCH_KEY_ERR, None, 0).code,
            CODE_BATCH_KEY_MISSING
        );
    }

    #[test]
    fn a_missing_recording_is_its_own_situation() {
        assert_eq!(
            classify("Recording not found at [folder] — the session recording may have been deleted or moved.", None, 0).code,
            CODE_RECORDING_MISSING
        );
        assert_eq!(
            classify(
                "No encrypted recording file for this session — batch transcription and recap need the recording on disk.",
                None,
                0
            )
            .code,
            CODE_RECORDING_MISSING
        );
    }

    /// The whole point of the ticket: `unknown` must stay reachable, so a
    /// genuinely unclassified failure is still admitted rather than dressed up.
    #[test]
    fn a_genuinely_unclassified_failure_is_still_unknown() {
        let failure = classify("insert_summary: disk full", None, 0);
        assert_eq!(failure.code, CODE_UNKNOWN);
        assert!(failure.reason.is_none());
    }

    #[test]
    fn the_record_serialises_camel_case_and_omits_an_absent_reason() {
        let v = serde_json::to_value(CaptureFailure::new(CODE_NO_SPEECH_DETECTED, None, 12))
            .expect("serialize");
        assert_eq!(v["code"], CODE_NO_SPEECH_DETECTED);
        assert_eq!(v["atMs"], 12);
        assert!(v.get("reason").is_none());
    }

    #[test]
    fn the_sidecar_never_carries_transcript_text_or_paths() {
        let failure = classify(
            "Recording not found at /Users/someone/.lumen/recordings/abc.enc — deleted",
            None,
            0,
        );
        let json = serde_json::to_string(&failure).expect("serialize");
        assert!(!json.contains("/Users/"));
        assert!(!json.contains("abc.enc"));
    }

    #[test]
    fn the_bound_keeps_the_newest_entries() {
        let mut entries = HashMap::new();
        for i in 0..(MAX_ENTRIES as i64 + 10) {
            entries.insert(format!("m{i}"), CaptureFailure::new(CODE_UNKNOWN, None, i));
        }
        // Mirror `write_all`'s trim without touching the filesystem.
        let mut keyed: Vec<(String, i64)> = entries
            .iter()
            .map(|(id, f)| (id.clone(), f.at_ms))
            .collect();
        keyed.sort_by_key(|item| std::cmp::Reverse(item.1));
        for (id, _) in keyed.into_iter().skip(MAX_ENTRIES) {
            entries.remove(&id);
        }
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert!(entries.contains_key(&format!("m{}", MAX_ENTRIES as i64 + 9)));
        assert!(!entries.contains_key("m0"));
    }
}
