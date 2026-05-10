// Prevents a console window from appearing on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assemblyai_gateway_recap;
mod audio;
mod batch_transcript_persist;
mod crypto;
mod db;
mod ipc;
mod meeting_abort;
mod pipeline;
mod post_meeting;
mod recording_cleanup;
mod speechmatics_batch;
mod transcription;

use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};

use audio::RecordingHandle;
use db::DbHandle;
use ipc::diagnostics::{get_diagnostic_info, open_external_url, reveal_log_folder};
use ipc::{
    margins::{add_note, delete_note, list_notes, update_note},
    meetings::{
        delete_meeting, empty_trash, get_meeting, list_meetings, list_trashed_meetings,
        permanently_delete_meeting, rename_meeting, restore_meeting, search_meetings,
    },
    pipeline::{
        assign_sentence_speaker, assign_speaker_name, confirm_speaker_match, delete_voice_profile,
        generate_summary, get_meeting_playback_path, get_speakers, get_summary,
        get_voice_profile_sessions, get_voice_profile_speakers, list_voice_library_profiles,
        merge_voice_profiles, prepare_playback, rename_voice_profile, run_meeting_followup,
        sync_summary_document, unlink_speaker_from_voice_profile, update_summary_section,
    },
    recording::{
        check_screen_recording_permission, close_pulse_window, focus_main_window,
        get_active_meeting_id, get_audio_level, get_recording_duration_ms, hide_pulse_window,
        is_pulse_window_hidden, is_recording_muted, list_audio_input_devices,
        minimize_pulse_window, mute_audio, open_pulse_window, pause_recording,
        request_screen_recording_permission, resize_pulse_window, resume_recording,
        set_capture_system_audio_live, start_recording, stop_recording,
    },
    settings::{get_settings, save_settings},
    transcription::{
        close_overlay_window, get_active_transcription_backend, get_transcript_segments,
        open_overlay_window, show_overlay_window, start_transcription, stop_transcription,
    },
};
use tauri::Manager;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};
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

/// Returns true only when the path is a non-empty, regular file.
/// Tauri's `bundle.externalBin` leaves 0-byte stub files during dev builds;
/// we must not attempt to execute those.
fn is_real_binary(path: &std::path::Path) -> bool {
    path.is_file() && path.metadata().map(|m| m.len()).unwrap_or(0) > 0
}

const SIDECAR_BIN_NAME: &str = if cfg!(windows) {
    "lumen-sidecar.exe"
} else {
    "lumen-sidecar"
};

/// Locate the PyInstaller-bundled sidecar binary. Search order:
/// 1. `LUMEN_SIDECAR_BIN` env var — manual override (testing).
/// 2. Sibling to the host executable — where Tauri's `bundle.externalBin`
///    places it in shipped installers (`<App.app>/Contents/MacOS/` on macOS).
/// 3. `apps/sidecar/dist/lumen-sidecar/` in the source tree — where
///    `scripts/build-sidecar.sh` writes for local testing.
///
/// Returns `None` if no bundle exists; callers fall back to the dev venv path.
fn find_bundled_sidecar() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("LUMEN_SIDECAR_BIN") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(SIDECAR_BIN_NAME);
            if is_real_binary(&candidate) {
                return Some(candidate);
            }
        }
    }

    let dev_dist = PathBuf::from(sidecar_dir())
        .join("dist/lumen-sidecar")
        .join(SIDECAR_BIN_NAME);
    if is_real_binary(&dev_dist) {
        return Some(dev_dist);
    }

    None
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

/// Spawn the sidecar process and read the `LUMEN_PORT=<n>` line it prints
/// on stdout. The protocol is the same regardless of whether the child is
/// the PyInstaller-bundled binary or `python -m lumen_ai.main` from a venv.
///
/// We pipe the child's **stdin** and intentionally never write to it: the
/// pipe stays open as long as this process is alive. When this process
/// exits or crashes, the OS closes the pipe; the sidecar's stdin reader
/// thread observes EOF and exits cleanly. Without this, a crashed Tauri
/// host leaves a 762 MB orphan PyInstaller process around.
fn spawn_and_read_port(mut cmd: Command, label: &str) -> (Option<u16>, Option<Child>) {
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .stdin(Stdio::piped())
        .env("LUMEN_PARENT_WATCHDOG", "1");
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[lumen] failed to spawn sidecar ({label}): {e}");
            return (None, None);
        }
    };

    let Some(stdout) = child.stdout.take() else {
        return (None, Some(child));
    };

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let port = loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => {
                eprintln!("[lumen] sidecar stdout closed before sending port");
                return (None, Some(child));
            }
            Ok(_) => {
                if let Some(port_str) = line.trim().strip_prefix("LUMEN_PORT=") {
                    if let Ok(port) = port_str.parse::<u16>() {
                        eprintln!("[lumen] sidecar ({label}) ready on port {port}");
                        break port;
                    }
                }
            }
        }
    };

    // CRITICAL: keep draining the child's stdout in a background thread.
    // If we drop the BufReader here, the read end of the pipe closes — which
    // means the next time the child writes to its own stdout (e.g.
    // huggingface_hub's tqdm warnings during model download), it gets a
    // BrokenPipeError and dies. The drain thread keeps the pipe open and
    // forwards lines to our stderr so they're still visible during dev.
    std::thread::spawn(move || loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = line.trim_end();
                if !trimmed.is_empty() {
                    eprintln!("[sidecar] {trimmed}");
                }
            }
        }
    });

    (Some(port), Some(child))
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

    // Preferred: PyInstaller bundle (production install, or local dev once
    // build-sidecar.sh has been run).
    if let Some(bin) = find_bundled_sidecar() {
        let label = bin.display().to_string();
        let cmd = Command::new(&bin);
        let (port, child) = spawn_and_read_port(cmd, &label);
        return (host, port, child);
    }

    // Dev fallback: run from source via the uv-managed venv.
    let python = python_executable();
    let label = format!("python={}", python.display());
    let mut cmd = Command::new(&python);
    cmd.args(["-m", "lumen_ai.main"]).current_dir(sidecar_dir());
    let (port, child) = spawn_and_read_port(cmd, &label);
    (host, port, child)
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() {
    let (sidecar_host, port, process) = launch_sidecar();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir {
                        file_name: Some("lumen".into()),
                    }),
                ])
                .level(log::LevelFilter::Info)
                .max_file_size(5 * 1024 * 1024)
                .rotation_strategy(RotationStrategy::KeepSome(7))
                .timezone_strategy(TimezoneStrategy::UseLocal)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(SidecarState {
            host: sidecar_host,
            port: Mutex::new(port),
            _process: Mutex::new(process),
        })
        .manage(Arc::new(RecordingHandle::new()))
        .manage(TranscriptionHandle::new())
        .setup(|app| {
            let db = match DbHandle::open() {
                Ok(d) => d,
                Err(e) => {
                    log::error!("failed to open database: {e}");
                    return Err(format!("failed to open database: {e}").into());
                }
            };

            match db.recover_orphaned_meetings_after_unclean_shutdown() {
                Ok(0) => {}
                Ok(n) => log::info!(
                    "marked {n} session(s) as interrupted after unclean shutdown (were stuck as recording)"
                ),
                Err(e) => log::warn!("recover orphaned meetings: {e}"),
            }

            match recording_cleanup::purge_expired_trash(&db) {
                Ok(0) => {}
                Ok(n) => log::info!("permanently removed {n} trashed session(s) past the 30-day retention"),
                Err(e) => log::warn!("purge expired trash: {e}"),
            }

            app.manage(Arc::new(db));
            log::info!(
                "lumen {} starting ({} / {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // sidecar
            get_sidecar_port,
            check_sidecar_health,
            get_diagnostic_info,
            open_external_url,
            reveal_log_folder,
            // recording
            list_audio_input_devices,
            start_recording,
            stop_recording,
            pause_recording,
            resume_recording,
            set_capture_system_audio_live,
            get_audio_level,
            get_recording_duration_ms,
            get_active_meeting_id,
            mute_audio,
            is_recording_muted,
            check_screen_recording_permission,
            request_screen_recording_permission,
            // pulse window
            open_pulse_window,
            resize_pulse_window,
            close_pulse_window,
            hide_pulse_window,
            minimize_pulse_window,
            is_pulse_window_hidden,
            focus_main_window,
            // transcription
            start_transcription,
            stop_transcription,
            get_active_transcription_backend,
            get_transcript_segments,
            open_overlay_window,
            show_overlay_window,
            close_overlay_window,
            // settings
            get_settings,
            save_settings,
            // meetings (sessions library)
            list_meetings,
            search_meetings,
            get_meeting,
            rename_meeting,
            delete_meeting,
            list_trashed_meetings,
            restore_meeting,
            permanently_delete_meeting,
            empty_trash,
            // margins (private notes)
            add_note,
            list_notes,
            update_note,
            delete_note,
            // pipeline
            assign_speaker_name,
            confirm_speaker_match,
            assign_sentence_speaker,
            generate_summary,
            run_meeting_followup,
            update_summary_section,
            sync_summary_document,
            get_summary,
            get_speakers,
            list_voice_library_profiles,
            get_voice_profile_sessions,
            delete_voice_profile,
            get_voice_profile_speakers,
            unlink_speaker_from_voice_profile,
            merge_voice_profiles,
            rename_voice_profile,
            prepare_playback,
            get_meeting_playback_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
