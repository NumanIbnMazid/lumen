//! Delete encrypted recordings and temp decrypt files when a meeting is permanently removed.

use std::path::PathBuf;

use crate::db::DbHandle;

fn safe_meeting_tmp_prefix(meeting_id: &str) -> String {
    let s: String = meeting_id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(160)
        .collect();
    let t = s.trim();
    if t.is_empty() {
        "meeting".to_string()
    } else {
        t.to_string()
    }
}

fn tmp_decrypt_dir() -> PathBuf {
    let base = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join(".lumen").join("tmp")
}

/// Removes decrypted `{meeting}_{uuid}.wav` scratch files under `~/.lumen/tmp/`.
fn cleanup_tmp_decrypts(meeting_id: &str) {
    let dir = tmp_decrypt_dir();
    if !dir.is_dir() {
        return;
    }
    let prefix = format!("{}_", safe_meeting_tmp_prefix(meeting_id));
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for ent in rd.flatten() {
        let Ok(ft) = ent.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with(&prefix) && name.ends_with(".wav") {
            let _ = std::fs::remove_file(ent.path());
        }
    }
}

fn default_recordings_home_subdir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".lumen")
        .join("recordings")
}

/// Deletes encrypted audio files listed in the DB and removes `<recordings-root>/<meeting_id>/` for
/// both the configured directory and the legacy default (`~/.lumen/recordings`).
pub fn delete_meeting_audio_files(db: &DbHandle, meeting_id: &str) -> Result<(), String> {
    let paths = db
        .recording_encrypted_paths_for_meeting(meeting_id)
        .map_err(|e| e.to_string())?;

    for p in paths {
        let pb = PathBuf::from(&p);
        if pb.is_file() {
            let _ = std::fs::remove_file(&pb);
        }
    }

    let resolved = crate::ipc::settings::resolved_recordings_directory();
    for root in [resolved, default_recordings_home_subdir()] {
        let d = root.join(meeting_id);
        if d.exists() {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    cleanup_tmp_decrypts(meeting_id);
    Ok(())
}

pub fn purge_expired_trash(db: &DbHandle) -> Result<usize, String> {
    let ids = db
        .expired_trashed_meeting_ids()
        .map_err(|e| e.to_string())?;
    let n = ids.len();
    for id in &ids {
        delete_meeting_audio_files(db, id)?;
        crate::sync::turso::try_delete_remote_meeting_scope_best_effort(id);
    }
    db.permanently_delete_meetings_by_id(&ids)
        .map_err(|e| e.to_string())?;
    Ok(n)
}
