//! Fetch signed releases in the background. Install only on the main window's
//! normal quit path, after its sync flush and off the UI thread.
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::PathBuf,
    process::Stdio,
    sync::Mutex,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Notify;

const PUBLIC_FEED: &str =
    "https://github.com/NumanIbnMazid/lumen/releases/latest/download/latest.json";
const REPO: &str = "repos/NumanIbnMazid/lumen";
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const GH_ACCESS: &str =
    "Private updates need GitHub CLI signed in with read access to the Lumen repository.";
const MISSING_ASSET: &str = "The latest release has no signed update for this installation.";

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

struct Updates {
    status: Mutex<Status>,
    pending: Mutex<Option<Pending>>,
    check: Notify,
}

pub fn setup(app: &mut tauri::App) -> tauri::Result<()> {
    let config = app.config().plugins.0.get("updater");
    let enabled = !cfg!(debug_assertions)
        && config
            .and_then(|v| v["pubkey"].as_str())
            .is_some_and(|s| !s.is_empty())
        && tauri::utils::platform::bundle_type().is_some();
    app.manage(Updates {
        status: Mutex::new(if enabled {
            Status::Checking
        } else {
            Status::Disabled
        }),
        pending: Mutex::default(),
        check: Notify::new(),
    });
    if enabled {
        app.handle().plugin(
            tauri_plugin_updater::Builder::new()
                .default_version_comparator(|current, release| {
                    release.version.pre.is_empty() && release.version > current
                })
                .build(),
        )?;
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<Updates>();
            loop {
                *state.status.lock().unwrap() = Status::Checking;
                let status = match download(&handle).await {
                    Ok(Some(pending)) => {
                        let version = pending.update.version.clone();
                        *state.pending.lock().unwrap() = Some(pending);
                        *state.status.lock().unwrap() = Status::Ready(version);
                        break;
                    }
                    Ok(None) => Status::Current,
                    Err(message) => Status::Error(message),
                };
                *state.status.lock().unwrap() = status;
                tokio::select! {
                    _ = tokio::time::sleep(CHECK_INTERVAL) => (),
                    _ = state.check.notified() => (),
                }
            }
        });
    }
    Ok(())
}

#[tauri::command]
pub fn get_app_update_status(app: AppHandle) -> Status {
    app.state::<Updates>().status.lock().unwrap().clone()
}

#[tauri::command]
pub fn check_for_app_update(app: AppHandle) {
    let state = app.state::<Updates>();
    let mut status = state.status.lock().unwrap();
    if matches!(*status, Status::Current | Status::Error(_)) {
        *status = Status::Checking;
        state.check.notify_one();
    }
}

async fn download(app: &AppHandle) -> Result<Option<Pending>, &'static str> {
    let updater = app
        .updater_builder()
        .configure_client(|client| client.https_only(true))
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|_| "This installation has an invalid update configuration.")?;
    let private_fallback = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|v| v["endpoints"].as_array())
        .is_some_and(|entries| entries.len() == 1 && entries[0].as_str() == Some(PUBLIC_FEED));
    let update = match updater.check().await {
        Ok(update) => update,
        Err(tauri_plugin_updater::Error::ReleaseNotFound) if private_fallback => {
            private_update(app).await?
        }
        Err(_) => return Err("Could not check the release feed. Try again later."),
    };
    let Some(mut update) = update else {
        return Ok(None);
    };
    if update.download_url.scheme() != "https" {
        return Err("The update requires a secure download link.");
    }
    *app.state::<Updates>().status.lock().unwrap() = Status::Downloading(update.version.clone());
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
    let Some(pending) = state.pending.lock().unwrap().take() else {
        return;
    };
    let Ok(bytes) = pending.verified.read() else {
        log::warn!("Discarded an unreadable or changed staged update");
        return;
    };
    if pending.update.install(bytes).is_err() {
        log::warn!("Could not install the verified update; Lumen will retry next launch");
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    browser_download_url: String,
}

fn github_cli() -> Option<PathBuf> {
    // Finder apps often lack Homebrew's PATH. Only use installed locations;
    // the current working directory must never supply a credentialed executable.
    #[cfg(windows)]
    let paths = std::env::var_os("ProgramFiles")
        .into_iter()
        .map(|root| PathBuf::from(root).join("GitHub CLI").join("gh.exe"));
    #[cfg(not(windows))]
    let paths = [
        "/opt/homebrew/bin/gh",
        "/usr/local/bin/gh",
        "/usr/bin/gh",
        "/snap/bin/gh",
    ]
    .into_iter()
    .map(PathBuf::from);
    paths
        .into_iter()
        .find(|path| path.is_absolute() && path.is_file())
}

async fn github(args: &[&str]) -> Result<zeroize::Zeroizing<Vec<u8>>, &'static str> {
    let mut cmd = tokio::process::Command::new(github_cli().ok_or(GH_ACCESS)?);
    cmd.args(["api", "--hostname", "github.com"])
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env_remove("GH_DEBUG")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let child = cmd.spawn().map_err(|_| GH_ACCESS)?;
    let output = tokio::time::timeout(CHECK_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| GH_ACCESS)?
        .map_err(|_| GH_ACCESS)?;
    if !output.status.success() {
        return Err(GH_ACCESS);
    }
    Ok(zeroize::Zeroizing::new(output.stdout))
}

fn asset_redirect(headers: &[u8]) -> Option<Url> {
    std::str::from_utf8(headers).ok()?.lines().find_map(|line| {
        let (key, value) = line.trim_start_matches("< ").split_once(':')?;
        if !key.eq_ignore_ascii_case("location") {
            return None;
        }
        let url = Url::parse(value.trim()).ok()?;
        (url.scheme() == "https"
            && url.host_str() == Some("release-assets.githubusercontent.com")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none())
        .then_some(url)
    })
}

async fn asset_url(asset: &Asset) -> Result<Url, &'static str> {
    // gh follows redirects. The HEAD response headers contain GitHub's temporary
    // download location. No CLI credentials are requested or sent to the CDN.
    let path = format!("{REPO}/releases/assets/{}", asset.id);
    let headers = github(&[
        "--verbose",
        "-X",
        "HEAD",
        "-H",
        "Accept: application/octet-stream",
        &path,
    ])
    .await?;
    asset_redirect(&headers).ok_or("GitHub did not provide a secure release download link.")
}

async fn private_update(app: &AppHandle) -> Result<Option<Update>, &'static str> {
    let json = github(&[&format!("{REPO}/releases/latest")]).await?;
    let release: Release = serde_json::from_slice(&json).map_err(|_| GH_ACCESS)?;
    let version = semver::Version::parse(release.tag_name.trim_start_matches('v'))
        .map_err(|_| MISSING_ASSET)?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || version <= app.package_info().version
    {
        return Ok(None);
    }
    let manifest = release
        .assets
        .iter()
        .find(|a| a.name == "latest.json")
        .ok_or(MISSING_ASSET)?;
    let updater = app
        .updater_builder()
        .endpoints(vec![asset_url(manifest).await?])
        .map_err(|_| MISSING_ASSET)?
        .configure_client(|client| client.https_only(true))
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|_| MISSING_ASSET)?;
    let Some(mut update) = updater.check().await.map_err(|_| MISSING_ASSET)? else {
        return Ok(None);
    };
    if update.version != version.to_string() {
        return Err(MISSING_ASSET);
    }
    let payload = release
        .assets
        .iter()
        .find(|a| a.browser_download_url == update.download_url.as_str())
        .ok_or(MISSING_ASSET)?;
    update.download_url = asset_url(payload).await?;
    Ok(Some(update))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn private_asset_redirect_selects_only_the_github_https_header() {
        let valid = "https://release-assets.githubusercontent.com/a?ticket=ephemeral";
        assert_eq!(
            asset_redirect(format!("HTTP/2 302\r\n< Location: {valid}\r\n").as_bytes())
                .unwrap()
                .as_str(),
            valid
        );
        for invalid in [
            "location: http://release-assets.githubusercontent.com/a",
            "location: https://release-assets.githubusercontent.com.evil.example/a",
            "location: https://release-assets.githubusercontent.com@evil.example/a",
            "location: https://token@release-assets.githubusercontent.com/a",
            "location: https://release-assets.githubusercontent.com:123/a",
            "X-Location: https://release-assets.githubusercontent.com/a",
        ] {
            assert!(asset_redirect(invalid.as_bytes()).is_none());
        }
    }
}
