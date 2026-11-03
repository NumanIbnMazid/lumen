use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tauri::{Emitter, Manager, State};

use crate::{
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    ipc::settings::load_settings_from_disk,
    transcription::{soniox, TranscriptionHandle},
};

/// Case/whitespace-insensitive vendor-string match for routing a managed
/// `LiveGrant` to a streamer. The server sets the grant's vendor when the user
/// switches vendors in the dashboard; comparing it raw (`vendor == "elevenlabs"`)
/// meant any casing/whitespace drift (`"ElevenLabs"`, `"elevenlabs "`) silently
/// fell through to the Speechmatics arm — a wrong-vendor session. This mirrors
/// the BYO path's `eq_ignore_ascii_case` and the settings/batch normalization,
/// so vendor routing is consistently tolerant of the string's exact form.
use crate::cloud::types::{validate_direct_wss_url, LiveCredentialRenewal};

fn vendor_matches(vendor: &str, expected: &str) -> bool {
    vendor.trim().eq_ignore_ascii_case(expected)
}

// ---------------------------------------------------------------------------
// Live-caption refusal state — the answer to "why are there no captions?"
// ---------------------------------------------------------------------------
//
// `live-captions-blocked` is fire-and-forget, and Tauri replays nothing to a
// listener that registers afterwards. The frontend store that consumes it lives
// **per webview**, so a Pulse window that reloaded, or one built by
// `open_pulse_window`'s cold-start fallback after `start_recording` had already
// spawned and failed the kick-off, never learns that captures were refused — and
// its placeholder then promises captions for the rest of the meeting (LUM-0174).
//
// This is the queryable half. The event stays the fast path; this is the one a
// window can ask for at any point in the session. It is deliberately *not* the
// post-meeting `capture_failure` sidecar: that one answers "why did this
// finished session end up with no transcript" and is written at the end of the
// pass. This answers "what is true right now", and is gone when the process is.

/// Why live captions are not running for the capture in progress.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCaptionBlock {
    pub meeting_id: String,
    /// A typed cause the frontend's `quotaWarningMessage` vocabulary recognises:
    /// a plan reason (`subscription_inactive`, `minutes_exhausted`, …) when the
    /// refusal was a plan block, or `not_signed_in` (LUM-0236) when managed cloud
    /// is configured but no session is active — the same precondition Settings →
    /// Transcription already reports as `Live caption backend: None (idle)`.
    /// `None` for every other, still-undistinguished cause.
    pub reason: Option<String>,
    /// The `quota_blocked:{…}` envelope, or a user-ready sentence. The frontend
    /// maps a recognised `reason` to its own copy and shows everything else as
    /// written.
    pub message: String,
}

static LIVE_CAPTION_BLOCK: Mutex<Option<LiveCaptionBlock>> = Mutex::new(None);

/// What Pulse says when the kick-off failed for a reason that is not a plan
/// block. Deliberately fixed rather than the raw error: those carry endpoint
/// URLs and vendor wording, and this string has to be safe to put on screen and
/// read aloud. The raw error still goes to the log and to `transcription-error`.
/// It names the remedy that actually exists — LUM-0151's recovery affordance.
const LIVE_CAPTIONS_UNAVAILABLE_MESSAGE: &str =
    "Live captions could not start, so this session is recording audio only. Your audio is safe \
     on this device — you can transcribe it from the saved recording after you stop.";

pub(crate) fn set_live_caption_block(meeting_id: &str, reason: Option<String>, message: String) {
    if let Ok(mut guard) = LIVE_CAPTION_BLOCK.lock() {
        *guard = Some(LiveCaptionBlock {
            meeting_id: meeting_id.to_string(),
            reason,
            message,
        });
    }
}

/// A stable setup refusal for the provider the personal workspace actually selected.
/// Never attach settings values or credentials to this diagnostic.
fn live_caption_setup_error(backend: &str) -> String {
    let provider = if vendor_matches(backend, "soniox") {
        "soniox"
    } else if vendor_matches(backend, "elevenlabs") {
        "elevenlabs"
    } else {
        "speechmatics"
    };
    format!("LIVE_CAPTIONS_NOT_CONFIGURED:{provider}")
}

fn report_live_caption_setup_required<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    backend: &str,
) -> String {
    let error = live_caption_setup_error(backend);
    let reason = "no_live_transcription_key";
    set_live_caption_block(meeting_id, Some(reason.to_string()), error.clone());
    let _ = app.emit(
        "live-captions-blocked",
        serde_json::json!({ "meetingId": meeting_id, "reason": reason, "message": error }),
    );
    log::info!("[recording] audio-only recording: {error}");
    error
}

/// Forget the refusal. Called when a kick-off succeeds and when a new capture
/// starts, so a previous session's reason can never colour the current one.
pub(crate) fn clear_live_caption_block() {
    if let Ok(mut guard) = LIVE_CAPTION_BLOCK.lock() {
        *guard = None;
    }
}

/// The refusal for the capture that is running right now, or `None`.
///
/// Keyed against the live `RecordingHandle` rather than against whatever was
/// stored last: a stale entry from an earlier meeting must read as "no block",
/// not as a block on this one.
#[tauri::command]
pub fn get_live_captions_block(audio: State<'_, Arc<RecordingHandle>>) -> Option<LiveCaptionBlock> {
    let active = audio.active_meeting_id()?;
    let guard = LIVE_CAPTION_BLOCK.lock().ok()?;
    guard
        .as_ref()
        .filter(|block| block.meeting_id == active)
        .cloned()
}

/// LUM-0236: the one precondition failure this refusal path can currently
/// prove outright — managed cloud is configured (`cloud_platform_configured`)
/// but no session is active, so `require_managed_cloud_session` inside
/// `kick_off_speechmatics` returned exactly this sentence via `?`. Matching the
/// literal message (rather than inventing a second wording) is what keeps this
/// tied to the one string `managed_sign_in_required_message` actually returns;
/// a substring match would risk catching an unrelated failure that happens to
/// mention signing in.
fn is_not_signed_in_kickoff_failure(err: &str) -> bool {
    err == crate::cloud::api_client::managed_sign_in_required_message()
}

fn emit_live_captions_kickoff_failure(app: &tauri::AppHandle, meeting_id: &str, err: String) {
    if crate::cloud::quota::is_quota_blocked_err(&err) {
        let reason = crate::cloud::quota::parse_quota_blocked(&err);
        log::warn!(
            "[recording] live captions blocked: {}",
            reason.as_deref().unwrap_or("plan_limit")
        );
        set_live_caption_block(meeting_id, reason.clone(), err.clone());
        let _ = app.emit(
            "live-captions-blocked",
            serde_json::json!({
                "meetingId": meeting_id,
                "reason": reason,
                "message": err,
            }),
        );
    } else if is_not_signed_in_kickoff_failure(&err) {
        // The precondition Settings → Transcription already names as
        // `Live caption backend: None (idle)`, reached here instead of there
        // (LUM-0236). Typed and logged distinctly so this refusal is never the
        // silent-log, unclassified failure the frontend would otherwise have to
        // guess about — `reason: "not_signed_in"` lets `quotaWarningMessage`
        // (apps/desktop/src/hooks/useRecording.ts) show the exact sentence the
        // Managed transcription panel already shows, instead of the generic
        // audio-only notice below.
        log::warn!("[recording] live captions blocked: not_signed_in (meeting {meeting_id})");
        set_live_caption_block(meeting_id, Some("not_signed_in".to_string()), err.clone());
        let _ = app.emit(
            "live-captions-blocked",
            serde_json::json!({
                "meetingId": meeting_id,
                "reason": "not_signed_in",
                "message": err,
            }),
        );
    } else {
        log::warn!("[recording] Speechmatics kick-off failed: {err}");
        // Previously this class ended here: `transcription-error` is rendered by
        // Pulse only behind the collapsed-by-default `Details` disclosure, so a
        // dead API or a missing sign-in produced a recording with no captions and
        // no visible explanation at all. Give it the same always-visible carrier
        // the plan block has.
        set_live_caption_block(
            meeting_id,
            None,
            LIVE_CAPTIONS_UNAVAILABLE_MESSAGE.to_string(),
        );
        let _ = app.emit(
            "live-captions-blocked",
            serde_json::json!({
                "meetingId": meeting_id,
                "reason": serde_json::Value::Null,
                "message": LIVE_CAPTIONS_UNAVAILABLE_MESSAGE,
            }),
        );
        let _ = app.emit("transcription-error", err);
    }
}

/// Seed the live speaker engine with the acoustic voice library (LUM-0055):
/// each profile's canonical embedding (powers the D-SPK-2 recognition veto +
/// acoustic library matching) and the correction negatives (LUM-0025 —
/// "this voice is NOT profile X" examples from past user corrections).
/// A failed read preserves the last complete seed; a new session stays anonymous.
fn seed_acoustic_voice_library(
    db: &Arc<DbHandle>,
    live_buffer: &Arc<crate::live_transcript_buffer::LiveTranscriptBuffer>,
) {
    let tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
    match db.get_voice_library_snapshot(tag) {
        Ok(library) => {
            let count = library.profiles.len();
            if live_buffer.load_voice_library(library) && count > 0 {
                log::info!("[speaker-engine] seeded {count} complete voice-library profile(s)");
            }
        }
        Err(error) => log::warn!("[speaker-engine] loading complete voice library failed: {error}"),
    }
}

#[cfg(test)]
mod library_seed_tests {
    use super::*;

    #[test]
    fn failed_negative_read_does_not_publish_positive_live_authority() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let profile = db.upsert_voice_profile_by_name("Synthetic A").unwrap();
        db.save_voice_profile_acoustic_embedding(
            &profile,
            &[1.0, 0.0, 0.0, 0.0],
            crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
            2,
        )
        .unwrap();
        let successful = Arc::new(crate::live_transcript_buffer::LiveTranscriptBuffer::new(
            "successful-empty-negatives".into(),
        ));
        seed_acoustic_voice_library(&db, &successful);
        assert_eq!(successful.enrolled_profile_count(), 1);
        let successful_revision = successful.acoustic_source_revision();

        db.with_test_conn(|conn| {
            conn.execute_batch("DROP TABLE voice_profile_negative_embedding")
                .unwrap();
        });
        let failed = Arc::new(crate::live_transcript_buffer::LiveTranscriptBuffer::new(
            "failed-negative-read".into(),
        ));
        seed_acoustic_voice_library(&db, &failed);
        assert_eq!(failed.enrolled_profile_count(), 0);
        seed_acoustic_voice_library(&db, &successful);
        assert_eq!(successful.enrolled_profile_count(), 1);
        assert_eq!(successful.acoustic_source_revision(), successful_revision);
    }
}

/// Interval between live-session heartbeats. Must stay well under the server's
/// `STALE_LIVE_SESSION_TTL_MS` (120 s) so a few missed beats (reconnect backoff,
/// brief network loss) don't free the slot mid-meeting.
const SESSION_HEARTBEAT_INTERVAL_SECS: u64 = 30;

/// Keep the managed live-session slot alive for the duration of the recording.
/// Polls the recording's own lifecycle: the moment capture is no longer active
/// (stop / finalize / crash-unwind) the loop exits, and `close_session` (on
/// graceful stop) or the server TTL (on an ungraceful exit) frees the slot.
fn spawn_session_heartbeat(audio: Arc<RecordingHandle>, meeting_id: String) {
    std::thread::Builder::new()
        .name("lumen-session-heartbeat".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(
                    SESSION_HEARTBEAT_INTERVAL_SECS,
                ));
                // Stop as soon as this meeting is no longer the active capture.
                if !audio.is_active() || audio.active_meeting_id().as_deref() != Some(&meeting_id) {
                    break;
                }
                crate::cloud::api_client::heartbeat_session(&meeting_id);
            }
        })
        .map(|_| ())
        .unwrap_or_else(|e| {
            log::warn!("[lumen] failed to spawn session heartbeat thread: {e}");
        });
}

// ---------------------------------------------------------------------------
// Live-STT kickoff — a refused kick-off must never be silent
// ---------------------------------------------------------------------------
//
// `TranscriptionHandle::try_begin_kickoff` refuses whenever a backend is still
// registered. That is not only "a session is running": `stop_and_join` clears
// `active_backend` **after** joining the streamer thread, and Soniox keeps its
// socket open for `FINAL_DRAIN_MS` after stop. So for ~15 s after a session
// ends, a brand-new recording's kick-off is refused — and the old code returned
// from `spawn_kick_off_speechmatics` with no log, no event and no error. A user
// pressing Record again (the natural remedy after a failed session) got a
// recording that captured audio and never transcribed a word.
//
// The slot is genuinely process-exclusive (one managed `TranscriptionHandle`,
// one `stop_tx`/`join`/`active_backend` triple, one `RecordingHandle` capture),
// so serialising is correct. What was wrong is that the exclusion was *unkeyed*
// and *silent*: it could not tell a duplicate request for the same meeting
// (drop it) from a new meeting waiting on the previous one's drain (wait for
// it). Both are now keyed by meeting id, logged, and surfaced to the UI.

/// Poll interval while the previous session's streamer still owns the slot.
/// Sleep-based, so waiting costs one parked thread — never a spin.
const KICKOFF_RETRY_INTERVAL_MS: u64 = 500;

/// Headroom over the vendor's own worst case, for the WebSocket close handshake
/// and streamer-thread teardown before `stop_and_join` clears `active_backend`.
const KICKOFF_TEARDOWN_HEADROOM_MS: u64 = 6_000;

/// Total time a refused kick-off keeps retrying before failing loudly.
///
/// **Derived, never hand-tuned.** The previous 25 s literal was sized against
/// `FINAL_DRAIN_MS` alone, back when the `<fin>` barrier ran *concurrently* with
/// the stop-time flush. Sequencing the barrier behind the flush (the LUM-0090
/// fix) made the worst case their **sum**, which silently spent that headroom:
/// 200 ms stop-signal bridge poll + `MAX_STOP_FLUSH_MS` + `FINAL_DRAIN_MS`
/// = 25.2 s against a 25 s budget whose last attempt lands at 24.5 s. The retry
/// trap came back in a new form — loud instead of silent, but still a dead
/// session. Importing the constants means the next change to either one moves
/// this budget with it instead of re-opening the same hole.
const KICKOFF_RETRY_BUDGET_MS: u64 =
    soniox::WORST_CASE_STOP_HOLD_MS + SONIOX_STOP_BRIDGE_POLL_MS + KICKOFF_TEARDOWN_HEADROOM_MS;

/// The stop-signal bridge in `soniox::stream_with_reconnect` polls at this
/// interval, so Stop can be observed this late.
const SONIOX_STOP_BRIDGE_POLL_MS: u64 = 200;

// The budget must strictly exceed the vendor hold, or the last retry attempt
// lands before the slot is released and the kick-off fails for a reason that
// was entirely predictable. Compile-time, so it cannot regress unnoticed.
const _: () =
    assert!(KICKOFF_RETRY_BUDGET_MS > soniox::WORST_CASE_STOP_HOLD_MS + SONIOX_STOP_BRIDGE_POLL_MS);

/// Derived so the budget and the interval can never drift apart.
const KICKOFF_MAX_ATTEMPTS: u32 = (KICKOFF_RETRY_BUDGET_MS / KICKOFF_RETRY_INTERVAL_MS) as u32;

/// Wall time at which the retry loop makes its **last** acquire attempt, on the
/// clock that starts when the kick-off thread starts. This — not the budget — is
/// the number that has to outlast the vendor's stop hold, and mis-stating it by
/// 200 ms is what reintroduced the retry trap. Exposed so the stop-wedge
/// injector can assert the derivation against the real constants rather than
/// against mirrored literals (the failure mode the previous guard test had).
#[cfg(test)]
pub(crate) fn kickoff_last_attempt_ms_for_test() -> u64 {
    u64::from(KICKOFF_MAX_ATTEMPTS.saturating_sub(1)) * KICKOFF_RETRY_INTERVAL_MS
}

/// Single event channel for every user-visible live-STT kick-off transition.
/// Payload shape (camelCase, matching `live-captions-blocked`):
/// `{ meetingId, status, reason, attempt, maxAttempts, retryInMs, waitedMs, message }`
/// where `status` is `waiting | started | failed | abandoned | not_configured`.
const LIVE_CAPTIONS_KICKOFF_STATE_EVENT: &str = "live-captions-kickoff-state";

/// Meeting id that currently owns the process-wide live-STT kick-off.
///
/// `TranscriptionHandle::kickoff_in_flight` is only held while an attempt is
/// actually executing; this stays held across the retry sleeps too, so a
/// duplicate request for the same meeting is dropped instead of starting a
/// second retry loop racing the first for the same slot.
static KICKOFF_OWNER: Mutex<Option<String>> = Mutex::new(None);

fn kickoff_owner() -> std::sync::MutexGuard<'static, Option<String>> {
    // A poisoned lock here must not wedge every future recording; the value is
    // a plain `Option<String>` with no invariant a panic could have broken.
    KICKOFF_OWNER.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, PartialEq, Eq)]
enum PendingDecision {
    /// Slot claimed. `evicted` names a stale owner whose recording is gone.
    Take { evicted: Option<String> },
    /// This meeting already has a kick-off pending — drop the duplicate.
    Duplicate,
    /// A different meeting owns it *and* is the live capture.
    Refuse { holder: String },
}

/// Pure decision for a kick-off request. A pending owner only matters while its
/// meeting is the one actually being captured; anything else is stale and gets
/// superseded, because leaving a dead meeting's claim in place is exactly how
/// the next recording ends up silently refused.
fn classify_pending_request(
    current_owner: Option<&str>,
    requested: &str,
    active_capture: Option<&str>,
) -> PendingDecision {
    match current_owner {
        None => PendingDecision::Take { evicted: None },
        Some(owner) if owner == requested => PendingDecision::Duplicate,
        Some(owner) if active_capture == Some(owner) => PendingDecision::Refuse {
            holder: owner.to_string(),
        },
        Some(owner) => PendingDecision::Take {
            evicted: Some(owner.to_string()),
        },
    }
}

fn register_pending_kickoff(meeting_id: &str, active_capture: Option<&str>) -> PendingDecision {
    let mut owner = kickoff_owner();
    let decision = classify_pending_request(owner.as_deref(), meeting_id, active_capture);
    if matches!(decision, PendingDecision::Take { .. }) {
        *owner = Some(meeting_id.to_string());
    }
    decision
}

/// Frees the pending slot, but only if we still hold it — a newer meeting may
/// have superseded us while we were waiting.
fn release_pending_kickoff(meeting_id: &str) {
    let mut owner = kickoff_owner();
    if owner.as_deref() == Some(meeting_id) {
        *owner = None;
    }
}

struct ReleasePendingOnDrop(String);
impl Drop for ReleasePendingOnDrop {
    fn drop(&mut self) {
        release_pending_kickoff(&self.0);
    }
}

/// Releases `kickoff_in_flight` on every exit path, panic included. Without it a
/// panicking kick-off would leave the latch set for the life of the process and
/// silently refuse every later recording — the failure mode being fixed here.
struct EndKickoffOnDrop<'a>(&'a TranscriptionHandle);
impl Drop for EndKickoffOnDrop<'_> {
    fn drop(&mut self) {
        self.0.end_kickoff();
    }
}

#[derive(Debug, PartialEq, Eq)]
enum KickoffWait {
    /// Slot acquired; the caller now owns the matching `end_kickoff`.
    Acquired { attempt: u32, waited_ms: u64 },
    /// The recording this kick-off belongs to is gone — nothing left to start.
    Abandoned { attempt: u32, waited_ms: u64 },
    /// The previous session never released the slot inside the budget.
    TimedOut { attempt: u32, waited_ms: u64 },
}

/// Bounded wait for the exclusive streamer slot.
///
/// Every dependency (acquire, liveness, announcement, sleep) is injected so the
/// exact loop that runs in production can be driven in tests against a fake
/// clock — no Tauri `AppHandle`, no vendor socket, no real 15-second wait.
fn await_kickoff_slot(
    mut acquire: impl FnMut() -> bool,
    mut still_wanted: impl FnMut() -> bool,
    mut on_wait: impl FnMut(u32, u64, u64),
    mut sleep: impl FnMut(u64),
    max_attempts: u32,
    interval_ms: u64,
) -> KickoffWait {
    let max_attempts = max_attempts.max(1);
    let mut waited_ms = 0u64;
    for attempt in 1..=max_attempts {
        // The first attempt is always made: `start_recording` brings capture up
        // before calling us, so liveness is trivially true there and checking it
        // would only add a race.
        if attempt > 1 && !still_wanted() {
            return KickoffWait::Abandoned { attempt, waited_ms };
        }
        if acquire() {
            return KickoffWait::Acquired { attempt, waited_ms };
        }
        if attempt == max_attempts {
            return KickoffWait::TimedOut { attempt, waited_ms };
        }
        on_wait(attempt, waited_ms, interval_ms);
        sleep(interval_ms);
        waited_ms = waited_ms.saturating_add(interval_ms);
    }
    KickoffWait::TimedOut {
        attempt: max_attempts,
        waited_ms,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_kickoff_state<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    status: &str,
    reason: Option<&str>,
    attempt: Option<u32>,
    retry_in_ms: Option<u64>,
    waited_ms: u64,
    message: &str,
) {
    let _ = app.emit(
        LIVE_CAPTIONS_KICKOFF_STATE_EVENT,
        serde_json::json!({
            "meetingId": meeting_id,
            "status": status,
            "reason": reason,
            "attempt": attempt,
            "maxAttempts": KICKOFF_MAX_ATTEMPTS,
            "retryInMs": retry_in_ms,
            "waitedMs": waited_ms,
            "message": message,
        }),
    );
}

/// Spawns the Speechmatics streamer for the active recording.
///
/// Network-heavy work (Supabase refresh, Lumen API session token mint) runs on a
/// dedicated thread so sync IPC handlers return immediately and the webview stays
/// responsive.
pub(crate) fn spawn_kick_off_speechmatics(
    app: tauri::AppHandle,
    meeting_id: String,
    transcription: Arc<TranscriptionHandle>,
    audio: Arc<RecordingHandle>,
    db: Arc<DbHandle>,
) {
    let active_capture = audio.active_meeting_id();
    match register_pending_kickoff(&meeting_id, active_capture.as_deref()) {
        PendingDecision::Duplicate => {
            // `start_recording` and the frontend's `start_transcription` fallback
            // both fire for the same meeting; the second one is expected.
            log::info!(
                "[recording] live-STT kickoff already pending for meeting {meeting_id}; ignoring duplicate request"
            );
            return;
        }
        PendingDecision::Refuse { holder } => {
            log::warn!(
                "[recording] live-STT kickoff for meeting {meeting_id} refused: meeting {holder} is the active capture"
            );
            emit_kickoff_state(
                &app,
                &meeting_id,
                "abandoned",
                Some("another_session_active"),
                None,
                None,
                0,
                "Live captions did not start: another recording is still active.",
            );
            return;
        }
        PendingDecision::Take { evicted } => {
            if let Some(previous) = evicted {
                log::warn!(
                    "[recording] superseding stale pending live-STT kickoff for meeting {previous} with {meeting_id}"
                );
            }
        }
    }

    let app_for_spawn_err = app.clone();
    let owner_for_spawn_err = meeting_id.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("lumen-live-stt-kickoff".into())
        .spawn(move || run_kickoff_with_retry(app, meeting_id, transcription, audio, db))
    {
        release_pending_kickoff(&owner_for_spawn_err);
        log::error!("[recording] spawn live-stt kickoff thread failed: {e}");
        emit_live_captions_kickoff_failure(
            &app_for_spawn_err,
            &owner_for_spawn_err,
            format!("Live captions could not start: {e}"),
        );
    }
}

/// The production wait: real acquire, real sleep, real log, real
/// `live-captions-kickoff-state` emission.
///
/// Extracted so the `waiting` branch can be exercised against a **real** held
/// streamer instead of being re-implemented in a test. Re-implementing it is how
/// the previous guard test came to model a stop path that no longer existed and
/// pass anyway; the QA live run then could not induce the wait (the slot is
/// released in 1.33–1.35 s on both vendors), so this branch and its copy had
/// never once run. Generic over the runtime for exactly that reason.
fn wait_for_streamer_slot<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    transcription: &TranscriptionHandle,
    still_wanted: impl FnMut() -> bool,
    announced: &std::cell::Cell<bool>,
) -> KickoffWait {
    await_kickoff_slot(
        || transcription.try_begin_kickoff(),
        still_wanted,
        |attempt, waited_ms, retry_in_ms| {
            announced.set(true);
            log::warn!(
                "[recording] live-STT kickoff for meeting {meeting_id} refused (attempt {attempt}/{KICKOFF_MAX_ATTEMPTS}, waited {waited_ms} ms): the previous session still owns the streamer (active_backend={:?}); retrying in {retry_in_ms} ms",
                transcription.active_backend()
            );
            emit_kickoff_state(
                app,
                meeting_id,
                "waiting",
                Some("previous_session_draining"),
                Some(attempt),
                Some(retry_in_ms),
                waited_ms,
                "Finishing the previous session — live captions will start in a moment.",
            );
        },
        |ms| std::thread::sleep(Duration::from_millis(ms)),
        KICKOFF_MAX_ATTEMPTS,
        KICKOFF_RETRY_INTERVAL_MS,
    )
}

/// Test seam: the stop-wedge/kickoff injector drives the same function
/// production does, so a passing test cannot describe a path that is not shipped.
#[cfg(test)]
pub(crate) fn wait_for_streamer_slot_for_test<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    transcription: &TranscriptionHandle,
) -> (bool, u32, u64) {
    let announced = std::cell::Cell::new(false);
    let outcome = wait_for_streamer_slot(app, meeting_id, transcription, || true, &announced);
    match outcome {
        KickoffWait::Acquired { attempt, waited_ms } => (announced.get(), attempt, waited_ms),
        other => panic!("expected the slot to be acquired, got {other:?}"),
    }
}

/// Waits (bounded) for the exclusive streamer slot, then runs the kick-off.
/// Every terminal outcome is logged and, once the user has been told we are
/// waiting, reported on `live-captions-kickoff-state`.
fn run_kickoff_with_retry(
    app: tauri::AppHandle,
    meeting_id: String,
    transcription: Arc<TranscriptionHandle>,
    audio: Arc<RecordingHandle>,
    db: Arc<DbHandle>,
) {
    let _release = ReleasePendingOnDrop(meeting_id.clone());
    let announced = std::cell::Cell::new(false);

    let outcome = wait_for_streamer_slot(
        &app,
        &meeting_id,
        &transcription,
        || audio.is_active() && audio.active_meeting_id().as_deref() == Some(meeting_id.as_str()),
        &announced,
    );

    match outcome {
        KickoffWait::Abandoned { attempt, waited_ms } => {
            log::warn!(
                "[recording] live-STT kickoff for meeting {meeting_id} abandoned after {attempt} attempt(s) / {waited_ms} ms: the recording is no longer active"
            );
            if announced.get() {
                emit_kickoff_state(
                    &app,
                    &meeting_id,
                    "abandoned",
                    Some("recording_no_longer_active"),
                    Some(attempt),
                    None,
                    waited_ms,
                    "Live captions were not started — the recording had already stopped.",
                );
            }
        }
        KickoffWait::TimedOut { attempt, waited_ms } => {
            log::error!(
                "[recording] live-STT kickoff for meeting {meeting_id} GAVE UP after {attempt} attempt(s) / {waited_ms} ms: the previous session never released the streamer (active_backend={:?})",
                transcription.active_backend()
            );
            let message = format!(
                "Live captions could not start: the previous session was still closing after {}s. Stop the recording and start it again.",
                waited_ms / 1000
            );
            emit_kickoff_state(
                &app,
                &meeting_id,
                "failed",
                Some("previous_session_never_released"),
                Some(attempt),
                None,
                waited_ms,
                &message,
            );
            emit_live_captions_kickoff_failure(&app, &meeting_id, message);
        }
        KickoffWait::Acquired { attempt, waited_ms } => {
            if attempt > 1 {
                log::info!(
                    "[recording] live-STT kickoff for meeting {meeting_id} acquired the streamer on attempt {attempt} after {waited_ms} ms"
                );
            }
            let result = {
                let _guard = EndKickoffOnDrop(transcription.as_ref());
                kick_off_speechmatics(app.clone(), meeting_id.clone(), &transcription, &audio, &db)
            };
            match result {
                Ok(Some(())) => {
                    // A later attempt succeeding retires an earlier attempt's
                    // refusal — leaving it set would be its own dishonesty.
                    clear_live_caption_block();
                    if announced.get() {
                        emit_kickoff_state(
                            &app,
                            &meeting_id,
                            "started",
                            None,
                            Some(attempt),
                            None,
                            waited_ms,
                            "Live captions started.",
                        );
                    }
                }
                Ok(None) => {
                    let settings = load_settings_from_disk();
                    report_live_caption_setup_required(
                        &app,
                        &meeting_id,
                        &settings.live_transcription_backend,
                    );
                }
                Err(e) => {
                    if announced.get() {
                        emit_kickoff_state(
                            &app,
                            &meeting_id,
                            "failed",
                            Some("kickoff_error"),
                            Some(attempt),
                            None,
                            waited_ms,
                            &e,
                        );
                    }
                    emit_live_captions_kickoff_failure(&app, &meeting_id, e);
                }
            }
        }
    }
}

/// Blocking kick-off — used for BYOK (local API key, no cloud round-trip) and from the
/// background thread above for managed cloud.
pub(crate) fn kick_off_speechmatics(
    app: tauri::AppHandle,
    meeting_id: String,
    transcription: &Arc<TranscriptionHandle>,
    audio: &Arc<RecordingHandle>,
    db: &Arc<DbHandle>,
) -> Result<Option<()>, String> {
    let settings = load_settings_from_disk();

    // Managed cloud: mint a short-lived Speechmatics token (no master key on client).
    if crate::cloud::api_client::cloud_platform_configured() {
        crate::cloud::api_client::require_managed_cloud_session()?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if let Some(reason) = crate::cloud::quota::live_block_reason(now_ms) {
            return Err(crate::cloud::quota::quota_blocked_err(&reason));
        }
        let routing_language = settings.transcription_language.trim();
        let routing_language = (!routing_language.is_empty() && routing_language != "auto")
            .then_some(routing_language);
        let token_resp =
            crate::cloud::api_client::mint_session_token(&meeting_id, routing_language)?;
        // Slot reserved server-side: keep it alive with heartbeats so a long
        // meeting is never reaped, and so an ungraceful exit self-heals.
        spawn_session_heartbeat(Arc::clone(audio), meeting_id.clone());
        let uplink = crate::ipc::settings::LiveTranscriptUplinkSettings::from_settings(&settings);
        let managed = crate::cloud::entitlements::trusted_config();
        let live_caption_mode = managed
            .as_ref()
            .map(|c| c.live_accuracy.value.clone())
            .unwrap_or_else(|| {
                crate::ipc::settings::normalize_live_caption_mode(&settings.live_caption_mode)
            });
        let transcript_mode = managed
            .as_ref()
            .map(|c| c.transcript_latency.value.clone())
            .unwrap_or_else(|| {
                crate::ipc::settings::normalize_live_transcript_mode(&settings.live_transcript_mode)
            });
        let speaker_match_threshold = managed
            .as_ref()
            .map(|c| c.speaker_threshold as f32)
            .unwrap_or(settings.speaker_match_threshold);
        let max_speakers = managed
            .as_ref()
            .map(|c| c.max_speakers as u32)
            .unwrap_or(settings.max_speakers);
        let soniox_endpointing = managed
            .as_ref()
            .and_then(|config| config.soniox_endpointing.clone());
        let (live_transcript_max_delay, _) =
            crate::ipc::settings::live_transcript_mode_to_streamer_params(&transcript_mode);
        let configured_language = settings.transcription_language.trim().to_string();
        let configured_language = if configured_language.is_empty() || configured_language == "auto"
        {
            None
        } else {
            Some(configured_language)
        };
        let region = token_resp.region.trim().to_ascii_lowercase();
        let ring = audio.ring_buffer_arc();
        let native_rate = audio.sample_rate();
        let live_buffer = audio
            .live_transcript_buffer()
            .ok_or_else(|| "Start recording before live captions.".to_string())?;
        seed_acoustic_voice_library(db, &live_buffer);
        // Dispatch on the server's LiveGrant (LUM-0062). Relay vendors stream
        // through Lumen with a ticket (no vendor key on the client); direct
        // vendors connect with a short-lived token. Absent grant / Speechmatics
        // → the existing direct Speechmatics path (unchanged).
        use crate::cloud::types::LiveGrant;
        match token_resp.grant.clone() {
            Some(LiveGrant::Relay {
                vendor,
                relay_wss_url,
                relay_ticket,
                ..
            }) => {
                transcription
                    .start_relay(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        relay_wss_url,
                        relay_ticket,
                        vendor,
                        uplink,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
            Some(LiveGrant::Direct {
                vendor,
                token,
                wss_url,
                ..
            }) if vendor_matches(&vendor, "soniox") => {
                let wss_url = validate_direct_wss_url(&vendor, &wss_url)?;
                let renewal = LiveCredentialRenewal::Managed {
                    meeting_id: meeting_id.clone(),
                };
                transcription
                    .start_soniox(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        configured_language,
                        token,
                        Some(wss_url),
                        uplink,
                        soniox_endpointing,
                        renewal,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
            Some(LiveGrant::Direct {
                vendor,
                token,
                wss_url,
                ..
            }) if vendor_matches(&vendor, "elevenlabs") => {
                let wss_url = validate_direct_wss_url(&vendor, &wss_url)?;
                let renewal = LiveCredentialRenewal::Managed {
                    meeting_id: meeting_id.clone(),
                };
                transcription
                    .start_elevenlabs(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        configured_language,
                        crate::transcription::elevenlabs::ElevenLabsAuth::Token(token),
                        Some(wss_url),
                        uplink,
                        renewal,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
            _ => {
                // Direct Speechmatics (or older API without a grant).
                let (token, wss_url) = match token_resp.grant.clone() {
                    Some(LiveGrant::Direct {
                        vendor,
                        token,
                        wss_url,
                        ..
                    }) => (token, Some(validate_direct_wss_url(&vendor, &wss_url)?)),
                    _ => (token_resp.token, None),
                };
                transcription
                    .start_speechmatics(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        configured_language,
                        token,
                        wss_url,
                        region,
                        live_caption_mode,
                        live_transcript_max_delay,
                        transcript_mode,
                        speaker_match_threshold,
                        max_speakers,
                        uplink,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        crate::cloud::quota::begin_live_session(now_ms);
        crate::cloud::usage::mark_live_stt_started();
        return Ok(Some(()));
    }

    if crate::cloud::api_client::managed_release_build() {
        return Err(crate::cloud::api_client::managed_sign_in_required_message());
    }

    let uplink = crate::ipc::settings::LiveTranscriptUplinkSettings::from_settings(&settings);
    let live_caption_mode =
        crate::ipc::settings::normalize_live_caption_mode(&settings.live_caption_mode);
    // The transcript-mode preset is the single source of truth for max_delay +
    // max_delay_mode. The legacy `live_transcript_max_delay` field is kept on
    // disk for backwards-compat but no longer drives the streamer.
    let transcript_mode =
        crate::ipc::settings::normalize_live_transcript_mode(&settings.live_transcript_mode);
    let (live_transcript_max_delay, _max_delay_mode) =
        crate::ipc::settings::live_transcript_mode_to_streamer_params(&transcript_mode);
    let configured_language = settings.transcription_language.trim().to_string();
    let configured_language = if configured_language.is_empty() || configured_language == "auto" {
        None
    } else {
        Some(configured_language)
    };

    let ring = audio.ring_buffer_arc();
    let native_rate = audio.sample_rate();
    let live_buffer = audio
        .live_transcript_buffer()
        .ok_or_else(|| "Start recording before live captions.".to_string())?;
    seed_acoustic_voice_library(db, &live_buffer);

    // Live backend dispatch (BYO-key / non-managed path). `sanitize_settings`
    // guarantees the value is one of SUPPORTED_LIVE_BACKENDS.
    if settings
        .live_transcription_backend
        .trim()
        .eq_ignore_ascii_case("soniox")
    {
        let Some(key) = settings
            .soniox_api_key
            .clone()
            .filter(|k| !k.trim().is_empty())
        else {
            return Ok(None);
        };
        transcription
            .start_soniox(
                app,
                meeting_id,
                ring,
                native_rate,
                configured_language,
                key,
                None,
                uplink,
                None,
                LiveCredentialRenewal::Reusable,
                Arc::clone(db),
                Some(live_buffer),
            )
            .map_err(|e| e.to_string())?;
        return Ok(Some(()));
    }

    if settings
        .live_transcription_backend
        .trim()
        .eq_ignore_ascii_case("elevenlabs")
    {
        let Some(key) = settings
            .elevenlabs_api_key
            .clone()
            .filter(|k| !k.trim().is_empty())
        else {
            return Ok(None);
        };
        transcription
            .start_elevenlabs(
                app,
                meeting_id,
                ring,
                native_rate,
                configured_language,
                crate::transcription::elevenlabs::ElevenLabsAuth::ApiKey(key),
                None,
                uplink,
                LiveCredentialRenewal::Reusable,
                Arc::clone(db),
                Some(live_buffer),
            )
            .map_err(|e| e.to_string())?;
        return Ok(Some(()));
    }

    let Some(key) = settings
        .speechmatics_api_key
        .filter(|k| !k.trim().is_empty())
    else {
        return Ok(None);
    };

    let mut region = settings.speechmatics_region.trim().to_ascii_lowercase();
    if region.is_empty() {
        region = "eu1".to_string();
    }

    transcription
        .start_speechmatics(
            app,
            meeting_id,
            ring,
            native_rate,
            configured_language,
            key,
            None,
            region,
            live_caption_mode,
            live_transcript_max_delay,
            transcript_mode,
            settings.speaker_match_threshold,
            settings.max_speakers,
            uplink,
            Arc::clone(db),
            Some(live_buffer),
        )
        .map_err(|e| e.to_string())?;
    Ok(Some(()))
}

#[tauri::command]
pub fn start_transcription(
    app: tauri::AppHandle,
    meeting_id: String,
    _language: Option<String>,
    _model: Option<String>,
    transcription: State<'_, Arc<TranscriptionHandle>>,
    audio: State<'_, Arc<RecordingHandle>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    // `start_recording` already kicked off Speechmatics on the Rust side as
    // soon as audio capture succeeded. If the streamer is already running for
    // this meeting we return `Ok(())` (idempotent — frontend can call this for
    // backwards compatibility without erroring). Only attempt a fresh start if
    // nothing is running yet (e.g. user toggled live captions off and back on
    // mid-session, or pre-warmed start failed silently because settings
    // weren't loaded yet).
    if transcription.active_backend().is_some() || transcription.kickoff_in_flight() {
        return Ok(());
    }
    if crate::cloud::api_client::cloud_platform_configured() {
        spawn_kick_off_speechmatics(
            app,
            meeting_id,
            Arc::clone(transcription.inner()),
            Arc::clone(audio.inner()),
            Arc::clone(db.inner()),
        );
        return Ok(());
    }
    match kick_off_speechmatics(app.clone(), meeting_id.clone(), &transcription, &audio, &db)? {
        Some(()) => {
            clear_live_caption_block();
            Ok(())
        }
        None => Err(report_live_caption_setup_required(
            &app,
            &meeting_id,
            &load_settings_from_disk().live_transcription_backend,
        )),
    }
}

#[tauri::command]
pub fn stop_transcription(transcription: State<'_, Arc<TranscriptionHandle>>) {
    transcription.stop();
}

/// Reads the full transcript for a meeting. The disk read can take hundreds of ms on long
/// sessions; running it on `spawn_blocking` keeps the Tauri IPC worker free so tab swaps and
/// the rest of the UI stay responsive while the (potentially mutex-contended) SQLite read
/// finishes in the background.
#[tauri::command]
pub async fn get_transcript_segments(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
    audio: State<'_, Arc<RecordingHandle>>,
) -> Result<Vec<TranscriptSegmentRow>, String> {
    if let Some(buf) = audio.live_transcript_if_matches(&meeting_id) {
        return Ok(buf.snapshot_segments());
    }
    let db = db.inner().clone();
    tokio::task::spawn_blocking(move || db.get_transcript_segments(&meeting_id))
        .await
        .map_err(|e| format!("get_transcript_segments join: {e}"))?
        .map_err(|e| e.to_string())
}

/// Incremental transcript fetch used by `useTranscript`'s safety-net poll
/// during live recording.
///
/// Returns segments whose `created_at` or `speaker_updated_at` is strictly
/// greater than `cursor_ms`. The frontend keeps a high-water-mark cursor
/// so each poll only ships the delta (0–2 rows in steady state) instead of
/// the entire transcript — the full poll variant would hold the global
/// `Mutex<Connection>` for ~O(transcript length) per tick, which is what
/// caused the Windows live-recording hangs (briefs/0012).
#[tauri::command]
pub async fn get_transcript_segments_since(
    meeting_id: String,
    cursor_ms: i64,
    db: State<'_, Arc<DbHandle>>,
    audio: State<'_, Arc<RecordingHandle>>,
) -> Result<Vec<TranscriptSegmentRow>, String> {
    if let Some(buf) = audio.live_transcript_if_matches(&meeting_id) {
        return Ok(buf.snapshot_segments_since(cursor_ms));
    }
    let db = db.inner().clone();
    tokio::task::spawn_blocking(move || db.get_transcript_segments_since(&meeting_id, cursor_ms))
        .await
        .map_err(|e| format!("get_transcript_segments_since join: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_active_transcription_backend(
    transcription: State<'_, Arc<TranscriptionHandle>>,
) -> Option<String> {
    transcription.active_backend()
}

#[tauri::command]
pub fn open_overlay_window(app: tauri::AppHandle, meeting_id: String) -> Result<(), String> {
    // Reuse the window; never close and rebuild it (LUM-0266).
    //
    // `close()` is asynchronous — it asks the window to go away and returns
    // before the label is free. Building "overlay" again on the next line
    // therefore raced the teardown and failed with a label-already-exists
    // error, which reached the owner as an UNEXPECTED error report the second
    // time they clicked the captions button. The first click always worked,
    // which is exactly why browser design QA could not see it: there is no
    // window to collide with until one exists.
    //
    // This is the shape `start_recording` already uses for Pulse
    // (`recording.rs`, "no new WebView2 is created here, so there is no
    // cold-start race"). Rebinding to another session goes over an event, the
    // same way `pulse-set-meeting-id` does, because a live window cannot be
    // handed a new URL.
    if let Some(w) = app.get_webview_window("overlay") {
        let _ = app.emit_to("overlay", "overlay-set-meeting-id", meeting_id.clone());
        let _ = w.unminimize();
        w.show().map_err(|e| e.to_string())?;
        // LUM-0237: never take focus during a background replay.
        if crate::sync::supabase_auth::background_replay_active() {
            return Ok(());
        }
        return w.set_focus().map_err(|e| e.to_string());
    }

    let url = format!("/?overlay=true&meeting_id={meeting_id}");
    tauri::WebviewWindowBuilder::new(&app, "overlay", tauri::WebviewUrl::App(url.into()))
        .title("Lumen Captions")
        .inner_size(480.0, 420.0)
        .min_inner_size(320.0, 220.0)
        .devtools(false)
        .resizable(true)
        .decorations(true)
        .always_on_top(true)
        .skip_taskbar(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn show_overlay_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("overlay") {
        w.show().map_err(|e| e.to_string())?;
        // LUM-0237: never take focus during a background replay.
        if crate::sync::supabase_auth::background_replay_active() {
            return Ok(());
        }
        w.set_focus().map_err(|e| e.to_string())
    } else {
        Err("No caption window open".to_string())
    }
}

#[tauri::command]
pub fn close_overlay_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("overlay") {
        if let Err(e) = w.close() {
            log::warn!("close_overlay_window: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        await_kickoff_slot, classify_pending_request, is_not_signed_in_kickoff_failure,
        vendor_matches, KickoffWait, PendingDecision, KICKOFF_MAX_ATTEMPTS,
        KICKOFF_RETRY_BUDGET_MS, KICKOFF_RETRY_INTERVAL_MS,
    };
    use crate::cloud::types::validate_direct_wss_url;
    use crate::transcription::TranscriptionHandle;
    use std::cell::{Cell, RefCell};

    /// **Imported, never mirrored.** These used to be hand-copied literals, and
    /// that is exactly how the guard below kept passing while modelling a stop
    /// path that no longer existed: the `<fin>` barrier was resequenced behind
    /// the flush, the real worst case became `MAX_STOP_FLUSH_MS + FINAL_DRAIN_MS`,
    /// and the test — still asserting against 15_000 — never noticed the budget
    /// had gone 200 ms short. Importing makes the drift impossible.
    use crate::ipc::transcription::SONIOX_STOP_BRIDGE_POLL_MS;
    use crate::transcription::soniox::WORST_CASE_STOP_HOLD_MS;

    #[test]
    fn vendor_matches_is_case_and_whitespace_insensitive() {
        // Exactly what a dashboard vendor switch might send in the grant.
        assert!(vendor_matches("elevenlabs", "elevenlabs"));
        assert!(vendor_matches("ElevenLabs", "elevenlabs"));
        assert!(vendor_matches("ELEVENLABS", "elevenlabs"));
        assert!(vendor_matches("  elevenlabs \t", "elevenlabs"));
    }

    // -----------------------------------------------------------------------
    // LUM-0236: the one kick-off refusal this path can currently prove —
    // managed cloud configured, no session active.
    // -----------------------------------------------------------------------

    #[test]
    fn recognises_the_exact_sign_in_required_sentence() {
        assert!(is_not_signed_in_kickoff_failure(
            &crate::cloud::api_client::managed_sign_in_required_message()
        ));
    }

    #[test]
    fn does_not_reclassify_an_unrelated_kickoff_failure() {
        // A network fault or a vendor 500 must stay in the generic
        // "recording audio only" bucket, not be mistaken for a sign-in
        // precondition just because both are kick-off failures.
        assert!(!is_not_signed_in_kickoff_failure(
            "entitlements request failed: timed out"
        ));
        assert!(!is_not_signed_in_kickoff_failure(""));
    }

    #[test]
    fn does_not_match_on_a_mere_substring() {
        // Wrapping context around the same words must not false-positive —
        // only the exact sentence `require_managed_cloud_session` returns
        // stands for "not signed in" here.
        assert!(!is_not_signed_in_kickoff_failure(&format!(
            "config request failed: {}",
            crate::cloud::api_client::managed_sign_in_required_message()
        )));
    }

    #[test]
    fn vendor_matches_rejects_a_different_vendor() {
        // A non-ElevenLabs Direct grant must NOT match — it routes to the
        // Speechmatics arm, and mis-matching here would send the wrong token.
        assert!(!vendor_matches("speechmatics", "elevenlabs"));
        assert!(!vendor_matches("soniox", "elevenlabs"));
        assert!(!vendor_matches("eleven", "elevenlabs"));
        assert!(!vendor_matches("", "elevenlabs"));
    }

    #[test]
    fn missing_live_key_reports_the_selected_provider_without_settings_content() {
        for (backend, expected) in [
            ("soniox", "soniox"),
            ("  ELEVENLABS ", "elevenlabs"),
            ("Speechmatics", "speechmatics"),
            ("unexpected-private-value", "speechmatics"),
        ] {
            assert_eq!(
                super::live_caption_setup_error(backend),
                format!("LIVE_CAPTIONS_NOT_CONFIGURED:{expected}")
            );
        }
    }

    #[test]
    fn missing_live_key_persists_and_emits_caption_setup_even_without_retry() {
        use tauri::Listener;
        let app = tauri::test::mock_app();
        let received = std::sync::Arc::new(std::sync::Mutex::new(None));
        let event_capture = received.clone();
        app.listen("live-captions-blocked", move |event| {
            *event_capture.lock().unwrap() = Some(event.payload().to_string());
        });
        let error =
            super::report_live_caption_setup_required(app.handle(), "synthetic-setup", "soniox");
        let block = super::LIVE_CAPTION_BLOCK.lock().unwrap().clone().unwrap();
        assert_eq!(block.meeting_id, "synthetic-setup");
        assert_eq!(block.reason.as_deref(), Some("no_live_transcription_key"));
        assert_eq!(block.message, error);
        let payload: serde_json::Value =
            serde_json::from_str(received.lock().unwrap().as_deref().unwrap()).unwrap();
        assert_eq!(payload["reason"], "no_live_transcription_key");
        assert_eq!(payload["message"], "LIVE_CAPTIONS_NOT_CONFIGURED:soniox");
        super::clear_live_caption_block();
    }

    #[test]
    fn direct_grant_urls_are_scoped_to_the_selected_vendor() {
        assert!(validate_direct_wss_url("speechmatics", "wss://eu.rt.speechmatics.com/v2").is_ok());
        assert!(
            validate_direct_wss_url("soniox", "wss://stt-rt.soniox.com/transcribe-websocket")
                .is_ok()
        );
        assert!(validate_direct_wss_url(
            "elevenlabs",
            "wss://api.elevenlabs.io/v1/speech-to-text/realtime?model_id=scribe_v2_realtime"
        )
        .is_ok());
    }

    #[test]
    fn direct_grant_url_cannot_redirect_a_temporary_token() {
        assert!(validate_direct_wss_url(
            "speechmatics",
            "wss://eu.rt.speechmatics.com.attacker.example/v2"
        )
        .is_err());
        assert!(validate_direct_wss_url(
            "soniox",
            "wss://stt-rt.soniox.com@attacker.example/transcribe-websocket"
        )
        .is_err());
        assert!(validate_direct_wss_url(
            "elevenlabs",
            "https://api.elevenlabs.io/v1/speech-to-text/realtime"
        )
        .is_err());
    }

    // -----------------------------------------------------------------------
    // Kick-off latch: keying
    // -----------------------------------------------------------------------

    #[test]
    fn a_free_slot_is_taken() {
        assert_eq!(
            classify_pending_request(None, "meeting-b", Some("meeting-b")),
            PendingDecision::Take { evicted: None }
        );
    }

    #[test]
    fn the_same_meeting_asking_twice_is_a_duplicate_not_a_retry() {
        // `start_recording` kicks off, then the frontend's `start_transcription`
        // fallback fires for the same meeting. Retrying that would race the
        // in-flight attempt for the same exclusive streamer.
        assert_eq!(
            classify_pending_request(Some("meeting-a"), "meeting-a", Some("meeting-a")),
            PendingDecision::Duplicate
        );
    }

    #[test]
    fn a_new_meeting_supersedes_a_pending_kickoff_for_a_dead_one() {
        // The exact regression: meeting A's kick-off is still pending (its
        // streamer is draining) when the user presses Record again. Meeting B is
        // now the capture, so A's claim is stale and must not refuse B.
        assert_eq!(
            classify_pending_request(Some("meeting-a"), "meeting-b", Some("meeting-b")),
            PendingDecision::Take {
                evicted: Some("meeting-a".to_string())
            }
        );
        // Same when nothing at all is capturing any more.
        assert_eq!(
            classify_pending_request(Some("meeting-a"), "meeting-b", None),
            PendingDecision::Take {
                evicted: Some("meeting-a".to_string())
            }
        );
    }

    #[test]
    fn a_kickoff_for_a_meeting_that_is_not_the_live_capture_is_refused() {
        // Capture is a singleton; a request for anything other than the meeting
        // actually being recorded is bogus and must not evict the real owner.
        assert_eq!(
            classify_pending_request(Some("meeting-a"), "meeting-b", Some("meeting-a")),
            PendingDecision::Refuse {
                holder: "meeting-a".to_string()
            }
        );
    }

    // -----------------------------------------------------------------------
    // Kick-off latch: bounded retry
    // -----------------------------------------------------------------------

    #[test]
    fn the_retry_budget_comfortably_outlasts_the_soniox_stop_hold() {
        // A budget that merely equals the hold would still lose the race to a
        // slow WebSocket close, which is how this became a silent failure.
        //
        // The bug this pins: the worst case is the flush budget PLUS the `<fin>`
        // barrier, because resequencing made them serial. Asserting against
        // `FINAL_DRAIN_MS` alone (as this test used to) passed at 25_000 while
        // the true hold was 25_200 — the retry gave up 700 ms early and the
        // session died anyway.
        const {
            assert!(KICKOFF_RETRY_BUDGET_MS >= WORST_CASE_STOP_HOLD_MS + 5_000);
        }
        // The last attempt must land strictly after the slot can be released.
        let last_attempt_at_ms = (KICKOFF_MAX_ATTEMPTS as u64 - 1) * KICKOFF_RETRY_INTERVAL_MS;
        assert!(
            last_attempt_at_ms > WORST_CASE_STOP_HOLD_MS + SONIOX_STOP_BRIDGE_POLL_MS,
            "last retry at {last_attempt_at_ms} ms must fall after the {WORST_CASE_STOP_HOLD_MS} ms hold plus the {SONIOX_STOP_BRIDGE_POLL_MS} ms stop bridge"
        );
    }

    /// Drives the production wait loop against a fake clock shaped like a real
    /// Soniox stop: the slot stays refused for the full worst-case hold, then
    /// frees.
    ///
    /// Every expectation here is **derived from the constants**, never a
    /// literal. Hard-coded `attempt: 32 / waited_ms: 15_500` is what let this
    /// test keep passing after the stop path was resequenced — it was asserting
    /// a timeline that no longer existed.
    #[test]
    fn a_kickoff_refused_by_a_draining_session_waits_and_then_starts() {
        let drain_ms = WORST_CASE_STOP_HOLD_MS;
        let clock = Cell::new(0u64);
        let waits: RefCell<Vec<(u32, u64, u64)>> = RefCell::new(Vec::new());

        let outcome = await_kickoff_slot(
            || clock.get() >= drain_ms,
            || true,
            |attempt, waited_ms, retry_in_ms| {
                waits.borrow_mut().push((attempt, waited_ms, retry_in_ms))
            },
            |ms| clock.set(clock.get() + ms),
            KICKOFF_MAX_ATTEMPTS,
            KICKOFF_RETRY_INTERVAL_MS,
        );

        // First poll at or after the drain window; the loop sleeps a whole
        // interval before re-testing, so it lands on the next multiple.
        let expected_waits = drain_ms.div_ceil(KICKOFF_RETRY_INTERVAL_MS) as u32;
        assert_eq!(
            outcome,
            KickoffWait::Acquired {
                attempt: expected_waits + 1,
                waited_ms: expected_waits as u64 * KICKOFF_RETRY_INTERVAL_MS,
            },
            "the kickoff must recover on the first poll after the drain window"
        );
        // The pre-fix behaviour was a bare `return` here. Every refusal now has
        // an announcement the UI can render.
        assert_eq!(waits.borrow().len(), expected_waits as usize);
        assert_eq!(waits.borrow()[0], (1, 0, KICKOFF_RETRY_INTERVAL_MS));
        // The load-bearing property: recovery happens INSIDE the budget. This is
        // the assertion that was 200 ms from false before the budget was derived.
        assert!(
            clock.get() < KICKOFF_RETRY_BUDGET_MS,
            "acquired at {} ms but the budget gives up at {KICKOFF_RETRY_BUDGET_MS} ms",
            clock.get()
        );
    }

    #[test]
    fn a_slot_that_is_never_released_fails_loudly_instead_of_returning_silently() {
        let waits = Cell::new(0u32);
        let outcome = await_kickoff_slot(
            || false,
            || true,
            |_, _, _| waits.set(waits.get() + 1),
            |_| {},
            KICKOFF_MAX_ATTEMPTS,
            KICKOFF_RETRY_INTERVAL_MS,
        );
        // TimedOut is what drives the `transcription-error` + `failed` state emit
        // in `run_kickoff_with_retry`; it is never a quiet return.
        assert_eq!(
            outcome,
            KickoffWait::TimedOut {
                attempt: KICKOFF_MAX_ATTEMPTS,
                waited_ms: (KICKOFF_MAX_ATTEMPTS as u64 - 1) * KICKOFF_RETRY_INTERVAL_MS,
            }
        );
        assert_eq!(waits.get(), KICKOFF_MAX_ATTEMPTS - 1);
    }

    #[test]
    fn a_kickoff_for_a_stopped_recording_is_abandoned_not_retried_to_the_budget() {
        let alive = Cell::new(true);
        let waits = Cell::new(0u32);
        let outcome = await_kickoff_slot(
            || false,
            || alive.get(),
            |_, _, _| {
                waits.set(waits.get() + 1);
                if waits.get() == 3 {
                    alive.set(false);
                }
            },
            |_| {},
            KICKOFF_MAX_ATTEMPTS,
            KICKOFF_RETRY_INTERVAL_MS,
        );
        assert_eq!(
            outcome,
            KickoffWait::Abandoned {
                attempt: 4,
                waited_ms: 1_500
            }
        );
    }

    /// Reproduction against the **real** latch: hold `try_begin_kickoff`, prove a
    /// second kick-off is refused (pre-fix this returned silently), then prove
    /// the production wait loop recovers as soon as the holder releases it.
    #[test]
    fn the_real_kickoff_latch_refusal_is_reproduced_and_then_recovered() {
        let handle = TranscriptionHandle::new();
        assert!(handle.try_begin_kickoff(), "first kickoff wins the slot");
        assert!(
            !handle.try_begin_kickoff(),
            "second kickoff is refused — the exact silent-return condition"
        );

        let clock = Cell::new(0u64);
        let waits = Cell::new(0u32);
        let outcome = await_kickoff_slot(
            || handle.try_begin_kickoff(),
            || true,
            |_, _, ms| {
                waits.set(waits.get() + 1);
                clock.set(clock.get() + ms);
                // Previous session finishes its drain after 4 polls (2 s).
                if waits.get() == 4 {
                    handle.end_kickoff();
                }
            },
            |_| {},
            KICKOFF_MAX_ATTEMPTS,
            KICKOFF_RETRY_INTERVAL_MS,
        );

        assert_eq!(
            outcome,
            KickoffWait::Acquired {
                attempt: 5,
                waited_ms: 2_000
            }
        );
        assert_eq!(waits.get(), 4);
        assert!(handle.kickoff_in_flight(), "the slot is now genuinely held");
    }
}
