use std::sync::Arc;

use tauri::{Manager, State};

use crate::{
    asr::WhisperBackend,
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    transcription::TranscriptionHandle,
};

#[tauri::command]
pub fn start_transcription(
    app: tauri::AppHandle,
    meeting_id: String,
    language: Option<String>,
    model: Option<String>,
    transcription: State<'_, TranscriptionHandle>,
    audio: State<'_, RecordingHandle>,
    asr: State<'_, Arc<WhisperBackend>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let ring = audio.ring_buffer_arc();
    let native_rate = audio.sample_rate();
    let asr_arc = Arc::clone(&asr);
    let db_arc = Arc::clone(&db);

    transcription
        .start(app, meeting_id, ring, native_rate, language, model, asr_arc, db_arc)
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
    .inner_size(520.0, 320.0)
    .min_inner_size(320.0, 200.0)
    .resizable(true)
    .decorations(true)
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
