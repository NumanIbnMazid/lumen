use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

use crate::db::DbHandle;
use crate::sync::push_tick;
use crate::sync::SyncQueueSnapshot;

/// Turso / libSQL connectivity hints for support (no secrets).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncDiagnostics {
    pub url_configured: bool,
    pub auth_token_configured: bool,
    /// Non-empty when `LUMEN_CLOUD_SYNC_USER_ID` is set (pull cursor + remote row filter).
    pub actor_user_id_configured: bool,
    /// `None` until a ping has been attempted with both URL and token (e.g. background tick).
    pub last_remote_ping_succeeded: Option<bool>,
}

/// Snapshot for bug reports and support (paths are OS-standard per Tauri).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticInfo {
    pub app_version: String,
    pub platform: String,
    pub arch: String,
    pub bundle_identifier: String,
    /// Resolved app log directory (contains rotated `lumen*.log` files when using plugin-log).
    pub log_directory: Option<String>,
    /// Typical active log file basename / hint for users opening the folder manually.
    pub primary_log_file_hint: Option<String>,
    /// Local `sync_state` queue (brief 0014); zeros until writes enqueue rows.
    pub sync_queue: SyncQueueSnapshot,
    pub cloud_sync: CloudSyncDiagnostics,
}

#[tauri::command]
pub fn get_diagnostic_info(
    app: AppHandle,
    db: State<'_, Arc<DbHandle>>,
) -> Result<DiagnosticInfo, String> {
    let log_directory = app
        .path()
        .app_log_dir()
        .ok()
        .map(|p| p.to_string_lossy().into_owned());

    let primary_log_file_hint = log_directory.as_ref().map(|dir| {
        let sep = if cfg!(windows) { '\\' } else { '/' };
        format!("{dir}{sep}lumen.log")
    });

    let sync_queue = db
        .sync_queue_snapshot()
        .map_err(|e| format!("sync queue snapshot: {e}"))?;

    let url_configured = std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let auth_token_configured = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let actor_user_id_configured = std::env::var("LUMEN_CLOUD_SYNC_USER_ID")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let cloud_sync = CloudSyncDiagnostics {
        url_configured,
        auth_token_configured,
        actor_user_id_configured,
        last_remote_ping_succeeded: push_tick::last_remote_ping_succeeded(),
    };

    Ok(DiagnosticInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        bundle_identifier: "app.lumen.desktop".to_string(),
        log_directory,
        primary_log_file_hint,
        sync_queue,
        cloud_sync,
    })
}

/// Opens `http:` / `https:` URLs in the system default browser (bug-report links).
#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Only http(s) URLs are allowed".to_string());
    }
    open::that(trimmed).map_err(|e| e.to_string())
}

/// Opens the OS file manager at the app log directory (Finder, Explorer, etc.).
#[tauri::command]
pub fn reveal_log_folder(app: AppHandle) -> Result<(), String> {
    let dir = app
        .path()
        .app_log_dir()
        .map_err(|e| format!("log directory: {e}"))?;
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("create log dir {}: {e}", dir.display());
    }
    open::that(&dir).map_err(|e| e.to_string())
}
