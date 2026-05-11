use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::SystemTime,
};

use tauri::AppHandle;
use tauri::Emitter;

use crate::{
    db::{DbHandle, SummaryRow},
    ipc::settings::get_settings,
    meeting_abort::POST_PROCESSING_ABORTED_MSG,
};

static SUMMARY_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[derive(Clone)]
struct PlaybackCacheEntry {
    encrypted_path: PathBuf,
    encrypted_mtime: SystemTime,
    plaintext_path: PathBuf,
}

/// Cache of decrypted playback temp files keyed by `meeting_id`. Repeated opens
/// of Audio Playback reuse the same plaintext WAV until the encrypted source
/// changes (e.g. post-meeting re-encryption) or the temp file is deleted.
static PLAYBACK_PATH_CACHE: LazyLock<Mutex<HashMap<String, PlaybackCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// `meeting_id`s currently being decrypted in a background thread. Repeated
/// IPC calls while a decrypt is in flight return `null` immediately and rely
/// on the in-flight thread to emit `playback-ready` when it finishes.
static PLAYBACK_DECRYPT_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackReadyEvent {
    meeting_id: String,
    path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackFailedEvent {
    meeting_id: String,
    message: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackProgressEvent {
    meeting_id: String,
    /// Monotonic 0..=100.
    percent: u8,
    /// One of `reading` | `decrypting` | `writing` (see `crypto::DecryptStage`).
    stage: &'static str,
}

/// Invalidate any cached plaintext temp file for a meeting. Called when a
/// recording is finalized or moved to trash so a subsequent playback opens
/// the freshly-encrypted source.
pub fn invalidate_playback_cache(meeting_id: &str) {
    if let Ok(mut cache) = PLAYBACK_PATH_CACHE.lock() {
        cache.remove(meeting_id);
    }
}

fn cache_lookup(meeting_id: &str, encrypted_path: &PathBuf) -> Option<PathBuf> {
    let cache = PLAYBACK_PATH_CACHE.lock().ok()?;
    let entry = cache.get(meeting_id)?;
    if entry.encrypted_path != *encrypted_path {
        return None;
    }
    let mtime = std::fs::metadata(&entry.encrypted_path)
        .ok()?
        .modified()
        .ok()?;
    if mtime != entry.encrypted_mtime {
        return None;
    }
    if !entry.plaintext_path.exists() {
        return None;
    }
    Some(entry.plaintext_path.clone())
}

fn cache_store(meeting_id: &str, encrypted_path: PathBuf, plaintext_path: PathBuf) {
    let Ok(meta) = std::fs::metadata(&encrypted_path) else {
        return;
    };
    let Ok(mtime) = meta.modified() else {
        return;
    };
    if let Ok(mut cache) = PLAYBACK_PATH_CACHE.lock() {
        cache.insert(
            meeting_id.to_string(),
            PlaybackCacheEntry {
                encrypted_path,
                encrypted_mtime: mtime,
                plaintext_path,
            },
        );
    }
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
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let mut in_flight = SUMMARY_IN_FLIGHT
            .lock()
            .map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Err("Summary generation is already in progress for this session.".to_string());
        }
        in_flight.insert(meeting_id.clone());
    }
    let settings = get_settings();

    let db_c = Arc::clone(&db);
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

        let enc = match db_c.get_meeting_recording_path(&meeting_id) {
            Ok(Some(p)) => PathBuf::from(p),
            Ok(None) => {
                let _ = app_c.emit(
                    "summary-error",
                    serde_json::json!({
                        "meetingId": meeting_id,
                        "message": "No encrypted recording file for this session — batch transcription and recap need the recording on disk.",
                    }),
                );
                return;
            }
            Err(e) => {
                let _ = app_c.emit(
                    "summary-error",
                    serde_json::json!({
                        "meetingId": meeting_id,
                        "message": e.to_string(),
                    }),
                );
                return;
            }
        };

        let _ = app_c.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": meeting_id }),
        );

        let detail_for_ui = detail_level
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| settings.summary_detail_level.as_str());

        let recap_lang = output_language
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| settings.summary_output_language.trim().to_string());
        let recap_lang = if recap_lang.is_empty() {
            "en".to_string()
        } else {
            recap_lang
        };

        let tpl_in = template.trim().to_string();
        let mut resolved_template = if tpl_in.is_empty() {
            settings.summary_template.trim().to_string()
        } else {
            tpl_in
        };
        if resolved_template.is_empty() {
            resolved_template = "meeting".to_string();
        }
        if let Err(e) = crate::post_meeting::run_post_meeting(
            &meeting_id,
            &enc,
            &resolved_template,
            recap_lang.as_str(),
            detail_for_ui,
            false,
            &settings,
            &db_c,
            &app_c,
        ) {
            if e == POST_PROCESSING_ABORTED_MSG {
                let _ = app_c.emit(
                    "post-processing-cancelled",
                    serde_json::json!({ "meetingId": meeting_id }),
                );
                return;
            }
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
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let mut in_flight = SUMMARY_IN_FLIGHT
            .lock()
            .map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Ok(());
        }
        in_flight.insert(meeting_id.clone());
    }
    let settings = get_settings();
    let db_c = Arc::clone(&db);
    let mid = meeting_id.clone();
    let path_buf = PathBuf::from(encrypted_path);
    let mid_for_cleanup = mid.clone();
    let app_c = app.clone();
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

        let _ = app_c.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": mid }),
        );

        let detail_for_ui = settings.summary_detail_level.as_str();
        let mut resolved_template = settings.summary_template.trim().to_string();
        if resolved_template.is_empty() {
            resolved_template = "meeting".to_string();
        }
        let recap_lang = settings.summary_output_language.trim();
        let recap_lang = if recap_lang.is_empty() {
            "en"
        } else {
            recap_lang
        };

        if let Err(e) = crate::post_meeting::run_post_meeting(
            &mid,
            &path_buf,
            &resolved_template,
            recap_lang,
            detail_for_ui,
            true,
            &settings,
            &db_c,
            &app_c,
        ) {
            if e == POST_PROCESSING_ABORTED_MSG {
                let _ = app_c.emit(
                    "post-processing-cancelled",
                    serde_json::json!({ "meetingId": mid }),
                );
                return;
            }
            eprintln!("[lumen] meeting follow-up error: {e}");
            let _ = app_c.emit(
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
    let pairs: Vec<(String, String)> = sections.into_iter().map(|s| (s.title, s.content)).collect();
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
    app: AppHandle,
) -> Result<Option<String>, String> {
    let Some(encrypted_path_str) = db
        .get_meeting_recording_path(&meeting_id)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let encrypted_path = PathBuf::from(&encrypted_path_str);

    // Cache hit: identical encrypted source + mtime + temp file still present.
    if let Some(cached) = cache_lookup(&meeting_id, &encrypted_path) {
        return cached
            .to_str()
            .map(|s| Some(s.to_string()))
            .ok_or_else(|| "temp path is not valid UTF-8".to_string());
    }

    // Coalesce concurrent calls — if a decrypt is already in flight, the
    // existing thread will emit `playback-ready` when it finishes.
    {
        let mut in_flight = PLAYBACK_DECRYPT_IN_FLIGHT
            .lock()
            .map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Ok(None);
        }
        in_flight.insert(meeting_id.clone());
    }

    let app_clone = app.clone();
    let meeting_id_clone = meeting_id.clone();
    let encrypted_path_for_thread = encrypted_path.clone();
    std::thread::Builder::new()
        .name("lumen-playback-decrypt".into())
        .spawn(move || {
            struct InFlightGuard {
                meeting_id: String,
            }
            impl Drop for InFlightGuard {
                fn drop(&mut self) {
                    if let Ok(mut in_flight) = PLAYBACK_DECRYPT_IN_FLIGHT.lock() {
                        in_flight.remove(&self.meeting_id);
                    }
                }
            }
            let _guard = InFlightGuard {
                meeting_id: meeting_id_clone.clone(),
            };

            let progress_meeting_id = meeting_id_clone.clone();
            let progress_app = app_clone.clone();
            let on_progress = move |percent: u8, stage: crate::crypto::DecryptStage| {
                let _ = progress_app.emit(
                    "playback-progress",
                    PlaybackProgressEvent {
                        meeting_id: progress_meeting_id.clone(),
                        percent,
                        stage: stage.as_str(),
                    },
                );
            };
            let decrypt_result = crate::crypto::decrypt_to_temp_with_progress(
                &encrypted_path_for_thread,
                &meeting_id_clone,
                Some(&on_progress),
            );
            match decrypt_result {
                Ok(plaintext_path) => {
                    cache_store(
                        &meeting_id_clone,
                        encrypted_path_for_thread,
                        plaintext_path.clone(),
                    );
                    let path_str = plaintext_path.to_string_lossy().to_string();
                    let _ = app_clone.emit(
                        "playback-ready",
                        PlaybackReadyEvent {
                            meeting_id: meeting_id_clone,
                            path: path_str,
                        },
                    );
                }
                Err(e) => {
                    eprintln!("[lumen] playback decrypt failed: {e}");
                    let _ = app_clone.emit(
                        "playback-failed",
                        PlaybackFailedEvent {
                            meeting_id: meeting_id_clone,
                            message: e.to_string(),
                        },
                    );
                }
            }
        })
        .map_err(|e| format!("failed to spawn decrypt thread: {e}"))?;

    Ok(None)
}
