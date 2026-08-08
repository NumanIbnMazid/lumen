use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub vendor: String,
    pub state: String,
    pub tag: Option<String>,
    pub path: Option<String>,
    pub size_mb: Option<u64>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub vendor: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<f64>,
}

#[tauri::command]
pub fn get_local_model_status() -> ModelStatus {
    let st = crate::transcription::local::model::model_state();
    match st {
        crate::transcription::local::model::ModelState::Ready { tag } => ModelStatus {
            vendor: "local".into(),
            state: "ready".into(),
            tag: Some(tag),
            path: crate::transcription::local::model::model_path().map(|p| p.display().to_string()),
            size_mb: Some(crate::transcription::local::model::LOCAL_MODEL_SIZE_MB),
            reason: None,
        },
        crate::transcription::local::model::ModelState::NotDownloaded => ModelStatus {
            vendor: "local".into(),
            state: "not_downloaded".into(),
            tag: None,
            path: crate::transcription::local::model::model_path().map(|p| p.display().to_string()),
            size_mb: Some(crate::transcription::local::model::LOCAL_MODEL_SIZE_MB),
            reason: None,
        },
        crate::transcription::local::model::ModelState::Failed { reason } => ModelStatus {
            vendor: "local".into(),
            state: "failed".into(),
            tag: None,
            path: None,
            size_mb: None,
            reason: Some(reason),
        },
    }
}

#[tauri::command]
pub async fn download_local_model(app: AppHandle) -> Result<String, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Emit started
        let _ = app2.emit(
            "model-download-progress",
            ModelDownloadProgress {
                vendor: "local".into(),
                downloaded_bytes: 0,
                total_bytes: Some(
                    crate::transcription::local::model::LOCAL_MODEL_SIZE_MB * 1024 * 1024,
                ),
                percent: Some(0.0),
            },
        );
        match crate::transcription::local::model::ensure_model_available_with_progress(
            |dl, total| {
                let percent = total.map(|t| {
                    if t > 0 {
                        dl as f64 / t as f64 * 100.0
                    } else {
                        0.0
                    }
                });
                let _ = app2.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        vendor: "local".into(),
                        downloaded_bytes: dl,
                        total_bytes: total,
                        percent,
                    },
                );
            },
        ) {
            Ok(p) => {
                let _ = app2.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        vendor: "local".into(),
                        downloaded_bytes: crate::transcription::local::model::LOCAL_MODEL_SIZE_MB
                            * 1024
                            * 1024,
                        total_bytes: Some(
                            crate::transcription::local::model::LOCAL_MODEL_SIZE_MB * 1024 * 1024,
                        ),
                        percent: Some(100.0),
                    },
                );
                Ok(p.display().to_string())
            }
            Err(e) => {
                let _ = app2.emit(
                    "model-download-error",
                    serde_json::json!({ "vendor": "local", "error": e.clone() }),
                );
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| format!("join: {e}"))?
}

#[tauri::command]
pub fn get_moonshine_model_status(lang: Option<String>, arch: Option<String>) -> ModelStatus {
    let lang =
        lang.unwrap_or_else(|| crate::transcription::moonshine::model::DEFAULT_LANG.to_string());
    let arch =
        arch.unwrap_or_else(|| crate::transcription::moonshine::model::DEFAULT_ARCH.to_string());
    let st = crate::transcription::moonshine::model::model_state_for(&lang, &arch);
    match st {
        crate::transcription::moonshine::model::ModelState::Ready { tag } => ModelStatus {
            vendor: "moonshine".into(),
            state: "ready".into(),
            tag: Some(tag),
            path: crate::transcription::moonshine::model::model_dir_for(&lang, &arch)
                .map(|p| p.display().to_string()),
            size_mb: None,
            reason: None,
        },
        crate::transcription::moonshine::model::ModelState::NotDownloaded => ModelStatus {
            vendor: "moonshine".into(),
            state: "not_downloaded".into(),
            tag: None,
            path: crate::transcription::moonshine::model::model_dir_for(&lang, &arch)
                .map(|p| p.display().to_string()),
            size_mb: None,
            reason: None,
        },
        crate::transcription::moonshine::model::ModelState::Failed { reason } => ModelStatus {
            vendor: "moonshine".into(),
            state: "failed".into(),
            tag: None,
            path: None,
            size_mb: None,
            reason: Some(reason),
        },
    }
}

#[tauri::command]
pub async fn download_moonshine_model(
    app: AppHandle,
    lang: Option<String>,
    arch: Option<String>,
) -> Result<String, String> {
    let lang =
        lang.unwrap_or_else(|| crate::transcription::moonshine::model::DEFAULT_LANG.to_string());
    let arch =
        arch.unwrap_or_else(|| crate::transcription::moonshine::model::DEFAULT_ARCH.to_string());
    let app2 = app.clone();
    let lang2 = lang.clone();
    let arch2 = arch.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = app2.emit(
            "model-download-progress",
            ModelDownloadProgress {
                vendor: "moonshine".into(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: Some(0.0),
            },
        );
        match crate::transcription::moonshine::model::ensure_model_available_for_with_progress(
            &lang2,
            &arch2,
            |dl, total| {
                let percent = total.map(|t| {
                    if t > 0 {
                        dl as f64 / t as f64 * 100.0
                    } else {
                        0.0
                    }
                });
                let _ = app2.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        vendor: "moonshine".into(),
                        downloaded_bytes: dl,
                        total_bytes: total,
                        percent,
                    },
                );
            },
        ) {
            Ok(p) => {
                let _ = app2.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        vendor: "moonshine".into(),
                        downloaded_bytes: 1,
                        total_bytes: Some(1),
                        percent: Some(100.0),
                    },
                );
                Ok(p.display().to_string())
            }
            Err(e) => {
                let _ = app2.emit(
                    "model-download-error",
                    serde_json::json!({ "vendor": "moonshine", "error": e.clone() }),
                );
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| format!("join: {e}"))?
}
