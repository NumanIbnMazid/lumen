//! LUM-0224 option A — the commands behind "work out the speakers again".
//!
//! Three commands and four events. The work runs on a worker thread, so a long
//! meeting never blocks the interface, and it is stoppable at any point before
//! the single transaction that writes.
//!
//! # The vocabulary the surface renders
//!
//! Outcomes are `changed`, `unchanged` and `cancelled`; failures carry a `code`.
//! Those are three different sentences to a reader and must stay distinguishable
//! — "nothing changed" is a result about the engine, "stopped" is an
//! interruption, and "the audio is gone" is neither.

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::{
    db::DbHandle,
    speaker_rederivation::{
        self, engine_replay::EngineReplay, row_replay::RowAnchoredReplay, RederivationOutcome,
        RederiveError,
    },
};

/// Whether the affordance can be offered at all, and what would stop it.
///
/// Read-only and cheap — safe to call while rendering. It reads the meeting row,
/// the recording row, and one `COUNT`; it never opens the audio.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RederiveStatus {
    pub meeting_id: String,
    /// True when the action should be offered.
    pub can_rederive: bool,
    /// Set when `can_rederive` is false — same vocabulary as `RederiveError.code`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_code: Option<String>,
    /// A plain sentence for the reason, so the surface never invents one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_message: Option<String>,
    pub segment_count: i64,
    /// How many of those rows the reader corrected by hand. These are frozen,
    /// so a meeting where this equals `segment_count` can only ever report
    /// "nothing changed" — the surface should say that up front rather than let
    /// it be discovered after a long run.
    pub protected_count: i64,
    pub in_flight: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RederiveAccepted {
    pub meeting_id: String,
    pub segment_count: i64,
    pub protected_count: i64,
}

fn counts(db: &DbHandle, meeting_id: &str) -> Result<(i64, i64), RederiveError> {
    db.saved_rederivation_counts(meeting_id)
        .map_err(|error| RederiveError::new("replay_failed", error.to_string()))
}

#[tauri::command]
pub fn rederive_speakers_status(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<RederiveStatus, RederiveError> {
    if db
        .get_meeting(&meeting_id)
        .map_err(|error| RederiveError::new("meeting_not_found", error.to_string()))?
        .is_none()
    {
        return Err(RederiveError::new(
            "meeting_not_found",
            "That session no longer exists.",
        ));
    }
    let (segment_count, protected_count) = counts(&db, &meeting_id)?;
    let in_flight = speaker_rederivation::is_running(&meeting_id);

    // Order matters: report the cheapest, most certain blocker first, so the
    // reader is never told "no audio" about a meeting that has no transcript.
    let blocked = if crate::meeting_abort::should_abort_post_processing(&db, &meeting_id) {
        Some(RederiveError::new(
            "meeting_in_trash",
            "This session is in Trash. Restore it before working out its speakers again.",
        ))
    } else if segment_count == 0 {
        Some(RederiveError::new(
            "no_transcript",
            "This session has no transcript lines, so there is nothing to re-attribute.",
        ))
    } else {
        speaker_rederivation::resolve_audio(&db, &meeting_id).err()
    };

    Ok(RederiveStatus {
        meeting_id,
        can_rederive: blocked.is_none() && !in_flight,
        blocked_code: blocked.as_ref().map(|error| error.code.clone()),
        blocked_message: blocked.as_ref().map(|error| error.message.clone()),
        segment_count,
        protected_count,
        in_flight,
    })
}

/// Ask the current engine to decide this meeting's speakers again.
///
/// Returns as soon as the background pass is accepted; progress and the outcome
/// arrive as events.
#[tauri::command]
pub fn rederive_speakers(
    meeting_id: String,
    expected_speaker_count: Option<usize>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<RederiveAccepted, RederiveError> {
    if expected_speaker_count.is_some_and(|count| !(1..=64).contains(&count)) {
        return Err(RederiveError::new(
            "invalid_speaker_count",
            "Choose between 1 and 64 speakers.",
        ));
    }
    let status = rederive_speakers_status(meeting_id.clone(), db.clone())?;
    if status.in_flight {
        return Err(RederiveError::new(
            "already_running",
            "This session's speakers are already being worked out.",
        ));
    }
    if let Some(code) = status.blocked_code {
        return Err(RederiveError::new(
            &code,
            status
                .blocked_message
                .unwrap_or_else(|| "This session cannot be re-derived.".to_string()),
        ));
    }

    // Claim before spawning: a second press must be refused synchronously, not
    // discovered by two threads racing the same rows.
    let Some(guard) = speaker_rederivation::try_begin(&meeting_id) else {
        return Err(RederiveError::new(
            "already_running",
            "This session's speakers are already being worked out.",
        ));
    };

    let accepted = RederiveAccepted {
        meeting_id: meeting_id.clone(),
        segment_count: status.segment_count,
        protected_count: status.protected_count,
    };

    let db = Arc::clone(&db);
    let thread_app = app.clone();
    let thread_meeting_id = meeting_id.clone();
    std::thread::spawn(move || {
        // Held for the whole run; releases the meeting and clears the cancel
        // request on every exit path, including a panic.
        let _guard = guard;

        let _ = thread_app.emit(
            "speaker-rederivation-started",
            serde_json::json!({ "meetingId": thread_meeting_id }),
        );

        // LUM-0286 — decide who spoke from each row's own audio.
        //
        // `EngineReplay` drives the saved meeting through the *live* engine: a
        // fixed 4 000 ms context grid, online clustering, rows named by span
        // overlap. That engine is causal because during a recording it has to
        // be. A re-derivation is not in that situation — the whole recording is
        // on disk and every row is known — so it was paying an accuracy penalty
        // for a constraint that no longer applied. Measured on the fixture that
        // reproduced the owner's report: 21/35 rows correct through the grid,
        // 35/35 from the row.
        //
        // The escape hatch is a real one, not a formality. This is the pass
        // that decides what a saved transcript says, and if a recording shape
        // nobody has fixtured makes it worse, an operator needs to be able to
        // put the old path back without a release.
        let use_grid = std::env::var("LUMEN_REDERIVE_USE_GRID").as_deref() == Ok("1");
        let source: &dyn speaker_rederivation::SpeakerReplaySource =
            if use_grid && expected_speaker_count.is_none() {
                log::info!("[rederive] LUMEN_REDERIVE_USE_GRID=1 — using the live-engine replay");
                &EngineReplay
            } else {
                &RowAnchoredReplay {
                    expected_speaker_count,
                }
            };
        match speaker_rederivation::run_rederivation(&db, &thread_meeting_id, source) {
            Ok(outcome) => {
                if outcome.status == "changed" {
                    // The same event every manual correction fans, so the
                    // transcript and the speaker list reload through the paths
                    // that already exist.
                    let _ = thread_app.emit("speaker-updated", thread_meeting_id.clone());
                }
                emit_finished(&thread_app, &outcome);
            }
            Err(error) => {
                let _ = thread_app.emit(
                    "speaker-rederivation-failed",
                    serde_json::json!({
                        "meetingId": thread_meeting_id,
                        "code": error.code,
                        "message": error.message,
                    }),
                );
            }
        }
    });

    Ok(accepted)
}

fn emit_finished(app: &AppHandle, outcome: &RederivationOutcome) {
    let _ = app.emit("speaker-rederivation-finished", outcome);
}

/// Stop a running pass. Nothing is written, because nothing has been written:
/// the replay is a pure computation and the plan lives in memory until one
/// transaction at the end.
#[tauri::command]
pub fn rederive_speakers_cancel(meeting_id: String) -> Result<(), RederiveError> {
    speaker_rederivation::request_cancel(&meeting_id);
    Ok(())
}
