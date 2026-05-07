use std::sync::Arc;

use tauri::{Manager, State};

use crate::{
    asr::{FallbackTranscriptionBackend, TranscriptionBackend, VoxtralBackend, WhisperBackend},
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    ipc::settings::get_settings,
    transcription::TranscriptionHandle,
};

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn start_transcription(
    app: tauri::AppHandle,
    meeting_id: String,
    _language: Option<String>,
    model: Option<String>,
    transcription: State<'_, TranscriptionHandle>,
    audio: State<'_, Arc<RecordingHandle>>,
    asr: State<'_, Arc<WhisperBackend>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let settings = get_settings();
    let configured_language = settings
        .transcription_language
        .trim()
        .to_string();
    let configured_language = if configured_language.is_empty() || configured_language == "auto" {
        None
    } else {
        Some(configured_language)
    };
    let ring = audio.ring_buffer_arc();
    let native_rate = audio.sample_rate();
    let db_arc = Arc::clone(&db);

    match settings.transcription_backend.as_str() {
        "speechmatics" => {
            let key = settings
                .speechmatics_api_key
                .filter(|k| !k.is_empty())
                .ok_or(
                "Speechmatics API key not configured. Add it in Settings → Transcription Backend.",
            )?;
            match transcription.start_speechmatics(
                app.clone(),
                meeting_id.clone(),
                Arc::clone(&ring),
                native_rate,
                configured_language.clone(),
                key,
                Arc::clone(&db_arc),
            ) {
                Ok(()) => Ok(()),
                Err(err) => {
                    eprintln!(
                        "[lumen] speechmatics start failed; falling back to whisper: {err}"
                    );
                    let whisper_backend = Arc::clone(&*asr) as Arc<dyn TranscriptionBackend>;
                    transcription
                        .start(
                            app,
                            meeting_id,
                            ring,
                            native_rate,
                            None,
                            model,
                            whisper_backend,
                            db_arc,
                        )
                        .map_err(|e| e.to_string())
                }
            }
        }
        backend => {
            let backend_language = match backend {
                "voxtral" => None,
                "whisper" => configured_language.clone(),
                _ => None,
            };
            let chunk_backend: Arc<dyn TranscriptionBackend> = match backend {
                "voxtral" => {
                    let key = settings
                        .mistral_api_key
                        .filter(|k| !k.is_empty())
                        .ok_or("Mistral API key not configured. Add it in Settings → Transcription Backend.")?;
                    let voxtral = Arc::new(VoxtralBackend::new(key)) as Arc<dyn TranscriptionBackend>;
                    let whisper = Arc::clone(&*asr) as Arc<dyn TranscriptionBackend>;
                    let fallback_on_rate_limit = |err: &str| {
                        let lower = err.to_ascii_lowercase();
                        lower.contains("voxtral api error 429")
                            || lower.contains("too many requests")
                            || lower.contains("rate limit")
                            || lower.contains("rate_limited")
                    };
                    Arc::new(FallbackTranscriptionBackend::new(
                        voxtral,
                        whisper,
                        fallback_on_rate_limit,
                    ))
                }
                _ => Arc::clone(&*asr) as Arc<dyn TranscriptionBackend>,
            };
            transcription
                .start(
                    app,
                    meeting_id,
                    ring,
                    native_rate,
                    backend_language,
                    model,
                    chunk_backend,
                    db_arc,
                )
                .map_err(|e| e.to_string())
        }
    }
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
    db.get_transcript_segments(&meeting_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_active_transcription_backend(
    transcription: State<'_, TranscriptionHandle>,
) -> Option<String> {
    transcription.active_backend()
}

#[tauri::command]
pub fn open_overlay_window(app: tauri::AppHandle, meeting_id: String) -> Result<(), String> {
    // Close any stale overlay from a previous recording session so the new
    // one gets the correct meeting_id URL.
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
        // Float above other windows so captions stay visible without the user
        // having to manage window stacking manually.
        .always_on_top(true)
        // Show in macOS dock / Windows taskbar so the user can always find
        // it even if it drifts out of view.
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
        w.close().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}
