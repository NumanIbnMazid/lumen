//! Opt-in readable recording backups, independent of managed account sync.
mod files;
pub(crate) mod model;
#[cfg(test)]
mod tests;

use crate::db::DbHandle;
use files::{AudioCodec, DeviceAudio, RestorePreview};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::State;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupConfig {
    pub destination: String,
    pub automatic: bool,
    pub include_audio: bool,
    pub readable_content_acknowledged: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Job {
    fingerprint: Option<String>,
    saved_at: Option<i64>,
    path: Option<String>,
    error: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredState {
    config: BackupConfig,
    jobs: BTreeMap<String, Job>,
    #[serde(default)]
    cursor: Option<String>,
    last_error: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub config: BackupConfig,
    pub running: bool,
    pub saved_count: usize,
    pub failed_count: usize,
    pub last_saved_at: Option<i64>,
    pub last_saved_path: Option<String>,
    pub last_error: Option<String>,
}

pub struct PersonalBackup {
    root: PathBuf,
    recordings_root: Box<dyn Fn() -> PathBuf + Send + Sync>,
    state: Mutex<StoredState>,
    running: AtomicBool,
}
impl PersonalBackup {
    pub fn new(
        root: PathBuf,
        recordings_root: impl Fn() -> PathBuf + Send + Sync + 'static,
    ) -> Self {
        let path = root.join("personal-backup.json");
        let state = if !path.exists() {
            StoredState::default()
        } else {
            fs::symlink_metadata(&path).ok().filter(|m|m.is_file()&&!m.file_type().is_symlink()&&m.len()<=8*1024*1024)
                .and_then(|_|fs::read(&path).ok()).and_then(|bytes|serde_json::from_slice(&bytes).ok())
                .unwrap_or_else(||StoredState {last_error:Some("Personal backup settings could not be read. Choose your destination and save settings again.".into()),..Default::default()})
        };
        Self {
            root,
            recordings_root: Box::new(recordings_root),
            state: Mutex::new(state),
            running: AtomicBool::new(false),
        }
    }
    fn persist(&self, state: &StoredState) -> Result<(), String> {
        crate::crypto::create_private_dir_all(&self.root)
            .map_err(|_| "Could not save personal backup settings.")?;
        let temporary = self
            .root
            .join(format!(".personal-backup-{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            let bytes =
                serde_json::to_vec(state).map_err(|_| "Could not prepare backup status.")?;
            crate::crypto::write_private_file(&temporary, &bytes)
                .map_err(|_| "Could not save backup status.")?;
            fs::File::open(&temporary)
                .and_then(|f| f.sync_all())
                .map_err(|_| "Could not finish saving backup status.")?;
            fs::rename(&temporary, self.root.join("personal-backup.json"))
                .map_err(|_| "Could not save backup status.")
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result.map_err(str::to_string)
    }
    pub fn status(&self) -> Result<BackupStatus, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "Personal backup is busy. Try again.")?;
        let latest = state
            .jobs
            .values()
            .filter(|j| j.saved_at.is_some())
            .max_by_key(|j| j.saved_at);
        Ok(BackupStatus {
            config: state.config.clone(),
            running: self.running.load(Ordering::Acquire),
            saved_count: state.jobs.values().filter(|j| j.saved_at.is_some()).count(),
            failed_count: state.jobs.values().filter(|j| j.error.is_some()).count(),
            last_saved_at: latest.and_then(|j| j.saved_at),
            last_saved_path: latest.and_then(|j| j.path.clone()),
            last_error: state
                .last_error
                .clone()
                .or_else(|| state.jobs.values().find_map(|j| j.error.clone())),
        })
    }
    fn save_config(&self, mut config: BackupConfig) -> Result<BackupStatus, String> {
        if config.automatic && !config.readable_content_acknowledged {
            return Err("Confirm that readable recordings and text may be copied to this folder before enabling backup.".into());
        }
        let disabling_existing =
            !config.automatic && self.status()?.config.destination == config.destination;
        if !config.destination.is_empty() && !disabling_existing {
            let path = files::existing_directory(Path::new(&config.destination))?;
            self.validate_destination(&path)?;
            config.destination = path
                .to_str()
                .ok_or("This folder path is not supported.")?
                .into();
        } else if config.automatic && config.destination.is_empty() {
            return Err("Choose a backup folder first.".into());
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Personal backup is busy. Try again.")?;
        let mut next = state.clone();
        if next.config.destination != config.destination
            || next.config.include_audio != config.include_audio
        {
            next.jobs.clear();
            next.cursor = None;
        }
        next.config = config;
        next.last_error = None;
        self.persist(&next)?;
        *state = next;
        drop(state);
        self.status()
    }
    fn validate_destination(&self, path: &Path) -> Result<(), String> {
        for protected in [&self.root, &(self.recordings_root)()] {
            let mut ancestor = protected.as_path();
            let mut suffix = Vec::new();
            while !ancestor.exists() {
                let name = ancestor
                    .file_name()
                    .ok_or("Could not validate the local storage folder.")?;
                suffix.push(name.to_os_string());
                ancestor = ancestor
                    .parent()
                    .ok_or("Could not validate the local storage folder.")?;
            }
            let mut local = ancestor
                .canonicalize()
                .map_err(|_| "Could not validate the local storage folder.")?;
            for name in suffix.into_iter().rev() {
                local.push(name);
            }
            if path.starts_with(&local) || local.starts_with(path) {
                return Err("Choose a separate backup folder outside the application data and recordings folders.".into());
            }
        }
        Ok(())
    }
    fn error(&self, message: String) {
        if let Ok(mut state) = self.state.lock() {
            state.last_error = Some(message);
            let _ = self.persist(&state);
        }
    }
    fn run(
        &self,
        db: &DbHandle,
        manual: bool,
        only: Option<&str>,
        codec: &dyn AudioCodec,
    ) -> Result<(), String> {
        if self.running.swap(true, Ordering::AcqRel) {
            return Err("Personal backup is already running.".into());
        }
        struct Reset<'a>(&'a AtomicBool);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _reset = Reset(&self.running);
        let result: Result<(), String> = (|| {
            let mut ids = if let Some(id) = only {
                vec![id.to_string()]
            } else {
                db.personal_backup_candidates()
                    .map_err(|_| "Could not read the recording library.")?
            };
            // Rotate the next automatic batch so repeated failures cannot starve later recordings.
            if !manual {
                if let Some(cursor) = &self
                    .state
                    .lock()
                    .map_err(|_| "Personal backup is busy.")?
                    .cursor
                {
                    if let Some(index) = ids.iter().position(|id| id == cursor) {
                        let len = ids.len();
                        ids.rotate_left((index + 1) % len);
                    }
                }
            }
            let mut attempted = 0;
            for id in ids {
                let config = self.status()?.config;
                if !manual && !config.automatic {
                    break;
                }
                if !config.readable_content_acknowledged || config.destination.is_empty() {
                    return Err("Choose a folder and acknowledge readable content in Personal backup first.".into());
                }
                let destination = files::existing_directory(Path::new(&config.destination))?;
                self.validate_destination(&destination)?;
                let snapshot = match db.personal_backup_snapshot(&id) {
                    Ok(snapshot) => snapshot,
                    Err(_) => {
                        let mut state =
                            self.state.lock().map_err(|_| "Personal backup is busy.")?;
                        if state.config == config {
                            state.jobs.entry(id.clone()).or_default().error=Some("Could not read this completed recording. Retry after processing finishes.".into());
                            state.cursor = Some(id);
                            self.persist(&state)?;
                        }
                        attempted += 1;
                        if !manual && attempted >= 10 {
                            break;
                        }
                        continue;
                    }
                };
                let mut fingerprint_bytes = serde_json::to_vec(&snapshot.recording)
                    .map_err(|_| "Could not prepare this recording.")?;
                fingerprint_bytes.push(u8::from(config.include_audio));
                if config.include_audio {
                    if let Some(path) = &snapshot.audio_path {
                        if let Ok(meta) = fs::metadata(path) {
                            fingerprint_bytes.extend_from_slice(&meta.len().to_le_bytes());
                            if let Ok(modified) = meta.modified() {
                                if let Ok(epoch) = modified.duration_since(std::time::UNIX_EPOCH) {
                                    fingerprint_bytes
                                        .extend_from_slice(&epoch.as_nanos().to_le_bytes());
                                }
                            }
                        }
                    }
                }
                let fingerprint = files::hash(&fingerprint_bytes);
                let saved_path = {
                    let state = self.state.lock().map_err(|_| "Personal backup is busy.")?;
                    state
                        .jobs
                        .get(&id)
                        .filter(|job| {
                            job.fingerprint.as_deref() == Some(&fingerprint) && job.error.is_none()
                        })
                        .and_then(|job| job.path.clone())
                };
                if saved_path.as_ref().is_some_and(|path| {
                    if manual {
                        files::verify_bundle(Path::new(path)).is_ok()
                    } else {
                        files::revision_available(Path::new(path))
                    }
                }) {
                    continue;
                }
                let result = files::write_bundle(
                    Path::new(&config.destination),
                    &id,
                    &snapshot.recording,
                    snapshot.audio_path.as_deref(),
                    config.include_audio,
                    codec,
                );
                let mut state = self.state.lock().map_err(|_| "Personal backup is busy.")?;
                if state.config == config {
                    state.last_error = None;
                    state.cursor = Some(id.clone());
                    let job = state.jobs.entry(id).or_default();
                    match result {
                        Ok(path) => {
                            job.fingerprint = Some(fingerprint);
                            job.saved_at = Some(crate::db::now_ms());
                            job.path = Some(path.to_string_lossy().into());
                            job.error = None;
                        }
                        Err(error) => {
                            job.error = Some(error);
                        }
                    }
                    self.persist(&state)?;
                }
                attempted += 1;
                // Manual backup processes the full library; automatic work resumes next minute.
                if !manual && attempted >= 10 {
                    break;
                }
            }
            Ok(())
        })();
        if let Err(error) = &result {
            self.error(error.clone());
        }
        result
    }
    pub fn spawn(self: Arc<Self>, db: Arc<DbHandle>) {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            if self.status().is_ok_and(|s| s.config.automatic) {
                let _ = self.run(&db, false, None, &DeviceAudio);
            }
        });
    }
}

#[tauri::command]
pub fn get_personal_backup_status(
    service: State<'_, Arc<PersonalBackup>>,
) -> Result<BackupStatus, String> {
    service.status()
}
#[tauri::command]
pub fn set_personal_backup_config(
    config: BackupConfig,
    service: State<'_, Arc<PersonalBackup>>,
) -> Result<BackupStatus, String> {
    service.save_config(config)
}
#[tauri::command]
pub async fn run_personal_backup(
    service: State<'_, Arc<PersonalBackup>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<BackupStatus, String> {
    let service = service.inner().clone();
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.run(&db, true, None, &DeviceAudio)?;
        service.status()
    })
    .await
    .map_err(|_| "Personal backup could not finish.")?
}
#[tauri::command]
pub async fn export_personal_recording(
    meeting_id: String,
    service: State<'_, Arc<PersonalBackup>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<BackupStatus, String> {
    let service = service.inner().clone();
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.run(&db, true, Some(&meeting_id), &DeviceAudio)?;
        service.status()
    })
    .await
    .map_err(|_| "Personal backup could not finish.")?
}
#[tauri::command]
pub async fn preview_personal_backup(path: String) -> Result<RestorePreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        files::verify_bundle(Path::new(&path)).map(|b| b.preview)
    })
    .await
    .map_err(|_| "Could not preview this backup.")?
}
#[tauri::command]
pub async fn restore_personal_backup(
    path: String,
    token: String,
    confirmed: bool,
    db: State<'_, Arc<DbHandle>>,
) -> Result<String, String> {
    if !confirmed {
        return Err("Review and confirm the restore preview first.".into());
    }
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        files::restore_bundle(
            Path::new(&path),
            &token,
            &db,
            &crate::ipc::settings::resolved_recordings_directory(),
            &DeviceAudio,
        )
    })
    .await
    .map_err(|_| "Could not restore this recording.")?
}
#[tauri::command]
pub fn open_personal_backup_folder(service: State<'_, Arc<PersonalBackup>>) -> Result<(), String> {
    let config = service.status()?.config;
    let folder = files::existing_directory(Path::new(&config.destination))?;
    open::that(folder).map_err(|_| "Could not open the backup folder.".into())
}
