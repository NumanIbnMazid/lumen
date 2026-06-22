use std::sync::Arc;

use tauri::{Manager, State};

use crate::{
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    ipc::settings::load_settings_from_disk,
    transcription::TranscriptionHandle,
};

/// Spawns the Speechmatics streamer for the active recording.
///
/// Pulled out of the `start_transcription` IPC so `start_recording` can kick
/// off the WebSocket handshake on the Rust side, in parallel with
/// `open_pulse_window` on the frontend. Eliminates the ~500 ms cold-start tax
/// where the UI flipped to "Recording" but the WS handshake had not yet
/// started because the frontend awaited Pulse first.
///
/// Returns `Ok(None)` if Speechmatics is not configured (caller treats as
/// non-fatal). Returns `Ok(Some(())) `on successful kick-off. Returns `Err`
/// only for real failures (already running, audio not started).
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
        if !crate::cloud::api_client::is_managed_mode() {
            return Err(crate::cloud::api_client::managed_sign_in_required_message());
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if let Some(reason) = crate::cloud::quota::live_block_reason(now_ms) {
            return Err(crate::cloud::quota::quota_blocked_err(&reason));
        }
        let token_resp = crate::cloud::api_client::mint_session_token(&meeting_id)?;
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
        transcription
            .start_speechmatics(
                app,
                meeting_id,
                ring,
                native_rate,
                configured_language,
                token_resp.token,
                region,
                live_caption_mode,
                live_transcript_max_delay,
                transcript_mode,
                uplink,
                Arc::clone(db),
                Some(live_buffer),
            )
            .map_err(|e| e.to_string())?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        crate::cloud::quota::begin_live_session(now_ms);
        crate::cloud::usage::mark_live_stt_started();
        return Ok(Some(()));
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
    let Some(key) = settings
        .speechmatics_api_key
        .filter(|k| !k.trim().is_empty())
    else {
        return Ok(None);
    };

    let configured_language = settings.transcription_language.trim().to_string();
    let configured_language = if configured_language.is_empty() || configured_language == "auto" {
        None
    } else {
        Some(configured_language)
    };

    let ring = audio.ring_buffer_arc();
    let native_rate = audio.sample_rate();

    let mut region = settings.speechmatics_region.trim().to_ascii_lowercase();
    if region.is_empty() {
        region = "eu1".to_string();
    }

    let live_buffer = audio
        .live_transcript_buffer()
        .ok_or_else(|| "Start recording before live captions.".to_string())?;
    transcription
        .start_speechmatics(
            app,
            meeting_id,
            ring,
            native_rate,
            configured_language,
            key,
            region,
            live_caption_mode,
            live_transcript_max_delay,
            transcript_mode,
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
    if transcription.active_backend().is_some() {
        return Ok(());
    }
    match kick_off_speechmatics(app, meeting_id, &transcription, &audio, &db)? {
        Some(()) => Ok(()),
        None => Err({
            let batch_hi = load_settings_from_disk()
                .transcription_backend
                .trim()
                .to_ascii_lowercase();
            if batch_hi == "assemblyai" {
                "Speechmatics API key not configured — live captions always use Speechmatics. Offline transcript after recording uses AssemblyAI as configured.".to_string()
            } else {
                "Speechmatics API key not configured. Add it in Settings → Speechmatics."
                    .to_string()
            }
        }),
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
    if let Some(w) = app.get_webview_window("overlay") {
        let _ = w.close();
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
