use std::sync::Arc;

use tauri::State;

use crate::db::{DbHandle, PrivateNoteRow};

#[tauri::command]
pub fn add_note(
    meeting_id: String,
    text: String,
    timestamp_ms: i64,
    db: State<'_, Arc<DbHandle>>,
) -> Result<PrivateNoteRow, String> {
    db.insert_private_note(&meeting_id, timestamp_ms, &text)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_notes(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<PrivateNoteRow>, String> {
    db.list_private_notes(&meeting_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_note(
    id: String,
    text: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.update_private_note(&id, &text)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_note(id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    db.delete_private_note(&id).map_err(|e| e.to_string())
}
