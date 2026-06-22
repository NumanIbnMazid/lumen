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
pub fn list_audio_input_devices() -> Vec<AudioDeviceInfo> {
    crate::audio::mic::list_input_devices()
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

#[tauri::command]
pub fn start_recording(
    app: tauri::AppHandle,
    handle: State<'_, Arc<RecordingHandle>>,
    transcription: State<'_, Arc<crate::transcription::TranscriptionHandle>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<StartResponse, String> {
    let settings = crate::ipc::settings::load_settings_from_disk();
    let meeting_id = Uuid::new_v4().to_string();
    crate::ipc::validation::validate_meeting_id(&meeting_id)?;
    db.insert_meeting(&meeting_id).map_err(|e| e.to_string())?;
    db.insert_recording(&meeting_id, &meeting_id)
        .map_err(|e| e.to_string())?;
    if let Err(e) = handle.start(
        meeting_id.clone(),
        crate::ipc::settings::resolved_recordings_directory(),
        settings.mic_device,
        settings.capture_system_audio,
    ) {
        let _ = db.permanently_delete_meeting(&meeting_id);
        return Err(e.to_string());
    }
    crate::cloud::usage::reset_live_stt_session();

    // Kick the Speechmatics WebSocket handshake off NOW, before we return
    // control to the frontend. The handshake (~200–500 ms TLS + auth + start)
    // then overlaps with the frontend's `open_pulse_window` show + every
    // mount-time IPC the user-visible UI fires. Without this, the UI flipped
    // to "Recording" and the user started speaking before we'd even opened
    // the WS — so the first ~300–800 ms of audio piled up in the ring buffer
    // waiting for handshake before a single frame reached Speechmatics.
    //
    // Pulse is preloaded hidden at startup (see `build_pulse_window` in
    // `main.rs`), so the Windows main-thread race that originally forced
    // the frontend's "Pulse first, transcription second" serialisation is
    // gone.
    //
    // Non-fatal: a missing API key or stale `TranscriptionHandle` lock here
    // just means the user has no live captions; audio still records and the
    // frontend can still call `start_transcription` after configuring the
    // key. We log at debug — anything louder would be noise on every record.
    let trx = Arc::clone(&transcription);
    let db_for_trx = Arc::clone(&db);
    let audio_for_trx = Arc::clone(&handle);
    let app_for_trx = app.clone();
    let meeting_for_trx = meeting_id.clone();
    match crate::ipc::transcription::kick_off_speechmatics(
        app_for_trx,
        meeting_for_trx,
        &trx,
        &audio_for_trx,
        &db_for_trx,
    ) {
        Ok(Some(())) => {}
        Ok(None) => {
            log::debug!("[recording] start_recording: skipping Speechmatics kick-off (no API key)")
        }
        Err(e) => {
            if crate::cloud::quota::is_quota_blocked_err(&e) {
                let reason = crate::cloud::quota::parse_quota_blocked(&e);
                log::warn!(
                    "[recording] live captions blocked: {}",
                    reason.as_deref().unwrap_or("plan_limit")
                );
                let _ = app.emit(
                    "live-captions-blocked",
                    serde_json::json!({
                        "meetingId": meeting_id,
                        "reason": reason,
                        "message": e,
                    }),
                );
            } else {
                log::warn!("[recording] start_recording: Speechmatics kick-off failed: {e}");
            }
        }
    }

    // Lengthen the cloud-sync debounce so the live transcript path doesn't trigger a Turso
    // round-trip every few seconds. Stop / finalize clears the flag again.
    crate::sync::notifier::set_recording_active(true);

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
                if ticks % 100 == 0 {
                    let recording_billable = ((duration_ms + 999) / 1000) as i64;
                    let billable_seconds = crate::cloud::usage::effective_live_stt_billable_seconds(
                        recording_billable,
                    );
                    crate::cloud::usage::set_active_session_billable_seconds(billable_seconds);
                    crate::cloud::usage::notify_usage_display_changed();
                    maybe_stop_live_for_quota(&app_clone, &meeting_hb, &trx_hb, recording_billable);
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
    let billable_seconds = crate::cloud::usage::effective_live_stt_billable_seconds(
        ((duration_ms + 999) / 1000) as i64,
    );

    // Queue billable minutes immediately so a fast app close after stop still
    // persists usage and the UI overlay updates without waiting for finalize.
    crate::cloud::usage::record_stt_stream_tick(&meeting_id, billable_seconds);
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
        .map_err(|e| format!("failed to spawn asr stop thread: {e}"))?;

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
                    let _ = app_clone.emit(
                        "recording-finalize-failed",
                        RecordingFinalizeFailedEvent {
                            meeting_id: finalize_meeting_id,
                            message: e.to_string(),
                        },
                    );
                    return;
                }
            };

            const ASR_DRAIN_TIMEOUT: Duration = Duration::from_secs(30);
            if asr_done_rx.recv_timeout(ASR_DRAIN_TIMEOUT).is_err() {
                log::warn!(
                    "Speechmatics stop join timed out after {:?} for meeting {meeting_id}",
                    ASR_DRAIN_TIMEOUT
                );
            }

            if let Err(e) = db_clone.flush_live_transcript_buffer(&meeting_id, &live_transcript) {
                log::warn!("[lumen] flush_live_transcript_buffer failed: {e}");
            }
            let speakers_changed =
                crate::transcription::speechmatics::finalize_speaker_enrollment_after_flush(
                    &db_clone,
                );

            if let Err(e) = db_clone.sync_transcript_document_snapshot(&meeting_id, "live_only") {
                log::warn!("[lumen] sync_transcript_document_snapshot failed: {e}");
            }
            if speakers_changed {
                let _ = app_clone.emit("speaker-updated", meeting_id.clone());
            }

            let encrypted_path = match crate::audio::RecordingHandle::finalize_encryption(&wav_path)
            {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("[lumen] stop finalize encryption failed: {e}");
                    let _ = app_clone.emit(
                        "recording-finalize-failed",
                        RecordingFinalizeFailedEvent {
                            meeting_id,
                            message: e.to_string(),
                        },
                    );
                    return;
                }
            };
            let encrypted_path_str = encrypted_path.to_string_lossy().to_string();

            if let Err(e) =
                db_clone.finish_recording(&meeting_id, &encrypted_path_str, duration_ms as i64)
            {
                log::warn!("[lumen] finish_recording failed: {e}");
            }
            if let Err(e) = db_clone.finish_meeting(&meeting_id, duration_ms as i64) {
                log::warn!("[lumen] finish_meeting failed: {e}");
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
                    meeting_id,
                    encrypted_path: encrypted_path_str,
                    duration_ms,
                },
            );
        })
        .map_err(|e| format!("failed to spawn finalize thread: {e}"))?;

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

/// Sets Pulse’s **inner** size from the frontend so hide/show layout toggles resize the window.
/// (Frontend `getCurrentWindow().set_size` is ACL-scoped per window; `pulse` must appear in
/// `capabilities` *and* this command works even if that list drifts.)
#[tauri::command]
pub fn resize_pulse_window(app: tauri::AppHandle, width: f64, height: f64) -> Result<(), String> {
    let Some(w) = app.get_webview_window("pulse") else {
        return Err("pulse window not found".to_string());
    };
    // Must stay ≤ Pulse `PULSE_COLLAPSED_FLOOR_COMPACT_H` so compact layouts can shrink (apps/desktop/src/windows/Pulse.tsx).
    let _ = w.set_min_size(Some(tauri::LogicalSize::new(400.0, 180.0)));
    w.set_size(tauri::LogicalSize::new(width, height))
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
        // Match `PULSE_COLLAPSED_FLOOR_FULL_CHROME_H` / Pulse.tsx first paint;
        // TS resizes after measure.
        .inner_size(440.0, 350.0)
        .min_inner_size(400.0, 180.0)
        .background_color(hwnd_background(&settings.theme))
        .devtools(false)
        .resizable(true)
        .skip_taskbar(false)
        .visible(visible)
        .focused(visible)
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
        w.set_focus().map_err(|e| e.to_string())?;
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
    if let Err(e) = w.set_focus() {
        log::warn!("focus_main_window set_focus: {e}");
    }
    Ok(())
}
