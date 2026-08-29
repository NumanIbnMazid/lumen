//! Cloud sync IPC commands.

use std::sync::{Arc, OnceLock, RwLock};

use tauri::State;

use crate::db::DbHandle;
use crate::sync::{
    push_tick, supabase_auth, AuthHealth, MeetingConflictRow, QueueHealth, RemoteHealth,
    SyncStatusSummary, SyncUserStatus,
};

static CLOUD_SYNC_CONFIG: OnceLock<RwLock<bool>> = OnceLock::new();

fn cloud_sync_config() -> &'static RwLock<bool> {
    CLOUD_SYNC_CONFIG.get_or_init(|| RwLock::new(read_cloud_sync_url_from_env()))
}

fn read_cloud_sync_url_from_env() -> bool {
    std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

pub fn init_cloud_sync_config_cache() {
    let lock = cloud_sync_config();
    if let Ok(mut g) = lock.write() {
        *g = read_cloud_sync_url_from_env();
    }
}

#[allow(dead_code)]
pub fn reload_cloud_sync_config() {
    init_cloud_sync_config_cache();
}

pub fn cloud_sync_url_configured() -> bool {
    cloud_sync_config()
        .read()
        .map(|g| *g)
        .unwrap_or_else(|_| read_cloud_sync_url_from_env())
}

fn build_status_summary(db: &DbHandle, url_configured: bool) -> Result<SyncStatusSummary, String> {
    // The labelled-audio replay harness deliberately uses an isolated local DB
    // and disables all remote pushes/pulls. Its setup and usage rows can still
    // exist in that DB, so reporting their raw outbox count as "N changes
    // waiting to sync" is both alarming and false. Present replay as disabled
    // before inspecting the queue; normal installations never take this path.
    if supabase_auth::isolated_debug_replay_active() {
        return Ok(SyncStatusSummary {
            status: SyncUserStatus::Disabled,
            auth_health: AuthHealth::Disabled,
            remote_health: RemoteHealth::Disabled,
            queue_health: QueueHealth::Clean,
            pending_changes: 0,
            last_synced_at_unix_ms: None,
            last_pushed_at_unix_ms: None,
            last_pulled_at_unix_ms: None,
            signed_in: false,
            user_email: None,
            message: Some(
                "Live-test replay is isolated; cloud sync is disabled to protect your library."
                    .to_string(),
            ),
            recent_push_error: None,
            recent_push_failures: vec![],
            conflict_count: 0,
            cloud_sync_paused: false,
        });
    }

    if !url_configured {
        return Ok(SyncStatusSummary {
            status: SyncUserStatus::Disabled,
            auth_health: AuthHealth::Disabled,
            remote_health: RemoteHealth::Disabled,
            queue_health: QueueHealth::Clean,
            pending_changes: 0,
            last_synced_at_unix_ms: None,
            last_pushed_at_unix_ms: None,
            last_pulled_at_unix_ms: None,
            signed_in: false,
            user_email: None,
            message: None,
            recent_push_error: None,
            recent_push_failures: vec![],
            conflict_count: 0,
            cloud_sync_paused: false,
        });
    }

    let settings = crate::ipc::settings::load_settings_from_disk();
    let cloud_sync_paused = settings.cloud_sync_paused;
    let supabase_env = supabase_auth::is_supabase_env_configured();
    let auth = supabase_auth::auth_status().ok();
    let signed_in = auth.as_ref().map(|a| a.signed_in).unwrap_or(false);
    let user_email = auth.as_ref().and_then(|a| a.user_email.clone());

    let auth_health = if !supabase_env {
        AuthHealth::Disabled
    } else if signed_in {
        AuthHealth::SignedIn
    } else if supabase_auth::has_persisted_refresh_token() {
        AuthHealth::RefreshFailing
    } else {
        AuthHealth::SignedOut
    };

    if supabase_env && !signed_in {
        let message = if auth_health == AuthHealth::RefreshFailing {
            Some("Could not refresh your cloud session. Sign in again to resume sync.".to_string())
        } else {
            Some("Sign in to back up your sessions to the cloud.".to_string())
        };
        return Ok(SyncStatusSummary {
            status: SyncUserStatus::SignedOut,
            auth_health,
            remote_health: RemoteHealth::Reachable,
            queue_health: QueueHealth::Clean,
            pending_changes: 0,
            last_synced_at_unix_ms: None,
            last_pushed_at_unix_ms: None,
            last_pulled_at_unix_ms: None,
            signed_in: false,
            user_email: None,
            message,
            recent_push_error: None,
            recent_push_failures: vec![],
            conflict_count: 0,
            cloud_sync_paused,
        });
    }

    let pending = match db.sync_pending_count() {
        Ok(n) => n,
        Err(e) => {
            log::warn!("sync pending count: {e}");
            return Ok(SyncStatusSummary {
                status: SyncUserStatus::Unavailable,
                auth_health,
                remote_health: RemoteHealth::Reachable,
                queue_health: QueueHealth::ErrorReadingQueue,
                pending_changes: 0,
                last_synced_at_unix_ms: None,
                last_pushed_at_unix_ms: None,
                last_pulled_at_unix_ms: None,
                signed_in,
                user_email,
                message: Some(
                    "Could not read the sync queue. Restart Lumen if this persists.".to_string(),
                ),
                recent_push_error: None,
                recent_push_failures: vec![],
                conflict_count: 0,
                cloud_sync_paused,
            });
        }
    };
    let recent_push_error = db
        .sync_recent_push_error()
        .map_err(|e| format!("Could not read sync diagnostics: {e}"))?;
    let recent_push_failures = db.sync_recent_push_failures(10).unwrap_or_default();
    let conflict_count = db.sync_unresolved_conflict_count().unwrap_or(0);
    let last_synced_at_unix_ms = push_tick::last_successful_sync_at_unix_ms();
    let last_pulled_at_unix_ms = push_tick::last_pulled_at_unix_ms();
    let last_pushed_at_unix_ms = last_synced_at_unix_ms;

    let tick_active = push_tick::cloud_sync_tick_active();
    let ping = push_tick::last_remote_ping_succeeded();
    let last_diag = push_tick::last_turso_ping_diagnostic();

    let remote_health = if ping == Some(false) {
        RemoteHealth::PingFailed
    } else {
        RemoteHealth::Reachable
    };

    let queue_health = if conflict_count > 0 {
        QueueHealth::Conflict
    } else if pending > 0 {
        QueueHealth::Pending
    } else {
        QueueHealth::Clean
    };

    let status = if cloud_sync_paused {
        SyncUserStatus::Pending
    } else if conflict_count > 0 {
        SyncUserStatus::Conflict
    } else if tick_active {
        SyncUserStatus::Syncing
    } else if ping == Some(false) {
        SyncUserStatus::Offline
    } else if pending > 0 {
        SyncUserStatus::Pending
    } else {
        // Local-first: an empty queue means everything is saved on-device. Cloud
        // catch-up is best-effort and must not block the UI in a perpetual
        // "connecting" state when the worker has not yet completed its first tick.
        SyncUserStatus::Synced
    };

    let message = match status {
        SyncUserStatus::Offline => Some(
            "Cloud database did not respond. Lumen will retry automatically when you're back online."
                .to_string(),
        ),
        SyncUserStatus::Conflict => Some(
            "Some sessions have conflicting edits that need your review.".to_string(),
        ),
        SyncUserStatus::Syncing if last_synced_at_unix_ms.is_none() => {
            Some("Connecting to the cloud…".to_string())
        }
        SyncUserStatus::Pending if recent_push_error.is_some() => recent_push_error.clone(),
        SyncUserStatus::Pending if pending > 0 && last_diag.is_some() => last_diag,
        _ => None,
    };

    Ok(SyncStatusSummary {
        status,
        auth_health,
        remote_health,
        queue_health,
        pending_changes: pending,
        last_synced_at_unix_ms,
        last_pushed_at_unix_ms,
        last_pulled_at_unix_ms,
        signed_in,
        user_email,
        message,
        recent_push_error,
        recent_push_failures,
        conflict_count,
        cloud_sync_paused,
    })
}

#[tauri::command]
pub async fn trigger_cloud_sync_now(db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    if push_tick::cloud_sync_tick_active() {
        return Err("Sync already running".to_string());
    }
    match push_tick::run_cloud_sync_tick_bounded(db.inner()).await {
        push_tick::SyncTickOutcome::Clean => Ok(()),
        push_tick::SyncTickOutcome::Paused => Ok(()),
        push_tick::SyncTickOutcome::NeedsRetry => {
            Err("Sync did not complete; Lumen will retry automatically.".to_string())
        }
    }
}

#[tauri::command]
pub async fn get_sync_status_summary(
    db: State<'_, Arc<DbHandle>>,
) -> Result<SyncStatusSummary, String> {
    let db = db.inner().clone();
    let url_configured = cloud_sync_url_configured();
    tokio::task::spawn_blocking(move || build_status_summary(&db, url_configured))
        .await
        .map_err(|e| format!("sync status task: {e}"))?
}

#[tauri::command]
pub fn get_sync_pause_state() -> bool {
    crate::ipc::settings::load_settings_from_disk().cloud_sync_paused
}

#[tauri::command]
pub async fn set_sync_pause_state(
    app_handle: tauri::AppHandle,
    db: State<'_, Arc<DbHandle>>,
    paused: bool,
) -> Result<crate::ipc::settings::Settings, String> {
    let db = db.inner().clone();
    let app = app_handle.clone();
    tokio::task::spawn_blocking(move || {
        let mut settings = crate::ipc::settings::get_settings_with_db(&db);
        settings.cloud_sync_paused = paused;
        crate::ipc::settings::save_settings_inner(&app, &db, settings)
    })
    .await
    .map_err(|e| format!("set sync pause: {e}"))?
}

#[tauri::command]
pub fn retry_sync_row(
    db: State<'_, Arc<DbHandle>>,
    table_name: String,
    row_id: String,
) -> Result<(), String> {
    db.retry_sync_row(&table_name, &row_id)
        .map_err(|e| format!("retry sync row: {e}"))
}

#[tauri::command]
pub fn list_meeting_conflicts(
    db: State<'_, Arc<DbHandle>>,
    meeting_id: String,
) -> Result<Vec<MeetingConflictRow>, String> {
    db.list_meeting_conflicts(&meeting_id)
        .map_err(|e| format!("list conflicts: {e}"))
}

#[tauri::command]
pub fn list_unresolved_sync_conflicts(
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::sync::UnresolvedSyncConflictRow>, String> {
    db.list_unresolved_sync_conflicts()
        .map_err(|e| format!("list unresolved conflicts: {e}"))
}

#[tauri::command]
pub fn resolve_meeting_conflict(
    db: State<'_, Arc<DbHandle>>,
    conflict_id: i64,
    resolution: String,
) -> Result<(), String> {
    db.resolve_meeting_conflict(conflict_id, &resolution)
        .map_err(|e| format!("resolve conflict: {e}"))
}

#[tauri::command]
pub fn reconcile_local_library_cloud_push(db: State<'_, Arc<DbHandle>>) -> Result<usize, String> {
    db.reconcile_local_library_cloud_push_queue()
        .map_err(|e| format!("reconcile cloud push queue: {e}"))
}

#[cfg(test)]
mod tests {
    // LUM-0023 (owner-commissioned): hermetic coverage for the sync-status
    // command layer.
    //
    // This module used to claim it was env-free and so "can never contribute to
    // the documented parallel-run flake class". That was not true, and it was
    // the flake: `build_status_summary` reaches `isolated_debug_replay_active()`,
    // which reads four env vars, so while another module's test had them set
    // the summary came back as the replay message rather than `None`. Measured
    // at one to three failures per full run, each passing in isolation.
    //
    // Reading env is enough to need the lock. Holding it here is what makes the
    // claim above finally true.
    use super::build_status_summary;
    use crate::db::DbHandle;
    use crate::sync::{AuthHealth, QueueHealth, RemoteHealth, SyncUserStatus};

    #[test]
    fn unconfigured_url_reports_fully_disabled_and_calm() {
        let _env = crate::sync_util::test_env_lock();
        let db = DbHandle::open_in_memory().expect("db");
        let summary = build_status_summary(&db, false).expect("summary");
        assert_eq!(summary.status, SyncUserStatus::Disabled);
        assert_eq!(summary.auth_health, AuthHealth::Disabled);
        assert_eq!(summary.remote_health, RemoteHealth::Disabled);
        assert_eq!(summary.queue_health, QueueHealth::Clean);
        assert_eq!(summary.pending_changes, 0);
        assert_eq!(summary.conflict_count, 0);
        assert!(!summary.signed_in);
        // No scary copy for a deliberately-unconfigured install.
        assert!(summary.message.is_none());
        assert!(summary.recent_push_failures.is_empty());
    }
}
