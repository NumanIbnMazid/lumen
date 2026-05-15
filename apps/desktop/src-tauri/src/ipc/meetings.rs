use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};

use crate::db::{DbHandle, MeetingRow};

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
    crate::sync::turso::try_delete_remote_meeting_scope_best_effort(&id);
    db.permanently_delete_meeting(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn empty_trash(db: State<'_, Arc<DbHandle>>) -> Result<usize, String> {
    let ids = db.trashed_meeting_ids().map_err(|e| e.to_string())?;
    let n = ids.len();
    for id in &ids {
        crate::recording_cleanup::delete_meeting_audio_files(db.as_ref(), id)?;
        crate::sync::turso::try_delete_remote_meeting_scope_best_effort(id);
    }
    db.permanently_delete_meetings_by_id(&ids)
        .map_err(|e| e.to_string())?;
    Ok(n)
}
