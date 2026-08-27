//! Folders and tags for the meeting library (LUM-0258).
//!
//! Creating a name that already exists returns the existing row rather than
//! failing, so "add the tag I always use" does the obvious thing instead of
//! making the caller check first and race.

use std::sync::Arc;

use tauri::State;

use crate::db::{DbHandle, FolderRow, TagRow};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub fn list_folders(db: State<'_, Arc<DbHandle>>) -> Result<Vec<FolderRow>, String> {
    db.list_folders().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_folder(name: String, db: State<'_, Arc<DbHandle>>) -> Result<FolderRow, String> {
    db.create_folder(&name, now_ms())
        .map_err(|_| "That folder name cannot be used.".to_string())
}

#[tauri::command]
pub fn delete_folder(id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    db.delete_folder(&id, now_ms()).map_err(|e| e.to_string())
}

/// `folder_id: None` takes the meeting out of every folder.
#[tauri::command]
pub fn set_meeting_folder(
    meeting_id: String,
    folder_id: Option<String>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.set_meeting_folder(&meeting_id, folder_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_tags(db: State<'_, Arc<DbHandle>>) -> Result<Vec<TagRow>, String> {
    db.list_tags().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_tag(
    name: String,
    color: Option<String>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<TagRow, String> {
    db.create_tag(&name, color.as_deref(), now_ms())
        .map_err(|_| "That tag name cannot be used.".to_string())
}

#[tauri::command]
pub fn delete_tag(id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    db.delete_tag(&id, now_ms()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn tags_for_meeting(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<TagRow>, String> {
    db.tags_for_meeting(&meeting_id).map_err(|e| e.to_string())
}

/// Attach a tag by name, creating it if this is the first use.
///
/// One call rather than create-then-attach, because the two-call version has a
/// race and makes every caller write the same three lines.
#[tauri::command]
pub fn tag_meeting(
    meeting_id: String,
    name: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<TagRow, String> {
    let now = now_ms();
    let tag = db
        .create_tag(&name, None, now)
        .map_err(|_| "That tag name cannot be used.".to_string())?;
    db.attach_tag(&meeting_id, &tag.id, now)
        .map_err(|e| e.to_string())?;
    Ok(tag)
}

#[tauri::command]
pub fn untag_meeting(
    meeting_id: String,
    tag_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.detach_tag(&meeting_id, &tag_id)
        .map_err(|e| e.to_string())
}
