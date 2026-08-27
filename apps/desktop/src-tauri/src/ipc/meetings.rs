use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};

use crate::db::{DbHandle, MeetingRow, MeetingSearchPage};

#[tauri::command]
pub fn list_meetings(db: State<'_, Arc<DbHandle>>) -> Result<Vec<MeetingRow>, String> {
    db.list_meetings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn search_meetings(
    query: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<MeetingRow>, String> {
    db.search_meetings(query.as_deref(), from_ms, to_ms)
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn search_meetings_page(
    query: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    language: Option<String>,
    sort: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    folder_id: Option<String>,
    tag_id: Option<String>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<MeetingSearchPage, String> {
    db.search_meetings_page_filtered(
        query.as_deref(),
        from_ms,
        to_ms,
        language.as_deref(),
        sort.as_deref().unwrap_or("newest"),
        page.unwrap_or(1),
        page_size.unwrap_or(20),
        // Empty string is what an unset select sends; treat it as no filter
        // rather than as a folder whose id is the empty string.
        folder_id.as_deref().filter(|id| !id.is_empty()),
        tag_id.as_deref().filter(|id| !id.is_empty()),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_meeting(id: String, db: State<'_, Arc<DbHandle>>) -> Result<Option<MeetingRow>, String> {
    db.get_meeting(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn rename_meeting(
    id: String,
    title: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.rename_meeting(&id, &title).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_meeting(
    id: String,
    db: State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    db.delete_meeting(&id).map_err(|e| e.to_string())?;
    let _ = app.emit(
        "post-processing-cancelled",
        serde_json::json!({ "meetingId": id }),
    );
    Ok(())
}

#[tauri::command]
pub fn list_trashed_meetings(db: State<'_, Arc<DbHandle>>) -> Result<Vec<MeetingRow>, String> {
    db.list_trashed_meetings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn restore_meeting(id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    db.restore_meeting(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn permanently_delete_meeting(id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    crate::recording_cleanup::delete_meeting_audio_files(db.as_ref(), &id)?;
    db.permanently_delete_meeting(&id)
        .map_err(|e| e.to_string())?;
    let remote_id = id.clone();
    std::thread::Builder::new()
        .name("lumen-turso-meeting-delete".into())
        .spawn(move || crate::sync::turso::try_delete_remote_meeting_scope_best_effort(&remote_id))
        .ok();
    Ok(())
}

#[tauri::command]
pub fn empty_trash(db: State<'_, Arc<DbHandle>>) -> Result<usize, String> {
    let ids = db.trashed_meeting_ids().map_err(|e| e.to_string())?;
    let n = ids.len();
    for id in &ids {
        crate::recording_cleanup::delete_meeting_audio_files(db.as_ref(), id)?;
    }
    db.permanently_delete_meetings_by_id(&ids)
        .map_err(|e| e.to_string())?;
    if !ids.is_empty() {
        std::thread::Builder::new()
            .name("lumen-turso-empty-trash".into())
            .spawn(move || {
                for id in ids {
                    crate::sync::turso::try_delete_remote_meeting_scope_best_effort(&id);
                }
            })
            .ok();
    }
    Ok(n)
}
