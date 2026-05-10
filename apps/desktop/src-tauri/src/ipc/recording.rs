use std::{path::PathBuf, sync::Arc, time::Duration};

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use uuid::Uuid;

use crate::{
    audio::{mic::AudioDeviceInfo, RecordingHandle},
    db::DbHandle,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartResponse {
    pub meeting_id: String,
    pub system_audio_active: bool,
    pub system_audio_warning: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopResponse {
    pub meeting_id: String,
    pub path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordingStateEvent {
    duration_ms: u64,
    audio_level: f32,
    muted: bool,
    is_paused: bool,
}

fn recordings_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".lumen").join("recordings")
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

#[tauri::command]
pub fn start_recording(
    app: tauri::AppHandle,
    handle: State<'_, Arc<RecordingHandle>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<StartResponse, String> {
    let settings = crate::ipc::settings::get_settings();
    let meeting_id = Uuid::new_v4().to_string();
    db.insert_meeting(&meeting_id).map_err(|e| e.to_string())?;
    db.insert_recording(&meeting_id, &meeting_id)
        .map_err(|e| e.to_string())?;
    handle
        .start(
            meeting_id.clone(),
            recordings_dir(),
            settings.mic_device,
            settings.capture_system_audio,
        )
        .map_err(|e| e.to_string())?;

    // Heartbeat thread — emits recording-state every 100ms while recording.
    // Stops automatically when the recording ends (is_active() returns false).
    let rh = Arc::clone(&handle);
    let app_clone = app.clone();
    std::thread::Builder::new()
        .name("lumen-heartbeat".into())
        .spawn(move || {
            while rh.is_active() {
                let _ = app_clone.emit(
                    "recording-state",
                    RecordingStateEvent {
                        duration_ms: rh.duration_ms(),
                        audio_level: rh.audio_level(),
                        muted: rh.is_muted(),
                        is_paused: rh.is_paused(),
                    },
                );
                std::thread::sleep(Duration::from_millis(100));
            }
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

#[tauri::command]
pub fn stop_recording(
    app: tauri::AppHandle,
    handle: State<'_, Arc<RecordingHandle>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<StopResponse, String> {
    let (meeting_id, path, duration_ms) = handle.stop().map_err(|e| e.to_string())?;
    db.finish_recording(&meeting_id, &path, duration_ms as i64)
        .map_err(|e| e.to_string())?;
    db.finish_meeting(&meeting_id, duration_ms as i64)
        .map_err(|e| e.to_string())?;
    let _ = db.auto_title_meeting(&meeting_id);
    // Broadcast to all windows so both main and Pulse can sync their state
    let _ = app.emit("recording-stopped", &meeting_id);
    Ok(StopResponse { meeting_id, path })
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

#[tauri::command]
pub fn open_pulse_window(app: tauri::AppHandle, meeting_id: String) -> Result<(), String> {
    // Fast path: if Pulse already exists (often minimized/hidden), bring it
    // back in one click.
    if let Some(w) = app.get_webview_window("pulse") {
        let _ = w.unminimize();
        w.show().map_err(|e| e.to_string())?;
        w.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let url = format!("/?pulse=true&meetingId={}", meeting_id);
    tauri::WebviewWindowBuilder::new(&app, "pulse", tauri::WebviewUrl::App(url.into()))
        .title("Lumen Recording")
        // Match `PULSE_COLLAPSED_FLOOR_FULL_CHROME_H` / Pulse.tsx first paint; TS resizes after measure.
        .inner_size(440.0, 350.0)
        .min_inner_size(400.0, 180.0)
        .devtools(false)
        .resizable(true)
        .skip_taskbar(false)
        .focused(true)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn close_pulse_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("pulse") {
        w.close().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn hide_pulse_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("pulse") {
        w.hide().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn minimize_pulse_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("pulse") {
        w.minimize().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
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
    if let Some(w) = app.get_webview_window("main") {
        w.show().map_err(|e| e.to_string())?;
        w.set_focus().map_err(|e| e.to_string())
    } else {
        Err("Main window not found".to_string())
    }
}
