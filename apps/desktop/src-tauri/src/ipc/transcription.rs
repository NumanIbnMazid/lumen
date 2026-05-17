use std::sync::Arc;

use tauri::{Manager, State};

use crate::{
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    ipc::settings::get_settings,
    transcription::TranscriptionHandle,
};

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
    let settings = get_settings();
    let key = settings
        .speechmatics_api_key
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| {
            let batch_hi = settings.transcription_backend.trim().to_ascii_lowercase();
            if batch_hi == "assemblyai" {
                "Speechmatics API key not configured — live captions always use Speechmatics. Offline transcript after recording uses AssemblyAI as configured.".to_string()
            } else {
                "Speechmatics API key not configured. Add it in Settings → Speechmatics.".to_string()
            }
        })?;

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
    let live_caption_mode =
        crate::ipc::settings::normalize_live_caption_mode(&settings.live_caption_mode);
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
            Arc::clone(&db),
            Some(live_buffer),
        )
        .map_err(|e| e.to_string())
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
