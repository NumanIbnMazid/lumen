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
        if tmp_decrypt_matches(&name, &prefix) {
            let _ = std::fs::remove_file(ent.path());
        }
    }
}

/// A scratch file belongs to this meeting iff it carries the meeting's sanitized
/// prefix AND the `.wav` extension. This is the deletion guard for
/// [`cleanup_tmp_decrypts`]; over-matching here would delete another meeting's (or
/// a non-audio) file, so it is pulled out as a pure predicate to lock under test.
fn tmp_decrypt_matches(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix) && name.ends_with(".wav")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_keeps_safe_chars_and_replaces_the_rest() {
        // UUID-style ids (the real case) pass through untouched.
        assert_eq!(safe_meeting_tmp_prefix("abc-123_DEF"), "abc-123_DEF");
        // Path separators, spaces, dots → underscores (can't escape the tmp dir).
        assert_eq!(safe_meeting_tmp_prefix("a/b c.d"), "a_b_c_d");
        assert_eq!(safe_meeting_tmp_prefix("../../etc"), "______etc");
    }

    #[test]
    fn prefix_falls_back_to_meeting_only_when_input_is_empty() {
        assert_eq!(safe_meeting_tmp_prefix(""), "meeting");
        // All-invalid input maps to underscores (non-empty), not the fallback.
        assert_eq!(safe_meeting_tmp_prefix("//"), "__");
    }

    #[test]
    fn prefix_is_capped_at_160_chars() {
        let long = "a".repeat(300);
        assert_eq!(safe_meeting_tmp_prefix(&long).len(), 160);
    }

    #[test]
    fn tmp_match_guard_deletes_only_this_meetings_wav_scratch() {
        let prefix = format!("{}_", safe_meeting_tmp_prefix("m1"));
        assert!(tmp_decrypt_matches("m1_abcd.wav", &prefix)); // ours
        assert!(!tmp_decrypt_matches("m1_abcd.txt", &prefix)); // not a wav
        assert!(!tmp_decrypt_matches("m10_abcd.wav", &prefix)); // different meeting id (no cross-delete)
        assert!(!tmp_decrypt_matches("other_m1_abcd.wav", &prefix)); // prefix not at start
    }
}
