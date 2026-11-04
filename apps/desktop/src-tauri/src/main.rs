// Prevents a console window from appearing on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_latency;
mod ai_models;
mod app_menu;
mod assemblyai_gateway_recap;
mod assistant_cli;
mod audio;
mod batch_transcript_persist;
mod calendar;
mod chatgpt_plan;
mod cloud;
mod credential_store;
mod cross_meeting_chat;
mod cross_meeting_search;
mod crypto;
mod db;
/// LUM-0286 — debug-only headless record→stop driver for the native lane.
/// Gated here so a release build never compiles it; the module carries a
/// `compile_error!` tripwire in case this gate is ever removed.
#[cfg(debug_assertions)]
mod dev_replay_drive;
mod export;
mod ipc;
mod live_transcript_buffer;
#[cfg(test)]
mod live_transcript_hostile_input;
mod meeting_abort;
mod model_transcript;
mod observability;
mod personal_backup;
mod personal_chat;
mod personal_mode;
mod pipeline;
mod playback_http;
mod post_meeting;
mod recap_notes;
#[cfg(test)]
mod recap_outcome_ledger;
mod recap_template_selection;
mod recording_cleanup;
mod runtime_paths;
mod sentence;
mod session_chat_ai;
mod speaker_engine;
mod speaker_rederivation;
mod speechmatics_batch;
mod sync;
mod sync_util;
mod text_provider;
mod theme_surface;
mod towline;
mod transcript_reliability;
mod transcription;
mod vocabulary;

/// App display name — kept as a single constant so it can be referenced from
/// the AI assistant system prompt without hardcoding "Lumen" in multiple places.
pub const APP_NAME: &str = "Lumen";

use std::{path::Path, sync::Arc};

use audio::RecordingHandle;
use db::DbHandle;
use export::{export_audio, export_clip, export_summary, export_transcript};
use ipc::account_profile::{import_profile_avatar, resolve_profile_avatar_path};
use ipc::cloud_platform::{
    cloud_claim_trial, cloud_flush_usage_outbox, cloud_get_status, cloud_refresh_platform,
};
use ipc::cloud_sync::{
    get_sync_pause_state, get_sync_status_summary, list_meeting_conflicts,
    list_unresolved_sync_conflicts, reconcile_local_library_cloud_push, resolve_meeting_conflict,
    retry_sync_row, set_sync_pause_state, trigger_cloud_sync_now,
};
use ipc::diagnostics::{get_diagnostic_info, open_external_url, reveal_log_folder};
use ipc::session_chat::{
    ask_across_meetings, cancel_chat_response, clear_chat_messages, list_chat_messages,
    send_chat_message,
};
use ipc::sync_queue::peek_sync_queue;
use ipc::{
    devices::{get_install_device_id, list_devices, remove_device},
    margins::{add_note, delete_note, list_notes, update_note},
    meetings::{
        delete_meeting, empty_trash, get_meeting, list_meetings, list_trashed_meetings,
        permanently_delete_meeting, rename_meeting, restore_meeting, search_meetings,
        search_meetings_page,
    },
    pipeline::{
        delete_voice_profile, edit_transcript_line_text, generate_summary,
        get_meeting_playback_path, get_speaker_snippet, get_summary, get_voice_profile_sessions,
        get_voice_profile_speakers, list_summary_versions, list_voice_library_profiles,
        list_voice_library_profiles_for_meeting, merge_voice_profiles, read_playback_wav,
        rename_voice_profile, restore_summary_version, run_meeting_followup, speaker_assign_voice,
        speaker_correct_lines, speaker_merge, speaker_rename, speakers_list, sync_summary_document,
        unlink_speaker_from_voice_profile, update_summary_section, wipe_all_voice_data,
    },
    recording::{
        check_screen_recording_permission, focus_main_window, get_acoustic_diagnostics,
        get_active_meeting_id, get_audio_level, get_recording_duration_ms, hide_pulse_window,
        is_pulse_always_on_top, is_pulse_window_hidden, is_recording_active, is_recording_muted,
        list_audio_input_devices, minimize_pulse_window, mute_audio, open_cloud_sync_settings,
        open_pulse_window, pause_recording, request_screen_recording_permission,
        resize_pulse_window, resume_recording, set_capture_system_audio_live,
        set_pulse_always_on_top, start_recording, stop_recording,
    },
    recovery::{meeting_recovery_status, retranscribe_meeting},
    rederive::{rederive_speakers, rederive_speakers_cancel, rederive_speakers_status},
    settings::{get_settings, get_settings_boot, save_settings},
    supabase_auth::{
        get_supabase_auth_status, supabase_delete_my_account, supabase_request_password_reset,
        supabase_sign_in_with_oauth, supabase_sign_in_with_password, supabase_sign_out,
    },
    transcription::{
        close_overlay_window, get_active_transcription_backend, get_live_captions_block,
        get_transcript_segments, get_transcript_segments_since, open_overlay_window,
        show_overlay_window, start_transcription, stop_transcription,
    },
};
use tauri::{Manager, WindowEvent};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};
use transcription::TranscriptionHandle;

/// Same identifier as `tauri.conf.json` -> `identifier` (used for log dirs).
const APP_IDENTIFIER: &str = "app.lumen.desktop";

/// The isolated file-as-mic harness is allowed to use the local control plane,
/// but never the user's remote library. Keeping this decision in one helper
/// prevents a future startup path from accidentally re-enabling sync during a
/// labelled vendor replay.
fn cloud_library_sync_enabled(isolated_debug_replay: bool) -> bool {
    !isolated_debug_replay
}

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
/// Loads, in priority order (later entries override earlier ones):
///   1. `~/.lumen/.env`  — installed-app path; works for all users after installing from DMG/MSI
///   2. repository root `.env`      ┐
///   3. `apps/desktop/.env`         ├ dev-only: CARGO_MANIFEST_DIR paths don't exist after install
///   4. `apps/desktop/src-tauri/.env` ┘
///
/// `CARGO_MANIFEST_DIR` is `apps/desktop/src-tauri`, so the workspace root is **three**
/// `..` segments up (`../../../.env`), not two — two would resolve to `apps/.env`.
///
/// The **user data** file and the **root** file use [`dotenvy::from_path`] so values
/// already exported in the shell are not overwritten. **Desktop** and **src-tauri** use
/// [`dotenvy::from_path_override`] so they can replace empty placeholders from earlier files.
fn load_optional_dotenv_files() {
    if crate::personal_mode::is_personal_build() {
        // Before any worker starts: prevent an inherited service environment
        // from turning an installed personal build into a managed client.
        crate::personal_mode::clear_managed_environment();
        return;
    }
    let user_env = dirs::home_dir().map(|h| h.join(".lumen").join(".env"));
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let chain: &[(std::path::PathBuf, bool)] = &[
        // installed-app path — the only one that works after installing from DMG/MSI/deb
        (user_env.unwrap_or_default(), false),
        // dev-only source-tree paths (CARGO_MANIFEST_DIR is baked in at compile time)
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
        let load_result = if *override_existing {
            dotenvy::from_path_override(path)
        } else {
            dotenvy::from_path(path)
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
            "no .env file loaded (checked ~/.lumen/.env, repo root, apps/desktop, src-tauri); use shell env or add ~/.lumen/.env",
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
    #[cfg(debug_assertions)]
    if crate::sync::supabase_auth::seed_debug_api_session_from_env() {
        // Do not include the token or its source in diagnostics. This only
        // makes the existing local API's static test bearer available to the
        // debug-only file-as-mic harness.
        log_bootstrap("debug live-vendor replay session enabled (process-local)");
    }
    // Snapshot LUMEN_CLOUD_SYNC_URL presence into the IPC cache so the sidebar's 1–2 s status
    // poll skips `env::var` on the hot path (see `ipc::cloud_sync::init_cloud_sync_config_cache`).
    crate::ipc::cloud_sync::init_cloud_sync_config_cache();
    log_bootstrap(&format!(
        "Lumen {} ({}) starting",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    ));

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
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
            // A file-as-mic replay still uses the real local control-plane API,
            // but it must not sync a human/test account's remote library into
            // its temporary database. Those voice profiles change acoustic
            // scoring and invalidate labelled-fixture results.
            let isolated_debug_replay =
                crate::sync::supabase_auth::isolated_debug_replay_active();

            // LUM-0237: a background replay runs while a person may be working
            // on this machine. Accessory policy removes the Dock icon, and
            // every later focus/front call is guarded — but tao still
            // activates the app programmatically ONCE when the event loop
            // launches (its `applicationDidFinishLaunching` calls
            // `activateIgnoringOtherApps`, which Accessory policy permits and
            // Tauri does not expose a switch for). So the honest contract is:
            // one activation at launch, then never again — the launch recipe's
            // idle gate covers that single moment. The main window is parked
            // small in the corner of ITS OWN monitor's work area (multi-display
            // Macs put the global origin on the primary display, so bare
            // monitor-size math would park it on whichever display the owner
            // is using). Debug builds only, and only with the full replay
            // tuple plus the explicit opt-in — a watched replay keeps today's
            // behavior.
            #[cfg(target_os = "macos")]
            if crate::sync::supabase_auth::background_replay_active() {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.unmaximize();
                    let _ = w.set_size(tauri::LogicalSize::new(960.0, 640.0));
                    if let Ok(Some(monitor)) = w.current_monitor() {
                        let scale = monitor.scale_factor();
                        let area = monitor.work_area();
                        let width_px = (1000.0 * scale) as i32;
                        let height_px = (700.0 * scale) as i32;
                        let x = area.position.x + (area.size.width as i32 - width_px).max(0);
                        let y = area.position.y + (area.size.height as i32 - height_px).max(0);
                        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
                    }
                }
                log::info!(
                    "[lumen] background replay: activation policy Accessory, main window parked without focus"
                );
            }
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

            // LUM-0144: the sweep below repairs the LOCAL rows, but the
            // server-side `live_session` those meetings opened is still counted
            // against the plan's concurrency limit until the 120 s liveness TTL
            // reaps it. An 8-second-old orphan is not stale under any defensible
            // TTL, so restarting after a crash and pressing Record is refused
            // with `concurrency_limit`. Only an explicit release fixes that.
            //
            // The sweep stamps `ended_at = now` on exactly the rows it touches,
            // so bracketing it by wall clock identifies that set without a
            // second scan on the overwhelmingly common clean-start path.
            let orphan_sweep_from_ms = crate::db::now_ms();
            let orphaned_session_count = match db.recover_orphaned_meetings_after_unclean_shutdown()
            {
                Ok(0) => 0,
                Ok(n) => {
                    log::info!(
                        "marked {n} session(s) as interrupted after unclean shutdown (were stuck as recording)"
                    );
                    n
                }
                Err(e) => {
                    log::warn!("recover orphaned meetings: {e}");
                    0
                }
            };

            match recording_cleanup::purge_expired_trash(&db) {
                Ok(0) => {}
                Ok(n) => log::info!("permanently removed {n} trashed session(s) past the 30-day retention"),
                Err(e) => log::warn!("purge expired trash: {e}"),
            }

            // LUM-0148: seal plaintext meeting audio left on disk. Two sources,
            // both world-readable at the process umask until now:
            //   - a crash before finalize leaves the session `.wav` unencrypted;
            //   - every playback and batch-STT run leaves a *fully decrypted*
            //     copy in `~/.lumen/tmp` that older builds did not remove.
            //
            // Deliberately synchronous and deliberately here: `setup` completes
            // before Tauri dispatches any IPC, so no recording or playback this
            // process will ever start can be in flight while it runs. That
            // ordering is what makes it safe to touch files that are otherwise
            // indistinguishable from a live recording. See
            // `crypto::sweep_plaintext_at_startup` for what it will and will not
            // delete — in short, it never removes a copy it cannot prove is
            // redundant.
            //
            // Ordered after `purge_expired_trash` so a meeting the user deleted
            // has already lost its ciphertext, and its stale decrypted copies
            // are correctly seen as unprovable and retained rather than silently
            // reaped as part of someone else's cleanup.
            crate::crypto::sweep_plaintext_at_startup(
                &crate::ipc::settings::resolved_recordings_directory(),
                &crate::runtime_paths::lumen_data_dir().join("tmp"),
            );

            if let Err(e) = playback_http::init() {
                log::warn!("playback HTTP server failed to start: {e}");
            }

            let db = Arc::new(db);
            crate::sync::push_tick::hydrate_last_successful_sync_from_db(db.as_ref());

            if crate::sync::supabase_auth::is_supabase_env_configured()
                && cloud_library_sync_enabled(isolated_debug_replay)
            {
                match tauri::async_runtime::block_on(
                    crate::sync::supabase_auth::restore_session_from_disk(),
                ) {
                    Ok(()) => {
                        if let Some(uid) = crate::sync::supabase_auth::session_user_id() {
                            if let Err(e) = db.stamp_cloud_actor_user_id_if_missing(&uid) {
                                log::warn!("stamp local user_id after session restore: {e}");
                            }
                            if let Err(e) =
                                crate::ipc::settings::hydrate_cloud_identity_from_user_prefs(&db, &uid)
                            {
                                log::warn!("hydrate cloud profile after session restore: {e}");
                            }
                            if let Err(e) =
                                crate::ipc::settings::queue_user_preferences_for_cloud_sync(&db)
                            {
                                log::warn!("queue preferences after session restore: {e}");
                            }
                        }
                        crate::cloud::usage::try_flush_pending();
                    }
                    Err(e) => log::warn!("Supabase session restore failed: {e}"),
                }
                // Retry usage flush periodically when offline at recording stop.
                std::thread::spawn(|| {
                    loop {
                        std::thread::sleep(std::time::Duration::from_secs(60));
                        crate::cloud::usage::try_flush_pending();
                    }
                });
                // Proactively refresh Supabase JWTs before they hard-expire so cloud features
                // keep working without blocking UI IPC on refresh.
                tauri::async_runtime::spawn(async move {
                    let mut interval = tokio::time::interval(std::time::Duration::from_secs(90));
                    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        interval.tick().await;
                        crate::sync::supabase_auth::spawn_proactive_token_refresh();
                    }
                });
            }

            // LUM-0144: release the server-side live-session slot each orphaned
            // meeting still holds. Deliberately placed AFTER the Supabase session
            // restore above — `close_session` needs a bearer token, and at the
            // point of the local sweep there is none yet, so a release there
            // would silently no-op. Fully detached and best-effort: startup never
            // waits on it, an offline launch just leaves the 120 s TTL as the
            // backstop, and only ids the local sweep just marked `interrupted`
            // are released (never a session that might still be alive elsewhere).
            if orphaned_session_count > 0 && crate::cloud::api_client::is_managed_mode() {
                let db_for_release = db.clone();
                std::thread::Builder::new()
                    .name("lumen-orphan-session-release".into())
                    .spawn(move || {
                        let swept: Vec<String> = match db_for_release.list_meetings() {
                            Ok(rows) => rows
                                .into_iter()
                                .filter(|m| {
                                    m.status == "interrupted"
                                        && m.ended_at.is_some_and(|t| t >= orphan_sweep_from_ms)
                                })
                                .map(|m| m.id)
                                .collect(),
                            Err(e) => {
                                log::warn!("[cloud] orphan live-session release: {e}");
                                return;
                            }
                        };
                        if swept.is_empty() {
                            return;
                        }
                        log::info!(
                            "[cloud] releasing {} orphaned live-session slot(s) after unclean shutdown",
                            swept.len()
                        );
                        for meeting_id in swept {
                            crate::cloud::api_client::close_session(&meeting_id);
                        }
                    })
                    .map(|_| ())
                    .unwrap_or_else(|e| {
                        log::warn!("[cloud] failed to spawn orphan live-session release: {e}");
                    });
            }

            if cloud_library_sync_enabled(isolated_debug_replay) {
                crate::sync::push_tick::spawn_background_worker(db.clone());
                // LUM-0086: best-effort remote tombstone purge. No-op unless
                // `LUMEN_SYNC_TOMBSTONE_PURGE` is set; detached so it never delays
                // launch. Runs after the local 30-day Trash purge above has enqueued
                // any freshly-tombstoned remote rows.
                crate::sync::turso::try_purge_remote_tombstones_best_effort();
            } else {
                log::info!(
                    "[lumen] debug live replay: cloud library sync disabled; control-plane entitlement and usage remain enabled"
                );
            }
            app.manage(db.clone());
            let personal_backup = Arc::new(personal_backup::PersonalBackup::new(
                crate::runtime_paths::lumen_data_dir(),
                crate::ipc::settings::resolved_recordings_directory,
            ));
            if !isolated_debug_replay {
                personal_backup.clone().spawn(db.clone());
            }
            app.manage(personal_backup);

            // LUM-0176 — install the real application menu. Until this line the
            // app shipped Tauri's stock default, which carries no application
            // command at all: there was no discoverable keyboard route to Stop
            // Recording, and `useKeyboardShortcuts` is mounted only in the main
            // webview so it was dead in the Pulse window the user actually looks
            // at while recording. A menu bar is also a first-class VoiceOver
            // surface. Failure is logged and non-fatal: an app with no menu is
            // degraded, but an app that refuses to boot is worse.
            match crate::app_menu::build(app.handle()) {
                Ok(menu) => {
                    if let Err(e) = app.set_menu(menu) {
                        log::error!("failed to install application menu: {e}");
                    } else {
                        app.on_menu_event(crate::app_menu::handle_event);
                    }
                }
                Err(e) => log::error!("failed to build application menu: {e}"),
            }

            crate::ipc::settings::register_settings_sync_emitter(app.handle().clone());
            crate::sync::register_cloud_sync_emitter(app.handle().clone());
            crate::cloud::usage::register_usage_emitter(app.handle().clone());
            crate::speaker_engine::embedding_worker::register_speaker_event_emitter(
                app.handle().clone(),
            );

            if crate::sync::supabase_auth::is_supabase_env_configured()
                && crate::sync::supabase_auth::session_user_id().is_some()
            {
                tauri::async_runtime::spawn(async move {
                    if crate::sync::supabase_auth::ensure_fresh_access_token()
                        .await
                        .is_err()
                    {
                        return;
                    }
                    match tokio::task::spawn_blocking(|| {
                        crate::cloud::api_client::fetch_entitlements()
                    })
                    .await
                    {
                        Ok(Ok(_)) => crate::cloud::usage::notify_usage_display_changed(),
                        Ok(Err(e)) => log::debug!("[lumen] startup entitlement refresh: {e}"),
                        Err(e) => log::debug!("[lumen] startup entitlement refresh join: {e}"),
                    }
                });
            }

            if crate::sync::supabase_auth::is_supabase_env_configured() {
                crate::ipc::supabase_auth::emit_supabase_auth_changed(app.handle());
                if crate::sync::supabase_auth::session_user_id().is_some()
                    && cloud_library_sync_enabled(isolated_debug_replay)
                {
                    crate::sync::notifier::pulse_local_change();
                }
            }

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
                            return;
                        }
                        api.prevent_close();
                        // Hide immediately so quit feels instant; upload continues off-thread.
                        if let Some(w) = app_handle_for_exit.get_webview_window("main") {
                            let _ = w.hide();
                        }
                        let db_for_flush = db_flush.clone();
                        let app_exit = app_handle_for_exit.clone();
                        std::thread::Builder::new()
                            .name("lumen-shutdown-flush".into())
                            .spawn(move || {
                                let rt = tokio::runtime::Builder::new_current_thread()
                                    .enable_all()
                                    .build()
                                    .expect("shutdown flush runtime");
                                rt.block_on(crate::sync::push_tick::flush_with_deadline(
                                    db_for_flush,
                                    std::time::Duration::from_secs(3),
                                ));
                                app_exit.exit(0);
                            })
                            .ok();
                    }
                });
            }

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

            // LUM-0286 — debug-only: drive one record -> stop cycle with no GUI,
            // so the post-stop speaker pass can be verified in the real binary
            // without a macOS Accessibility grant. Inert unless the full replay
            // tuple, a fixture microphone AND LUMEN_TEST_DRIVE_MS are all set;
            // not compiled into a release build at all. Placed last so every
            // managed state it needs — including the database at :506 — exists.
            #[cfg(debug_assertions)]
            dev_replay_drive::arm(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc::towline::towline_connection,
            ipc::towline::towline_connect,
            ipc::towline::towline_disconnect,
            ipc::towline::towline_transfers,
            ipc::towline::towline_send_action,
            ipc::towline::towline_retry_transfer,
            ipc::towline::towline_refresh_transfer,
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
            list_unresolved_sync_conflicts,
            reconcile_local_library_cloud_push,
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
            get_acoustic_diagnostics,
            mute_audio,
            is_recording_muted,
            check_screen_recording_permission,
            request_screen_recording_permission,
            // pulse window
            open_pulse_window,
            resize_pulse_window,
            hide_pulse_window,
            minimize_pulse_window,
            set_pulse_always_on_top,
            is_pulse_always_on_top,
            is_pulse_window_hidden,
            focus_main_window,
            open_cloud_sync_settings,
            // transcription
            start_transcription,
            stop_transcription,
            get_active_transcription_backend,
            get_live_captions_block,
            get_transcript_segments,
            get_transcript_segments_since,
            crate::ipc::calendar::list_todays_events,
            crate::ipc::calendar::get_calendar_url,
            crate::ipc::calendar::set_calendar_url,
            crate::ipc::calendar::set_meeting_attendees,
            crate::ipc::calendar::meeting_attendees,
            crate::ipc::organisation::list_folders,
            crate::ipc::organisation::create_folder,
            crate::ipc::organisation::delete_folder,
            crate::ipc::organisation::set_meeting_folder,
            crate::ipc::organisation::list_tags,
            crate::ipc::organisation::create_tag,
            crate::ipc::organisation::delete_tag,
            crate::ipc::organisation::tags_for_meeting,
            crate::ipc::organisation::tag_meeting,
            crate::ipc::organisation::untag_meeting,
            crate::ipc::vocabulary::get_custom_vocabulary,
            crate::ipc::vocabulary::save_custom_vocabulary,
            crate::ipc::vocabulary::add_custom_vocabulary_term,
            open_overlay_window,
            show_overlay_window,
            close_overlay_window,
            // settings
            get_settings,
            get_settings_boot,
            save_settings,
            get_supabase_auth_status,
            cloud_get_status,
            cloud_refresh_platform,
            cloud_claim_trial,
            cloud_flush_usage_outbox,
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
            search_meetings_page,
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
            // AI assistant chat (brief 0020)
            ai_models::list_personal_ai_models,
            chatgpt_plan::list_chatgpt_plan_models,
            chatgpt_plan::ipc::get_chatgpt_plan_status,
            chatgpt_plan::ipc::start_chatgpt_plan_sign_in,
            chatgpt_plan::ipc::cancel_chatgpt_plan_sign_in,
            chatgpt_plan::ipc::select_chatgpt_plan_account,
            chatgpt_plan::ipc::disconnect_chatgpt_plan_account,
            personal_chat::send_personal_chat,
            personal_chat::cancel_personal_chat,
            list_chat_messages,
            send_chat_message,
            ask_across_meetings,
            cancel_chat_response,
            clear_chat_messages,
            // export (brief 0021)
            export_transcript,
            export_clip,
            export_audio,
            personal_backup::get_personal_backup_status,
            personal_backup::get_personal_backup_storage,
            personal_backup::preview_personal_backup_cleanup,
            personal_backup::cleanup_personal_backups,
            personal_backup::set_personal_backup_config,
            personal_backup::run_personal_backup,
            personal_backup::export_personal_recording,
            personal_backup::preview_personal_backup,
            personal_backup::restore_personal_backup,
            personal_backup::open_personal_backup_folder,
            ipc::voiceprint_sync::get_voiceprint_sync_state,
            ipc::voiceprint_sync::enable_voiceprint_sync,
            ipc::voiceprint_sync::disable_voiceprint_sync,
            ipc::voiceprint_sync::set_voiceprint_recovery_passphrase,
            ipc::voiceprint_sync::restore_voiceprint_dek,
            ipc::transcript_backup::get_transcript_backup_state,
            ipc::transcript_backup::set_transcript_recovery_passphrase,
            ipc::transcript_backup::restore_transcript_key,
            ipc::transcript_backup::reset_transcript_key,
            export_summary,
            // pipeline — speaker IPC v2 (brief 0024)
            speaker_rename,
            speaker_merge,
            speaker_assign_voice,
            speaker_correct_lines,
            edit_transcript_line_text,
            speakers_list,
            generate_summary,
            run_meeting_followup,
            meeting_recovery_status,
            retranscribe_meeting,
            rederive_speakers,
            rederive_speakers_cancel,
            rederive_speakers_status,
            update_summary_section,
            sync_summary_document,
            get_summary,
            list_summary_versions,
            restore_summary_version,
            list_voice_library_profiles,
            list_voice_library_profiles_for_meeting,
            get_voice_profile_sessions,
            delete_voice_profile,
            wipe_all_voice_data,
            get_voice_profile_speakers,
            unlink_speaker_from_voice_profile,
            merge_voice_profiles,
            rename_voice_profile,
        get_meeting_playback_path,
        get_speaker_snippet,
        read_playback_wav,
        playback_http::register_playback_media_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod replay_isolation_tests {
    use super::cloud_library_sync_enabled;

    #[test]
    fn isolated_replay_never_starts_cloud_library_sync() {
        assert!(!cloud_library_sync_enabled(true));
        assert!(cloud_library_sync_enabled(false));
    }
}
