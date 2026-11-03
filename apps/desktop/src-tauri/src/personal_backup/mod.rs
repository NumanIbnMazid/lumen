//! Opt-in readable recording backups, independent of managed account sync.
mod cleanup;
mod files;
pub(crate) mod model;
mod storage;
#[cfg(test)]
mod tests;
use crate::db::DbHandle;
use files::{AudioCodec, DeviceAudio, RestorePreview};
use model::ContentSelection;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::State;

fn yes() -> bool {
    true
}
fn default_cap() -> Option<u64> {
    Some(5 * 1024 * 1024 * 1024)
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupDestination {
    pub destination: String,
    pub automatic: bool,
    pub include_audio: bool,
    pub readable_content_acknowledged: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "yes")]
    pub include_transcript: bool,
    #[serde(default = "yes")]
    pub include_summary: bool,
    #[serde(default = "yes")]
    pub include_notes: bool,
    #[serde(default)]
    pub max_bytes: Option<u64>,
}
impl Default for BackupDestination {
    fn default() -> Self {
        Self {
            destination: String::new(),
            automatic: false,
            include_audio: false,
            readable_content_acknowledged: false,
            enabled: false,
            include_transcript: true,
            include_summary: true,
            include_notes: true,
            max_bytes: default_cap(),
        }
    }
}
impl BackupDestination {
    fn selection(&self) -> ContentSelection {
        ContentSelection {
            transcript: self.include_transcript,
            summary: self.include_summary,
            notes: self.include_notes,
            audio: self.include_audio,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupConfig {
    pub local: BackupDestination,
    pub cloud: BackupDestination,
}
impl BackupConfig {
    fn get(&self, id: &str) -> Result<&BackupDestination, String> {
        match id {
            "local" => Ok(&self.local),
            "cloud" => Ok(&self.cloud),
            _ => Err("Choose a valid backup destination.".into()),
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Job {
    fingerprint: Option<String>,
    saved_at: Option<i64>,
    path: Option<String>,
    error: Option<String>,
    #[serde(default)]
    partial: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DestinationState {
    jobs: BTreeMap<String, Job>,
    cursor: Option<String>,
    last_error: Option<String>,
    pause_reason: Option<String>,
    #[serde(default)]
    owned_revisions: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredState {
    config: BackupConfig,
    #[serde(default)]
    destinations: BTreeMap<String, DestinationState>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyState {
    config: BackupDestination,
    jobs: BTreeMap<String, Job>,
    #[serde(default)]
    cursor: Option<String>,
    last_error: Option<String>,
}
fn decode_state(bytes: &[u8]) -> Result<StoredState, ()> {
    if let Ok(state) = serde_json::from_slice::<StoredState>(bytes) {
        return Ok(state);
    }
    let legacy: LegacyState = serde_json::from_slice(bytes).map_err(|_| ())?;
    let mut local = legacy.config;
    local.enabled = !local.destination.is_empty() && local.readable_content_acknowledged;
    Ok(StoredState {
        config: BackupConfig {
            local,
            cloud: BackupDestination::default(),
        },
        destinations: BTreeMap::from([(
            "local".into(),
            DestinationState {
                jobs: legacy.jobs,
                cursor: legacy.cursor,
                last_error: legacy.last_error,
                pause_reason: None,
                owned_revisions: BTreeMap::new(),
            },
        )]),
    })
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DestinationStatus {
    pub id: String,
    pub saved_count: usize,
    pub failed_count: usize,
    pub partial_count: usize,
    pub last_saved_at: Option<i64>,
    pub last_saved_path: Option<String>,
    pub last_error: Option<String>,
    pub paused: bool,
    pub pause_reason: Option<String>,
    pub notice: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub config: BackupConfig,
    pub running: bool,
    pub destinations: Vec<DestinationStatus>,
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
    cleanup_plan: Mutex<Option<cleanup::Plan>>,
}
struct Operation<'a>(&'a AtomicBool, Option<fs::File>);
impl Drop for Operation<'_> {
    fn drop(&mut self) {
        if let Some(file) = &self.1 {
            let _ = fs4::fs_std::FileExt::unlock(file);
        }
        self.0.store(false, Ordering::Release);
    }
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
            fs::symlink_metadata(&path).ok().filter(|m|m.is_file()&&!m.file_type().is_symlink()&&m.len()<=8*1024*1024).and_then(|_|fs::read(&path).ok()).and_then(|bytes|decode_state(&bytes).ok()).unwrap_or_else(||StoredState {destinations:BTreeMap::from([("local".into(),DestinationState {last_error:Some("Personal backup settings could not be read. Choose folders and save settings again.".into()),..Default::default()})]),..Default::default()})
        };
        Self {
            root,
            recordings_root: Box::new(recordings_root),
            state: Mutex::new(state),
            running: AtomicBool::new(false),
            cleanup_plan: Mutex::new(None),
        }
    }
    fn begin(&self) -> Result<Operation<'_>, String> {
        self.begin_mode(false)
    }
    fn begin_mode(&self, resetting: bool) -> Result<Operation<'_>, String> {
        if self.running.swap(true, Ordering::AcqRel) {
            return Err(
                "Personal backup is busy. Wait for the current operation to finish.".into(),
            );
        }
        let mut operation = Operation(&self.running, None);
        crate::crypto::create_private_dir_all(&self.root)
            .map_err(|_| "Could not access backup state.")?;
        let path = self.root.join("personal-backup.lock");
        if fs::symlink_metadata(&path).is_ok_and(|metadata| !metadata.is_file()) {
            return Err("Backup state lock is unsafe.".into());
        }
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(&path)
            .map_err(|_| "Could not lock backup state.")?;
        let metadata =
            fs::symlink_metadata(&path).map_err(|_| "Could not inspect backup state lock.")?;
        if !metadata.is_file() {
            return Err("Backup state lock is unsafe.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let opened = file
                .metadata()
                .map_err(|_| "Could not inspect backup lock.")?;
            if metadata.ino() != opened.ino()
                || metadata.dev() != opened.dev()
                || opened.nlink() != 1
            {
                return Err("Backup state lock is unsafe.".into());
            }
        }
        fs4::fs_std::FileExt::try_lock_exclusive(&file).map_err(|_| {
            "Another Lumen process is using backup settings. Retry when it finishes."
        })?;
        operation.1 = Some(file);
        let stored = self.root.join("personal-backup.json");
        match fs::symlink_metadata(&stored) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let config = self.status()?.config;
                if !resetting && (config.local.enabled || config.cloud.enabled) {
                    return Err("Backup settings were removed. Review and save settings before continuing.".into());
                }
            }
            Ok(metadata) if metadata.is_file() && metadata.len() <= 8 * 1024 * 1024 => {
                match fs::read(&stored).ok().and_then(|bytes| decode_state(&bytes).ok()) {
                    Some(state) => *self.state.lock().map_err(|_| "Personal backup is busy.")? = state,
                    None if resetting => {},
                    None => return Err("Backup settings changed or could not be read. Review and save settings before continuing.".into()),
                }
            }
            _ if resetting => {},
            _ => return Err("Backup settings are unavailable or unsafe. Review and save settings before continuing.".into()),
        }
        Ok(operation)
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
            if bytes.len() > 8 * 1024 * 1024 {
                return Err("Backup history reached its safe metadata limit. Review older registered copies before continuing.");
            }
            crate::crypto::write_private_file(&temporary, &bytes)
                .map_err(|_| "Could not save backup status.")?;
            fs::File::open(&temporary)
                .and_then(|file| file.sync_all())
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
        let state = self.state.lock().map_err(|_| "Personal backup is busy.")?;
        let destinations:[DestinationStatus;2]=["local","cloud"].map(|id|{
            let empty=DestinationState::default();let data=state.destinations.get(id).unwrap_or(&empty);
            let latest=data.jobs.values().filter(|job|job.saved_at.is_some()).max_by_key(|job|job.saved_at);
            let partial_count=data.jobs.values().filter(|job|job.partial).count();
            DestinationStatus {id:id.into(),saved_count:data.jobs.values().filter(|job|job.saved_at.is_some()).count(),failed_count:data.jobs.values().filter(|job|job.error.is_some()&&!job.partial).count(),partial_count,last_saved_at:latest.and_then(|job|job.saved_at),last_saved_path:latest.and_then(|job|job.path.clone()),last_error:data.last_error.clone().or_else(||data.jobs.values().find_map(|job|job.error.clone())),paused:data.pause_reason.is_some(),pause_reason:data.pause_reason.clone(),notice:(partial_count>0).then(||"Selected text was saved, but requested audio was unavailable. The original was kept. Retry after checking the recording or turn off audio.".into())}
        });
        let latest = destinations
            .iter()
            .max_by_key(|status| status.last_saved_at);
        Ok(BackupStatus {
            config: state.config.clone(),
            running: self.running.load(Ordering::Acquire),
            saved_count: destinations.iter().map(|s| s.saved_count).sum(),
            failed_count: destinations.iter().map(|s| s.failed_count).sum(),
            last_saved_at: latest.and_then(|s| s.last_saved_at),
            last_saved_path: latest.and_then(|s| s.last_saved_path.clone()),
            last_error: destinations.iter().find_map(|s| s.last_error.clone()),
            destinations: destinations.to_vec(),
        })
    }
    fn save_config(&self, mut config: BackupConfig) -> Result<BackupStatus, String> {
        let operation = self.begin_mode(true)?;
        let previous = self.status()?.config;
        for (id, destination) in [("local", &mut config.local), ("cloud", &mut config.cloud)] {
            if destination
                .max_bytes
                .is_some_and(|n| n == 0 || n > 9_007_199_254_740_991)
            {
                return Err("Set a positive storage limit within the supported range.".into());
            }
            if destination.enabled {
                if !destination.readable_content_acknowledged {
                    return Err(
                        "Acknowledge readable content before enabling this destination.".into(),
                    );
                }
                if !destination.selection().has_text() && !destination.include_audio {
                    return Err("Choose at least one content type for this destination.".into());
                }
                if !destination.automatic
                    && previous.get(id)?.destination == destination.destination
                {
                    continue;
                }
                let path = files::existing_directory(Path::new(&destination.destination))?;
                self.validate_destination(&path)?;
                destination.destination = path
                    .to_str()
                    .ok_or("This folder path is not supported.")?
                    .into();
            }
        }
        if !config.local.destination.is_empty() && !config.cloud.destination.is_empty() {
            let local = Path::new(&config.local.destination);
            let cloud = Path::new(&config.cloud.destination);
            if local.starts_with(cloud) || cloud.starts_with(local) {
                return Err(
                    "Choose separate non-overlapping local and cloud-client folders.".into(),
                );
            }
        }
        let mut state = self.state.lock().map_err(|_| "Personal backup is busy.")?;
        let mut next = state.clone();
        for id in ["local", "cloud"] {
            let old = next.config.get(id)?;
            let new = config.get(id)?;
            if old.destination != new.destination || old.selection() != new.selection() {
                if let Some(data) = next.destinations.get_mut(id) {
                    data.jobs.clear();
                    data.cursor = None;
                }
            }
            if let Some(data) = next.destinations.get_mut(id) {
                data.last_error = None;
                data.pause_reason = None;
            }
        }
        next.config = config;
        self.persist(&next)?;
        *state = next;
        drop(state);
        drop(operation);
        self.status()
    }
    #[cfg(test)]
    fn save_local_config(&self, local: BackupDestination) -> Result<BackupStatus, String> {
        let mut config = self.status()?.config;
        config.local = local;
        self.save_config(config)
    }
    fn validate_destination(&self, path: &Path) -> Result<(), String> {
        for protected in [&self.root, &(self.recordings_root)()] {
            let mut ancestor = protected.as_path();
            let mut suffix = Vec::new();
            while !ancestor.exists() {
                suffix.push(
                    ancestor
                        .file_name()
                        .ok_or("Could not validate the local storage folder.")?
                        .to_os_string(),
                );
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
    fn save_destination_state(&self, id: &str, data: DestinationState) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "Personal backup is busy.")?;
        state.destinations.insert(id.into(), data);
        self.persist(&state)
    }
    #[cfg(test)]
    fn run(
        &self,
        db: &DbHandle,
        manual: bool,
        only: Option<&str>,
        codec: &dyn AudioCodec,
    ) -> Result<(), String> {
        self.run_destinations(db, manual, only, None, codec)
    }
    fn run_destinations(
        &self,
        db: &DbHandle,
        manual: bool,
        only: Option<&str>,
        selected: Option<&str>,
        codec: &dyn AudioCodec,
    ) -> Result<(), String> {
        let _operation = self.begin()?;
        if let Some(id) = selected {
            self.status()?.config.get(id)?;
        }
        let mut errors = Vec::new();
        let mut successful = 0;
        let mut enabled = 0;
        for id in ["local", "cloud"] {
            if selected.is_some_and(|selected| selected != id) {
                continue;
            }
            let config = self.status()?.config.get(id)?.clone();
            if !config.enabled || (!manual && !config.automatic) {
                continue;
            }
            enabled += 1;
            let mut data = self
                .state
                .lock()
                .map_err(|_| "Personal backup is busy.")?
                .destinations
                .get(id)
                .cloned()
                .unwrap_or_default();
            data.last_error = None;
            data.pause_reason = None;
            match self.run_destination(db, manual, only, id, &mut data, codec) {
                Ok(()) => successful += 1,
                Err(error) => {
                    data.last_error = Some(error.clone());
                    if data.pause_reason.is_none() {
                        data.pause_reason = Some("unavailable".into());
                    }
                    errors.push(error);
                }
            }
            self.save_destination_state(id, data)?;
        }
        if manual && enabled == 0 {
            return Err("Enable and acknowledge a backup destination in Settings first.".into());
        }
        if successful == 0 && !errors.is_empty() {
            return Err(errors.remove(0));
        }
        Ok(())
    }
    fn run_destination(
        &self,
        db: &DbHandle,
        manual: bool,
        only: Option<&str>,
        destination_id: &str,
        state: &mut DestinationState,
        codec: &dyn AudioCodec,
    ) -> Result<(), String> {
        let config = self.status()?.config.get(destination_id)?.clone();
        if !config.readable_content_acknowledged {
            return Err("Acknowledge readable content before backing up.".into());
        }
        let destination = files::existing_directory(Path::new(&config.destination))?;
        self.validate_destination(&destination)?;
        let mut usage = storage::measure(&storage::backup_root(&destination));
        let ids = if let Some(id) = only {
            vec![id.into()]
        } else {
            db.personal_backup_batch(state.cursor.as_deref(), if manual { 25 } else { 10 })
                .map_err(|_| "Could not read the recording library.")?
        };
        let started = Instant::now();
        for id in ids {
            if started.elapsed() > Duration::from_secs(30) {
                break;
            }
            state.cursor = Some(id.clone());
            self.save_destination_state(destination_id, state.clone())?;
            let snapshot = match db.personal_backup_snapshot(&id) {
                Ok(snapshot) => snapshot,
                Err(_) => {
                    state.jobs.entry(id).or_default().error = Some(
                        "Could not read this completed recording. Retry after processing finishes."
                            .into(),
                    );
                    continue;
                }
            };
            let projected = config.selection().project(&snapshot.recording);
            let mut fingerprint_bytes =
                serde_json::to_vec(&projected).map_err(|_| "Could not prepare this recording.")?;
            fingerprint_bytes.extend_from_slice(&model::MANIFEST_SCHEMA.to_le_bytes());
            fingerprint_bytes.extend_from_slice(
                &serde_json::to_vec(&config.selection())
                    .map_err(|_| "Could not prepare content selection.")?,
            );
            if config.include_audio {
                if let Some(path) = &snapshot.audio_path {
                    if let Ok(meta) = fs::symlink_metadata(path) {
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
            let previous = state
                .jobs
                .get(&id)
                .filter(|job| job.fingerprint.as_deref() == Some(&fingerprint));
            if previous.is_some_and(|job| {
                !job.partial
                    && job.error.is_none()
                    && job.path.as_ref().is_some_and(|path| {
                        if manual {
                            files::verify_bundle(Path::new(path)).is_ok()
                        } else {
                            files::revision_available(Path::new(path))
                        }
                    })
            }) {
                continue;
            }
            let previous_partial = previous
                .filter(|job| job.partial)
                .and_then(|job| job.path.clone());
            let estimate = match files::estimated_bytes(
                &projected,
                config.selection(),
                snapshot.audio_path.as_deref(),
            ) {
                Ok(size) => size,
                Err(error) => {
                    state.jobs.entry(id).or_default().error = Some(error);
                    continue;
                }
            };
            if let Err(reason) = storage::capacity(
                &usage,
                fs4::available_space(&destination).ok(),
                config.max_bytes,
                estimate,
            ) {
                state.pause_reason = Some(reason.into());
                return Err(match reason {"limit"=>"Backup paused at the configured storage limit. Increase the limit or review older backups.","free-space"=>"Backup paused because the drive needs more free space.",_=>"Backup paused because folder usage or free space could not be measured completely."}.into());
            }
            let result = files::write_selected_bundle(
                &destination,
                &id,
                &projected,
                snapshot.audio_path.as_deref(),
                config.selection(),
                codec,
                previous_partial.as_deref().map(Path::new),
            );
            let job = state.jobs.entry(id).or_default();
            match result {
                Ok(result) => {
                    let reused = job.path.as_deref() == result.path.to_str();
                    job.fingerprint = Some(fingerprint);
                    job.saved_at = Some(crate::db::now_ms());
                    job.path = Some(result.path.to_string_lossy().into());
                    let (manifest, _) = files::read_manifest(&result.path)?;
                    state
                        .owned_revisions
                        .insert(result.path.to_string_lossy().into(), files::hash(&manifest));
                    job.partial = result.partial;
                    job.error=result.partial.then(||"Selected text was saved; requested audio was unavailable. Retry after checking the recording.".into());
                    if !reused {
                        usage.bytes = usage.bytes.saturating_add(estimate);
                    }
                }
                Err(error) => {
                    job.error = Some(error);
                    job.partial = false;
                }
            }
        }
        self.save_destination_state(destination_id, state.clone())?;
        Ok(())
    }
    fn storage(&self) -> Result<storage::BackupStorage, String> {
        let config = self.status()?.config;
        let destinations = ["local", "cloud"]
            .into_iter()
            .map(|id| {
                let config = config.get(id).expect("fixed destination");
                let path = Path::new(&config.destination);
                let valid = !config.destination.is_empty()
                    && files::existing_directory(path).is_ok()
                    && self.validate_destination(path).is_ok();
                storage::DestinationUsage {
                    id: id.into(),
                    usage: if valid {
                        storage::measure(&storage::backup_root(path))
                    } else {
                        storage::Usage {
                            bytes: 0,
                            complete: false,
                            error: Some("Choose an available backup folder.".into()),
                        }
                    },
                    free_bytes: valid.then(|| fs4::available_space(path).ok()).flatten(),
                    max_bytes: config.max_bytes,
                }
            })
            .collect();
        Ok(storage::BackupStorage {
            app_data: storage::measure(&self.root),
            recordings: storage::measure(&(self.recordings_root)()),
            destinations,
        })
    }
    pub fn spawn(self: Arc<Self>, db: Arc<DbHandle>) {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            let _ = self.run_destinations(&db, false, None, None, &DeviceAudio);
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
    destination_id: Option<String>,
    service: State<'_, Arc<PersonalBackup>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<BackupStatus, String> {
    let service = service.inner().clone();
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.run_destinations(&db, true, None, destination_id.as_deref(), &DeviceAudio)?;
        service.status()
    })
    .await
    .map_err(|_| "Personal backup could not finish.")?
}
#[tauri::command]
pub async fn export_personal_recording(
    meeting_id: String,
    destination_id: Option<String>,
    service: State<'_, Arc<PersonalBackup>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<BackupStatus, String> {
    let service = service.inner().clone();
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.run_destinations(
            &db,
            true,
            Some(&meeting_id),
            destination_id.as_deref(),
            &DeviceAudio,
        )?;
        service.status()
    })
    .await
    .map_err(|_| "Personal backup could not finish.")?
}
#[tauri::command]
pub async fn get_personal_backup_storage(
    service: State<'_, Arc<PersonalBackup>>,
) -> Result<storage::BackupStorage, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.storage())
        .await
        .map_err(|_| "Could not measure storage.")?
}
#[tauri::command]
pub async fn preview_personal_backup_cleanup(
    destination_id: String,
    service: State<'_, Arc<PersonalBackup>>,
) -> Result<storage::CleanupPreview, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _operation = service.begin()?;
        let status = service.status()?;
        let config = status.config.get(&destination_id)?;
        let path = files::existing_directory(Path::new(&config.destination))?;
        service.validate_destination(&path)?;
        cleanup::preview(&service, &destination_id, &path, config)
    })
    .await
    .map_err(|_| "Could not preview backup cleanup.")?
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
pub fn open_personal_backup_folder(
    destination_id: Option<String>,
    service: State<'_, Arc<PersonalBackup>>,
) -> Result<(), String> {
    let status = service.status()?;
    let config = status
        .config
        .get(destination_id.as_deref().unwrap_or("local"))?;
    let folder = files::existing_directory(Path::new(&config.destination))?;
    service.validate_destination(&folder)?;
    open::that(folder).map_err(|_| "Could not open the backup folder.".into())
}

#[tauri::command]
pub async fn cleanup_personal_backups(
    destination_id: String,
    token: String,
    revision_tokens: Vec<String>,
    confirmed: bool,
    cloud_deletion_acknowledged: bool,
    service: State<'_, Arc<PersonalBackup>>,
) -> Result<cleanup::CleanupResult, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        cleanup::execute(
            &service,
            &destination_id,
            &token,
            &revision_tokens,
            confirmed,
            cloud_deletion_acknowledged,
        )
    })
    .await
    .map_err(|_| "Backup cleanup could not finish. Review the folder before retrying.")?
}
