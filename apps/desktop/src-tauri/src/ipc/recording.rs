use std::{sync::Arc, time::Duration};

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use uuid::Uuid;

use crate::{
    audio::{mic::AudioDeviceInfo, RecordingHandle},
    db::DbHandle,
    transcription::TranscriptionHandle,
};

use crate::theme_surface::hwnd_background;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartResponse {
    pub meeting_id: String,
    pub system_audio_active: bool,
    pub system_audio_warning: Option<String>,
}

/// Phase-1 response returned immediately when the user hits Stop. The
/// expensive AES encryption + DB finalize runs on a worker thread and emits
/// a `recording-finalized` event with the encrypted path when complete.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopResponse {
    pub meeting_id: String,
    pub duration_ms: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordingFinalizedEvent {
    meeting_id: String,
    encrypted_path: String,
    duration_ms: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordingFinalizeFailedEvent {
    meeting_id: String,
    message: String,
}

fn report_recording_finalization_failure(
    app: &tauri::AppHandle,
    db: &DbHandle,
    meeting_id: &str,
    duration_ms: u64,
    message: String,
) {
    if let Err(error) = db.fail_recording_finalization(meeting_id, duration_ms as i64) {
        log::warn!("[lumen] could not persist recording failure: {error}");
    }
    let _ = app.emit(
        "recording-finalize-failed",
        RecordingFinalizeFailedEvent {
            meeting_id: meeting_id.to_owned(),
            message,
        },
    );
}

struct ClearPostStopLive(Arc<RecordingHandle>);
impl Drop for ClearPostStopLive {
    fn drop(&mut self) {
        self.0.clear_post_stop_live();
    }
}

fn maybe_stop_live_for_quota(
    app: &tauri::AppHandle,
    meeting_id: &str,
    transcription: &Arc<TranscriptionHandle>,
    billable_seconds: i64,
) {
    if transcription.active_backend().is_none() {
        return;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let exhausted = crate::cloud::quota::live_quota_exhausted(billable_seconds)
        || crate::cloud::quota::live_continue_blocked(now_ms, billable_seconds).is_some();
    if !exhausted {
        return;
    }
    let reason = crate::cloud::quota::live_continue_blocked(now_ms, billable_seconds)
        .unwrap_or_else(|| "minutes_exhausted".to_string());
    log::warn!(
        "[recording] live captions stopped after {} billable sec: {}",
        billable_seconds,
        reason
    );
    crate::cloud::usage::cap_live_stt_billable_seconds(billable_seconds);
    transcription.stop();
    crate::cloud::quota::end_live_session();
    let message = crate::cloud::quota::quota_blocked_err(&reason);
    // Mid-session stop: the same durable carrier the kick-off refusal uses, so a
    // window that opens (or reloads) after this point still learns that captions
    // ended rather than showing them as running.
    crate::ipc::transcription::set_live_caption_block(
        meeting_id,
        Some(reason.clone()),
        message.clone(),
    );
    let _ = app.emit(
        "live-captions-blocked",
        serde_json::json!({
            "meetingId": meeting_id,
            "reason": reason,
            "message": message,
        }),
    );
    crate::cloud::usage::notify_usage_display_changed();
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordingStateEvent {
    duration_ms: u64,
    audio_level: f32,
    muted: bool,
    is_paused: bool,
}

#[tauri::command]
pub async fn list_audio_input_devices() -> Vec<AudioDeviceInfo> {
    // CoreAudio device capability enumeration may synchronously wait on the
    // audio daemon (notably while an input is being attached or removed).
    // Tauri commands execute on the app event loop unless they yield; doing
    // this work directly therefore froze the entire desktop window, including
    // Pulse and Stop. Keep the OS query off that loop. A failed worker returns
    // an empty list and the existing "System default" selection remains usable.
    tauri::async_runtime::spawn_blocking(crate::audio::mic::list_input_devices)
        .await
        .unwrap_or_default()
}

/// Returns the meeting ID of the currently active recording, or null if idle.
/// Called by the frontend on mount to sync state after a page reload.
#[tauri::command]
pub fn get_active_meeting_id(handle: State<'_, Arc<RecordingHandle>>) -> Option<String> {
    handle.active_meeting_id()
}

/// True only while mic/system capture is active (not during post-stop encrypt).
#[tauri::command]
pub fn is_recording_active(handle: State<'_, Arc<RecordingHandle>>) -> bool {
    handle.is_active()
}

/// Acoustic-engine liveness for the active recording (LUM-0073c). Lets the UI
/// show whether on-device speaker ID is actually running here — the answer to
/// "why aren't speakers detected?" without reading Rust logs. None = not
/// recording.
#[tauri::command]
pub fn get_acoustic_diagnostics(
    handle: State<'_, Arc<RecordingHandle>>,
) -> Option<crate::speaker_engine::embedding_worker::AcousticDiagnostics> {
    handle.acoustic_diagnostics()
}

/// The pre-capture critical section of [`start_recording`]: create the
/// meeting row and start audio capture. Extracted so it is directly
/// unit-testable without a full Tauri app/runtime (`start_recording` takes
/// the concrete, non-generic `tauri::AppHandle`, which `tauri::test::mock_app`
/// cannot supply) — see `start_recording_logging_tests` below.
///
/// LUM-0236: this used to be the silent stretch. Every early exit here
/// returned `Err` straight to the frontend with no preceding `log::` call
/// anywhere in this function or in `RecordingHandle::start`, so a failure
/// left `lumen.log` with no trace that Start recording had even been
/// pressed — "Code: UNEXPECTED" on screen, nothing in the log. The entry
/// line below means an attempt is never invisible again; the `log::error!`
/// calls on each branch say which specific step failed and why.
fn begin_recording(handle: &Arc<RecordingHandle>, db: &Arc<DbHandle>) -> Result<String, String> {
    let settings = crate::ipc::settings::load_settings_from_disk();
    let meeting_id = Uuid::new_v4().to_string();
    log::info!("[recording] start_recording requested (meeting {meeting_id})");
    if let Err(e) = crate::ipc::validation::validate_meeting_id(&meeting_id) {
        log::error!("[recording] start_recording refused: {e}");
        return Err(e);
    }
    if let Err(e) = handle.preflight_start() {
        log::error!(
            "[recording] start_recording failed: audio capture could not start for meeting {meeting_id}: {e}"
        );
        return Err(e.to_string());
    }
    if let Err(e) = db.insert_meeting(&meeting_id) {
        log::error!(
            "[recording] start_recording failed: could not create meeting {meeting_id}: {e}"
        );
        return Err(e.to_string());
    }
    // Record the language the user selected for this meeting (a code or "auto"), so the session
    // shows the language it was actually recorded in rather than whatever the setting is later
    // (LUM-0054). `detected_language` stays null until post-meeting auto-detection resolves it.
    if let Err(e) =
        db.set_meeting_languages(&meeting_id, Some(&settings.transcription_language), None)
    {
        log::warn!("[lumen] persist declared language for {meeting_id} failed: {e}");
    }
    if let Err(e) = db.insert_recording(&meeting_id, &meeting_id) {
        log::error!(
            "[recording] start_recording failed: could not create recording row for {meeting_id}: {e}"
        );
        return Err(e.to_string());
    }
    if let Err(e) = handle.start(
        meeting_id.clone(),
        crate::ipc::settings::resolved_recordings_directory(),
        settings.mic_device,
        settings.capture_system_audio,
        settings.capture_system_audio && settings.meeting_mute_privacy_enabled,
    ) {
        log::error!(
            "[recording] start_recording failed: audio capture could not start for meeting {meeting_id}: {e}"
        );
        let _ = db.permanently_delete_meeting(&meeting_id);
        return Err(e.to_string());
    }
    Ok(meeting_id)
}

#[tauri::command]
pub async fn start_recording(
    app: tauri::AppHandle,
    handle: State<'_, Arc<RecordingHandle>>,
    transcription: State<'_, Arc<crate::transcription::TranscriptionHandle>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<StartResponse, String> {
    // Freeze dashboard-selected acoustic controls before `RecordingHandle`
    // creates the live speaker engine. This short, off-thread refresh closes a
    // contract hole where a newly added field in the signed config could leave
    // a valid user on compiled fallback thresholds for the entire meeting.
    // Recording remains available offline from the last verified cache.
    if crate::cloud::api_client::cloud_platform_configured() {
        let refresh = tauri::async_runtime::spawn_blocking(
            crate::cloud::api_client::fetch_config_for_live_start,
        )
        .await;
        match refresh {
            Ok(Err(err)) => {
                log::warn!("[cloud] managed config refresh before recording failed: {err}")
            }
            Err(err) => {
                log::warn!("[cloud] managed config refresh join before recording failed: {err}")
            }
            Ok(Ok(_)) => {}
        }
    }
    let handle_for_start = Arc::clone(&handle);
    let db_for_start = Arc::clone(&db);
    let meeting_id = tauri::async_runtime::spawn_blocking(move || {
        begin_recording(&handle_for_start, &db_for_start)
    })
    .await
    .map_err(|e| format!("recording start task failed: {e}"))??;

    // Seed the enrolled voice library into the live acoustic engine (LUM-0072)
    // so vendor-agnostic recognition can name known voices from turn one. This
    // is what makes cross-session speaker identity work on Soniox / ElevenLabs,
    // which — unlike Speechmatics — have no vendor-side enrollment echo. Only
    // embeddings for the CURRENT embedder tag are loaded (stale CAM++ vectors
    // are filtered out by the DB query), so a model swap can't poison matching.
    {
        use crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
        match db.get_voice_library_snapshot(EMBEDDING_MODEL_TAG) {
            Ok(library) => {
                let count = library.profiles.len();
                if handle.seed_active_voice_library(library) && count > 0 {
                    log::info!("[lumen] seeded {count} complete acoustic voice-library profile(s)");
                }
            }
            Err(error) => log::warn!("[lumen] loading complete voice library failed: {error}"),
        }
    }

    crate::cloud::usage::reset_live_stt_session();
    // A new capture starts with no refusal on record (LUM-0174).
    crate::ipc::transcription::clear_live_caption_block();

    // Lengthen the cloud-sync debounce before any live transcript rows enqueue so the
    // worker does not run a full Turso tick on the IPC thread pool during capture.
    crate::sync::notifier::set_recording_active(true);

    // Mint cloud tokens + open the Speechmatics WS on a worker thread — never block
    // `start_recording` on HTTP (that wedged the whole webview for seconds).
    crate::ipc::transcription::spawn_kick_off_speechmatics(
        app.clone(),
        meeting_id.clone(),
        Arc::clone(&transcription),
        Arc::clone(&handle),
        Arc::clone(&db),
    );

    // Heartbeat thread — emits recording-state every 100ms while recording.
    // Quota + usage overlay checks run every 30s (not every tick).
    let rh = Arc::clone(&handle);
    let trx_hb = Arc::clone(&transcription);
    let meeting_hb = meeting_id.clone();
    let app_clone = app.clone();
    std::thread::Builder::new()
        .name("lumen-heartbeat".into())
        .spawn(move || {
            let mut ticks: u32 = 0;
            while rh.is_active() {
                let duration_ms = rh.duration_ms();
                let _ = app_clone.emit(
                    "recording-state",
                    RecordingStateEvent {
                        duration_ms,
                        audio_level: rh.audio_level(),
                        muted: rh.is_muted(),
                        is_paused: rh.is_paused(),
                    },
                );
                ticks += 1;
                if ticks.is_multiple_of(100) {
                    let recording_billable = duration_ms.div_ceil(1000) as i64;
                    let billable_seconds = crate::cloud::usage::effective_live_stt_billable_seconds(
                        recording_billable,
                    );
                    crate::cloud::usage::set_active_session_billable_seconds(billable_seconds);
                    crate::cloud::usage::notify_usage_display_changed();
                    maybe_stop_live_for_quota(&app_clone, &meeting_hb, &trx_hb, recording_billable);

                    // Resolve `Unknown speaker` rows *during* the meeting, not
                    // only when the reader stops.
                    //
                    // `finalize_adjacent_unattributed_fragments` used to run in
                    // exactly one place: `flush_live_transcript_buffer`, which
                    // `stop_recording` calls. So a row the two-sided adjacency
                    // repair could name sat unattributed for the whole session
                    // and resolved at the end. Measured on the labelled replay:
                    // 35 speechmatics rows named at the final frame, 30 of them
                    // by this repair, the worst having read `Unknown speaker`
                    // for 117 of 120 seconds. That is the reader's report — an
                    // unknown row that never resolves while they are watching,
                    // then a relabel of text they have already read.
                    //
                    // Safe to run early because it is the same call stop makes:
                    // conservative and two-sided, it never promotes a weak
                    // cluster or guesses across a speaker boundary, and it is
                    // idempotent — a second pass over settled rows resolves
                    // nothing. Running it sooner does not change *what* it
                    // decides, only *when* the reader is told.
                    //
                    // On the 10 s branch rather than every tick: it walks the
                    // segment list, and a long meeting has a lot of segments.
                    if let Some(buffer) = rh.live_transcript_if_matches(&meeting_hb) {
                        let healed = buffer.finalize_adjacent_unattributed_fragments();
                        if healed > 0 {
                            log::info!(
                                "[live-heal] resolved {healed} adjacent unattributed fragment(s) mid-session for {meeting_hb}"
                            );
                            let _ = app_clone.emit("speaker-updated", meeting_hb.clone());
                        }
                        // A small speaker that has gone silent rests without anybody's line
                        // saying so (LUM-0329): tell the views when the resting ones change.
                        if buffer.resting_speakers_changed() {
                            log::info!(
                                "[live-rest] the resting speakers changed for {meeting_hb}; views told"
                            );
                            let _ = app_clone.emit("speaker-updated", meeting_hb.clone());
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            crate::cloud::usage::reset_live_stt_session();
        })
        .ok();

    Ok(StartResponse {
        meeting_id,
        system_audio_active: handle.system_audio_active(),
        system_audio_warning: handle.system_audio_warning(),
    })
}

#[tauri::command]
pub fn check_screen_recording_permission() -> bool {
    crate::audio::system::screen_recording_permission_granted()
}

#[tauri::command]
pub fn request_screen_recording_permission() -> bool {
    crate::audio::system::request_screen_recording_permission()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemAudioLiveStatus {
    pub system_audio_active: bool,
    pub system_audio_warning: Option<String>,
}

/// Apply Settings → capture system audio while recording (macOS loopback / WASAPI / Pulse monitor).
#[tauri::command]
pub fn set_capture_system_audio_live(
    app: tauri::AppHandle,
    handle: State<'_, Arc<RecordingHandle>>,
    enabled: bool,
) -> Result<SystemAudioLiveStatus, String> {
    let (active, warning) = handle
        .set_capture_system_audio(enabled)
        .map_err(|e| e.to_string())?;
    if enabled
        && active
        && crate::ipc::settings::load_settings_from_disk().meeting_mute_privacy_enabled
    {
        handle.mute(true);
    }
    let payload = SystemAudioLiveStatus {
        system_audio_active: active,
        system_audio_warning: warning.clone(),
    };
    let _ = app.emit("system-audio-live-changed", &payload);
    Ok(payload)
}

/// Two-phase stop. Phase 1 detaches capture and emits `recording-stopped` so the
/// UI can leave "Stopping…" immediately. Phase 2 waits for the Speechmatics
/// worker to drain (including post-`EndOfStream` `SpeakersResult`), flushes the
/// live transcript, replays queued speaker payloads, encrypts audio, and
/// emits `recording-finalized`.
#[tauri::command]
pub fn stop_recording(
    app: tauri::AppHandle,
    handle: State<'_, Arc<RecordingHandle>>,
    db: State<'_, Arc<DbHandle>>,
    transcription: State<'_, Arc<TranscriptionHandle>>,
) -> Result<StopResponse, String> {
    let pending = handle.stop_capture_begin().map_err(|e| e.to_string())?;
    let meeting_id = pending.meeting_id().to_string();
    let duration_ms = pending.duration_ms();
    let finalize_meeting_id = meeting_id.clone();
    let billable_seconds =
        crate::cloud::usage::effective_live_stt_billable_seconds(duration_ms.div_ceil(1000) as i64);

    // Queue billable minutes immediately so a fast app close after stop still
    // persists usage and the UI overlay updates without waiting for finalize.
    // active_backend() is read before reset_live_stt_session() below clears
    // per-recording state, so it still reflects the vendor that served THIS
    // session (LUM-0062 cost attribution).
    let served_vendor = transcription.active_backend();
    crate::cloud::usage::record_stt_stream_tick_deferred(
        &meeting_id,
        billable_seconds,
        served_vendor.clone(),
    );
    crate::cloud::quota::end_live_session();
    crate::cloud::usage::reset_live_stt_session();

    // Audio is halted from the UI's perspective — unblock sync debounce before
    // worker threads drain Speechmatics and finalize the WAV.
    crate::sync::notifier::set_recording_active(false);
    crate::sync::notifier::pulse_local_change();

    let trx_for_stop = Arc::clone(&transcription);
    let (asr_done_tx, asr_done_rx) = std::sync::mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("lumen-asr-stop-join".into())
        .spawn(move || {
            trx_for_stop.stop_and_join();
            let _ = asr_done_tx.send(());
        })
        .map_err(|e| {
            let message = format!("failed to spawn asr stop thread: {e}");
            report_recording_finalization_failure(
                &app,
                &db,
                &meeting_id,
                duration_ms,
                message.clone(),
            );
            message
        })?;

    let _ = app.emit("recording-stopped", &meeting_id);

    // Phase 2: finish capture, wait for ASR worker, then flush + replay + encrypt + finalize.
    let db_clone = Arc::clone(&db);
    let app_clone = app.clone();
    let recording = Arc::clone(&handle);
    std::thread::Builder::new()
        .name("lumen-stop-finalize".into())
        .spawn(move || {
            let _clear_post_stop = ClearPostStopLive(Arc::clone(&recording));
            let crate::audio::StopCapture {
                meeting_id,
                wav_path,
                duration_ms,
                live_transcript,
            } = match RecordingHandle::finish_capture(pending) {
                Ok(capture) => capture,
                Err(e) => {
                    log::warn!("[lumen] finish_capture failed: {e}");
                    report_recording_finalization_failure(
                        &app_clone, &db_clone, &finalize_meeting_id, duration_ms, e.to_string(),
                    );
                    return;
                }
            };

            const ASR_DRAIN_TIMEOUT: Duration = Duration::from_secs(30);
            if asr_done_rx.recv_timeout(ASR_DRAIN_TIMEOUT).is_err() {
                live_transcript.mark_stream_incomplete("asr_drain_timeout");
                log::warn!(
                    "Speechmatics stop join timed out after {:?} for meeting {meeting_id}",
                    ASR_DRAIN_TIMEOUT
                );
            }

            // Once ASR has stopped producing finals, wait for the independent
            // acoustic queue before taking the durable transcript snapshot. This
            // prevents stop from discarding already-computed speaker windows and
            // leaving whole spans permanently in "Identifying…".
            const ACOUSTIC_DRAIN_TIMEOUT: Duration = Duration::from_secs(45);
            let acoustic_drained = live_transcript.drain_embedding_pipeline(ACOUSTIC_DRAIN_TIMEOUT);
            if !acoustic_drained {
                log::warn!(
                    "Acoustic speaker drain did not complete within {:?} for meeting {meeting_id}; persisting available evidence",
                    ACOUSTIC_DRAIN_TIMEOUT
                );
            }

            let transcript_source = served_vendor
                .as_deref()
                .map(|vendor| format!("live_{}", vendor.trim().to_ascii_lowercase()))
                .unwrap_or_else(|| "live_only".to_string());
            if let Err(e) = db_clone.flush_live_transcript_buffer_with_source(
                &meeting_id,
                &live_transcript,
                &transcript_source,
            ) {
                log::warn!("[lumen] flush_live_transcript_buffer failed: {e}");
            } else if acoustic_drained {
                crate::ipc::pipeline::retry_confirmed_acoustic_enrollments(
                    &db_clone, &meeting_id, &live_transcript,
                );
            }
            let speakers_changed =
                crate::transcription::speechmatics::finalize_speaker_enrollment_after_flush(
                    &db_clone,
                );

            if let Err(e) =
                db_clone.sync_transcript_document_snapshot(&meeting_id, &transcript_source)
            {
                log::warn!("[lumen] sync_transcript_document_snapshot failed: {e}");
            }
            // The finished meeting can save a speaker numbered while recording as "Unknown
            // speaker" (LUM-0318), or keep a quiet one the floor hid (LUM-0326); the open views
            // still hold the live list until told.
            if speakers_changed || live_transcript.speakers_changed_at_stop() {
                let _ = app_clone.emit("speaker-updated", meeting_id.clone());
            }

            let encrypted_path = match crate::audio::RecordingHandle::finalize_encryption(&wav_path)
            {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("[lumen] stop finalize encryption failed: {e}");
                    report_recording_finalization_failure(
                        &app_clone, &db_clone, &meeting_id, duration_ms, e.to_string(),
                    );
                    return;
                }
            };
            let encrypted_path_str = encrypted_path.to_string_lossy().to_string();

            if let Err(e) =
                db_clone.finish_recording(&meeting_id, &encrypted_path_str, duration_ms as i64)
            {
                log::warn!("[lumen] finish_recording failed: {e}");
                report_recording_finalization_failure(
                    &app_clone, &db_clone, &meeting_id, duration_ms, e.to_string(),
                );
                return;
            }
            crate::cloud::api_client::close_session(&meeting_id);
            // Usage was queued at stop phase-1; do not bill twice on finalize.
            // Do NOT call `auto_title_meeting` here. That helper rewrites the
            // placeholder `Session-…` title to the first transcript segment
            // ("yeah so um…"), which is visible to the user for the seconds
            // between stop-recording and the AI summary landing. The summary
            // path (`apply_meeting_title_from_first_summary`) is the only
            // renamer post-stop — keeping the placeholder until then matches
            // the user's expectation that the title doesn't churn mid-flight.
            // If the summary never runs (e.g. AssemblyAI not configured), the
            // placeholder is the durable title, which is fine.
            // Live transcript was applied via `flush_live_transcript_buffer` →
            // `apply_transcript_document_with_rebuild`, which already refreshed FTS once.
            // Any prior decrypted playback temp for this meeting is now stale —
            // drop the cache so the next Audio Playback open decrypts the new
            // encrypted source.
            crate::ipc::pipeline::invalidate_playback_cache(&meeting_id);

            let _ = app_clone.emit(
                "recording-finalized",
                RecordingFinalizedEvent {
                    meeting_id: meeting_id.clone(),
                    encrypted_path: encrypted_path_str,
                    duration_ms,
                },
            );

            // LUM-0286 — settle who spoke, now that the whole recording exists.
            //
            // Everything above this line was decided *causally*: the live
            // engine had to name each row while the meeting was still running,
            // from a fixed 4 000 ms grid, before it had heard the rest of the
            // call. That is the best a live view can do and it is measurably
            // not good enough — on the fixture that reproduced the owner's
            // report it gets 21 of 35 rows right.
            //
            // At this point none of that constraint applies. The audio is on
            // disk, every row is known, and the same evidence read row-by-row
            // gets 35 of 35. Running it here is what makes a saved transcript
            // correct without the reader having to find the "work out speakers"
            // button and ask for it.
            //
            // Deliberately AFTER `recording-finalized`: the UI leaves its
            // finalising state on that event, so this must never be in front of
            // it. The reader sees the transcript immediately and the names
            // settle a moment later through `speaker-updated`, the same event
            // every manual correction already fans.
            //
            // Failure here is never the recording's failure. The meeting is
            // saved, encrypted and complete; a re-derivation that cannot run
            // leaves the live engine's answer in place, which is exactly what
            // shipped before this existed.
            // Skipped only when the live row attributor's final pass landed
            // while Stop waited and no row arrived after it. That pass decides
            // every row of the meeting, a long one in overlapping windows
            // (LUM-0328). The saved rows are then what the reader watched at
            // Stop, decided by the same decision function over the whole
            // meeting (with turn-sized units rather than one per row);
            // re-deriving here would silently change them after the fact. A
            // failed or late final pass, or a row committed after it, leaves
            // this pass as the safety net it has always been.
            let saved_by_live_rows = live_transcript.row_attribution_finished();
            if saved_by_live_rows {
                log::info!(
                    "[lumen] post-stop speaker pass skipped for {meeting_id}: the live row \
                     attributor's final pass already decided every row"
                );
            } else if std::env::var("LUMEN_SKIP_POST_STOP_REDERIVE").as_deref() != Ok("1") {
                match crate::speaker_rederivation::try_begin(&meeting_id) {
                    None => log::info!(
                        "[lumen] post-stop speaker pass skipped for {meeting_id}: already running"
                    ),
                    Some(guard) => {
                        let _guard = guard;
                        match crate::speaker_rederivation::run_rederivation(
                            &db_clone,
                            &meeting_id,
                            &crate::speaker_rederivation::row_replay::RowAnchoredReplay::default(),
                        ) {
                            Ok(outcome) => {
                                log::info!(
                                    "[lumen] post-stop speaker pass for {meeting_id}: {} \
                                     ({} examined, {} rewritten, {} protected)",
                                    outcome.status,
                                    outcome.rows_examined,
                                    outcome.rows_rewritten,
                                    outcome.rows_protected
                                );
                                if outcome.status == "changed" {
                                    let _ =
                                        app_clone.emit("speaker-updated", meeting_id.clone());
                                }
                            }
                            Err(error) => log::info!(
                                "[lumen] post-stop speaker pass for {meeting_id} did not run \
                                 ({}): {} — the capture's own attribution stands",
                                error.code,
                                error.message
                            ),
                        }
                    }
                }
            }
        })
        .map_err(|e| {
            let message = format!("failed to spawn finalize thread: {e}");
            report_recording_finalization_failure(&app, &db, &meeting_id, duration_ms, message.clone());
            message
        })?;

    Ok(StopResponse {
        meeting_id,
        duration_ms,
    })
}

#[tauri::command]
pub fn pause_recording(handle: State<'_, Arc<RecordingHandle>>) -> Result<(), String> {
    handle.pause().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume_recording(handle: State<'_, Arc<RecordingHandle>>) -> Result<(), String> {
    handle.resume().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_audio_level(handle: State<'_, Arc<RecordingHandle>>) -> f32 {
    handle.audio_level()
}

#[tauri::command]
pub fn get_recording_duration_ms(handle: State<'_, Arc<RecordingHandle>>) -> u64 {
    handle.duration_ms()
}

#[tauri::command]
pub fn mute_audio(handle: State<'_, Arc<RecordingHandle>>, muted: bool) {
    handle.mute(muted);
}

#[tauri::command]
pub fn is_recording_muted(handle: State<'_, Arc<RecordingHandle>>) -> bool {
    handle.is_muted()
}

fn pulse_target_width(current: f64, requested: f64) -> f64 {
    if requested > 0.0 { requested } else { current }.max(320.0)
}

#[cfg(target_os = "macos")]
const PULSE_MIN_VERTICAL_FRAME_ALLOWANCE: f64 = 28.0;
#[cfg(not(target_os = "macos"))]
const PULSE_MIN_VERTICAL_FRAME_ALLOWANCE: f64 = 0.0;

fn pulse_outer_dimension(
    target_inner: f64,
    current_inner: f64,
    current_outer: f64,
    minimum_frame_allowance: f64,
) -> f64 {
    target_inner + (current_outer - current_inner).max(minimum_frame_allowance)
}

/// Sets Pulse’s **inner** size from the frontend so hide/show layout toggles resize the window.
/// (Frontend `getCurrentWindow().set_size` is ACL-scoped per window; `pulse` must appear in
/// `capabilities` *and* this command works even if that list drifts.)
#[tauri::command]
pub fn resize_pulse_window(app: tauri::AppHandle, width: f64, height: f64) -> Result<(), String> {
    let Some(w) = app.get_webview_window("pulse") else {
        return Err("pulse window not found".to_string());
    };
    // A non-positive width means "preserve the user's width". Expanding captions
    // must not undo the careful placement of this screen-sharing companion.
    let scale = w.scale_factor().map_err(|e| e.to_string())?;
    let current_inner = w
        .inner_size()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let current_outer = w
        .outer_size()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let target_inner_width = pulse_target_width(current_inner.width, width);

    // `WebviewWindow::set_size` applies the OUTER frame size, while Pulse.tsx
    // measures and requests INNER webview content. Add the live frame delta so
    // the macOS title bar (and Windows borders) never clips the disclosure strip
    // or transport controls after expanding Details/Captions.
    let target_outer_width = pulse_outer_dimension(
        target_inner_width,
        current_inner.width,
        current_outer.width,
        0.0,
    );
    // WKWebView reports equal inner/outer heights for this decorated window even
    // though macOS still reserves 28 px for the native title bar. Keep that
    // platform inset when the measured frame delta is zero.
    let target_outer_height = pulse_outer_dimension(
        height,
        current_inner.height,
        current_outer.height,
        PULSE_MIN_VERTICAL_FRAME_ALLOWANCE,
    );
    let min_outer_width =
        pulse_outer_dimension(320.0, current_inner.width, current_outer.width, 0.0);
    let min_outer_height = pulse_outer_dimension(
        140.0,
        current_inner.height,
        current_outer.height,
        PULSE_MIN_VERTICAL_FRAME_ALLOWANCE,
    );

    let _ = w.set_min_size(Some(tauri::LogicalSize::new(
        min_outer_width,
        min_outer_height,
    )));
    w.set_size(tauri::LogicalSize::new(
        target_outer_width,
        target_outer_height,
    ))
    .map_err(|e| e.to_string())
}

/// Build the Pulse window. When `visible` is false the webview is created
/// hidden so the app can preload it at startup; on first record click we just
/// `show()` instead of cold-starting a fresh WebView2 in the middle of
/// `start_recording`, which previously left users staring at a black,
/// unresponsive Pulse shell on Windows.
pub(crate) fn build_pulse_window(
    app: &tauri::AppHandle,
    meeting_id: Option<&str>,
    visible: bool,
) -> Result<(), String> {
    let settings = crate::ipc::settings::load_settings_from_disk();
    let url = match meeting_id {
        Some(id) => format!("/?pulse=true&meetingId={id}"),
        // Preloaded shell; Pulse.tsx listens for `pulse-set-meeting-id` to
        // bind to a session once recording actually starts.
        None => "/?pulse=true".to_string(),
    };
    tauri::WebviewWindowBuilder::new(app, "pulse", tauri::WebviewUrl::App(url.into()))
        .title("Lumen Recording")
        // Match Pulse's own default disclosure so the preloaded first paint
        // never flashes a wrong-sized card. Captions ship expanded
        // (LUM-0196), so that is `COMPACT_WITH_TRANSCRIPT_H` in `Pulse.tsx` —
        // compact chrome plus the transcript panel. When this and the
        // frontend default disagree the window visibly jumps on open, which is
        // what the 140 px compact height did once Captions stopped opening
        // collapsed.
        .inner_size(380.0, 500.0)
        .min_inner_size(320.0, 140.0)
        .background_color(hwnd_background(&settings.theme))
        .devtools(false)
        .resizable(true)
        .skip_taskbar(false)
        .visible(visible)
        .focused(visible && !crate::sync::supabase_auth::background_replay_active())
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_pulse_window(app: tauri::AppHandle, meeting_id: String) -> Result<(), String> {
    // Fast path: Pulse was preloaded at app startup (or is already showing for
    // an earlier session). Tell it which meeting to bind to, then bring it
    // forward. No new WebView2 is created here, so there is no cold-start race
    // against the heartbeat + transcription startup that follows.
    if let Some(w) = app.get_webview_window("pulse") {
        let _ = app.emit_to("pulse", "pulse-set-meeting-id", meeting_id.clone());
        let _ = w.unminimize();
        w.show().map_err(|e| e.to_string())?;
        // LUM-0237: a background replay observes Pulse by window id; taking
        // focus here would yank the screen from whoever is working on this
        // machine.
        if !crate::sync::supabase_auth::background_replay_active() {
            w.set_focus().map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    // Fallback: preload was somehow lost (e.g. user closed Pulse via OS X and
    // we have not yet re-preloaded). Build a fresh visible window.
    build_pulse_window(&app, Some(&meeting_id), true)
}

/// Hide Pulse without destroying it. Used by the in-app Close button, the
/// stop-recording flow, and the OS title-bar `CloseRequested` interceptor in
/// `main.rs`. Keeping the preloaded WebView2 alive across sessions avoids the
/// Windows black-shell cold-start hang.
#[tauri::command]
pub fn hide_pulse_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("pulse") {
        if let Err(e) = w.hide() {
            log::warn!("hide_pulse_window: {e}");
        }
    }
    Ok(())
}

#[tauri::command]
pub fn minimize_pulse_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("pulse") {
        if let Err(e) = w.minimize() {
            log::warn!("minimize_pulse_window: {e}");
        }
    }
    Ok(())
}

/// Keep the recording window above other applications, or stop doing so.
///
/// On one screen the recording window is only useful while the user works in
/// something else, and until this existed it sank behind whatever they clicked
/// (LUM-0249). Deliberately a toggle rather than a permanent property: a window
/// that will not get out of the way is its own kind of nuisance.
#[tauri::command]
pub fn set_pulse_always_on_top(app: tauri::AppHandle, pinned: bool) -> Result<(), String> {
    let Some(w) = app.get_webview_window("pulse") else {
        return Err("recording window is not open".to_string());
    };
    w.set_always_on_top(pinned).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn is_pulse_always_on_top(app: tauri::AppHandle) -> Result<bool, String> {
    let Some(w) = app.get_webview_window("pulse") else {
        return Ok(false);
    };
    w.is_always_on_top().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn is_pulse_window_hidden(app: tauri::AppHandle) -> Result<bool, String> {
    let Some(w) = app.get_webview_window("pulse") else {
        // If the recording window does not exist, caller should show the
        // "Open Recording Window" affordance so the user can bring it back.
        return Ok(true);
    };
    let minimized = w.is_minimized().map_err(|e| e.to_string())?;
    let visible = w.is_visible().map_err(|e| e.to_string())?;
    let focused = w.is_focused().map_err(|e| e.to_string())?;
    // Show reopen affordance whenever Pulse is not actively in front.
    Ok(minimized || !visible || !focused)
}

#[tauri::command]
pub fn focus_main_window(app: tauri::AppHandle) -> Result<(), String> {
    let Some(w) = app.get_webview_window("main") else {
        log::warn!("focus_main_window: main webview not found");
        return Ok(());
    };
    if let Err(e) = w.show() {
        log::warn!("focus_main_window show: {e}");
    }
    // LUM-0237: this is reached on EVERY stop, not only on clicks — the stop
    // path emits `recording-stopped` and the main webview's handler invokes
    // this command — so without the guard a background replay would steal the
    // screen at the end of every run.
    if !crate::sync::supabase_auth::background_replay_active() {
        if let Err(e) = w.set_focus() {
            log::warn!("focus_main_window set_focus: {e}");
        }
    }
    Ok(())
}

/// Mirrors `OPEN_CLOUD_SYNC_SETTINGS_EVENT` in
/// `src/lib/crossWindowEvents.ts`, which has the full cross-window contract
/// this command is one half of (LUM-0236). Rust and TypeScript cannot share
/// an import, so this value is pinned independently by
/// `open_cloud_sync_settings_tests::event_name_matches_the_typescript_side`
/// below — if that test fails after an edit here, the TypeScript constant
/// (and `Main.tsx`'s listener) needs the same edit or the button goes
/// silently inert.
const OPEN_CLOUD_SYNC_SETTINGS_EVENT: &str = "open-cloud-sync-settings";

/// Asks the main window to open Settings → Storage & backup (LUM-0236). See
/// `OPEN_CLOUD_SYNC_SETTINGS_EVENT`'s doc comment for the cross-window
/// contract this is one half of.
#[tauri::command]
pub fn open_cloud_sync_settings(app: tauri::AppHandle) -> Result<(), String> {
    let _ = app.emit_to("main", OPEN_CLOUD_SYNC_SETTINGS_EVENT, ());
    focus_main_window(app)
}

#[cfg(test)]
mod open_cloud_sync_settings_tests {
    use super::OPEN_CLOUD_SYNC_SETTINGS_EVENT;

    /// Pins the literal event-name string against its TypeScript mirror —
    /// see the constant's doc comment.
    #[test]
    fn event_name_matches_the_typescript_side() {
        assert_eq!(OPEN_CLOUD_SYNC_SETTINGS_EVENT, "open-cloud-sync-settings");
    }
}

#[cfg(test)]
mod pulse_layout_tests {
    use super::{pulse_outer_dimension, pulse_target_width};

    #[test]
    fn pulse_resize_preserves_user_width_and_enforces_compact_floor() {
        assert_eq!(pulse_target_width(517.0, 0.0), 517.0);
        assert_eq!(pulse_target_width(517.0, 380.0), 380.0);
        assert_eq!(pulse_target_width(280.0, 0.0), 320.0);
        assert_eq!(pulse_target_width(517.0, 300.0), 320.0);
    }

    #[test]
    fn pulse_resize_converts_requested_inner_size_to_outer_frame_size() {
        assert_eq!(pulse_outer_dimension(320.0, 292.0, 320.0, 0.0), 348.0);
        assert_eq!(pulse_outer_dimension(500.0, 292.0, 320.0, 0.0), 528.0);
        assert_eq!(pulse_outer_dimension(380.0, 380.0, 380.0, 0.0), 380.0);
        assert_eq!(pulse_outer_dimension(380.0, 400.0, 380.0, 0.0), 380.0);
        assert_eq!(pulse_outer_dimension(320.0, 320.0, 320.0, 28.0), 348.0);
    }
}

#[cfg(test)]
mod start_recording_logging_tests {
    //! LUM-0236: `start_recording`'s critical section used to return `Err`
    //! through several early exits with no `log::` call anywhere on the way —
    //! the reader saw "Code: UNEXPECTED" and `lumen.log` stayed silent, with
    //! no trace an attempt had even been made. This reproduces that failure
    //! shape headlessly (no mic hardware, no GUI): the debug-only file-as-mic
    //! swap (`RecordingHandle::start`, `audio/mod.rs:199-216`) engages
    //! whenever `isolated_debug_replay_active()` is true and
    //! `LUMEN_TEST_AUDIO_FILE` is non-empty — regardless of whether the
    //! reader is signed in, because that gate is a pure env-var check
    //! re-read on every call, independent of the in-memory Supabase session
    //! `sign_out()` clears (`sync::supabase_auth::sign_out`,
    //! `isolated_debug_replay_active`). A `LUMEN_TEST_AUDIO_FILE` that can't
    //! be opened — the state left behind by a missing/moved fixture, or a
    //! path baked in from the wrong shell `$PWD` — fails
    //! `RecordingHandle::start` synchronously with text that (unlike a
    //! permission or DB error) matches none of the frontend's specific
    //! classifiers, so it reproduces the exact "UNEXPECTED" shape end to end.
    //!
    //! Before the fix in this change, this test's error assertions passed
    //! but the log assertions failed: `begin_recording` returned the right
    //! `Err`, and nothing at all was captured in the log.
    //!
    //! Targets `begin_recording` directly rather than the `#[tauri::command]`
    //! `start_recording`: that command's signature takes the concrete,
    //! non-generic `tauri::AppHandle` (the Wry runtime), which
    //! `tauri::test::mock_app()`'s `AppHandle<MockRuntime>` cannot satisfy —
    //! confirmed by trying it, not assumed. `begin_recording` is the whole
    //! critical section this fix touches, with no Tauri types in its
    //! signature, so it is both the precise unit under test and something
    //! this harness can actually call.

    use super::*;
    use std::sync::{Mutex, Once};

    // ---- minimal capturing logger (nothing in this crate installs one for tests) ----

    struct CapturingLogger;
    static CAPTURED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static LOGGER_INIT: Once = Once::new();
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    impl log::Log for CapturingLogger {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= log::Level::Info
        }
        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                CAPTURED
                    .lock()
                    .unwrap()
                    .push(format!("{}: {}", record.level(), record.args()));
            }
        }
        fn flush(&self) {}
    }

    fn install_capturing_logger() {
        LOGGER_INIT.call_once(|| {
            log::set_boxed_logger(Box::new(CapturingLogger)).expect("install test logger");
            log::set_max_level(log::LevelFilter::Info);
        });
    }

    // The local EnvVarGuard this module used to define did the same
    // save-and-restore, but under a lock only this module held — so it could
    // still run alongside a test in another module that reads the same
    // variables. `TestEnvVars` is the crate-wide one.

    #[test]
    fn a_bad_replay_audio_file_fails_start_recording_and_now_logs_it() {
        install_capturing_logger();
        let _serial = TEST_LOCK.lock().unwrap();
        CAPTURED.lock().unwrap().clear();

        let data_root = std::env::temp_dir().join(format!(
            "lumen-lum0236-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&data_root).expect("scratch data root");
        let bogus_audio = data_root.join("missing-fixture-lum-0236.wav");

        let _env = crate::sync_util::TestEnvVars::set(&[
            ("LUMEN_TEST_REPLAY", "1".to_string()),
            ("LUMEN_TEST_DATA_DIR", data_root.display().to_string()),
            ("LUMEN_TEST_API_TOKEN", "lum-0236-test-token".to_string()),
            ("LUMEN_TEST_API_USER_ID", "lum-0236-test-user".to_string()),
            ("LUMEN_TEST_AUDIO_FILE", bogus_audio.display().to_string()),
        ]);
        // The sign-in session is process-wide, and another test may have seeded one while
        // this one runs; the check below then failed in most threaded runs (LUM-0304). Hold
        // the session lock — after the env lock, the crate's order — and clear it.
        let _session = crate::sync::supabase_auth::test_session_guard();
        crate::sync::supabase_auth::test_reset_session_and_disk();

        // The precondition this test actually exercises: replay is genuinely
        // active by the same check `RecordingHandle::start` uses, independent
        // of whether a Supabase session is signed in — see the module doc.
        assert!(
            crate::sync::supabase_auth::isolated_debug_replay_active(),
            "test env should satisfy isolated_debug_replay_active()"
        );
        assert!(
            !crate::sync::supabase_auth::cloud_session_active(),
            "this test never seeds a debug session — it asserts the swap engages \
             regardless of whether one exists"
        );

        let handle = Arc::new(RecordingHandle::new());
        let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));

        let result = begin_recording(&handle, &db);

        let err = result.expect_err(
            "a LUMEN_TEST_AUDIO_FILE that cannot be opened must fail start_recording, \
             not silently fall back to a real microphone",
        );
        assert!(
            err.contains("missing-fixture-lum-0236.wav"),
            "error should name the file that could not be opened, got: {err}"
        );
        // The same shape the ticket reports: generic enough that the
        // frontend's classifier falls through to UNEXPECTED rather than
        // "File access problem" or "Could not save changes".
        let lower = err.to_lowercase();
        for banned in [
            "permission",
            "access denied",
            "database",
            "sqlite",
            "network",
        ] {
            assert!(
                !lower.contains(banned),
                "error text unexpectedly matches a specific frontend classifier \
                 ({banned}), so this is no longer the UNEXPECTED shape: {err}"
            );
        }

        // The actual fix: the failure is no longer invisible in the log.
        let captured = CAPTURED.lock().unwrap();
        assert!(
            captured
                .iter()
                .any(|line| line.starts_with("ERROR") && line.contains("start_recording failed")),
            "expected an ERROR log line naming the start_recording failure; captured: {captured:?}"
        );
        assert!(
            captured
                .iter()
                .any(|line| line.contains("start_recording requested")),
            "expected the entry log line so an attempt is never silently invisible; captured: {captured:?}"
        );

        let _ = std::fs::remove_dir_all(&data_root);
    }
}
