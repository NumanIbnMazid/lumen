//! Manual cloud sync trigger (e.g. when the network becomes available after offline use).

use std::sync::Arc;

use tauri::State;

use crate::db::DbHandle;

/// Runs one full sync tick immediately (Turso ping, push, pull). Safe when offline — ping fails
/// quickly and queue state is unchanged.
#[tauri::command]
pub async fn trigger_cloud_sync_now(db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    crate::sync::push_tick::run_cloud_sync_tick(db.inner()).await;
    Ok(())
}
