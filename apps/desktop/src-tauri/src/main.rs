// Prevents a console window from appearing on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assemblyai_gateway_recap;
mod audio;
mod batch_transcript_persist;
mod crypto;
mod db;
mod ipc;
mod live_transcript_buffer;
mod meeting_abort;
mod observability;
mod pipeline;
mod playback_http;
mod post_meeting;
mod recording_cleanup;
mod speechmatics_batch;
mod sync;
mod sync_util;
mod theme_surface;
mod transcription;

use std::{path::Path, sync::Arc};

use audio::RecordingHandle;
use db::DbHandle;
use ipc::account_profile::{import_profile_avatar, resolve_profile_avatar_path};
use ipc::cloud_sync::{
    get_sync_pause_state, get_sync_status_summary, list_meeting_conflicts,
    resolve_meeting_conflict, retry_sync_row, set_sync_pause_state, trigger_cloud_sync_now,
};
use ipc::diagnostics::{get_diagnostic_info, open_external_url, reveal_log_folder};
use ipc::sync_queue::peek_sync_queue;
use ipc::{
    devices::{get_install_device_id, list_devices, remove_device},
    margins::{add_note, delete_note, list_notes, update_note},
    meetings::{
        delete_meeting, empty_trash, get_meeting, list_meetings, list_trashed_meetings,
        permanently_delete_meeting, rename_meeting, restore_meeting, search_meetings,
    },
    pipeline::{
        assign_sentence_range_to_display_name, assign_sentence_speaker,
        assign_sentence_to_voice_profile, assign_speaker_name, confirm_speaker_match,
        delete_voice_profile, generate_summary, get_meeting_playback_path, get_speakers,
        get_summary, get_voice_profile_sessions, get_voice_profile_speakers,
        list_voice_library_profiles, merge_voice_profiles, read_playback_wav,
        reassign_meeting_speaker, rename_voice_profile, run_meeting_followup,
        sync_summary_document, unlink_speaker_from_voice_profile, update_summary_section,
        wipe_all_voice_data,
    },
    recording::{
        check_screen_recording_permission, focus_main_window, get_active_meeting_id,
        get_audio_level, get_recording_duration_ms, hide_pulse_window, is_pulse_window_hidden,
        is_recording_active, is_recording_muted, list_audio_input_devices, minimize_pulse_window,
        mute_audio, open_pulse_window, pause_recording, request_screen_recording_permission,
        resize_pulse_window, resume_recording, set_capture_system_audio_live, start_recording,
        stop_recording,
    },
    settings::{get_settings, get_settings_boot, save_settings},
    supabase_auth::{
        get_supabase_auth_status, supabase_delete_my_account, supabase_request_password_reset,
        supabase_sign_in_with_oauth, supabase_sign_in_with_password, supabase_sign_out,
    },
    transcription::{
        close_overlay_window, get_active_transcription_backend, get_transcript_segments,
        get_transcript_segments_since, open_overlay_window, show_overlay_window,
        start_transcription, stop_transcription,
    },
};
use tauri::{Manager, WindowEvent};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};
use transcription::TranscriptionHandle;

/// Same identifier as `tauri.conf.json` -> `identifier` (used for log dirs).
const APP_IDENTIFIER: &str = "app.lumen.desktop";

/// Writes one line to `%LOCALAPPDATA%/<identifier>/logs/bootstrap.log` (Windows) or the
/// equivalent on other OSes. Runs before `tauri_plugin_log` so installs still get a trail
/// when early startup fails (release builds use `windows_subsystem = "windows"`,
/// so `eprintln!` is invisible).
fn log_bootstrap(msg: &str) {
    use std::io::Write;
    if let Some(base) = dirs::data_local_dir() {
        let dir = base.join(APP_IDENTIFIER).join("logs");
        if std::fs::create_dir_all(&dir).is_ok() {
            let path = dir.join("bootstrap.log");
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut f| writeln!(f, "{msg}"));
        }
    }
}

fn install_bootstrap_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("panic: {info}");
        log_bootstrap(&msg);
        eprintln!("{msg}");
    }));
}

/// Load optional `.env` files before anything reads process env (cloud sync, API keys).
///
/// Loads, in order: repository root `.env`, `apps/desktop/.env`,
/// `apps/desktop/src-tauri/.env`.
///
/// `CARGO_MANIFEST_DIR` is `apps/desktop/src-tauri`, so the workspace root is **three**
/// `..` segments up (`../../../.env`), not two — two would resolve to `apps/.env`.
///
/// The **root** file uses [`dotenvy::from_path`] so a value already exported in the
/// shell is not overwritten. **Desktop** and **src-tauri** use
/// [`dotenvy::from_path_override`] so they can replace empty placeholders from the
/// root file (a plain `from_path` chain would leave those keys stuck empty).
fn load_optional_dotenv_files() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let chain = [
        (crate_dir.join("../../../.env"), false),
        (crate_dir.join("../.env"), true),
        (crate_dir.join(".env"), true),
    ];
    let mut loaded_any = false;
    for (path, override_existing) in chain {
        if !path.is_file() {
            continue;
        }
        loaded_any = true;
        let load_result = if override_existing {
            dotenvy::from_path_override(&path)
        } else {
            dotenvy::from_path(&path)
        };
        match load_result {
            Ok(()) => {
                let shown = path
                    .canonicalize()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| path.display().to_string());
                log_bootstrap(&format!("loaded env file {shown}"));
            }
            Err(e) => log_bootstrap(&format!(
                "warning: could not parse env file {}: {e}",
                path.display()
            )),
        }
    }
    if !loaded_any {
        log_bootstrap(
            "no .env file loaded (checked repo root, apps/desktop, src-tauri); use shell env or add .env",
        );
    }

    let url = std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let tok = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let supa = crate::sync::supabase_auth::is_supabase_env_configured();
    match (url, tok) {
        (true, true) => {
            log_bootstrap(
                "cloud sync: remote URL and LUMEN_CLOUD_SYNC_AUTH_TOKEN are set; uploads run after you sign in (Settings → Cloud sync), or set LUMEN_CLOUD_SYNC_HEADLESS=1 for token-only/CI sync",
            );
        }
        (true, false) => {
            let mut msg =
                String::from("cloud sync: remote URL is set; LUMEN_CLOUD_SYNC_AUTH_TOKEN missing");
            if supa {
                msg.push_str(" (sign in under Settings → Cloud sync, or set a Turso token)");
            } else {
                msg.push_str(
                    " (set LUMEN_SUPABASE_* for sign-in, or set LUMEN_CLOUD_SYNC_AUTH_TOKEN)",
                );
            }
            log_bootstrap(&msg);
        }
        (false, true) => log_bootstrap(
            "cloud sync: auth token is set without URL (set LUMEN_CLOUD_SYNC_URL in .env)",
        ),
        (false, false) => {}
    }
    if supa {
        log_bootstrap("cloud sync: LUMEN_SUPABASE_URL + LUMEN_SUPABASE_ANON_KEY present (Supabase password sign-in)");
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() {
    install_bootstrap_panic_hook();
    load_optional_dotenv_files();
    // Snapshot LUMEN_CLOUD_SYNC_URL presence into the IPC cache so the sidebar's 1–2 s status
    // poll skips `env::var` on the hot path (see `ipc::cloud_sync::init_cloud_sync_config_cache`).
    crate::ipc::cloud_sync::init_cloud_sync_config_cache();
    log_bootstrap(&format!(
        "Lumen {} ({}) starting",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    ));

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
        .plugin(tauri_plugin_fs::init())
        .manage(Arc::new(RecordingHandle::new()))
        .manage(Arc::new(TranscriptionHandle::new()))
        .setup(|app| {
            let db = match DbHandle::open() {
                Ok(d) => d,
                Err(e) => {
                    log::error!("failed to open database: {e}");
                    return Err(format!("failed to open database: {e}").into());
                }
            };

            match db.recover_sync_queue_stale_in_flight() {
                Ok(0) => {}
                Ok(n) => log::info!(
                    "reset {n} sync_state row(s) from in_flight to pending_push after restart"
                ),
                Err(e) => log::warn!("recover sync queue in_flight: {e}"),
            }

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

            if let Err(e) = playback_http::init() {
                log::warn!("playback HTTP server failed to start: {e}");
            }

            let db = Arc::new(db);
            crate::sync::push_tick::spawn_background_worker(db.clone());
            app.manage(db.clone());
            crate::ipc::settings::register_settings_sync_emitter(app.handle().clone());
            crate::sync::register_cloud_sync_emitter(app.handle().clone());

            let db_persist = db.clone();
            std::thread::spawn(move || {
                if let Err(e) =
                    crate::ipc::settings::persist_user_preferences_snapshot(db_persist.as_ref())
                {
                    log::warn!("persist user_preferences snapshot on startup: {e}");
                }
            });

            if let Some(main_win) = app.get_webview_window("main") {
                let theme = crate::ipc::settings::load_settings_from_disk().theme;
                let _ = main_win.set_background_color(Some(theme_surface::hwnd_background(&theme)));
            }

            // Intercept the main window's close so a user who quits right after a meeting still
            // gets the recording uploaded. The flush is bounded so a stuck network won't trap
            // the user — see `push_tick::flush_with_deadline`.
            if let Some(main_win) = app.get_webview_window("main") {
                let db_flush = db.clone();
                let app_handle_for_exit = app.handle().clone();
                let already_flushing = Arc::new(std::sync::atomic::AtomicBool::new(false));
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        if already_flushing
                            .swap(true, std::sync::atomic::Ordering::SeqCst)
                        {
                            // Second close request while flush is already running: let it close.
                            return;
                        }
                        api.prevent_close();
                        let db_for_flush = db_flush.clone();
                        let app_exit = app_handle_for_exit.clone();
                        tauri::async_runtime::spawn(async move {
                            crate::sync::push_tick::flush_with_deadline(
                                db_for_flush,
                                std::time::Duration::from_secs(8),
                            )
                            .await;
                            app_exit.exit(0);
                        });
                    }
                });
            }

            let db_restore = db.clone();
            let app_restore = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if crate::sync::supabase_auth::is_supabase_env_configured() {
                    match crate::sync::supabase_auth::restore_session_from_disk().await {
                        Ok(()) => {
                            crate::ipc::supabase_auth::emit_supabase_auth_changed(&app_restore);
                            if let Some(uid) = crate::sync::supabase_auth::session_user_id() {
                                match tokio::task::spawn_blocking({
                                    let dbr = db_restore.clone();
                                    let uclone = uid.clone();
                                    move || {
                                        dbr.stamp_cloud_actor_user_id_if_missing(&uclone)
                                            .map_err(|e| e.to_string())?;
                                        crate::ipc::settings::queue_user_preferences_for_cloud_sync(&dbr)
                                    }
                                })
                                .await
                                {
                                    Ok(Ok(())) => {}
                                    Ok(Err(e)) => {
                                        log::warn!("stamp local user_id / queue preferences after restore: {e}")
                                    }
                                    Err(e) => log::warn!("stamp local user_id join after restore: {e}"),
                                }
                                // Wake the sync worker explicitly: cold-start race protection.
                                // The first tick may have run before sign-in restored, leaving
                                // any v20-backfilled queue rows stranded. Stamping above only
                                // pulses if it actually wrote any rows; this is the
                                // unconditional kick so the worker re-checks now that we have
                                // a bearer token.
                                crate::sync::notifier::pulse_local_change();
                            }
                        }
                        Err(e) => log::debug!("Supabase session restore skipped: {e}"),
                    }
                }
            });
            log::info!(
                "lumen {} starting ({} / {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );

            // Preload the Pulse window hidden. On Windows, building a fresh
            // WebView2 in the middle of `start_recording` shares the main UI
            // thread with audio startup, the heartbeat emit loop, and the
            // Speechmatics handshake. Starvation of that thread used to leave
            // Pulse stuck on a black/white unresponsive shell. Doing the
            // expensive cold-start while the app is otherwise idle (right
            // after main window setup) eliminates that race - `open_pulse_window`
            // then only has to `show()` an already-mounted webview.
            let handle = app.handle().clone();
            if let Err(e) = crate::ipc::recording::build_pulse_window(&handle, None, false) {
                log::warn!("preload pulse window failed (fallback will build on demand): {e}");
            } else if let Some(pulse) = app.get_webview_window("pulse") {
                // Intercept the OS title-bar X so closing the window only hides
                // it; the preloaded webview stays around so the *next* recording
                // session is also fast. Pulse.tsx mirrors this with
                // `hide_pulse_window` on its in-app close affordances.
                let pulse_handle = pulse.clone();
                pulse.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = pulse_handle.hide();
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_diagnostic_info,
            open_external_url,
            reveal_log_folder,
            peek_sync_queue,
            trigger_cloud_sync_now,
            get_sync_status_summary,
            get_sync_pause_state,
            set_sync_pause_state,
            retry_sync_row,
            list_meeting_conflicts,
            resolve_meeting_conflict,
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
            is_recording_active,
            mute_audio,
            is_recording_muted,
            check_screen_recording_permission,
            request_screen_recording_permission,
            // pulse window
            open_pulse_window,
            resize_pulse_window,
            hide_pulse_window,
            minimize_pulse_window,
            is_pulse_window_hidden,
            focus_main_window,
            // transcription
            start_transcription,
            stop_transcription,
            get_active_transcription_backend,
            get_transcript_segments,
            get_transcript_segments_since,
            open_overlay_window,
            show_overlay_window,
            close_overlay_window,
            // settings
            get_settings,
            get_settings_boot,
            save_settings,
            get_supabase_auth_status,
            supabase_sign_in_with_password,
            supabase_sign_in_with_oauth,
            supabase_sign_out,
            supabase_request_password_reset,
            supabase_delete_my_account,
            import_profile_avatar,
            resolve_profile_avatar_path,
            list_devices,
            remove_device,
            get_install_device_id,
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
            assign_sentence_range_to_display_name,
            assign_sentence_to_voice_profile,
            reassign_meeting_speaker,
            generate_summary,
            run_meeting_followup,
            update_summary_section,
            sync_summary_document,
            get_summary,
            get_speakers,
            list_voice_library_profiles,
            get_voice_profile_sessions,
            delete_voice_profile,
            wipe_all_voice_data,
            get_voice_profile_speakers,
            unlink_speaker_from_voice_profile,
            merge_voice_profiles,
            rename_voice_profile,
        get_meeting_playback_path,
        read_playback_wav,
        playback_http::register_playback_media_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
