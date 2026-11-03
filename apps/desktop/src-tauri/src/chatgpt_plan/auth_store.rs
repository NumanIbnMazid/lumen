//! Atomic protected-record publication with a non-secret cross-process revision signal.
use super::auth_http::AuthError;
use crate::credential_store::{delete_verified, set_verified, CredentialStore};
use base64::{engine::general_purpose::STANDARD, Engine};
use fs4::fs_std::FileExt;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const SERVICE: &str = "app.lumen.desktop.chatgpt-plan";
const MANIFEST: &str = "vault-v1";
const CHUNK_SIZE: usize = 768; // 1024 ASCII bytes, below native credential entry limits.
const MAX_CHUNKS: usize = 256;
#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u8,
    slot: String,
    chunks: usize,
    revision: [u8; 16],
}
fn manifest(store: &impl CredentialStore) -> Result<Option<Manifest>, AuthError> {
    store
        .get(SERVICE, MANIFEST)?
        .map(|value| {
            let parsed: Manifest = serde_json::from_str(&value).map_err(|_| AuthError::Storage)?;
            if parsed.version != 1
                || uuid::Uuid::parse_str(&parsed.slot).is_err()
                || parsed.chunks == 0
                || parsed.chunks > MAX_CHUNKS
            {
                return Err(AuthError::Storage);
            }
            Ok(parsed)
        })
        .transpose()
}
fn chunk_key(manifest: &Manifest, i: usize) -> String {
    format!("{}-{i}", manifest.slot)
}
pub(super) fn read<T: DeserializeOwned + Default>(
    store: &impl CredentialStore,
    lock_path: &Path,
) -> Result<(T, bool), AuthError> {
    let Some(record) = manifest(store)? else {
        return Ok((T::default(), true));
    };
    let mut bytes = Zeroizing::new(Vec::new());
    for index in 0..record.chunks {
        let encoded = store
            .get(SERVICE, &chunk_key(&record, index))?
            .ok_or(AuthError::Storage)?;
        if encoded.len() > 1024 {
            return Err(AuthError::Storage);
        }
        let mut part = Zeroizing::new(
            STANDARD
                .decode(encoded.as_bytes())
                .map_err(|_| AuthError::Storage)?,
        );
        bytes.append(&mut part);
    }
    let value = serde_json::from_slice(&bytes).map_err(|_| AuthError::Storage)?;
    // A failed or interrupted update must never revive the previous token set.
    let current = revision(lock_path).is_ok_and(|revision| revision == record.revision);
    Ok((value, current))
}
pub(super) fn write<T: Serialize>(
    store: &impl CredentialStore,
    value: &T,
    lock_path: &Path,
) -> Result<bool, AuthError> {
    let old = manifest(store)?;
    let revision = invalidate(lock_path)?;
    let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| AuthError::Storage)?);
    if bytes.is_empty() || bytes.len() > CHUNK_SIZE * MAX_CHUNKS {
        return Err(AuthError::Storage);
    }
    let next = Manifest {
        version: 1,
        slot: uuid::Uuid::new_v4().to_string(),
        chunks: bytes.len().div_ceil(CHUNK_SIZE),
        revision,
    };
    for (index, chunk) in bytes.chunks(CHUNK_SIZE).enumerate() {
        let encoded = Zeroizing::new(STANDARD.encode(chunk));
        if set_verified(store, SERVICE, &chunk_key(&next, index), &encoded).is_err() {
            cleanup(store, &next);
            return Err(AuthError::Storage);
        }
    }
    let pointer = serde_json::to_string(&next).map_err(|_| AuthError::Storage)?;
    // Do not delete the new chunks on an uncertain manifest write: it may have committed.
    set_verified(store, SERVICE, MANIFEST, &pointer)?;
    Ok(old.as_ref().is_none_or(|old| cleanup(store, old)))
}
fn cleanup(store: &impl CredentialStore, record: &Manifest) -> bool {
    let mut complete = true;
    for index in 0..record.chunks {
        if delete_verified(store, SERVICE, &chunk_key(record, index)).is_err() {
            complete = false;
        }
    }
    complete
}
pub(super) struct ProcessLock(File);
impl ProcessLock {
    pub fn acquire(path: &Path, abort: &mut dyn FnMut() -> bool) -> Result<Self, AuthError> {
        let directory = path.parent().ok_or(AuthError::Storage)?;
        std::fs::create_dir_all(directory).map_err(|_| AuthError::Storage)?;
        if std::fs::symlink_metadata(directory)
            .map_err(|_| AuthError::Storage)?
            .file_type()
            .is_symlink()
        {
            return Err(AuthError::Storage);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| AuthError::Storage)?;
        }
        if let Ok(metadata) = std::fs::symlink_metadata(path) {
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err(AuthError::Storage);
            }
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let file = options.open(path).map_err(|_| AuthError::Storage)?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if abort() {
                return Err(AuthError::Cancelled);
            }
            match FileExt::try_lock_exclusive(&file) {
                Ok(()) => return Ok(Self(file)),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(AuthError::Storage),
            }
            if Instant::now() >= deadline {
                return Err(AuthError::Busy);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for ProcessLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credential_store::testing::Store;
    struct TestPath(std::path::PathBuf);
    impl TestPath {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("lumen-auth-store-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn lock(&self) -> std::path::PathBuf {
            self.0.join("session.lock")
        }
    }
    impl Drop for TestPath {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn chunked_protected_records_round_trip_and_replace() {
        let path = TestPath::new();
        let store = Store::default();
        let first = "synthetic-fixture".repeat(400);
        write(&store, &first, &path.lock()).unwrap();
        assert_eq!(read::<String>(&store, &path.lock()).unwrap(), (first, true));
        write(&store, &"replacement", &path.lock()).unwrap();
        assert_eq!(
            read::<String>(&store, &path.lock()).unwrap(),
            ("replacement".into(), true)
        );
        assert_eq!(store.values.lock().unwrap().len(), 2);
    }
    #[test]
    fn failed_write_preserves_committed_record() {
        let path = TestPath::new();
        let store = Store::default();
        write(&store, &"first", &path.lock()).unwrap();
        let failed = Store {
            write_error: Some(crate::credential_store::CredentialError::Locked),
            ..store.clone()
        };
        assert!(write(&failed, &"second", &path.lock()).is_err());
        assert_eq!(
            read::<String>(&store, &path.lock()).unwrap(),
            ("first".into(), false)
        );
    }
    #[test]
    fn protected_store_errors_are_not_empty_accounts() {
        let path = TestPath::new();
        let store = Store {
            read_error: Some(crate::credential_store::CredentialError::Locked),
            ..Store::default()
        };
        assert!(read::<String>(&store, &path.lock()).is_err());
    }
}

/// A non-secret revocation signal: safe to read at cancellation checkpoints without keychain I/O.
pub(super) fn revision(lock_path: &Path) -> Result<[u8; 16], AuthError> {
    use std::io::Read;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options
        .open(lock_path.with_extension("revision"))
        .map_err(|_| AuthError::Storage)?;
    let mut bytes = [0; 16];
    file.read_exact(&mut bytes)
        .map_err(|_| AuthError::Storage)?;
    if file.metadata().map_err(|_| AuthError::Storage)?.len() != 16 {
        return Err(AuthError::Storage);
    }
    Ok(bytes)
}
pub(super) fn invalidate(lock_path: &Path) -> Result<[u8; 16], AuthError> {
    use std::io::Write;
    let temporary = lock_path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let result = (|| {
        let mut file = options.open(&temporary).map_err(|_| AuthError::Storage)?;
        let revision = *uuid::Uuid::new_v4().as_bytes();
        file.write_all(&revision).map_err(|_| AuthError::Storage)?;
        file.sync_all().map_err(|_| AuthError::Storage)?;
        std::fs::rename(&temporary, lock_path.with_extension("revision"))
            .map_err(|_| AuthError::Storage)?;
        #[cfg(unix)]
        File::open(lock_path.parent().ok_or(AuthError::Storage)?)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| AuthError::Storage)?;
        Ok(revision)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}
