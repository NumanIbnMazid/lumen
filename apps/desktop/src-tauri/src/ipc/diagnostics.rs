use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

use crate::db::{active_blob_backend, DbHandle};
use crate::sync::push_tick;
use crate::sync::supabase_auth;
use crate::sync::SyncQueueSnapshot;

/// Turso / libSQL connectivity hints for support (no secrets).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncDiagnostics {
    pub url_configured: bool,
    /// True when Turso can obtain a bearer (admin-configured env token, valid Supabase access JWT,
    /// or persisted refresh token on disk).
    pub auth_token_configured: bool,
    /// Non-empty resolved [`crate::sync::cloud_sync_actor_user_id`] (Supabase session or
    /// `LUMEN_CLOUD_SYNC_USER_ID`).
    pub actor_user_id_configured: bool,
    /// `LUMEN_SUPABASE_URL` + `LUMEN_SUPABASE_ANON_KEY` (trimmed, non-empty).
    pub supabase_url_configured: bool,
    /// In-memory Supabase session present (may still be refreshing for Turso).
    pub supabase_signed_in: bool,
    /// `None` until a ping has been attempted with URL + bearer (e.g. background tick).
    pub last_remote_ping_succeeded: Option<bool>,
    /// `None` until a ping is attempted with URL + bearer; user-safe text when ping failed or bearer missing.
    pub last_turso_ping_diagnostic: Option<String>,
    /// True while a cloud sync tick (ping + push, pull) is running; `sync_state.in_flight` alone
    /// is often zero because claims finish quickly.
    pub sync_tick_active: bool,
    /// Wall-clock Unix ms when the last tick finished (any outcome), if a tick has completed.
    pub last_sync_tick_completed_at_unix_ms: Option<i64>,
    /// Duration of the last tick in ms (ping + push rounds + pull).
    pub last_sync_tick_duration_ms: Option<u32>,
    /// Resolved cap on push batches per sync tick (env `LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS`, default 40).
    pub max_push_rounds_per_tick: u32,
}

/// Speaker-engine config + on-disk model presence for support (LUM-0022). The
/// first thing to check on a "speakers over-split / not recognised" report is
/// whether the acoustic models are actually present — a missing embedder means
/// no acoustic identity at all, which looks exactly like over-splitting. No secrets.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerEngineDiagnostics {
    /// Embedder identity — every cosine threshold is tuned to THIS model, so a
    /// mismatch here explains recognition regressions after a model swap.
    pub embedding_model_tag: String,
    /// Is the embedder ONNX file present on disk? False ⇒ no acoustic recognition.
    pub embedding_model_present: bool,
    pub embedding_model_path: Option<String>,
    /// Is the pyannote segmentation ONNX file present on disk?
    pub segmentation_model_present: bool,
    /// Compiled-default acoustic gates. The RUNTIME value can be overridden by env
    /// (`LUMEN_ACOUSTIC_MATCH_THRESHOLD`) or managed config — see the startup log +
    /// `get_acoustic_diagnostics`; these are the build-time reference points.
    pub compiled_match_threshold: f32,
    pub compiled_max_distinct_threshold: f32,
}

fn speaker_engine_diagnostics() -> SpeakerEngineDiagnostics {
    use crate::speaker_engine::{embedder, gates, segmentation};
    let emb_path = embedder::embedding_model_path();
    SpeakerEngineDiagnostics {
        embedding_model_tag: embedder::EMBEDDING_MODEL_TAG.to_string(),
        embedding_model_present: emb_path.as_ref().map(|p| p.exists()).unwrap_or(false),
        embedding_model_path: emb_path.map(|p| p.to_string_lossy().into_owned()),
        segmentation_model_present: segmentation::segmentation_model_path()
            .map(|p| p.exists())
            .unwrap_or(false),
        compiled_match_threshold: gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        compiled_max_distinct_threshold: gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
    }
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
    /// Last browser / loopback OAuth failure (no secrets). Cleared after successful cloud sign-in.
    pub last_auth_diagnostic: Option<String>,
    /// Future off-row attachments; today always `None` (see `db::blob_storage`).
    pub blob_storage_backend: String,
    /// Local `sync_state` queue (brief 0014); zeros until writes enqueue rows.
    pub sync_queue: SyncQueueSnapshot,
    pub cloud_sync: CloudSyncDiagnostics,
    /// Speaker-engine config + on-disk model presence (LUM-0022).
    pub speaker_engine: SpeakerEngineDiagnostics,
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
    let env_auth = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let auth_token_configured = env_auth
        || supabase_auth::has_usable_access_token()
        || supabase_auth::has_persisted_refresh_token();
    let actor_user_id_configured = !crate::sync::cloud_sync_actor_user_id().is_empty();
    let supabase_url_configured = supabase_auth::is_supabase_env_configured();
    let supabase_signed_in = supabase_auth::auth_status()
        .map(|s| s.signed_in)
        .unwrap_or(false);
    let cloud_sync = CloudSyncDiagnostics {
        url_configured,
        auth_token_configured,
        actor_user_id_configured,
        supabase_url_configured,
        supabase_signed_in,
        last_remote_ping_succeeded: push_tick::last_remote_ping_succeeded(),
        last_turso_ping_diagnostic: push_tick::last_turso_ping_diagnostic(),
        sync_tick_active: push_tick::cloud_sync_tick_active(),
        last_sync_tick_completed_at_unix_ms: push_tick::last_sync_tick_completed_at_unix_ms(),
        last_sync_tick_duration_ms: push_tick::last_sync_tick_duration_ms(),
        max_push_rounds_per_tick: push_tick::max_push_rounds_per_tick(),
    };

    Ok(DiagnosticInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        bundle_identifier: "app.lumen.desktop".to_string(),
        log_directory,
        primary_log_file_hint,
        last_auth_diagnostic: supabase_auth::last_auth_diagnostic_snapshot(),
        blob_storage_backend: active_blob_backend().as_api_str().to_string(),
        sync_queue,
        cloud_sync,
        speaker_engine: speaker_engine_diagnostics(),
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

#[cfg(test)]
mod tests {
    use super::speaker_engine_diagnostics;
    use crate::speaker_engine::{embedder, gates};

    #[test]
    fn speaker_diagnostics_surface_the_tuned_model_and_gates() {
        let d = speaker_engine_diagnostics();
        // The embedder tag pins which model the cosine thresholds are tuned for —
        // support uses this to spot a stale build after a model swap.
        assert_eq!(d.embedding_model_tag, embedder::EMBEDDING_MODEL_TAG);
        assert_eq!(
            d.compiled_match_threshold,
            gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
        );
        assert_eq!(
            d.compiled_max_distinct_threshold,
            gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
        );
        // Presence is a filesystem probe (bool either way — models may be absent in CI).
        let _ = d.embedding_model_present;
        let _ = d.segmentation_model_present;
    }
}
