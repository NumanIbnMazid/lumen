// Prevents a console window from appearing on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod crypto;
mod db;
mod ipc;
mod pipeline;
mod transcription;

use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};

use audio::RecordingHandle;
use db::DbHandle;
use ipc::{
    pipeline::{
        assign_speaker_name, generate_summary, get_speakers, get_summary, prepare_playback,
        run_diarization,
    },
    recording::{
        get_audio_level, get_recording_duration_ms, pause_recording, resume_recording,
        start_recording, stop_recording,
    },
    settings::{get_settings, save_settings},
    transcription::{
        close_overlay_window, get_transcript_segments, open_overlay_window, start_transcription,
        stop_transcription,
    },
};
use transcription::TranscriptionHandle;

// ---------------------------------------------------------------------------
// Sidecar state
// ---------------------------------------------------------------------------

pub struct SidecarState {
    /// Hostname or IP of the sidecar. Set once at startup, never mutated.
    pub host: String,
    pub port: Mutex<Option<u16>>,
    _process: Mutex<Option<Child>>,
}

impl SidecarState {
    /// Returns `http://<host>:<port>` or an error if the port is not yet set.
    pub fn base_url(&self) -> Result<String, String> {
        let port = self
            .port
            .lock()
            .expect("sidecar state poisoned")
            .ok_or_else(|| "Sidecar not running".to_string())?;
        Ok(format!("http://{}:{}", self.host, port))
    }
}

#[tauri::command]
fn get_sidecar_port(state: tauri::State<'_, SidecarState>) -> Option<u16> {
    *state.port.lock().expect("sidecar state poisoned")
}

#[tauri::command]
fn check_sidecar_health(
    state: tauri::State<'_, SidecarState>,
) -> Result<serde_json::Value, String> {
    let url = state.base_url()?;
    reqwest::blocking::get(format!("{url}/health"))
        .map_err(|e| format!("HTTP request failed: {e}"))?
        .json::<serde_json::Value>()
        .map_err(|e| format!("Failed to parse response: {e}"))
}

// ---------------------------------------------------------------------------
// Sidecar launch
// ---------------------------------------------------------------------------

fn sidecar_dir() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../sidecar")
}

fn python_executable() -> PathBuf {
    // Prefer the uv-managed venv so faster-whisper is available.
    let venv_python = PathBuf::from(sidecar_dir()).join(".venv/bin/python3");
    if venv_python.exists() {
        venv_python
    } else {
        PathBuf::from("python3")
    }
}

fn launch_sidecar() -> (String, Option<u16>, Option<Child>) {
    let host = std::env::var("LUMEN_SIDECAR_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());

    // Docker / external-sidecar mode: skip subprocess launch.
    if let Ok(port_str) = std::env::var("LUMEN_SIDECAR_PORT") {
        if let Ok(port) = port_str.parse::<u16>() {
            eprintln!("[lumen] external sidecar at {host}:{port}");
            return (host, Some(port), None);
        }
    }

    let python = python_executable();

    let mut child = match Command::new(&python)
        .args(["-m", "lumen_ai.main"])
        .current_dir(sidecar_dir())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[lumen] failed to spawn sidecar (python={python:?}): {e}");
            return (host, None, None);
        }
    };

    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => return (host, None, Some(child)),
    };

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => {
                eprintln!("[lumen] sidecar stdout closed before sending port");
                break;
            }
            Ok(_) => {
                if let Some(port_str) = line.trim().strip_prefix("LUMEN_PORT=") {
                    if let Ok(port) = port_str.parse::<u16>() {
                        eprintln!("[lumen] sidecar ready on port {port}");
                        return (host, Some(port), Some(child));
                    }
                }
            }
        }
    }

    (host, None, Some(child))
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() {
    let (sidecar_host, port, process) = launch_sidecar();

    let db = Arc::new(match DbHandle::open() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[lumen] failed to open database: {e}");
            std::process::exit(1);
        }
    });

    tauri::Builder::default()
        .manage(SidecarState { host: sidecar_host, port: Mutex::new(port), _process: Mutex::new(process) })
        .manage(RecordingHandle::new())
        .manage(TranscriptionHandle::new())
        .manage(db)
        .invoke_handler(tauri::generate_handler![
            // sidecar
            get_sidecar_port,
            check_sidecar_health,
            // recording
            start_recording,
            stop_recording,
            pause_recording,
            resume_recording,
            get_audio_level,
            get_recording_duration_ms,
            // transcription
            start_transcription,
            stop_transcription,
            get_transcript_segments,
            open_overlay_window,
            close_overlay_window,
            // settings
            get_settings,
            save_settings,
            // pipeline
            run_diarization,
            assign_speaker_name,
            generate_summary,
            get_summary,
            get_speakers,
            prepare_playback,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
