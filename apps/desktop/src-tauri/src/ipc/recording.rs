use std::{path::PathBuf, sync::Arc};

use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::{
    audio::{mic::AudioDeviceInfo, RecordingHandle},
    db::DbHandle,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartResponse {
    pub meeting_id: String,
    /// True if system-audio capture was requested AND successfully started.
    /// False either because it was disabled in settings or because it failed
    /// to start (in which case `system_audio_warning` is populated).
    pub system_audio_active: bool,
    /// Human-readable reason system-audio failed to start. None when it was
    /// disabled or started cleanly. The UI surfaces this so users can act
    /// (e.g. grant macOS Screen Recording permission and restart).
    pub system_audio_warning: Option<String>,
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
    Ok(StartResponse {
        meeting_id,
        system_audio_active: handle.system_audio_active(),
        system_audio_warning: handle.system_audio_warning(),
    })
}

/// True if the OS has granted Screen Recording / System Audio permission to
/// the running binary (macOS only — other platforms always return true).
#[tauri::command]
pub fn check_screen_recording_permission() -> bool {
    crate::audio::system::screen_recording_permission_granted()
}

/// Trigger the macOS Screen Recording permission prompt. On other platforms
/// this is a no-op that always returns true. Returns the post-prompt status:
/// false means the user has not yet granted (or denied) — newly-granted access
/// requires an app restart on macOS, so the UI should advise that.
#[tauri::command]
pub fn request_screen_recording_permission() -> bool {
    crate::audio::system::request_screen_recording_permission()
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
