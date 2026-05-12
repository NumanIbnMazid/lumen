//! Background push tick (brief 0014).
//!
//! When `LUMEN_CLOUD_SYNC_URL` is non-empty, a Tokio interval task is started
//! so the plumbing is in place before Turso/libSQL is wired. Until then the
//! tick is a no-op aside from a one-time warning log.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tokio::time::MissedTickBehavior;

static WARNED_TRANSPORT_STUB: AtomicBool = AtomicBool::new(false);

/// Non-empty `LUMEN_CLOUD_SYNC_URL` opts into the background sync loop.
pub fn should_spawn_background_worker() -> bool {
    std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// Runs one logical tick on the blocking pool. Today: log once if cloud URL is
/// set; later: claim rows, call Turso, then [`crate::db::DbHandle::sync_mark_in_flight_as_clean`]
/// or [`crate::db::DbHandle::sync_revert_in_flight_to_pending_push`].
pub fn run_cloud_sync_push_tick_blocking(
    _db: &crate::db::DbHandle,
) -> Result<(), crate::db::DbError> {
    if !should_spawn_background_worker() {
        return Ok(());
    }
    if !WARNED_TRANSPORT_STUB.swap(true, Ordering::SeqCst) {
        log::warn!(
            "LUMEN_CLOUD_SYNC_URL is set but Turso push is not implemented yet; the queue will not drain."
        );
    }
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
            let db2 = db.clone();
            match tokio::task::spawn_blocking(move || run_cloud_sync_push_tick_blocking(&db2)).await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("cloud sync tick: {e}"),
                Err(e) => log::warn!("cloud sync tick join error: {e}"),
            }
        }
    });
}
