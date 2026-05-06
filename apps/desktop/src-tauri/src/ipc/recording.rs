use std::{path::PathBuf, sync::Arc};

use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::{
    audio::{mic::AudioDeviceInfo, RecordingHandle},
    db::DbHandle,
};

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
pub fn list_audio_input_devices() -> Vec<AudioDeviceInfo> {
    crate::audio::mic::list_input_devices()
}

#[tauri::command]
pub fn start_recording(
    handle: State<'_, RecordingHandle>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<StartResponse, String> {
    let settings = crate::ipc::settings::get_settings();
    let meeting_id = Uuid::new_v4().to_string();
    // Persist the meeting row first so transcript_segment FK inserts succeed.
    db.insert_meeting(&meeting_id).map_err(|e| e.to_string())?;
    handle
        .start(
            meeting_id.clone(),
            recordings_dir(),
            settings.mic_device,
            settings.capture_system_audio,
        )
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
