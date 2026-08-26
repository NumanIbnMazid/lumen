//! User-initiated transcript recovery for sessions that produced nothing.
//!
//! A session can end with **zero transcript segments** while its audio is still
//! sitting on disk (live captions never connected, the app died before finalize,
//! the automatic post-meeting pass was switched off). Until now nothing in the
//! product could turn that audio back into a transcript — `generate_summary`
//! silently declines to run batch STT when the automatic-batch preference is off
//! and then fails with "Transcription produced no usable lines".
//!
//! Two shapes of request, deliberately priced differently:
//!
//! * **Recovery** — the meeting has 0 segments. Nothing was ever successfully
//!   transcribed, so this runs on the plan the user already has and ignores the
//!   automatic-batch *cost preference* (that preference governs the unattended
//!   pass; its own settings copy promises "you can still manually re-transcribe
//!   from a session when needed").
//! * **Reprocess** — the meeting already has ≥1 segment. Re-running batch STT
//!   spends money the user did not ask to spend and replaces a transcript that
//!   exists, so it needs explicit confirmation *and* the plan's `batchReprocess`
//!   entitlement (`cloud::quota::batch_block_reason(now, true)`).

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::{
    db::DbHandle,
    ipc::{
        pipeline::{assess_playback_source, playback_encrypted_path_from_db, PlaybackAvailability},
        settings::{load_settings_from_disk, merge_settings_from_db},
    },
    meeting_abort::POST_PROCESSING_ABORTED_MSG,
    post_meeting::PostMeetingRun,
};

/// Meetings with a recovery pass in flight. Pressing the button twice is a
/// no-op rather than a second Speechmatics job.
///
/// NOTE: `ipc::pipeline` keeps its own private `SUMMARY_IN_FLIGHT` set, so a
/// recovery and a `generate_summary` for the same meeting can still overlap.
/// Merging the two guards means touching `ipc/pipeline.rs`, which another agent
/// owns this round — see the report.
static RECOVERY_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Below this an "audio artifact" is a finalize stub, not something to offer
/// the user a recovery for. 44 bytes is a bare WAV header with no samples.
const MIN_RECOVERABLE_AUDIO_BYTES: u64 = 1024;

/// Machine-readable failure. Tauri serialises this straight to the frontend, so
/// the UI renders `code` and never has to string-match `message`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryError {
    /// One of: `meeting_not_found`, `no_recording`, `audio_no_longer_available`,
    /// `audio_file_empty`, `audio_unreadable`, `meeting_in_trash`,
    /// `already_running`, `reprocess_confirmation_required`, `quota_blocked`,
    /// `cancelled`, `transcription_failed`.
    pub code: String,
    pub message: String,
    /// Plan reason behind a `quota_blocked` (`minutes_exhausted`,
    /// `feature_not_in_plan`, `subscription_inactive`, `snapshot_expired`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Present on `reprocess_confirmation_required` so the dialog can say how
    /// many lines are about to be replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_count: Option<i64>,
}

impl RecoveryError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            reason: None,
            segment_count: None,
        }
    }
}

/// Which kind of run a meeting would get, and whether it can run at all.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStatus {
    pub meeting_id: String,
    /// `recovery` (0 segments) | `reprocess` (≥1 segment).
    pub mode: String,
    pub segment_count: i64,
    /// True when the affordance should be offered at all.
    pub can_recover: bool,
    /// Set when `can_recover` is false — same vocabulary as `RecoveryError.code`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_code: Option<String>,
    /// True when the caller must pass `confirm_reprocess`.
    pub requires_confirmation: bool,
    pub audio_present: bool,
    pub audio_bytes: u64,
    /// The audio is unencrypted on disk — a session that died before finalize.
    pub audio_unencrypted: bool,
    /// Meeting is in the trash. Recovery needs `restore_from_trash: true`,
    /// because post-processing refuses to write to a trashed session.
    pub in_trash: bool,
    /// A recovery pass is already running for this meeting.
    pub in_flight: bool,
    /// LUM-0152 — **why** this session has no transcript, recorded at the moment
    /// the pass failed (`post_meeting::capture_failure`). This is the only
    /// durable carrier: the live `live-captions-blocked` reason dies with the
    /// recording store, and a zero-segment meeting writes no transcript document
    /// at all (`db/transcript_document.rs` returns `Ok(None)`), so its stream
    /// evidence is discarded too.
    ///
    /// `None` means genuinely unrecorded — the UI must say it does not know
    /// rather than invent a cause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture_failure: Option<crate::post_meeting::capture_failure::CaptureFailure>,
}

fn artifact_is_unencrypted(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 12];
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(read) = f.read(&mut head) else {
        return false;
    };
    crate::post_meeting::classify_recording_artifact(&head[..read])
        == crate::post_meeting::RecordingArtifact::PlaintextWav
}

/// Everything the UI needs to decide whether to offer recovery, and what the
/// button should say. Read-only — safe to call while rendering a list.
#[tauri::command]
pub fn meeting_recovery_status(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<RecoveryStatus, RecoveryError> {
    let meeting = db
        .get_meeting(&meeting_id)
        .map_err(|e| RecoveryError::new("meeting_not_found", e.to_string()))?
        .ok_or_else(|| RecoveryError::new("meeting_not_found", "Session not found."))?;

    let in_trash = !db
        .meeting_is_active_not_trashed(&meeting_id)
        .unwrap_or(false);
    let in_flight = RECOVERY_IN_FLIGHT
        .lock()
        .map(|s| s.contains(&meeting_id))
        .unwrap_or(false);

    let raw_path = db
        .get_meeting_recording_path(&meeting_id)
        .map_err(|e| RecoveryError::new("no_recording", e.to_string()))?;
    let availability = assess_playback_source(raw_path.as_deref(), Some(&meeting_id));

    let (audio_present, audio_bytes, blocked_code) = match &availability {
        PlaybackAvailability::Ready(path) => {
            let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            if len < MIN_RECOVERABLE_AUDIO_BYTES {
                (false, len, Some("audio_file_empty".to_string()))
            } else {
                (true, len, None)
            }
        }
        PlaybackAvailability::NoRecording => (false, 0, Some("no_recording".to_string())),
        PlaybackAvailability::MissingFile(_) => {
            (false, 0, Some("audio_no_longer_available".to_string()))
        }
        PlaybackAvailability::EmptyFile(_) => (false, 0, Some("audio_file_empty".to_string())),
    };

    let audio_unencrypted = match &availability {
        PlaybackAvailability::Ready(path) if audio_present => artifact_is_unencrypted(path),
        _ => false,
    };

    let segment_count = meeting.segment_count;
    let mode = if segment_count == 0 {
        "recovery"
    } else {
        "reprocess"
    };

    // A session that has lines is not a failed session, so a stale record from an
    // earlier pass must not be reported as its current state.
    let capture_failure = if segment_count == 0 {
        crate::post_meeting::capture_failure::lookup(&meeting_id)
    } else {
        None
    };

    Ok(RecoveryStatus {
        meeting_id,
        mode: mode.to_string(),
        segment_count,
        can_recover: audio_present,
        blocked_code,
        requires_confirmation: segment_count > 0,
        audio_present,
        audio_bytes,
        audio_unencrypted,
        in_trash,
        in_flight,
        capture_failure,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryAccepted {
    pub meeting_id: String,
    /// `recovery` | `reprocess`.
    pub mode: String,
    pub segment_count: i64,
}

/// Re-run batch transcription for a session and rebuild its recap.
///
/// Returns as soon as the background pass is accepted; progress arrives as
/// events (see the module docs and the frontend contract in the ticket).
///
/// * `confirm_reprocess` — required when the meeting already has segments.
/// * `restore_from_trash` — required when the meeting is in the trash, because
///   `meeting_abort` refuses to write post-processing output to a trashed
///   session. Recovering in place is not possible without this.
#[tauri::command]
pub fn retranscribe_meeting(
    meeting_id: String,
    confirm_reprocess: Option<bool>,
    restore_from_trash: Option<bool>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<RecoveryAccepted, RecoveryError> {
    let status = meeting_recovery_status(meeting_id.clone(), db.clone())?;

    if !status.audio_present {
        let code = status
            .blocked_code
            .unwrap_or_else(|| "audio_no_longer_available".to_string());
        let message = match code.as_str() {
            "no_recording" => {
                "This session has no recording on disk, so there is no audio to transcribe."
            }
            "audio_file_empty" => {
                "This session's recording is empty — no audio was captured before it ended."
            }
            _ => "The audio for this session is no longer available on disk.",
        };
        return Err(RecoveryError::new(&code, message));
    }

    if status.in_flight {
        return Err(RecoveryError::new(
            "already_running",
            "Recovery is already running for this session.",
        ));
    }

    if status.requires_confirmation && !confirm_reprocess.unwrap_or(false) {
        let mut err = RecoveryError::new(
            "reprocess_confirmation_required",
            "This session already has a transcript. Re-transcribing costs additional \
             minutes and replaces the existing lines.",
        );
        err.segment_count = Some(status.segment_count);
        return Err(err);
    }

    // Post-processing cooperatively aborts on trashed sessions
    // (`meeting_abort::should_abort_post_processing`), so recovering in place is
    // impossible. Restoring is a visible, reversible mutation — keep it behind
    // an explicit flag rather than doing it as a side effect.
    if status.in_trash {
        if !restore_from_trash.unwrap_or(false) {
            return Err(RecoveryError::new(
                "meeting_in_trash",
                "This session is in Trash. Restore it to recover its transcript.",
            ));
        }
        db.restore_meeting(&meeting_id)
            .map_err(|e| RecoveryError::new("meeting_in_trash", e.to_string()))?;
    }

    let raw_path = db
        .get_meeting_recording_path(&meeting_id)
        .map_err(|e| RecoveryError::new("no_recording", e.to_string()))?
        .ok_or_else(|| RecoveryError::new("no_recording", "This session has no recording."))?;
    let audio_path: PathBuf = playback_encrypted_path_from_db(&raw_path, Some(&meeting_id));

    {
        let mut in_flight = RECOVERY_IN_FLIGHT
            .lock()
            .map_err(|_| RecoveryError::new("already_running", "lock poisoned"))?;
        if !in_flight.insert(meeting_id.clone()) {
            return Err(RecoveryError::new(
                "already_running",
                "Recovery is already running for this session.",
            ));
        }
    }

    let is_reprocess = status.segment_count > 0;
    let mode = status.mode.clone();
    let settings = merge_settings_from_db(&db, load_settings_from_disk());
    let db_c = Arc::clone(&db);
    let app_c = app.clone();
    let mid = meeting_id.clone();
    let mode_for_thread = mode.clone();

    std::thread::spawn(move || {
        struct InFlightGuard(String);
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                if let Ok(mut set) = RECOVERY_IN_FLIGHT.lock() {
                    set.remove(&self.0);
                }
            }
        }
        let _guard = InFlightGuard(mid.clone());

        let _ = app_c.emit(
            "post-processing-started",
            serde_json::json!({
                "meetingId": mid,
                "phase": "retranscribe",
                "mode": mode_for_thread,
            }),
        );
        // The recap half of this run reuses the existing summary lifecycle, so
        // the UI's current listeners light up unchanged.
        let _ = app_c.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": mid }),
        );

        let run = if is_reprocess {
            PostMeetingRun::reprocess()
        } else {
            PostMeetingRun::recovery()
        };

        let mut resolved_template = settings.summary_template.trim().to_string();
        if resolved_template.is_empty() {
            resolved_template = "meeting".to_string();
        }
        let recap_lang = settings.summary_output_language.trim();
        let recap_lang = if recap_lang.is_empty() {
            "en"
        } else {
            recap_lang
        };

        if let Err(e) = crate::post_meeting::run_post_meeting_with_options(
            &mid,
            &audio_path,
            &resolved_template,
            recap_lang,
            settings.summary_detail_level.as_str(),
            run,
            &settings,
            &db_c,
            &app_c,
        ) {
            if e == POST_PROCESSING_ABORTED_MSG {
                let _ = app_c.emit(
                    "post-processing-cancelled",
                    serde_json::json!({ "meetingId": mid }),
                );
                return;
            }
            // LUM-0152: persist and classify with the same vocabulary the empty
            // state reads, so a failed recovery explains itself in the session
            // view instead of pointing at a tab that says "unexpected".
            let failure = crate::post_meeting::capture_failure::record_post_meeting_error(&mid, &e);
            log::warn!(
                "[lumen] retranscribe failed for {mid} ({}): {e}",
                failure.code
            );
            let _ = app_c.emit(
                "summary-error",
                serde_json::json!({
                    "meetingId": mid,
                    "message": e,
                    "code": failure.code,
                    "reason": failure.reason,
                }),
            );
        }
    });

    Ok(RecoveryAccepted {
        meeting_id,
        mode,
        segment_count: status.segment_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_error_serialises_code_first_and_omits_absent_detail() {
        let err = RecoveryError::new("audio_no_longer_available", "gone");
        let v = serde_json::to_value(&err).expect("serialize");
        assert_eq!(v["code"], "audio_no_longer_available");
        assert!(v.get("reason").is_none());
        assert!(v.get("segmentCount").is_none());
    }

    #[test]
    fn reprocess_confirmation_error_carries_the_line_count_for_the_dialog() {
        let mut err = RecoveryError::new("reprocess_confirmation_required", "confirm");
        err.segment_count = Some(12);
        let v = serde_json::to_value(&err).expect("serialize");
        assert_eq!(v["segmentCount"], 12);
    }

    /// The UI predicate is a *byte-size* test, never `duration_ms`: on the real
    /// zero-transcript sessions `duration_ms` is 0 or NULL while the file holds
    /// a minute-plus of audio.
    #[test]
    fn empty_audio_is_not_offered_as_recoverable() {
        const {
            assert!(MIN_RECOVERABLE_AUDIO_BYTES > 44);
        }
    }

    #[test]
    fn status_payload_uses_camel_case_for_the_frontend() {
        let status = RecoveryStatus {
            meeting_id: "m1".into(),
            mode: "recovery".into(),
            segment_count: 0,
            can_recover: true,
            blocked_code: None,
            requires_confirmation: false,
            audio_present: true,
            audio_bytes: 4_250_952,
            audio_unencrypted: false,
            in_trash: true,
            in_flight: false,
            capture_failure: None,
        };
        let v = serde_json::to_value(&status).expect("serialize");
        assert_eq!(v["meetingId"], "m1");
        assert_eq!(v["segmentCount"], 0);
        assert_eq!(v["canRecover"], true);
        assert_eq!(v["inTrash"], true);
        assert_eq!(v["audioBytes"], 4_250_952u64);
        assert!(v.get("blockedCode").is_none());
        assert!(v.get("captureFailure").is_none());
    }

    /// LUM-0152. The empty state must be able to say *why*, not just *that*.
    #[test]
    fn a_recorded_capture_failure_reaches_the_frontend_in_camel_case() {
        let status = RecoveryStatus {
            meeting_id: "m1".into(),
            mode: "recovery".into(),
            segment_count: 0,
            can_recover: true,
            blocked_code: None,
            requires_confirmation: false,
            audio_present: true,
            audio_bytes: 6_500_000,
            audio_unencrypted: false,
            in_trash: false,
            in_flight: false,
            capture_failure: Some(crate::post_meeting::capture_failure::classify(
                crate::post_meeting::capture_failure::NO_USABLE_LINES_ERR,
                Some("subscription_inactive"),
                1_700_000_000_000,
            )),
        };
        let v = serde_json::to_value(&status).expect("serialize");
        assert_eq!(v["captureFailure"]["code"], "plan_blocked");
        assert_eq!(v["captureFailure"]["reason"], "subscription_inactive");
        assert_eq!(v["captureFailure"]["atMs"], 1_700_000_000_000i64);
    }
}
