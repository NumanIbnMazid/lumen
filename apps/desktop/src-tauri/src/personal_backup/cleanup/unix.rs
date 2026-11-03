//! All destructive resolution stays relative to held directory descriptors.
use super::super::{files, model};
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString},
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path},
};
const CHANGED: &str = "The backup changed or has unsafe paths. No further files were removed.";
fn name(value: &std::ffi::OsStr) -> Result<CString, String> {
    CString::new(value.as_bytes()).map_err(|_| CHANGED.into())
}
fn open_at(parent: &File, name: &CStr, directory: bool) -> Result<File, String> {
    let flags = libc::O_RDONLY
        | libc::O_NOFOLLOW
        | libc::O_CLOEXEC
        | if directory {
            libc::O_DIRECTORY
        } else {
            libc::O_NONBLOCK
        };
    // SAFETY: valid held directory fd and NUL-terminated name; successful fd transfers ownership.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        return Err(CHANGED.into());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn directory(path: &Path) -> Result<File, String> {
    if !path.is_absolute() {
        return Err(CHANGED.into());
    }
    let mut current = File::open("/").map_err(|_| CHANGED)?;
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(part) => current = open_at(&current, &name(part)?, true)?,
            _ => return Err(CHANGED.into()),
        }
    }
    Ok(current)
}
struct DirectoryStream(*mut libc::DIR);
impl Drop for DirectoryStream {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}
fn names(directory: &File, limit: usize) -> Result<Vec<CString>, String> {
    // SAFETY: dup creates an owned fd; fdopendir consumes it only on success.
    let fd = unsafe { libc::dup(directory.as_raw_fd()) };
    if fd < 0 {
        return Err(CHANGED.into());
    }
    let pointer = unsafe { libc::fdopendir(fd) };
    if pointer.is_null() {
        unsafe { libc::close(fd) };
        return Err(CHANGED.into());
    }
    let stream = DirectoryStream(pointer);
    unsafe { libc::rewinddir(stream.0) };
    let mut result = Vec::new();
    loop {
        let entry = unsafe { libc::readdir(stream.0) };
        if entry.is_null() {
            break;
        }
        let value = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        if value.to_bytes() == b"." || value.to_bytes() == b".." {
            continue;
        }
        result.push(value.to_owned());
        if result.len() > limit {
            return Err(CHANGED.into());
        }
    }
    Ok(result)
}
fn verify_file(file: &mut File, expected: &files::FileEntry) -> Result<(), String> {
    let metadata = file.metadata().map_err(|_| CHANGED)?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() != expected.bytes {
        return Err(CHANGED.into());
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| CHANGED)?;
    let mut digest = Sha256::new();
    let mut read = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|_| CHANGED)?;
        if count == 0 {
            break;
        }
        read += count as u64;
        if read > expected.bytes {
            return Err(CHANGED.into());
        }
        digest.update(&buffer[..count]);
    }
    if read != expected.bytes || format!("{:x}", digest.finalize()) != expected.sha256 {
        return Err(CHANGED.into());
    }
    Ok(())
}
struct OwnedFile {
    name: CString,
    file: File,
    entry: files::FileEntry,
}
fn revision(directory: &File, token: &str) -> Result<Vec<OwnedFile>, String> {
    let manifest_name = c"manifest.json";
    let mut manifest_file = open_at(directory, manifest_name, false)?;
    let metadata = manifest_file.metadata().map_err(|_| CHANGED)?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > 16 * 1024 {
        return Err(CHANGED.into());
    }
    let mut bytes = Vec::new();
    (&mut manifest_file)
        .take(16 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| CHANGED)?;
    if bytes.len() > 16 * 1024 || files::hash(&bytes) != token {
        return Err(CHANGED.into());
    }
    let manifest = files::manifest_from_bytes(&bytes)?;
    if manifest.schema != model::MANIFEST_SCHEMA {
        return Err(CHANGED.into());
    }
    let names = names(directory, manifest.files.len() + 1)?;
    if names.len() != manifest.files.len() + 1
        || names.iter().any(|value| {
            value.to_bytes() != b"manifest.json"
                && value
                    .to_str()
                    .ok()
                    .is_none_or(|name| !manifest.files.contains_key(name))
        })
    {
        return Err(CHANGED.into());
    }
    let mut opened = Vec::new();
    for (value, entry) in manifest.files {
        if entry.bytes
            > if value == "audio.wav" {
                model::MAX_AUDIO
            } else {
                model::MAX_JSON
            }
        {
            return Err(CHANGED.into());
        }
        let name = CString::new(value).map_err(|_| CHANGED)?;
        let mut file = open_at(directory, &name, false)?;
        verify_file(&mut file, &entry)?;
        opened.push(OwnedFile { name, file, entry });
    }
    opened.push(OwnedFile {
        name: manifest_name.to_owned(),
        file: manifest_file,
        entry: files::FileEntry {
            bytes: bytes.len() as u64,
            sha256: files::hash(&bytes),
        },
    });
    Ok(opened)
}
pub(super) fn verify_revision(path: &Path, token: &str) -> Result<(), String> {
    revision(&directory(path)?, token).map(|_| ())
}
pub(super) fn remove_revision(
    path: &Path,
    token: &str,
    cover: &Path,
    cover_token: &str,
) -> Result<(bool, u64), String> {
    remove_revision_with_hook(path, token, cover, cover_token, || {})
}
pub(in super::super) fn remove_revision_with_hook(
    path: &Path,
    token: &str,
    cover: &Path,
    cover_token: &str,
    after_open: impl FnOnce(),
) -> Result<(bool, u64), String> {
    let parent = directory(path.parent().ok_or(CHANGED)?)?;
    let original = name(path.file_name().ok_or(CHANGED)?)?;
    let held = open_at(&parent, &original, true)?;
    revision(&held, token)?;
    after_open();
    let quarantine =
        CString::new(format!("Cleanup pending [{}]", uuid::Uuid::new_v4())).map_err(|_| CHANGED)?;
    let renamed = unsafe {
        libc::renameat(
            parent.as_raw_fd(),
            original.as_ptr(),
            parent.as_raw_fd(),
            quarantine.as_ptr(),
        )
    };
    if renamed != 0 {
        return Err(CHANGED.into());
    }
    let result = (|| {
        let post = open_at(&parent, &quarantine, true)?;
        let before = held.metadata().map_err(|_| CHANGED)?;
        let after = post.metadata().map_err(|_| CHANGED)?;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(CHANGED.into());
        }
        let files = revision(&held, token)?;
        // Recheck the covering newer copy after isolation, immediately before physical deletion.
        verify_revision(cover, cover_token)?;
        let mut freed = 0u64;
        for mut owned in files {
            if verify_file(&mut owned.file, &owned.entry).is_err() {
                return Ok((false, freed));
            }
            let current = match open_at(&held, &owned.name, false) {
                Ok(file) => file,
                Err(_) => return Ok((false, freed)),
            };
            let (Ok(a), Ok(b)) = (owned.file.metadata(), current.metadata()) else {
                return Ok((false, freed));
            };
            if a.ino() != b.ino() || a.dev() != b.dev() || b.nlink() != 1 {
                return Ok((false, freed));
            }
            if unsafe { libc::unlinkat(held.as_raw_fd(), owned.name.as_ptr(), 0) } != 0 {
                return Ok((false, freed));
            }
            freed += owned.entry.bytes;
        }
        let Ok(current) = open_at(&parent, &quarantine, true) else {
            return Ok((false, freed));
        };
        let Ok(metadata) = current.metadata() else {
            return Ok((false, freed));
        };
        if metadata.ino() != before.ino() || metadata.dev() != before.dev() {
            return Ok((false, freed));
        }
        let complete =
            unsafe { libc::unlinkat(parent.as_raw_fd(), quarantine.as_ptr(), libc::AT_REMOVEDIR) }
                == 0;
        Ok((complete, freed))
    })();
    // Failed cleanup stays in its uniquely named quarantine. A path-based rollback
    // could overwrite a replacement created by another filesystem writer.
    result
}
