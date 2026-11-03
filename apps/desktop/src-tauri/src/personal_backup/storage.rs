//! Bounded no-follow accounting. Counts logical file bytes, not remote cloud usage.
use super::files;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub bytes: u64,
    pub complete: bool,
    pub error: Option<String>,
}
impl Usage {
    fn unknown(bytes: u64) -> Self {
        Self {bytes,complete:false,error:Some("Storage could not be measured completely. Reconnect the folder and retry; links and oversized directory trees are not followed.".into())}
    }
}
pub fn measure(root: &Path) -> Usage {
    if !root.exists() {
        return match fs::symlink_metadata(root) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Usage {
                bytes: 0,
                complete: true,
                error: None,
            },
            _ => Usage::unknown(0),
        };
    }
    if files::existing_directory(root).is_err() {
        return Usage::unknown(0);
    }
    let start = Instant::now();
    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut count = 0;
    let mut bytes = 0u64;
    while let Some((path, depth)) = pending.pop() {
        if depth > 16 || start.elapsed() > Duration::from_secs(2) {
            return Usage::unknown(bytes);
        }
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(_) => return Usage::unknown(bytes),
        };
        for entry in entries {
            count += 1;
            if count > 20_000 || start.elapsed() > Duration::from_secs(2) {
                return Usage::unknown(bytes);
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => return Usage::unknown(bytes),
            };
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(_) => return Usage::unknown(bytes),
            };
            if meta.is_dir() {
                pending.push((entry.path(), depth + 1));
            } else if meta.is_file() {
                bytes = match bytes.checked_add(meta.len()) {
                    Some(bytes) => bytes,
                    None => return Usage::unknown(bytes),
                };
            } else {
                return Usage::unknown(bytes);
            }
        }
    }
    Usage {
        bytes,
        complete: true,
        error: None,
    }
}
pub fn backup_root(destination: &Path) -> PathBuf {
    destination.join("Lumen").join("Recordings")
}
pub const FREE_HEADROOM: u64 = 32 * 1024 * 1024;
pub fn capacity(
    usage: &Usage,
    free: Option<u64>,
    max: Option<u64>,
    required: u64,
) -> Result<(), &'static str> {
    if !usage.complete {
        return Err("measurement");
    }
    if max.is_some_and(|max| usage.bytes.saturating_add(required) > max) {
        return Err("limit");
    }
    if free.is_none() {
        return Err("measurement");
    }
    if free.is_some_and(|free| required.saturating_add(FREE_HEADROOM) > free) {
        return Err("free-space");
    }
    Ok(())
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DestinationUsage {
    pub id: String,
    pub usage: Usage,
    pub free_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStorage {
    pub app_data: Usage,
    pub recordings: Usage,
    pub destinations: Vec<DestinationUsage>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupRevision {
    pub path: String,
    pub bytes: u64,
    pub title: String,
    pub token: String,
    #[serde(skip)]
    pub cover: Option<(String, String)>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPreview {
    pub destination_id: String,
    pub revisions: Vec<CleanupRevision>,
    pub complete: bool,
    pub notice: String,
    pub deletion_available: bool,
    pub token: Option<String>,
}

#[cfg(test)]
pub fn preview_cleanup(id: &str, destination: &Path) -> Result<CleanupPreview, String> {
    preview_owned_cleanup(id, destination, None, None)
}
pub fn preview_owned_cleanup(
    id: &str,
    destination: &Path,
    owned: Option<&std::collections::BTreeMap<String, String>>,
    only_token: Option<&str>,
) -> Result<CleanupPreview, String> {
    let base = files::existing_directory(destination)?;
    let mut pending = vec![(backup_root(&base), 0)];
    let mut groups = std::collections::BTreeMap::<String, Vec<(i64, u8, CleanupRevision)>>::new();
    let start = Instant::now();
    let mut count = 0;
    let mut complete = true;
    'walk: while let Some((path, depth)) = pending.pop() {
        if depth > 5 || count > 2000 || start.elapsed() > Duration::from_secs(3) {
            complete = false;
            break;
        }
        if !path.exists() {
            continue;
        }
        if files::existing_directory(&path).is_err() {
            complete = false;
            continue;
        }
        if path.join("manifest.json").exists() {
            let Ok((bytes, manifest)) = files::read_manifest(&path) else {
                complete = false;
                continue;
            };
            if manifest.schema != super::model::MANIFEST_SCHEMA {
                continue;
            }
            let path_text = path.to_string_lossy().into_owned();
            let token = files::hash(&bytes);
            if owned.is_some_and(|owned| owned.get(&path_text) != Some(&token)) {
                continue;
            }
            let names = match fs::read_dir(&path).and_then(|entries| {
                entries
                    .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                    .collect::<Result<Vec<String>, _>>()
            }) {
                Ok(names) => names,
                Err(_) => {
                    complete = false;
                    continue;
                }
            };
            if names.len() != manifest.files.len() + 1
                || names
                    .iter()
                    .any(|name| name != "manifest.json" && !manifest.files.contains_key(name))
                || !files::revision_available(&path)
            {
                complete = false;
                continue;
            }
            let Some(size) = manifest
                .files
                .values()
                .try_fold(bytes.len() as u64, |total, entry| {
                    total.checked_add(entry.bytes)
                })
            else {
                complete = false;
                continue;
            };
            let selection = manifest.selection.expect("validated schema2 selection");
            let mask = u8::from(selection.transcript)
                | (u8::from(selection.summary) << 1)
                | (u8::from(selection.notes) << 2)
                | (u8::from(manifest.audio_status == "included") << 3);
            groups
                .entry(manifest.source_key.unwrap_or_default())
                .or_default()
                .push((
                    manifest.exported_at.unwrap_or_default(),
                    mask,
                    CleanupRevision {
                        path: path_text,
                        bytes: size,
                        title: String::new(),
                        token,
                        cover: None,
                    },
                ));
            continue;
        }
        for entry in fs::read_dir(&path).map_err(|_| "Could not read the backup folder.")? {
            count += 1;
            if count > 2000 {
                complete = false;
                break 'walk;
            }
            let entry = entry.map_err(|_| "Could not inspect the backup folder.")?;
            let metadata = fs::symlink_metadata(entry.path())
                .map_err(|_| "Could not inspect the backup folder.")?;
            if metadata.is_dir() {
                pending.push((entry.path(), depth + 1));
            } else {
                complete = false;
            }
        }
    }
    let mut revisions = Vec::new();
    let mut hashed = 0u64;
    if complete {
        'groups: for group in groups.values() {
            for (time, mask, item) in group {
                if only_token.is_some_and(|token| token != item.token) {
                    continue;
                }
                let Some((_, _, cover)) = group
                    .iter()
                    .filter(|(new_time, new_mask, _)| new_time > time && new_mask & mask == *mask)
                    .max_by_key(|(time, _, _)| *time)
                else {
                    continue;
                };
                let pair_bytes = item.bytes.saturating_add(cover.bytes);
                if hashed.saturating_add(pair_bytes) > 2 * 1024 * 1024 * 1024
                    || revisions.len() >= 100
                {
                    break 'groups;
                }
                hashed += pair_bytes;
                let verified = files::verify_bundle(Path::new(&item.path));
                let verified_cover = files::verify_bundle(Path::new(&cover.path));
                match (verified, verified_cover) {
                    (Ok(bundle), Ok(newer))
                        if bundle.preview.token == item.token
                            && newer.preview.token == cover.token =>
                    {
                        let mut item = item.clone();
                        item.title = bundle.data.title;
                        item.cover = Some((cover.path.clone(), cover.token.clone()));
                        revisions.push(item);
                    }
                    _ => {
                        complete = false;
                        revisions.clear();
                        break 'groups;
                    }
                }
            }
        }
    }
    Ok(CleanupPreview{destination_id:id.into(),revisions,complete,notice:"A bounded batch of verified older copies is shown. No files have been removed. Original recordings and newest content copies are excluded.".into(),deletion_available:false,token:None})
}
