// Prevents a console window from appearing on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod crypto;
mod ipc;

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use audio::RecordingHandle;
use ipc::recording::{
    get_audio_level, get_recording_duration_ms, pause_recording, resume_recording, start_recording,
    stop_recording,
};

struct SidecarState {
    port: Mutex<Option<u16>>,
    // Held so the process lives as long as the app; field is intentionally unread.
    _process: Mutex<Option<Child>>,
}

/// Returns the port the Python sidecar is listening on, or null if it failed to start.
#[tauri::command]
fn get_sidecar_port(state: tauri::State<'_, SidecarState>) -> Option<u16> {
    *state.port.lock().expect("sidecar state poisoned")
}

/// Calls the sidecar's /health endpoint and returns the parsed response.
/// Per architecture §11: React never talks to the sidecar directly — Rust proxies.
#[tauri::command]
fn check_sidecar_health(
    state: tauri::State<'_, SidecarState>,
) -> Result<serde_json::Value, String> {
    let port = state
        .port
        .lock()
        .expect("sidecar state poisoned")
        .ok_or_else(|| "Sidecar did not start — check stderr for details".to_string())?;

    reqwest::blocking::get(format!("http://127.0.0.1:{port}/health"))
        .map_err(|e| format!("HTTP request failed: {e}"))?
        .json::<serde_json::Value>()
        .map_err(|e| format!("Failed to parse response: {e}"))
}

/// Spawns the Python sidecar, waits for it to print its port, and returns both.
/// The sidecar signals readiness by writing "LUMEN_PORT=<n>" to stdout.
fn launch_sidecar() -> (Option<u16>, Option<Child>) {
    let sidecar_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../sidecar");

    let mut child = match Command::new("python3")
        .args(["-m", "lumen_ai.main"])
        .current_dir(sidecar_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[lumen] Failed to spawn sidecar: {e}");
            return (None, None);
        }
    };

    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            eprintln!("[lumen] Could not capture sidecar stdout");
            return (None, Some(child));
        }
    };

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => {
                eprintln!("[lumen] Sidecar stdout closed before sending port");
                break;
            }
            Ok(_) => {
                if let Some(port_str) = line.trim().strip_prefix("LUMEN_PORT=") {
                    if let Ok(port) = port_str.parse::<u16>() {
                        eprintln!("[lumen] Sidecar ready on port {port}");
                        return (Some(port), Some(child));
                    }
                }
            }
        }
    }

    (None, Some(child))
}

fn main() {
    let (port, process) = launch_sidecar();

    tauri::Builder::default()
        .manage(SidecarState {
            port: Mutex::new(port),
            _process: Mutex::new(process),
        })
        .manage(RecordingHandle::new())
        .invoke_handler(tauri::generate_handler![
            get_sidecar_port,
            check_sidecar_health,
            start_recording,
            stop_recording,
            pause_recording,
            resume_recording,
            get_audio_level,
            get_recording_duration_ms,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
