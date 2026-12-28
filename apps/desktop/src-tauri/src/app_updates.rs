//! Fetch signed releases in the background. Install only on the main window's
//! normal quit path, after its sync flush and off the UI thread.
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Notify;

mod github;

const PUBLIC_FEED: &str =
    "https://github.com/NumanIbnMazid/lumen/releases/latest/download/latest.json";
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const FEED_ERROR: &str = "Could not check the release feed. Try again later.";

#[derive(Clone, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum Status {
    Disabled,
    Checking,
    Current,
    Downloading(String),
    Ready(String),
    Error(&'static str),
}

struct Pending {
    update: Update,
    verified: VerifiedDownload,
}

struct VerifiedDownload {
    payload: File,
    hash: [u8; 32],
}

impl VerifiedDownload {
    fn stage(bytes: &[u8]) -> std::io::Result<Self> {
        let mut payload = tempfile::tempfile()?;
        payload.write_all(bytes)?;
        Ok(Self {
            payload,
            hash: Sha256::digest(bytes).into(),
        })
    }

    fn read(mut self) -> std::io::Result<Vec<u8>> {
        self.payload.rewind()?;
        let mut bytes = Vec::new();
        self.payload.read_to_end(&mut bytes)?;
        // Update::install does not repeat the signature check performed by download.
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != self.hash {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
}

struct Session {
    status: Status,
    pending: Option<Pending>,
    include_prereleases: Option<bool>,
    revision: u64,
    installing: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(flatten)]
    status: Status,
    include_prereleases: Option<bool>,
    revision: u64,
}

impl Session {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            status: self.status.clone(),
            include_prereleases: self.include_prereleases,
            revision: self.revision,
        }
    }

    fn change_channel(&mut self, include: bool) {
        self.include_prereleases = Some(include);
        self.revision += 1;
        self.pending = None;
        self.status = Status::Checking;
    }

    fn finish(&mut self, revision: u64, result: Result<Option<Pending>, &'static str>) {
        if revision != self.revision {
            return;
        }
        self.status = match result {
            Ok(Some(pending)) => {
                let version = pending.update.version.clone();
                self.pending = Some(pending);
                Status::Ready(version)
            }
            Ok(None) => Status::Current,
            Err(error) => Status::Error(error),
        };
    }
}

struct Updates {
    session: Mutex<Session>,
    check: Notify,
}

fn channel_file() -> PathBuf {
    crate::runtime_paths::lumen_data_dir().join("include-prerelease-updates")
}

pub fn setup(app: &mut tauri::App) -> tauri::Result<()> {
    let config = app.config().plugins.0.get("updater");
    let enabled = !cfg!(debug_assertions)
        && config
            .and_then(|v| v["pubkey"].as_str())
            .is_some_and(|s| !s.is_empty())
        && tauri::utils::platform::bundle_type().is_some();
    app.manage(Updates {
        session: Mutex::new(Session {
            status: if enabled {
                Status::Checking
            } else {
                Status::Disabled
            },
            include_prereleases: config
                .and_then(|v| v["endpoints"].as_array())
                .filter(|entries| entries.len() == 1 && entries[0].as_str() == Some(PUBLIC_FEED))
                .map(|_| channel_file().is_file()),
            pending: None,
            revision: 0,
            installing: false,
        }),
        check: Notify::new(),
    });
    if enabled {
        app.handle().plugin(
            tauri_plugin_updater::Builder::new()
                .default_version_comparator(|current, release| {
                    release.version.pre.is_empty()
                        && release.version.cmp_precedence(&current).is_gt()
                })
                .build(),
        )?;
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<Updates>();
            loop {
                let (revision, channel) = {
                    let mut session = state.session.lock().unwrap();
                    session.status = Status::Checking;
                    (session.revision, session.include_prereleases)
                };
                let result = tokio::select! {
                    biased;
                    _ = state.check.notified() => continue,
                    result = download(&handle, revision, channel) => result,
                };
                let ready = {
                    let mut session = state.session.lock().unwrap();
                    session.finish(revision, result);
                    session.pending.is_some()
                };
                tokio::select! {
                    _ = tokio::time::sleep(CHECK_INTERVAL), if !ready => (),
                    _ = state.check.notified() => (),
                }
            }
        });
    }
    Ok(())
}

#[tauri::command]
pub fn get_app_update_status(app: AppHandle) -> Snapshot {
    app.state::<Updates>().session.lock().unwrap().snapshot()
}

#[tauri::command]
pub fn set_app_update_prereleases(app: AppHandle, include: bool) -> Result<Snapshot, &'static str> {
    let state = app.state::<Updates>();
    let mut session = state.session.lock().unwrap();
    if session.installing {
        return Err("The update is already installing.");
    }
    if matches!(session.status, Status::Disabled) || session.include_prereleases.is_none() {
        return Err("This installation uses a different update feed.");
    }
    if session.include_prereleases != Some(include) {
        let path = channel_file();
        let saved = if include {
            let dir = path.parent().unwrap();
            std::fs::create_dir_all(dir)
                .and_then(|()| tempfile::NamedTempFile::new_in(dir))
                .and_then(|file| file.persist(&path).map(drop).map_err(|err| err.error))
        } else {
            std::fs::remove_file(path).or_else(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(err)
                }
            })
        };
        saved.map_err(|_| "Could not save the update preference on this device.")?;
        session.change_channel(include);
        state.check.notify_one();
    }
    Ok(session.snapshot())
}

#[tauri::command]
pub fn check_for_app_update(app: AppHandle) {
    let state = app.state::<Updates>();
    let mut session = state.session.lock().unwrap();
    if matches!(session.status, Status::Current | Status::Error(_)) {
        session.status = Status::Checking;
        state.check.notify_one();
    }
}

async fn download(
    app: &AppHandle,
    revision: u64,
    channel: Option<bool>,
) -> Result<Option<Pending>, &'static str> {
    let update = if let Some(include_prereleases) = channel {
        github::check(app, include_prereleases).await?
    } else {
        app.updater_builder()
            .configure_client(|client| client.https_only(true))
            .timeout(CHECK_TIMEOUT)
            .build()
            .map_err(|_| "This installation has an invalid update configuration.")?
            .check()
            .await
            .map_err(|_| FEED_ERROR)?
    };
    let Some(mut update) = update else {
        return Ok(None);
    };
    if update.download_url.scheme() != "https" {
        return Err("The update requires a secure download link.");
    }
    {
        let state = app.state::<Updates>();
        let mut session = state.session.lock().unwrap();
        if session.revision != revision {
            return Ok(None);
        }
        session.status = Status::Downloading(update.version.clone());
    }
    update.timeout = Some(Duration::from_secs(600));
    let verified = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|_| "Could not download or verify the signed update. Try again later.")?;
    let verified =
        VerifiedDownload::stage(&verified).map_err(|_| "Could not save the downloaded update.")?;
    Ok(Some(Pending { update, verified }))
}

pub fn install_on_quit(app: &AppHandle) {
    if app
        .state::<std::sync::Arc<crate::audio::RecordingHandle>>()
        .recording_or_finalizing()
    {
        return;
    }
    let state = app.state::<Updates>();
    let pending = {
        let mut session = state.session.lock().unwrap();
        let Some(pending) = session.pending.take() else {
            return;
        };
        session.installing = true;
        pending
    };
    let Ok(bytes) = pending.verified.read() else {
        log::warn!("Discarded an unreadable or changed staged update");
        return;
    };
    if pending.update.install(bytes).is_err() {
        log::warn!("Could not install the verified update; Lumen will retry next launch");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_changes_invalidate_in_flight_results_even_after_toggling_back() {
        let mut state = Session {
            status: Status::Ready("1.0.3".into()),
            pending: None,
            include_prereleases: Some(true),
            revision: 0,
            installing: false,
        };
        state.change_channel(false);
        assert!(matches!(state.status, Status::Checking));
        state.change_channel(true);
        state.finish(0, Ok(None));
        assert!(matches!(state.status, Status::Checking));
        state.finish(1, Err(FEED_ERROR));
        assert!(matches!(state.status, Status::Checking));
        state.finish(2, Ok(None));
        assert!(matches!(state.status, Status::Current));
    }

    #[test]
    fn only_the_original_verified_bytes_can_be_installed() {
        let original = b"verified release payload";
        assert_eq!(
            VerifiedDownload::stage(original).unwrap().read().unwrap(),
            original
        );
        let mut changed = VerifiedDownload::stage(original).unwrap();
        changed.payload.rewind().unwrap();
        changed.payload.write_all(b"altered").unwrap();
        assert_eq!(
            changed.read().unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}
