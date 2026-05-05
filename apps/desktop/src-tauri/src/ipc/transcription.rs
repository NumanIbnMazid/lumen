use std::sync::Arc;

use tauri::{Manager, State};

use crate::{
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    transcription::TranscriptionHandle,
    SidecarState,
};

#[tauri::command]
pub fn start_transcription(
    app: tauri::AppHandle,
    meeting_id: String,
    language: Option<String>,
    transcription: State<'_, TranscriptionHandle>,
    audio: State<'_, RecordingHandle>,
    sidecar: State<'_, SidecarState>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let port = sidecar
        .port
        .lock()
        .unwrap()
        .ok_or_else(|| "sidecar not running".to_string())?;
    let ring = audio.ring_buffer_arc();
    let native_rate = audio.sample_rate();
    let db_arc = Arc::clone(&db);

    transcription
        .start(app, meeting_id, port, ring, native_rate, language, db_arc)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn stop_transcription(transcription: State<'_, TranscriptionHandle>) {
    transcription.stop();
}

#[tauri::command]
pub fn get_transcript_segments(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<TranscriptSegmentRow>, String> {
    db.get_transcript_segments(&meeting_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_overlay_window(app: tauri::AppHandle, meeting_id: String) -> Result<(), String> {
    let url = format!("/?overlay=true&meeting_id={meeting_id}");
    tauri::WebviewWindowBuilder::new(
        &app,
        "overlay",
        tauri::WebviewUrl::App(url.into()),
    )
    .title("Lumen Captions")
    .inner_size(480.0, 240.0)
    .always_on_top(true)
    .decorations(false)
    .build()
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn close_overlay_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("overlay") {
        w.close().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}
