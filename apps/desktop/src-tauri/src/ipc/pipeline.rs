use std::{path::PathBuf, sync::Arc};

use tauri::AppHandle;
use tauri::Emitter;

use crate::{
    db::{DbHandle, SummaryRow},
    ipc::settings::get_settings,
    pipeline, SidecarState,
};

fn sidecar_base_url(state: &tauri::State<'_, SidecarState>) -> Result<String, String> {
    state.base_url()
}

#[tauri::command]
pub fn run_diarization(
    meeting_id: String,
    encrypted_path: String,
    sidecar: tauri::State<'_, SidecarState>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let base_url = sidecar_base_url(&sidecar)?;
    let settings = get_settings();
    let hf_token = settings
        .hf_token
        .ok_or_else(|| "HuggingFace token not configured in Settings".to_string())?;

    let db = Arc::clone(&db);
    let app_c = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = pipeline::run_diarization(
            &meeting_id,
            &PathBuf::from(&encrypted_path),
            &hf_token,
            &base_url,
            &db,
            &app_c,
        ) {
            eprintln!("[lumen] diarization error: {e}");
        }
    });

    Ok(())
}

#[tauri::command]
pub fn assign_speaker_name(
    speaker_id: String,
    name: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    db.update_speaker_name(&speaker_id, &name)
        .map_err(|e| e.to_string())?;
    let trimmed = name.trim();
    if !trimmed.is_empty() {
        let profile_id = db
            .upsert_voice_profile_by_name(trimmed)
            .map_err(|e| e.to_string())?;
        if !profile_id.is_empty() {
            db.link_speaker_to_voice_profile(&speaker_id, &profile_id)
                .map_err(|e| e.to_string())?;
            if let Ok(Some(embedding)) = db.get_speaker_embedding(&speaker_id) {
                let _ = db.insert_voice_embedding(&profile_id, &embedding);
            }
        }
    }
    if let Ok(Some(speaker)) = db.get_speaker(&speaker_id) {
        let _ = app.emit("speaker-updated", speaker.meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn generate_summary(
    meeting_id: String,
    template: String,
    sidecar: tauri::State<'_, SidecarState>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let base_url = sidecar_base_url(&sidecar)?;
    let settings = get_settings();

    let db = Arc::clone(&db);
    let app_c = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = pipeline::run_summary(
            &meeting_id,
            &template,
            &settings.llm_provider,
            settings.anthropic_api_key.as_deref(),
            &settings.ollama_model,
            &base_url,
            &db,
            &app_c,
        ) {
            eprintln!("[lumen] summary error: {e}");
        }
    });

    Ok(())
}

#[tauri::command]
pub fn get_summary(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Option<SummaryRow>, String> {
    db.get_summary(&meeting_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_speakers(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::SpeakerRow>, String> {
    db.get_speakers(&meeting_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn prepare_playback(meeting_id: String, encrypted_path: String) -> Result<String, String> {
    let path = crate::crypto::decrypt_to_temp(&PathBuf::from(&encrypted_path), &meeting_id)
        .map_err(|e| e.to_string())?;

    path.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "temp path is not valid UTF-8".to_string())
}

#[tauri::command]
pub fn get_meeting_playback_path(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Option<String>, String> {
    let Some(encrypted_path) = db
        .get_meeting_recording_path(&meeting_id)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = crate::crypto::decrypt_to_temp(&PathBuf::from(&encrypted_path), &meeting_id)
        .map_err(|e| e.to_string())?;
    let path = path
        .to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "temp path is not valid UTF-8".to_string())?;
    Ok(Some(path))
}
