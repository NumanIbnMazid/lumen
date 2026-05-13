//! Local profile avatar import under `~/.lumen` (brief 0014 companion to Settings).

use std::path::{Path, PathBuf};

fn lumen_home() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".lumen")
}

/// Copies a user-selected image into `~/.lumen/profile_avatar.<ext>`. Returns the destination file
/// name (safe to store in Settings).
#[tauri::command]
pub fn import_profile_avatar(source_path: String) -> Result<String, String> {
    let src = Path::new(source_path.trim());
    if !src.is_file() {
        return Err("The selected file could not be read.".to_string());
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = match ext.as_str() {
        "jpg" | "jpeg" => "jpg",
        "png" => "png",
        "webp" => "webp",
        "gif" => "gif",
        _ => {
            return Err("Please choose a JPG, PNG, WebP, or GIF image.".to_string());
        }
    };
    let dest_name = format!("profile_avatar.{ext}");
    let dest = lumen_home().join(&dest_name);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    std::fs::copy(src, &dest).map_err(|e| format!("copy avatar: {e}"))?;
    Ok(dest_name)
}

/// Resolves a stored avatar file name to an absolute path when the file exists.
#[tauri::command]
pub fn resolve_profile_avatar_path(avatar_file_name: String) -> Result<Option<String>, String> {
    let t = avatar_file_name.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.contains('/') || t.contains('\\') || !t.starts_with("profile_avatar.") {
        return Err("Invalid avatar file name.".to_string());
    }
    let p = lumen_home().join(t);
    if p.is_file() {
        Ok(Some(p.to_string_lossy().into_owned()))
    } else {
        Ok(None)
    }
}

/// Removes `profile_avatar.*` files from `~/.lumen` (e.g. after account deletion).
pub fn remove_profile_avatar_files() {
    let dir = lumen_home();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("profile_avatar.") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
