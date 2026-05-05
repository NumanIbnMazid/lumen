use std::path::PathBuf;

use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::audio::RecordingHandle;

#[derive(Serialize)]
pub struct StartResponse {
    pub meeting_id: String,
}

#[derive(Serialize)]
pub struct StopResponse {
    pub meeting_id: String,
    pub path: String,
}

fn recordings_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".lumen").join("recordings")
}

#[tauri::command]
pub fn start_recording(handle: State<'_, RecordingHandle>) -> Result<StartResponse, String> {
    let meeting_id = Uuid::new_v4().to_string();
    handle
        .start(meeting_id.clone(), recordings_dir())
        .map_err(|e| e.to_string())?;
    Ok(StartResponse { meeting_id })
}

#[tauri::command]
pub fn stop_recording(handle: State<'_, RecordingHandle>) -> Result<StopResponse, String> {
    let (meeting_id, path) = handle.stop().map_err(|e| e.to_string())?;
    Ok(StopResponse { meeting_id, path })
}

#[tauri::command]
pub fn pause_recording(handle: State<'_, RecordingHandle>) -> Result<(), String> {
    handle.pause().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume_recording(handle: State<'_, RecordingHandle>) -> Result<(), String> {
    handle.resume().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_audio_level(handle: State<'_, RecordingHandle>) -> f32 {
    handle.audio_level()
}

#[tauri::command]
pub fn get_recording_duration_ms(handle: State<'_, RecordingHandle>) -> u64 {
    handle.duration_ms()
}
