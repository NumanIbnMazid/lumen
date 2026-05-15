use std::sync::Arc;

use tauri::State;

use crate::db::{DbHandle, DeviceRow};
use crate::sync::cloud_sync_actor_user_id;

#[tauri::command]
pub fn get_install_device_id(db: State<'_, Arc<DbHandle>>) -> Result<Option<String>, String> {
    db.install_device_id().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_devices(db: State<'_, Arc<DbHandle>>) -> Result<Vec<DeviceRow>, String> {
    db.list_devices_visible().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_device(device_id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    let actor = cloud_sync_actor_user_id();
    db.mark_device_removed(&device_id, &actor)
        .map_err(|e| e.to_string())
}
