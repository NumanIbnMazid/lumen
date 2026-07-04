//! IPC for cloud entitlements, managed config, and usage flush.

use crate::cloud::{
    api_client,
    types::{CloudStatusPayload, TrialClaimPayload},
};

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
pub async fn cloud_claim_trial(device_fingerprint: String) -> Result<TrialClaimPayload, String> {
    tokio::task::spawn_blocking(move || {
        let result = api_client::claim_trial(&device_fingerprint)?;
        if result.ok
            || matches!(
                result.reason.as_deref(),
                Some("already_claimed" | "has_subscription")
            )
        {
            let _ = api_client::refresh_platform_cache();
        }
        Ok::<TrialClaimPayload, String>(result)
    })
    .await
    .map_err(|e| format!("trial claim join: {e}"))?
}

#[tauri::command]
pub async fn cloud_flush_usage_outbox() -> Result<usize, String> {
    tokio::task::spawn_blocking(crate::cloud::usage::flush_outbox)
        .await
        .map_err(|e| format!("usage flush join: {e}"))?
}
