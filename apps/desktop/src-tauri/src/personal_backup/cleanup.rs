//! Explicit, installation-owned cleanup. Never recursively remove a revision.
use super::{files, storage, BackupDestination, PersonalBackup};
#[cfg(unix)]
pub(super) mod unix;
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone)]
pub(super) struct Plan {
    id: String,
    config: BackupDestination,
    token: String,
    expires: i64,
    revisions: Vec<storage::CleanupRevision>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub removed_count: usize,
    pub freed_bytes: u64,
    pub remaining_count: usize,
    pub notice: String,
}

pub(super) fn preview(
    service: &PersonalBackup,
    id: &str,
    root: &Path,
    config: &BackupDestination,
) -> Result<storage::CleanupPreview, String> {
    let owned = service
        .state
        .lock()
        .map_err(|_| "Personal backup is busy.")?
        .destinations
        .get(id)
        .map(|data| data.owned_revisions.clone())
        .unwrap_or_default();
    let mut preview = storage::preview_owned_cleanup(id, root, Some(&owned), None)?;
    preview
        .revisions
        .retain(|item| owned_files(Path::new(&item.path), &item.token).is_ok());
    preview.deletion_available = cfg!(unix) && preview.complete && !preview.revisions.is_empty();
    preview.notice="Only older copies written by this installation are eligible. The newest copy of every included content type, original recordings and unrelated files are kept. Cloud-client deletions may propagate to other devices.".into();
    if !cfg!(unix) {
        preview.notice="Cleanup execution is unavailable on this platform. This preview is read-only; no files were removed.".into();
    }
    let mut pending = service
        .cleanup_plan
        .lock()
        .map_err(|_| "Personal backup is busy.")?;
    *pending = None;
    if preview.deletion_available {
        let token = uuid::Uuid::new_v4().to_string();
        *pending = Some(Plan {
            id: id.into(),
            config: config.clone(),
            token: token.clone(),
            expires: crate::db::now_ms() + 10 * 60 * 1000,
            revisions: preview.revisions.clone(),
        });
        preview.token = Some(token);
    }
    Ok(preview)
}
/// Hash-verified exact regular-file allowlist, with no hardlink alias to user files.
fn owned_files(path: &Path, token: &str) -> Result<Vec<(String, files::FileEntry)>, String> {
    let base = files::existing_directory(path)?;
    let (bytes, manifest) = files::read_manifest(&base)?;
    if manifest.schema != super::model::MANIFEST_SCHEMA || files::hash(&bytes) != token {
        return Err("The backup changed after preview. Preview cleanup again.".into());
    }
    let expected = manifest.files.len() + 1;
    let mut count = 0usize;
    for entry in fs::read_dir(&base).map_err(|_| "Could not inspect backup files.")? {
        count += 1;
        if count > expected {
            return Err("The backup contains unrelated files and cannot be removed.".into());
        }
        let entry = entry.map_err(|_| "Could not inspect backup files.")?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or("The backup contains an unsupported file name.")?;
        if name != "manifest.json" && !manifest.files.contains_key(name) {
            return Err("The backup contains unrelated files and cannot be removed.".into());
        }
        let metadata =
            fs::symlink_metadata(entry.path()).map_err(|_| "Could not inspect backup files.")?;
        if !metadata.is_file() {
            return Err("Linked or non-file backup contents cannot be removed.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.nlink() != 1 {
                return Err("Linked backup contents cannot be removed.".into());
            }
        }
    }
    if count != expected {
        return Err("The backup is incomplete and cannot be removed.".into());
    }
    files::verify_bundle(&base)?;
    let mut entries: Vec<_> = manifest.files.into_iter().collect();
    entries.push((
        "manifest.json".into(),
        files::FileEntry {
            bytes: bytes.len() as u64,
            sha256: files::hash(&bytes),
        },
    ));
    Ok(entries)
}
pub(super) fn execute(
    service: &PersonalBackup,
    id: &str,
    token: &str,
    selected: &[String],
    confirmed: bool,
    cloud_ack: bool,
) -> Result<CleanupResult, String> {
    if !cfg!(unix) {
        return Err(
            "Cleanup execution is unavailable on this platform. No files were removed.".into(),
        );
    }
    if !confirmed || (id == "cloud" && !cloud_ack) {
        return Err("Review the selected copies and confirm deletion, including cloud-client propagation when applicable.".into());
    }
    if selected.is_empty()
        || selected.len() > 100
        || selected.iter().collect::<HashSet<_>>().len() != selected.len()
    {
        return Err("Select between one and one hundred distinct copies from the preview.".into());
    }
    let _operation = service.begin()?;
    let plan = service
        .cleanup_plan
        .lock()
        .map_err(|_| "Personal backup is busy.")?
        .take()
        .ok_or("Preview backup cleanup again before deleting copies.")?;
    let status = service.status()?;
    let config = status.config.get(id)?;
    if plan.id != id
        || plan.token != token
        || plan.config != *config
        || plan.expires < crate::db::now_ms()
    {
        return Err("The cleanup preview expired or settings changed. Preview again.".into());
    }
    let root = files::existing_directory(Path::new(&config.destination))?;
    service.validate_destination(&root)?;
    let registry = service
        .state
        .lock()
        .map_err(|_| "Personal backup is busy.")?
        .destinations
        .get(id)
        .ok_or("No owned backups are available for cleanup.")?
        .owned_revisions
        .clone();
    let current = storage::preview_owned_cleanup(id, &root, Some(&registry), None)?;
    if !current.complete {
        return Err("The folder could not be verified completely. Nothing was removed; preview again after checking it.".into());
    }
    let mut requested = Vec::<PathBuf>::new();
    for token in selected {
        let prior = plan
            .revisions
            .iter()
            .find(|item| &item.token == token)
            .ok_or("A selected copy was not in this preview.")?;
        if registry.get(&prior.path) != Some(token)
            || !current
                .revisions
                .iter()
                .any(|item| item.path == prior.path && item.token == *token)
        {
            return Err("A selected copy changed or is no longer obsolete. Nothing was removed; preview again.".into());
        }
        let path = files::existing_directory(Path::new(&prior.path))?;
        if !path.starts_with(storage::backup_root(&root)) {
            return Err("A selected copy is outside the owned backup folder.".into());
        }
        owned_files(&path, token)?;
        requested.push(path);
    }
    let mut removed = 0;
    let mut freed = 0;
    let mut partial = false;
    for (path, token) in requested.iter().zip(selected) {
        let fresh = match storage::preview_owned_cleanup(id, &root, Some(&registry), Some(token)) {
            Ok(value) => value,
            Err(_) => {
                partial = true;
                break;
            }
        };
        let Some(candidate) = fresh
            .revisions
            .iter()
            .find(|item| item.token == *token && Path::new(&item.path) == path)
        else {
            partial = true;
            break;
        };
        if !fresh.complete {
            partial = true;
            break;
        }
        let Some((cover, cover_token)) = &candidate.cover else {
            partial = true;
            break;
        };
        #[cfg(unix)]
        let removal = unix::remove_revision(path, token, Path::new(cover), cover_token);
        #[cfg(not(unix))]
        let removal: Result<(bool, u64), String> = {
            let _ = (cover, cover_token);
            Err("Cleanup is unavailable.".into())
        };
        match removal {
            Ok((complete, bytes)) => {
                freed += bytes;
                if complete {
                    removed += 1;
                } else {
                    partial = true;
                }
            }
            Err(_) => {
                partial = true;
                break;
            }
        }
        if let Ok(mut state) = service.state.lock() {
            if let Some(destination) = state.destinations.get_mut(id) {
                destination
                    .owned_revisions
                    .remove(&path.to_string_lossy().into_owned());
            }
            if service.persist(&state).is_err() {
                partial = true;
                break;
            }
        }
        if partial {
            break;
        }
    }
    Ok(CleanupResult {removed_count:removed,freed_bytes:freed,remaining_count:selected.len()-removed,notice:if partial {"Some selected copies could not be fully removed. Review any Cleanup pending folders before retrying. Original recordings and newer backups were kept."}else{"Selected older copies were removed. Reported bytes are logical file bytes; physical free space and cloud quota may update differently."}.into()})
}
