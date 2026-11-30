//! Discover eligible published GitHub releases and resolve their signed assets.
use std::{path::PathBuf, process::Stdio};

use semver::Version;
use serde::Deserialize;
use tauri::{AppHandle, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use super::{CHECK_TIMEOUT, FEED_ERROR};

const REPO: &str = "repos/NumanIbnMazid/lumen";
const GH_ACCESS: &str =
    "Private updates need GitHub CLI signed in with read access to the Lumen repository.";
const MISSING_ASSET: &str = "The latest release has no signed update for this installation.";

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

fn eligible_version(
    release: &Release,
    current: &Version,
    include_prereleases: bool,
) -> Option<Version> {
    let tag = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    let version = Version::parse(tag).ok()?;
    (!release.draft
        && (include_prereleases || (!release.prerelease && version.pre.is_empty()))
        && version.cmp_precedence(current).is_gt())
    .then_some(version)
}

fn public_asset(release: &Release, asset: &Asset) -> Result<Url, &'static str> {
    let mut url = Url::parse("https://github.com/NumanIbnMazid/lumen/releases/download/").unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .push(&release.tag_name)
        .push(&asset.name);
    if asset.name.is_empty()
        || asset.name == "."
        || asset.name == ".."
        || asset.name.contains(['/', '\\'])
        || asset.browser_download_url != url.as_str()
    {
        return Err(MISSING_ASSET);
    }
    Ok(url)
}

async fn release_asset_url(
    release: &Release,
    asset: &Asset,
    use_cli: bool,
) -> Result<Url, &'static str> {
    let public = public_asset(release, asset)?;
    if use_cli {
        asset_url(asset).await
    } else {
        Ok(public)
    }
}

pub(super) async fn check(
    app: &AppHandle,
    include_prereleases: bool,
) -> Result<Option<Update>, &'static str> {
    // GitHub's latest endpoint omits numeric tags explicitly marked as prereleases.
    // Choose by SemVer across all published releases instead of relying on list order.
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(CHECK_TIMEOUT)
        .user_agent("Lumen-desktop-updater")
        .build()
        .map_err(|_| FEED_ERROR)?;
    let mut use_cli = false;
    let mut newest: Option<(Version, Release)> = None;
    for page in 1u32.. {
        let path = format!("{REPO}/releases?per_page=100&page={page}");
        let mut releases: Option<Vec<Release>> = None;
        if !use_cli {
            let response = client
                .get(format!("https://api.github.com/{path}"))
                .send()
                .await
                .map_err(|_| FEED_ERROR)?;
            match response.status().as_u16() {
                200 => releases = Some(response.json().await.map_err(|_| FEED_ERROR)?),
                404 => use_cli = true,
                403 | 429 if github_cli().is_some() => use_cli = true,
                403 | 429 => return Err("GitHub limited update checks. Try again later."),
                _ => return Err(FEED_ERROR),
            }
        }
        let releases = match releases {
            Some(batch) => batch,
            None => serde_json::from_slice(&github(&[&path]).await?).map_err(|_| FEED_ERROR)?,
        };
        let complete = releases.len() < 100;
        for release in releases {
            if let Some(version) =
                eligible_version(&release, &app.package_info().version, include_prereleases)
            {
                if newest
                    .as_ref()
                    .is_none_or(|(previous, _)| version.cmp_precedence(previous).is_gt())
                {
                    newest = Some((version, release));
                }
            }
        }
        if complete {
            break;
        }
    }
    let Some((version, release)) = newest else {
        return Ok(None);
    };
    let manifest = release
        .assets
        .iter()
        .find(|a| a.name == "latest.json")
        .ok_or(MISSING_ASSET)?;
    let updater = app
        .updater_builder()
        .endpoints(vec![release_asset_url(&release, manifest, use_cli).await?])
        .map_err(|_| MISSING_ASSET)?
        .version_comparator(move |current, remote| {
            remote.version.cmp_precedence(&current).is_gt()
                && (include_prereleases || remote.version.pre.is_empty())
        })
        .configure_client(|client| client.https_only(true))
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|_| MISSING_ASSET)?;
    let mut update = updater
        .check()
        .await
        .map_err(|_| MISSING_ASSET)?
        .ok_or(MISSING_ASSET)?;
    if update.version != version.to_string() {
        return Err(MISSING_ASSET);
    }
    let payload = release
        .assets
        .iter()
        .find(|a| a.browser_download_url == update.download_url.as_str())
        .ok_or(MISSING_ASSET)?;
    update.download_url = release_asset_url(&release, payload, use_cli).await?;
    Ok(Some(update))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_github_prereleases_require_opt_in_and_never_downgrade() {
        let current = Version::parse("1.0.2").unwrap();
        let mut release = Release {
            tag_name: "v1.0.3".into(),
            draft: false,
            prerelease: true,
            assets: vec![],
        };
        assert_eq!(
            eligible_version(&release, &current, true)
                .unwrap()
                .to_string(),
            "1.0.3"
        );
        assert!(eligible_version(&release, &current, false).is_none());
        release.draft = true;
        assert!(eligible_version(&release, &current, true).is_none());
        release.draft = false;
        release.prerelease = false;
        assert!(eligible_version(&release, &current, false).is_some());
        for old in ["v1.0.1", "v1.0.2", "v1.0.2+rebuild", "v1.0.2-rc.1"] {
            release.tag_name = old.into();
            assert!(eligible_version(&release, &current, true).is_none());
        }
        release.tag_name = "v1.0.3-rc.1".into();
        assert!(eligible_version(&release, &current, true).is_some());
        assert!(eligible_version(&release, &current, false).is_none());
    }

    #[test]
    fn github_assets_must_belong_to_the_selected_repository_and_tag() {
        let release = Release {
            tag_name: "v1.0.3".into(),
            draft: false,
            prerelease: true,
            assets: vec![],
        };
        let mut asset = Asset {
            id: 7,
            name: "latest.json".into(),
            browser_download_url:
                "https://github.com/NumanIbnMazid/lumen/releases/download/v1.0.3/latest.json".into(),
        };
        assert!(public_asset(&release, &asset).is_ok());
        asset.browser_download_url = asset.browser_download_url.replace("v1.0.3", "v1.0.4");
        assert!(public_asset(&release, &asset).is_err());
        asset.browser_download_url = "https://unrelated.example/latest.json".into();
        assert!(public_asset(&release, &asset).is_err());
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
