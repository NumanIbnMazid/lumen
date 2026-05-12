//! Background push tick (brief 0014).
//!
//! When `LUMEN_CLOUD_SYNC_URL` is non-empty, a Tokio interval task runs every
//! two minutes. If `LUMEN_CLOUD_SYNC_AUTH_TOKEN` is also set, the tick pings the
//! remote libSQL endpoint. Actual row push/pull is still TODO.

use std::{
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    time::Duration,
};

use tokio::time::MissedTickBehavior;

const PING_UNKNOWN: u8 = 0;
const PING_OK: u8 = 1;
const PING_FAIL: u8 = 2;

static LAST_REMOTE_PING_OUTCOME: AtomicU8 = AtomicU8::new(PING_UNKNOWN);
static LOGGED_PING_OK_ONCE: AtomicBool = AtomicBool::new(false);
static WARNED_MISSING_AUTH_TOKEN: AtomicBool = AtomicBool::new(false);

/// Latest Turso ping outcome for diagnostics (`None` if ping never ran with full credentials).
pub fn last_remote_ping_succeeded() -> Option<bool> {
    match LAST_REMOTE_PING_OUTCOME.load(Ordering::SeqCst) {
        PING_OK => Some(true),
        PING_FAIL => Some(false),
        _ => None,
    }
}

fn record_remote_ping_outcome(ok: bool) {
    LAST_REMOTE_PING_OUTCOME.store(if ok { PING_OK } else { PING_FAIL }, Ordering::SeqCst);
}

/// Non-empty `LUMEN_CLOUD_SYNC_URL` opts into the background sync loop.
pub fn should_spawn_background_worker() -> bool {
    std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// URL set without auth token — used for diagnostics only.
pub fn cloud_sync_url_configured_without_token() -> bool {
    let url_ok = std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !url_ok {
        return false;
    }
    std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN")
        .map(|s| s.trim().is_empty())
        .unwrap_or(true)
}

/// Runs one interval tick: optional Turso ping, then any synchronous DB work.
pub async fn run_cloud_sync_tick(db: &std::sync::Arc<crate::db::DbHandle>) {
    match super::turso::remote_credentials() {
        Some((url, token)) => match super::turso::ping_remote(&url, &token).await {
            Ok(()) => {
                record_remote_ping_outcome(true);
                if !LOGGED_PING_OK_ONCE.swap(true, Ordering::SeqCst) {
                    log::info!("Turso / libSQL remote database responded to ping");
                }
            }
            Err(e) => {
                record_remote_ping_outcome(false);
                log::warn!("Turso ping failed: {e}");
            }
        },
        None => {
            if cloud_sync_url_configured_without_token()
                && !WARNED_MISSING_AUTH_TOKEN.swap(true, Ordering::SeqCst)
            {
                log::warn!(
                    "LUMEN_CLOUD_SYNC_URL is set but LUMEN_CLOUD_SYNC_AUTH_TOKEN is empty; set the token to verify Turso connectivity."
                );
            }
        }
    }

    let db2 = db.clone();
    match tokio::task::spawn_blocking(move || run_cloud_sync_push_tick_blocking(&db2)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => log::warn!("cloud sync tick (local db): {e}"),
        Err(e) => log::warn!("cloud sync tick join error: {e}"),
    }
}

/// Placeholder for future claim / upsert / mark-clean work on the blocking pool.
pub fn run_cloud_sync_push_tick_blocking(
    _db: &crate::db::DbHandle,
) -> Result<(), crate::db::DbError> {
    Ok(())
}

/// Spawns a low-frequency interval task. Call from `main` setup after `DbHandle` is ready.
pub fn spawn_background_worker(db: std::sync::Arc<crate::db::DbHandle>) {
    if !should_spawn_background_worker() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(120));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            run_cloud_sync_tick(&db).await;
        }
    });
}
