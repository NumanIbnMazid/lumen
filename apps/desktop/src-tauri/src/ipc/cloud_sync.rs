//! Cloud sync IPC commands.
//!
//! `trigger_cloud_sync_now` — manual catch-up button (Settings → Cloud sync). Runs one
//! [`crate::sync::push_tick::run_cloud_sync_tick`] inline.
//!
//! `get_sync_status_summary` — high-level snapshot used by every steady-state UI poll. Does
//! **not** scan `sync_state` so the sidebar / settings panel can refresh every second without
//! contending with the live recording write path on the global SQLite mutex.

use std::sync::Arc;

use tauri::State;

use crate::db::DbHandle;
use crate::sync::{push_tick, supabase_auth, SyncStatusSummary, SyncUserStatus};

/// Runs one full sync tick immediately (Turso ping, push, pull). Safe when offline — ping fails
/// quickly and queue state is unchanged.
#[tauri::command]
pub async fn trigger_cloud_sync_now(db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    crate::sync::push_tick::run_cloud_sync_tick(db.inner()).await;
    Ok(())
}

/// User-facing sync state for the sidebar / settings panel. Cheap to poll: counts come from
/// fast indexed queries on `sync_state` and the rest is in-memory state from the worker.
#[tauri::command]
pub fn get_sync_status_summary(db: State<'_, Arc<DbHandle>>) -> Result<SyncStatusSummary, String> {
    let url_configured = std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    if !url_configured {
        return Ok(SyncStatusSummary {
            status: SyncUserStatus::Disabled,
            pending_changes: 0,
            last_synced_at_unix_ms: None,
            signed_in: false,
            user_email: None,
            message: None,
            recent_push_error: None,
        });
    }

    let supabase_env = supabase_auth::is_supabase_env_configured();
    let auth = supabase_auth::auth_status().ok();
    let signed_in = auth.as_ref().map(|a| a.signed_in).unwrap_or(false);
    let user_email = auth.as_ref().and_then(|a| a.user_email.clone());

    // Auth gate: a build with Supabase enabled treats "signed out" as the headline state, since
    // pushes scoped by `user_id` won't work anyway. Installs that pin a Turso platform token
    // without Supabase fall through to the connectivity branches below.
    if supabase_env && !signed_in {
        return Ok(SyncStatusSummary {
            status: SyncUserStatus::SignedOut,
            pending_changes: 0,
            last_synced_at_unix_ms: None,
            signed_in: false,
            user_email: None,
            message: Some("Sign in to back up your sessions to the cloud.".to_string()),
            recent_push_error: None,
        });
    }

    let pending = db
        .sync_pending_count()
        .map_err(|e| format!("sync pending count: {e}"))?;
    let recent_push_error = db.sync_recent_push_error().unwrap_or(None);
    let last_synced_at_unix_ms = push_tick::last_successful_sync_at_unix_ms();

    let tick_active = push_tick::cloud_sync_tick_active();
    let ping = push_tick::last_remote_ping_succeeded();
    let last_diag = push_tick::last_turso_ping_diagnostic();

    let status = if tick_active {
        SyncUserStatus::Syncing
    } else if ping == Some(false) {
        SyncUserStatus::Offline
    } else if pending > 0 {
        SyncUserStatus::Pending
    } else if last_synced_at_unix_ms.is_some() {
        SyncUserStatus::Synced
    } else {
        // No outstanding writes and no successful round-trip yet (cold start, before the first
        // tick lands). Treat as Pending so the UI doesn't promise "Synced" before any cloud
        // confirmation. The first successful tick promotes us to Synced.
        SyncUserStatus::Pending
    };

    // Pick the most actionable line for the user:
    //  - Offline: explain the network state.
    //  - Pending with a recent per-row error: surface it so they can fix the underlying cause
    //    instead of staring at a stuck counter.
    //  - Pending with a worker-level diagnostic (e.g. missing bearer): show that.
    //  - Cold start before first round-trip: friendly "Connecting".
    let message = match status {
        SyncUserStatus::Offline => Some(
            "Cloud database did not respond. Lumen will retry automatically when you're back online."
                .to_string(),
        ),
        SyncUserStatus::Pending if recent_push_error.is_some() => recent_push_error.clone(),
        SyncUserStatus::Pending if last_diag.is_some() => last_diag,
        SyncUserStatus::Pending if last_synced_at_unix_ms.is_none() => {
            Some("Connecting to the cloud…".to_string())
        }
        _ => None,
    };

    Ok(SyncStatusSummary {
        status,
        pending_changes: pending,
        last_synced_at_unix_ms,
        signed_in,
        user_email,
        message,
        recent_push_error,
    })
}
