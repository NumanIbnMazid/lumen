//! IPC for cloud entitlements, managed config, and usage flush.

use crate::cloud::{api_client, types::CloudStatusPayload};

#[tauri::command]
pub fn cloud_get_status() -> CloudStatusPayload {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    api_client::build_status(now_ms)
}

#[tauri::command]
pub async fn cloud_refresh_platform() -> Result<CloudStatusPayload, String> {
    tokio::task::spawn_blocking(|| {
        api_client::refresh_platform_cache()?;
        let _ = crate::cloud::usage::flush_outbox();
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| format!("cloud refresh join: {e}"))??;
    Ok(cloud_get_status())
}

#[tauri::command]
pub async fn cloud_flush_usage_outbox() -> Result<usize, String> {
    tokio::task::spawn_blocking(crate::cloud::usage::flush_outbox)
        .await
        .map_err(|e| format!("usage flush join: {e}"))?
}
