use serde::Deserialize;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

use tauri::AppHandle;
use tauri::Emitter;

use crate::{
    db::{DbHandle, SummaryRow},
    ipc::settings::{get_settings, Settings},
    pipeline, SidecarState,
};

static SUMMARY_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

fn sidecar_base_url(state: &tauri::State<'_, SidecarState>) -> Result<String, String> {
    state.base_url()
}

fn llm_api_key(s: &Settings) -> Option<&str> {
    match s.llm_provider.as_str() {
        "claude" => s.anthropic_api_key.as_deref(),
        "openai" => s.openai_api_key.as_deref(),
        "groq" => s.groq_api_key.as_deref(),
        "openrouter" => s.openrouter_api_key.as_deref(),
        "gemini" => s.google_api_key.as_deref(),
        "mistral" => s.mistral_api_key.as_deref(),
        "ollama" => None,
        _ => None,
    }
    .filter(|k| !k.trim().is_empty())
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
pub fn confirm_speaker_match(
    speaker_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    db.set_speaker_match_source(&speaker_id, "manual")
        .map_err(|e| e.to_string())?;
    if let Ok(Some(speaker)) = db.get_speaker(&speaker_id) {
        let _ = app.emit("speaker-updated", speaker.meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn assign_sentence_speaker(
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    speaker_id: Option<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    db.assign_speaker_for_range(
        &meeting_id,
        start_ms,
        end_ms,
        speaker_id.as_deref(),
        if speaker_id.is_some() {
            "manual_sentence_assign"
        } else {
            "manual_sentence_reset"
        },
    )
        .map_err(|e| e.to_string())?;
    if let Some(speaker_id) = speaker_id {
        db.set_speaker_match_source(&speaker_id, "manual")
            .map_err(|e| e.to_string())?;
    }
    let _ = app.emit("speaker-updated", meeting_id);
    Ok(())
}

#[tauri::command]
pub fn generate_summary(
    meeting_id: String,
    template: String,
    output_language: Option<String>,
    detail_level: Option<String>,
    sidecar: tauri::State<'_, SidecarState>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let mut in_flight = SUMMARY_IN_FLIGHT.lock().map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Err("Summary generation is already in progress for this session.".to_string());
        }
        in_flight.insert(meeting_id.clone());
    }
    let base_url = sidecar_base_url(&sidecar)?;
    let settings = get_settings();

    let db = Arc::clone(&db);
    let app_c = app.clone();
    let meeting_id_for_cleanup = meeting_id.clone();
    std::thread::spawn(move || {
        struct InFlightGuard {
            meeting_id: String,
        }
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                if let Ok(mut in_flight) = SUMMARY_IN_FLIGHT.lock() {
                    in_flight.remove(&self.meeting_id);
                }
            }
        }
        let _guard = InFlightGuard {
            meeting_id: meeting_id_for_cleanup,
        };
        let key = llm_api_key(&settings);
        let can_run = settings.llm_provider.as_str() == "ollama" || key.is_some();
        if !can_run {
            let _ = app_c.emit(
                "summary-error",
                serde_json::json!({
                    "meetingId": meeting_id,
                    "message": "Configure an API key for the selected LLM provider (or switch to Ollama) under Settings.",
                }),
            );
            return;
        }
        let _ = app_c.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": meeting_id }),
        );
        let output_language = output_language
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&settings.summary_output_language);
        let detail_level = detail_level
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&settings.summary_detail_level);
        if let Err(e) = pipeline::run_summary(
            &meeting_id,
            &template,
            &settings.llm_provider,
            key,
            &settings.ollama_model,
            &settings.ollama_host,
            &settings.openrouter_model,
            output_language,
            detail_level,
            &settings.summary_extra_instructions,
            &base_url,
            &db,
            &app_c,
        ) {
            eprintln!("[lumen] summary error: {e}");
            let _ = app_c.emit(
                "summary-error",
                serde_json::json!({ "meetingId": meeting_id, "message": e }),
            );
        }
    });

    Ok(())
}

#[tauri::command]
pub fn run_meeting_followup(
    meeting_id: String,
    encrypted_path: String,
    sidecar: tauri::State<'_, SidecarState>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let mut in_flight = SUMMARY_IN_FLIGHT.lock().map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Ok(());
        }
        in_flight.insert(meeting_id.clone());
    }
    let base_url = sidecar_base_url(&sidecar)?;
    let db_c = Arc::clone(&db);
    let mid = meeting_id.clone();
    let enc = encrypted_path.clone();
    let mid_for_cleanup = mid.clone();
    std::thread::spawn(move || {
        struct InFlightGuard {
            meeting_id: String,
        }
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                if let Ok(mut in_flight) = SUMMARY_IN_FLIGHT.lock() {
                    in_flight.remove(&self.meeting_id);
                }
            }
        }
        let _guard = InFlightGuard {
            meeting_id: mid_for_cleanup,
        };
        let settings = get_settings();
        let _ = app.emit(
            "post-processing-started",
            serde_json::json!({ "meetingId": mid, "phase": "diarization" }),
        );

        let path_buf = PathBuf::from(enc);
        if let Some(ref hf) = settings.hf_token {
            if !hf.trim().is_empty() {
                let _ =
                    pipeline::run_diarization(&mid, &path_buf, hf.trim(), &base_url, &db_c, &app);
            }
        }

        let settings = get_settings();
        let key = llm_api_key(&settings);
        let can_run = settings.llm_provider.as_str() == "ollama" || key.is_some();
        if !can_run {
            let _ = app.emit(
                "summary-error",
                serde_json::json!({
                    "meetingId": mid,
                    "message":
                        "Add an LLM API key or select Ollama in Settings → Intelligence to enable meeting summaries.",
                }),
            );
            return;
        }
        let tpl = settings.summary_template.clone();
        let _ = app.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": mid }),
        );
        if let Err(e) = pipeline::run_summary(
            &mid,
            &tpl,
            &settings.llm_provider,
            key,
            &settings.ollama_model,
            &settings.ollama_host,
            &settings.openrouter_model,
            &settings.summary_output_language,
            &settings.summary_detail_level,
            &settings.summary_extra_instructions,
            &base_url,
            &db_c,
            &app,
        ) {
            eprintln!("[lumen] summary error: {e}");
            let _ = app.emit(
                "summary-error",
                serde_json::json!({ "meetingId": mid, "message": e }),
            );
        }
    });

    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarySectionSync {
    pub title: String,
    pub content: String,
}

#[tauri::command]
pub fn sync_summary_document(
    meeting_id: String,
    summary_id: String,
    title: String,
    sections: Vec<SummarySectionSync>,
    action_items: Vec<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<SummaryRow, String> {
    let pairs: Vec<(String, String)> = sections
        .into_iter()
        .map(|s| (s.title, s.content))
        .collect();
    db.sync_summary_document(&meeting_id, &summary_id, &title, &pairs, &action_items)
        .map_err(|e| e.to_string())?;
    db.get_summary(&meeting_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Summary not found after sync".to_string())
}

#[tauri::command]
pub fn update_summary_section(
    section_id: String,
    title: Option<String>,
    content: Option<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.update_summary_section(&section_id, title.as_deref(), content.as_deref())
        .map_err(|e| e.to_string())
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
pub fn list_voice_library_profiles(
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibraryProfileRow>, String> {
    db.list_voice_library_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_voice_profile_sessions(
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibraryProfileSessionRow>, String> {
    db.get_voice_profile_sessions(&voice_profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_voice_profile(
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let affected_meetings: Vec<String> = db
        .get_voice_profile_speakers(&voice_profile_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|row| row.meeting_id)
        .collect();
    db.delete_voice_profile(&voice_profile_id)
        .map_err(|e| e.to_string())?;
    for meeting_id in affected_meetings {
        let _ = app.emit("speaker-updated", meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn get_voice_profile_speakers(
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibrarySpeakerRow>, String> {
    db.get_voice_profile_speakers(&voice_profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn unlink_speaker_from_voice_profile(
    speaker_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let meeting_id = db
        .get_speaker(&speaker_id)
        .map_err(|e| e.to_string())?
        .map(|s| s.meeting_id);
    db.unlink_speaker_from_voice_profile(&speaker_id)
        .map_err(|e| e.to_string())?;
    if let Some(meeting_id) = meeting_id {
        let _ = app.emit("speaker-updated", meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn merge_voice_profiles(
    source_profile_id: String,
    target_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let affected_meetings: Vec<String> = db
        .get_voice_profile_speakers(&source_profile_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|row| row.meeting_id)
        .collect();
    db.merge_voice_profiles(&source_profile_id, &target_profile_id)
        .map_err(|e| e.to_string())?;
    for meeting_id in affected_meetings {
        let _ = app.emit("speaker-updated", meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn rename_voice_profile(
    voice_profile_id: String,
    name: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.rename_voice_profile(&voice_profile_id, &name)
        .map_err(|e| e.to_string())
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
