use super::model::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const TEXT_FILES: [&str; 5] = [
    "recording.json",
    "transcript.md",
    "transcript.srt",
    "summary.md",
    "notes.md",
];
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileEntry {
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub audio_status: String,
    pub files: BTreeMap<String, FileEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<ContentSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_at: Option<i64>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub title: String,
    pub created_at: i64,
    pub duration_ms: i64,
    pub segment_count: usize,
    pub note_count: usize,
    pub has_summary: bool,
    pub completion_state: Option<String>,
    pub summary_notice: Option<String>,
    pub audio_status: String,
    pub token: String,
}
pub struct VerifiedBundle {
    pub data: PortableRecording,
    pub audio: Option<PathBuf>,
    audio_entry: Option<FileEntry>,
    pub preview: RestorePreview,
}

pub trait AudioCodec: Send + Sync {
    fn decrypt(&self, source: &Path, destination: &Path) -> Result<(), String>;
    fn encrypt(&self, source: &Path) -> Result<PathBuf, String>;
}
pub struct DeviceAudio;
impl AudioCodec for DeviceAudio {
    fn decrypt(&self, source: &Path, destination: &Path) -> Result<(), String> {
        crate::crypto::decrypt_file(source, destination).map_err(|_| {
            "Could not decrypt this recording for backup. The local recording was kept.".into()
        })
    }
    fn encrypt(&self, source: &Path) -> Result<PathBuf, String> {
        crate::crypto::encrypt_file(source)
            .map_err(|_| "Could not encrypt the restored audio on this device.".into())
    }
}

pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn file_entry(path: &Path, limit: u64) -> Result<FileEntry, String> {
    let mut file = regular_file(path, limit)?;
    let mut digest = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|_| "Could not read a backup file.")?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > limit {
            return Err("A backup file exceeds the supported size.".into());
        }
        digest.update(&buffer[..n]);
    }
    Ok(FileEntry {
        bytes,
        sha256: format!("{:x}", digest.finalize()),
    })
}
fn regular_file(path: &Path, limit: u64) -> Result<File, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| "A required backup file is missing or unavailable.")?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return Err("Backup files must be regular files within the supported size limits.".into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|_| "Could not open a backup file.")?;
    let opened = file
        .metadata()
        .map_err(|_| "Could not inspect a backup file.")?;
    if !opened.is_file() || opened.len() > limit {
        return Err("The backup file changed while it was being read.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.ino() != opened.ino() || metadata.dev() != opened.dev() {
            return Err("The backup file changed while it was being read.".into());
        }
    }
    Ok(file)
}
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    regular_file(path, limit)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read a backup file.")?;
    if bytes.len() as u64 > limit {
        return Err("A backup file exceeds the supported size.".into());
    }
    Ok(bytes)
}
fn read_checked(path: &Path, limit: u64, expected: &FileEntry) -> Result<Vec<u8>, String> {
    let bytes = read_bounded(path, limit)?;
    if bytes.len() as u64 != expected.bytes || hash(&bytes) != expected.sha256 {
        return Err("The backup changed during restore. Download the complete revision and preview it again.".into());
    }
    Ok(bytes)
}
pub fn existing_directory(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("Choose an absolute folder path.".into());
    }
    let mut ancestor = PathBuf::new();
    for component in path.components() {
        if matches!(component, std::path::Component::ParentDir) {
            return Err("Choose a folder without parent path components.".into());
        }
        ancestor.push(component);
        if fs::symlink_metadata(&ancestor).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("Choose a folder whose path does not contain symbolic links.".into());
        }
    }

    let meta = fs::symlink_metadata(path)
        .map_err(|_| "The selected folder is unavailable. Reconnect the drive and retry.")?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("Choose an existing folder, not a symbolic link.".into());
    }
    path.canonicalize()
        .map_err(|_| "Could not open the selected folder.".into())
}
fn child_directory(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let path = parent.join(name);
    if !path.exists() {
        fs::create_dir(&path)
            .map_err(|_| "Could not create the backup folder. Check free space and permissions.")?;
    }
    let resolved = existing_directory(&path)?;
    if resolved.parent() != Some(parent) {
        return Err("The backup folder contains an unsafe path.".into());
    }
    Ok(resolved)
}
fn private_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Could not create a backup file. Check free space and permissions.")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Could not finish writing the backup file.".into())
}

#[cfg(test)]
pub fn write_bundle(
    base: &Path,
    recording_key: &str,
    data: &PortableRecording,
    audio: Option<&Path>,
    include_audio: bool,
    codec: &dyn AudioCodec,
) -> Result<PathBuf, String> {
    write_selected_bundle(
        base,
        recording_key,
        data,
        audio,
        ContentSelection {
            transcript: true,
            summary: true,
            notes: true,
            audio: include_audio,
        },
        codec,
        None,
    )
    .map(|result| result.path)
}
pub struct BundleWrite {
    pub path: PathBuf,
    pub partial: bool,
}
fn safe_title(title: &str) -> String {
    let title: String = title.chars().filter(|c| !c.is_control() && !matches!(c, '/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}')).scan(0usize, |bytes,c| { *bytes+=c.len_utf8(); (*bytes<=120).then_some(c) }).collect();
    let title = title.trim_matches([' ', '.']);
    if title.is_empty() {
        "Recording".into()
    } else {
        title.into()
    }
}
fn selected_contents(
    data: &PortableRecording,
    selection: ContentSelection,
) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let data = selection.project(data);
    data.validate()?;
    let mut contents = vec![(
        "recording.json",
        serde_json::to_vec_pretty(&data).map_err(|_| "Could not prepare recording data.")?,
    )];
    if selection.transcript {
        contents.push(("transcript.md", data.transcript_text().into_bytes()));
        contents.push(("transcript.srt", data.transcript_srt().into_bytes()));
    }
    if selection.summary {
        contents.push(("summary.md", data.summary_text().into_bytes()));
    }
    if selection.notes {
        contents.push(("notes.md", data.notes_text().into_bytes()));
    }
    if contents
        .iter()
        .any(|(_, bytes)| bytes.len() as u64 > MAX_JSON)
    {
        return Err("A readable export exceeds the 32 MiB limit.".into());
    }
    Ok(contents)
}
pub fn estimated_bytes(
    data: &PortableRecording,
    selection: ContentSelection,
    audio: Option<&Path>,
) -> Result<u64, String> {
    let text: u64 = selected_contents(data, selection)?
        .iter()
        .map(|(_, bytes)| bytes.len() as u64)
        .sum();
    let audio = if selection.audio {
        audio
            .and_then(|p| fs::symlink_metadata(p).ok())
            .filter(|m| m.is_file() && m.len() <= MAX_AUDIO + 28)
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };
    Ok(text + audio + 16 * 1024)
}
pub fn write_selected_bundle(
    base: &Path,
    recording_key: &str,
    data: &PortableRecording,
    audio: Option<&Path>,
    selection: ContentSelection,
    codec: &dyn AudioCodec,
    previous_partial: Option<&Path>,
) -> Result<BundleWrite, String> {
    let contents = selected_contents(data, selection)?;
    let mut parent = existing_directory(base)?;
    let (year, month) = year_month(data.created_at);
    let source_key = hash(recording_key.as_bytes());
    for part in [
        "Lumen".into(),
        "Recordings".into(),
        format!("{year:04}"),
        format!("{month:02}"),
        format!(
            "{} - {} [{}]",
            readable_date(data.created_at),
            safe_title(&data.title),
            &source_key[..12]
        ),
    ] {
        parent = child_directory(&parent, &part)?;
    }
    let now = crate::db::now_ms();
    let revision = format!(
        "{}-{:03} [{}]",
        readable_date(now),
        now % 1000,
        &Uuid::new_v4().to_string()[..8]
    );
    let staging = parent.join(format!(".partial-{}", Uuid::new_v4()));
    fs::create_dir(&staging).map_err(|_| "Could not stage this backup.")?;
    let result = (|| {
        let mut manifest = Manifest {
            schema: MANIFEST_SCHEMA,
            audio_status: if selection.audio {
                "unavailable"
            } else {
                "not_requested"
            }
            .into(),
            files: BTreeMap::new(),
            selection: Some(selection),
            source_key: Some(source_key),
            exported_at: Some(now),
        };
        for (name, bytes) in &contents {
            private_write(&staging.join(name), bytes)?;
            manifest.files.insert(
                (*name).into(),
                FileEntry {
                    bytes: bytes.len() as u64,
                    sha256: hash(bytes),
                },
            );
        }
        if selection.audio {
            let path = staging.join("audio.wav");
            let audio_result = (|| -> Result<FileEntry, String> {
                let source = audio.ok_or("Recording audio is unavailable.")?;
                regular_file(source, MAX_AUDIO + 28)?;
                codec.decrypt(source, &path)?;
                validate_wav(&path)?;
                File::open(&path)
                    .and_then(|file| file.sync_all())
                    .map_err(|_| "Could not finish audio backup.")?;
                file_entry(&path, MAX_AUDIO)
            })();
            match audio_result {
                Ok(entry) => {
                    manifest.files.insert("audio.wav".into(), entry);
                    manifest.audio_status = "included".into();
                }
                Err(_) => {
                    if path.exists() {
                        fs::remove_file(&path).map_err(|_| {
                            "Could not remove incomplete audio; this backup was not published."
                        })?;
                    }
                    if !selection.has_text() {
                        return Err("Audio could not be backed up. The original was kept; select text content or retry after checking the recording.".into());
                    }
                    if let Some(previous) = previous_partial {
                        if previous.starts_with(base)
                            && verify_bundle(previous).is_ok_and(|bundle| {
                                bundle.preview.audio_status == "unavailable"
                                    && bundle.data == selection.project(data)
                            })
                        {
                            return Ok(BundleWrite {
                                path: previous.to_path_buf(),
                                partial: true,
                            });
                        }
                    }
                }
            }
        }
        let bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|_| "Could not prepare backup manifest.")?;
        private_write(&staging.join("manifest.json"), &bytes)?;
        let final_path = parent.join(revision);
        fs::rename(&staging, &final_path).map_err(|_| "Could not publish the completed backup.")?;
        Ok(BundleWrite {
            path: final_path,
            partial: manifest.audio_status == "unavailable",
        })
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

pub(super) fn read_manifest(base: &Path) -> Result<(Vec<u8>, Manifest), String> {
    let manifest_bytes = read_bounded(&base.join("manifest.json"), 16 * 1024)?;
    let manifest = manifest_from_bytes(&manifest_bytes)?;
    Ok((manifest_bytes, manifest))
}
pub(super) fn manifest_from_bytes(manifest_bytes: &[u8]) -> Result<Manifest, String> {
    let manifest: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|_| "This folder does not contain a supported completed backup.")?;
    let included = manifest.audio_status == "included";
    let expected = if manifest.schema == 1
        && manifest.selection.is_none()
        && manifest.source_key.is_none()
        && manifest.exported_at.is_none()
    {
        TEXT_FILES.to_vec()
    } else if manifest.schema == MANIFEST_SCHEMA {
        let selection = manifest
            .selection
            .ok_or("The backup selection is missing.")?;
        if (!selection.has_text() && !selection.audio)
            || !manifest
                .source_key
                .as_ref()
                .is_some_and(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
            || !manifest.exported_at.is_some_and(|time| time > 0)
            || (selection.audio && manifest.audio_status == "not_requested")
            || (!selection.audio && manifest.audio_status != "not_requested")
        {
            return Err("The backup manifest has invalid content selections.".into());
        }
        selection.text_files()
    } else {
        return Err(
            "This backup version is not supported. Update Lumen before restoring it.".into(),
        );
    };
    if !["included", "not_requested", "unavailable"].contains(&manifest.audio_status.as_str())
        || manifest.files.len() != expected.len() + usize::from(included)
        || expected
            .into_iter()
            .chain(included.then_some("audio.wav"))
            .any(|name| !manifest.files.contains_key(name))
    {
        return Err("The backup manifest has invalid contents.".into());
    }
    Ok(manifest)
}
/// A cheap automatic check; manual backup verifies every checksum as well.
pub fn revision_available(path: &Path) -> bool {
    let check = (|| -> Result<(), String> {
        let base = existing_directory(path)?;
        let (_, manifest) = read_manifest(&base)?;
        for (name, entry) in manifest.files {
            let file = regular_file(
                &base.join(&name),
                if name == "audio.wav" {
                    MAX_AUDIO
                } else {
                    MAX_JSON
                },
            )?;
            if file
                .metadata()
                .map_err(|_| "Could not inspect a backup file.")?
                .len()
                != entry.bytes
            {
                return Err("A backup file is incomplete.".into());
            }
        }
        Ok(())
    })();
    check.is_ok()
}

pub fn verify_bundle(path: &Path) -> Result<VerifiedBundle, String> {
    let base = existing_directory(path)?;
    let (manifest_bytes, manifest) = read_manifest(&base)?;
    let included = manifest.audio_status == "included";
    for name in manifest.files.keys().map(String::as_str) {
        let entry = manifest
            .files
            .get(name)
            .ok_or("The backup manifest is incomplete.")?;
        let actual = file_entry(
            &base.join(name),
            if name == "audio.wav" {
                MAX_AUDIO
            } else {
                MAX_JSON
            },
        )?;
        if entry.bytes != actual.bytes || entry.sha256 != actual.sha256 {
            return Err("Backup integrity check failed. Download the complete revision again; nothing was restored.".into());
        }
    }
    let recording_bytes = read_checked(
        &base.join("recording.json"),
        MAX_JSON,
        &manifest.files["recording.json"],
    )?;
    let data: PortableRecording = serde_json::from_slice(&recording_bytes)
        .map_err(|_| "The recording data is invalid or contains unsupported fields.")?;
    data.validate()?;
    if let Some(selection) = manifest.selection {
        if selection.project(&data) != data {
            return Err("The backup contains content excluded by its manifest.".into());
        }
    }
    let audio = included.then(|| base.join("audio.wav"));
    if let Some(audio) = &audio {
        validate_wav(audio)?;
    }
    let preview = RestorePreview {
        title: data.title.clone(),
        created_at: data.created_at,
        duration_ms: data.duration_ms,
        segment_count: data.segments.len(),
        note_count: data.notes.len(),
        has_summary: data.summary.is_some(),
        completion_state: data.completion_state.clone(),
        summary_notice: data
            .summary
            .as_ref()
            .and_then(|s| s.fallback_notice.clone()),
        audio_status: manifest.audio_status,
        token: hash(&manifest_bytes),
    };
    Ok(VerifiedBundle {
        data,
        audio,
        audio_entry: manifest.files.get("audio.wav").cloned(),
        preview,
    })
}

pub fn validate_wav(path: &Path) -> Result<(), String> {
    let file = regular_file(path, MAX_AUDIO)?;
    let length = file
        .metadata()
        .map_err(|_| "Could not inspect the audio backup.")?
        .len();
    let reader = hound::WavReader::new(file)
        .map_err(|_| "The included audio is not a supported WAV file.")?;
    let spec = reader.spec();
    if !(1..=2).contains(&spec.channels)
        || !(8_000..=192_000).contains(&spec.sample_rate)
        || ![8, 16, 24, 32].contains(&spec.bits_per_sample)
        || reader.duration() == 0
        || u64::from(reader.len()) * u64::from(spec.bits_per_sample.div_ceil(8))
            > length.saturating_sub(44)
    {
        return Err("The included audio format is not supported.".into());
    }
    Ok(())
}

pub fn restore_bundle(
    path: &Path,
    token: &str,
    db: &crate::db::DbHandle,
    recordings_root: &Path,
    codec: &dyn AudioCodec,
) -> Result<String, String> {
    let bundle = verify_bundle(path)?;
    if bundle.preview.token != token {
        return Err("The backup changed after preview. Preview it again before restoring.".into());
    }
    let id = Uuid::new_v4().to_string();
    let mut owned_dir = None;
    let result = (|| {
        let encrypted = if let Some(source) = &bundle.audio {
            fs::create_dir_all(recordings_root)
                .map_err(|_| "Could not create the local recordings folder.")?;
            let root = existing_directory(recordings_root)?;
            let folder = root.join(&id);
            fs::create_dir(&folder).map_err(|_| "Could not stage the restored audio.")?;
            owned_dir = Some(folder.clone());
            let plain = folder.join("audio.wav");
            let bytes = read_checked(
                source,
                MAX_AUDIO,
                bundle
                    .audio_entry
                    .as_ref()
                    .ok_or("Missing audio checksum.")?,
            )?;
            private_write(&plain, &bytes)?;
            let encrypted = codec.encrypt(&plain)?;
            fs::remove_file(&plain)
                .map_err(|_| "Could not remove the temporary readable audio.")?;
            Some(encrypted)
        } else {
            None
        };
        let encrypted_path = encrypted
            .as_ref()
            .map(|p| {
                p.to_str()
                    .ok_or("This recordings folder path is not supported.")
            })
            .transpose()?;
        db.import_personal_backup(&bundle.data, &id, encrypted_path)?;
        Ok(id)
    })();
    if result.is_err() {
        if let Some(folder) = owned_dir {
            let _ = fs::remove_dir_all(folder);
        }
    }
    result
}
