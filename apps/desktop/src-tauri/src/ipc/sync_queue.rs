use std::sync::Arc;

use tauri::State;

use crate::db::DbHandle;
use crate::sync::SyncQueuePeekRow;

/// Returns up to `limit` `sync_state` rows (ordered with `pending_push` first) for debugging.
/// Capped at 500. Does not mutate the queue.
#[tauri::command]
pub fn peek_sync_queue(
    db: State<'_, Arc<DbHandle>>,
    limit: Option<u32>,
) -> Result<Vec<SyncQueuePeekRow>, String> {
    let dev = cfg!(debug_assertions)
        || std::env::var("LUMEN_DEV_DIAGNOSTICS")
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
    if !dev {
        return Err(
            "peek_sync_queue is only available in debug builds or when LUMEN_DEV_DIAGNOSTICS=1"
                .to_string(),
        );
    }
    let lim = limit.unwrap_or(50).min(500) as usize;
    db.sync_queue_peek(lim).map_err(|e| e.to_string())
}
