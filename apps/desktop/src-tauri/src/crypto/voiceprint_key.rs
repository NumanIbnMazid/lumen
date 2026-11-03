//! Device DEK persistence with verified native storage and recoverable legacy files.
//! Damaged or conflicting records never authorize minting a replacement key.
use super::voiceprint::Dek;
use crate::credential_store::{delete_verified, set_verified, CredentialError, CredentialStore};
use rand::{rngs::OsRng, RngCore};
#[cfg(test)]
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

const KEY_LEN: usize = 32;
const DEK_FILE: &str = "voiceprint.dek";
const DEK_ID_FILE: &str = "voiceprint.dek.id";
#[cfg(not(test))]
const KEYCHAIN_SERVICE: &str = "app.lumen.desktop";
#[cfg(not(test))]
const KEYCHAIN_USER: &str = "voiceprint_device_dek";

#[derive(Debug, thiserror::Error)]
pub enum VoiceprintKeyError {
    #[error("device key file could not be accessed")]
    Io(#[from] std::io::Error),
    #[error("device key record is incomplete or corrupt; recover it before continuing")]
    Corrupt,
    #[error("device key records conflict; explicit recovery is required")]
    Conflict,
    #[error(transparent)]
    Store(#[from] CredentialError),
}

/// Whether cross-device voiceprint sync is enabled on this device (LUM-0076 dark
/// slice). Off unless `LUMEN_VOICEPRINT_SYNC` is truthy. The real opt-in +
/// GDPR consent surface is LUM-0079; this env gate lets the plumbing be exercised
/// dark until then, mirroring `LUMEN_SPEAKER_IDENTITY_SOURCE`.
pub fn voiceprint_sync_enabled() -> bool {
    std::env::var("LUMEN_VOICEPRINT_SYNC")
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        })
        .unwrap_or(false)
}

/// THE biometric-egress gate (LUM-0078, D1 conditions C1+C3): the ONLY profile
/// id whose ciphertext may leave this device, or `None`. Requires ALL of:
/// the dark-dev env flag, a recorded explicit consent for `user_id`, and the
/// self-profile marker (third-party profiles are unreachable by construction —
/// see `DbHandle::voiceprint_push_scope`). Every future push call site MUST
/// route through this fn; nothing else may read the encrypted columns for
/// network purposes.
pub fn voiceprint_egress_scope(
    db: &crate::db::DbHandle,
    user_id: &str,
) -> Result<Option<String>, crate::db::DbError> {
    if !voiceprint_sync_enabled() {
        return Ok(None);
    }
    db.voiceprint_push_scope(user_id)
}

#[cfg(not(test))]
fn lumen_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| {
            std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
        })
        .join(".lumen")
}

#[cfg(not(test))]
pub fn rotate_device_dek() -> Result<(), VoiceprintKeyError> {
    let _lock =
        crate::credential_store::NamespaceLock::for_credential(KEYCHAIN_SERVICE, KEYCHAIN_USER)?;
    rotate_with_store(
        &lumen_dir(),
        &crate::credential_store::NativeStore,
        KEYCHAIN_SERVICE,
        KEYCHAIN_USER,
    )
}
#[cfg(test)]
pub fn rotate_device_dek() -> Result<(), VoiceprintKeyError> {
    Err(CredentialError::Unavailable.into())
}

fn remove_if_present(path: &Path) -> Result<(), VoiceprintKeyError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
/// File-only helper: a temporary directory must never imply a production OS entry.
pub fn rotate_device_dek_in(dir: &Path) -> Result<(), VoiceprintKeyError> {
    remove_if_present(&dir.join(DEK_FILE))?;
    remove_if_present(&dir.join(DEK_ID_FILE))
}
fn rotate_with_store(
    dir: &Path,
    store: &impl CredentialStore,
    service: &str,
    user: &str,
) -> Result<(), VoiceprintKeyError> {
    delete_verified(store, service, user)?;
    rotate_device_dek_in(dir)
}

fn mint_dek() -> (Dek, String) {
    let mut raw = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut raw);
    let dek = Dek::from_bytes(raw);
    raw.zeroize();
    (dek, Uuid::new_v4().to_string())
}

#[cfg(not(test))]
pub fn load_or_create_device_dek() -> Result<(Dek, String), VoiceprintKeyError> {
    let _lock =
        crate::credential_store::NamespaceLock::for_credential(KEYCHAIN_SERVICE, KEYCHAIN_USER)?;
    load_with_store(
        &lumen_dir(),
        &crate::credential_store::NativeStore,
        KEYCHAIN_SERVICE,
        KEYCHAIN_USER,
    )
}
#[cfg(test)]
pub fn load_or_create_device_dek() -> Result<(Dek, String), VoiceprintKeyError> {
    Err(CredentialError::Unavailable.into())
}

fn load_with_store(
    dir: &Path,
    store: &impl CredentialStore,
    service: &str,
    user: &str,
) -> Result<(Dek, String), VoiceprintKeyError> {
    let file = read_file_dek(dir);
    let payload = match store.get(service, user) {
        Ok(payload) => payload,
        Err(CredentialError::Unavailable) => {
            return file?.ok_or(CredentialError::Unavailable.into())
        }
        Err(e) => return Err(e.into()),
    };
    if let Some(payload) = payload {
        let protected = decode(&payload)?;
        match file {
            Ok(Some((key, id)))
                if id != protected.1 || key.expose_bytes() != protected.0.expose_bytes() =>
            {
                return Err(VoiceprintKeyError::Conflict)
            }
            Err(VoiceprintKeyError::Corrupt)
                if partial_matches_protected(dir, &protected.0, &protected.1)? => {}
            Err(e) => return Err(e),
            _ => {}
        }
        return Ok(protected);
    }
    let (key, id) = file?.unwrap_or_else(mint_dek);
    set_verified(store, service, user, &encode(&key, &id)?)?;
    // Only exact fresh-entry readback permits removing legacy plaintext.
    rotate_device_dek_in(dir)?;
    Ok((key, id))
}

fn legacy_metadata(path: &Path) -> Result<Option<std::fs::Metadata>, VoiceprintKeyError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn partial_matches_protected(dir: &Path, key: &Dek, id: &str) -> Result<bool, VoiceprintKeyError> {
    let key_path = dir.join(DEK_FILE);
    let id_path = dir.join(DEK_ID_FILE);
    match (legacy_metadata(&key_path)?, legacy_metadata(&id_path)?) {
        (None, Some(meta)) if meta.is_file() && meta.len() <= 256 => {
            Ok(std::fs::read_to_string(id_path)?.trim() == id)
        }
        (Some(meta), None) if meta.is_file() && meta.len() == KEY_LEN as u64 => {
            Ok(Zeroizing::new(std::fs::read(key_path)?).as_slice() == key.expose_bytes())
        }
        _ => Ok(false),
    }
}

fn read_file_dek(dir: &Path) -> Result<Option<(Dek, String)>, VoiceprintKeyError> {
    let key_path = dir.join(DEK_FILE);
    let id_path = dir.join(DEK_ID_FILE);
    match (legacy_metadata(&key_path)?, legacy_metadata(&id_path)?) {
        (None, None) => Ok(None),
        (Some(key), Some(id))
            if key.is_file() && id.is_file() && key.len() == KEY_LEN as u64 && id.len() <= 256 =>
        {
            let bytes = Zeroizing::new(std::fs::read(key_path)?);
            if bytes.len() != KEY_LEN {
                return Err(VoiceprintKeyError::Corrupt);
            }
            let id = std::fs::read_to_string(id_path)?;
            let id = id.trim();
            if id.is_empty() {
                return Err(VoiceprintKeyError::Corrupt);
            }
            let mut raw = Zeroizing::new([0u8; KEY_LEN]);
            raw.copy_from_slice(&bytes);
            Ok(Some((Dek::from_bytes(*raw), id.to_string())))
        }
        _ => Err(VoiceprintKeyError::Corrupt),
    }
}

#[cfg(test)]
pub fn load_or_create_device_dek_in(dir: &Path) -> Result<(Dek, String), VoiceprintKeyError> {
    if let Some(pair) = read_file_dek(dir)? {
        return Ok(pair);
    }
    let (key, id) = mint_dek();
    write_file_dek(dir, &key, &id)?;
    Ok((key, id))
}

#[cfg(not(test))]
pub fn install_device_dek(key: &Dek, id: &str) -> Result<(), VoiceprintKeyError> {
    let _lock =
        crate::credential_store::NamespaceLock::for_credential(KEYCHAIN_SERVICE, KEYCHAIN_USER)?;
    install_with_store(
        &lumen_dir(),
        key,
        id,
        &crate::credential_store::NativeStore,
        KEYCHAIN_SERVICE,
        KEYCHAIN_USER,
    )
}
#[cfg(test)]
pub fn install_device_dek(_: &Dek, _: &str) -> Result<(), VoiceprintKeyError> {
    Err(CredentialError::Unavailable.into())
}

fn install_with_store(
    dir: &Path,
    key: &Dek,
    id: &str,
    store: &impl CredentialStore,
    service: &str,
    user: &str,
) -> Result<(), VoiceprintKeyError> {
    read_file_dek(dir)?;
    if let Some(old) = store.get(service, user)? {
        decode(&old)?;
    }
    set_verified(store, service, user, &encode(key, id)?)?;
    rotate_device_dek_in(dir)
}

#[cfg(test)]
pub fn install_device_dek_in(dir: &Path, key: &Dek, id: &str) -> Result<(), VoiceprintKeyError> {
    write_file_dek(dir, key, id)
}

#[cfg(test)]
fn write_file_dek(dir: &Path, key: &Dek, id: &str) -> Result<(), VoiceprintKeyError> {
    if id.is_empty() || id.trim() != id || id.len() > 256 {
        return Err(VoiceprintKeyError::Corrupt);
    }
    if let Some((old, old_id)) = read_file_dek(dir)? {
        return if old.expose_bytes() == key.expose_bytes() && old_id == id {
            Ok(())
        } else {
            Err(VoiceprintKeyError::Conflict)
        };
    }
    std::fs::create_dir_all(dir)?;
    for (name, bytes) in [
        (DEK_FILE, key.expose_bytes().as_slice()),
        (DEK_ID_FILE, id.as_bytes()),
    ] {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(dir.join(name))?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StoredDek {
    dek: Vec<u8>,
    id: String,
}
impl Drop for StoredDek {
    fn drop(&mut self) {
        self.dek.zeroize();
    }
}
fn encode(key: &Dek, id: &str) -> Result<Zeroizing<String>, VoiceprintKeyError> {
    if id.is_empty() || id.trim() != id || id.len() > 256 {
        return Err(VoiceprintKeyError::Corrupt);
    }
    serde_json::to_string(&StoredDek {
        dek: key.expose_bytes().to_vec(),
        id: id.into(),
    })
    .map(Zeroizing::new)
    .map_err(|_| VoiceprintKeyError::Corrupt)
}
fn decode(payload: &str) -> Result<(Dek, String), VoiceprintKeyError> {
    if payload.len() > 4096 {
        return Err(VoiceprintKeyError::Corrupt);
    }
    let stored: StoredDek =
        serde_json::from_str(payload).map_err(|_| VoiceprintKeyError::Corrupt)?;
    if stored.dek.len() != KEY_LEN
        || stored.id.is_empty()
        || stored.id.trim() != stored.id
        || stored.id.len() > 256
    {
        return Err(VoiceprintKeyError::Corrupt);
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&stored.dek);
    Ok((Dek::from_bytes(*key), stored.id.clone()))
}

#[cfg(test)]
mod tests {
    use super::super::voiceprint::{open_voiceprint, seal_voiceprint};
    use super::*;

    #[test]
    fn partial_key_pair_is_preserved_for_recovery() {
        for file in [DEK_FILE, DEK_ID_FILE] {
            let dir = tmp_dir("partial");
            std::fs::create_dir_all(&dir).unwrap();
            let original = b"synthetic-existing-material";
            std::fs::write(dir.join(file), original).unwrap();
            assert!(load_or_create_device_dek_in(&dir).is_err());
            assert_eq!(std::fs::read(dir.join(file)).unwrap(), original);
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn migration_survives_reopen_and_preserves_failed_readback() {
        use crate::credential_store::testing::Store;
        for store in [
            Store {
                volatile: true,
                ..Store::default()
            },
            Store {
                wrong_after_write: true,
                ..Store::default()
            },
            Store {
                read_error_after_write: Some(CredentialError::Locked),
                ..Store::default()
            },
            Store {
                write_error: Some(CredentialError::Locked),
                ..Store::default()
            },
        ] {
            let dir = tmp_dir("migration-failure");
            let (key, id) = load_or_create_device_dek_in(&dir).unwrap();
            assert!(load_with_store(&dir, &store, "synthetic", "device").is_err());
            let (loaded, loaded_id) = load_or_create_device_dek_in(&dir).unwrap();
            assert_eq!(loaded.expose_bytes(), key.expose_bytes());
            assert_eq!(loaded_id, id);
            std::fs::remove_dir_all(dir).unwrap();
        }
        let dir = tmp_dir("migration-success");
        let (key, id) = load_or_create_device_dek_in(&dir).unwrap();
        let store = Store::default();
        let migrated = load_with_store(&dir, &store, "synthetic", "device").unwrap();
        assert_eq!(migrated.1, id);
        assert!(!dir.join(DEK_FILE).exists());
        assert!(!dir.join(DEK_ID_FILE).exists());
        let reopened = store.clone();
        let (loaded, loaded_id) = load_with_store(&dir, &reopened, "synthetic", "device").unwrap();
        assert_eq!(loaded.expose_bytes(), key.expose_bytes());
        assert_eq!(loaded_id, id);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn errors_conflicts_and_rotation_failure_preserve_files() {
        use crate::credential_store::testing::Store;
        let dir = tmp_dir("preserve");
        let (key, id) = load_or_create_device_dek_in(&dir).unwrap();
        let locked = Store {
            read_error: Some(CredentialError::Locked),
            ..Store::default()
        };
        assert!(load_with_store(&dir, &locked, "synthetic", "device").is_err());
        let store = Store::default();
        let (other, other_id) = mint_dek();
        store
            .set("synthetic", "device", &encode(&other, &other_id).unwrap())
            .unwrap();
        assert!(matches!(
            load_with_store(&dir, &store, "synthetic", "device"),
            Err(VoiceprintKeyError::Conflict)
        ));
        let denied = Store {
            delete_error: Some(CredentialError::Locked),
            ..store.clone()
        };
        assert!(rotate_with_store(&dir, &denied, "synthetic", "device").is_err());
        let loaded = read_file_dek(&dir).unwrap().unwrap();
        assert_eq!(loaded.0.expose_bytes(), key.expose_bytes());
        assert_eq!(loaded.1, id);
        let wrong = Store {
            wrong_readback: true,
            ..Store::default()
        };
        assert!(
            install_with_store(&dir, &other, &other_id, &wrong, "synthetic", "device").is_err()
        );
        assert_eq!(read_file_dek(&dir).unwrap().unwrap().1, id);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interrupted_legacy_cleanup_can_reopen_the_exact_protected_key() {
        use crate::credential_store::testing::Store;
        for removed in [DEK_FILE, DEK_ID_FILE] {
            let dir = tmp_dir("interrupted-cleanup");
            let (key, id) = load_or_create_device_dek_in(&dir).unwrap();
            let store = Store::default();
            set_verified(&store, "synthetic", "device", &encode(&key, &id).unwrap()).unwrap();
            std::fs::remove_file(dir.join(removed)).unwrap();
            let loaded = load_with_store(&dir, &store.clone(), "synthetic", "device").unwrap();
            assert_eq!(loaded.0.expose_bytes(), key.expose_bytes());
            assert_eq!(loaded.1, id);
            let remaining = if removed == DEK_FILE {
                DEK_ID_FILE
            } else {
                DEK_FILE
            };
            let conflicting = if remaining == DEK_ID_FILE {
                b"synthetic-other-id".to_vec()
            } else {
                vec![0; KEY_LEN]
            };
            std::fs::write(dir.join(remaining), &conflicting).unwrap();
            assert!(load_with_store(&dir, &store, "synthetic", "device").is_err());
            assert_eq!(std::fs::read(dir.join(remaining)).unwrap(), conflicting);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn simultaneous_first_users_share_one_durable_key_under_namespace_lock() {
        use crate::credential_store::{testing::Store, NamespaceLock};
        use std::time::Duration;
        let root = tmp_dir("concurrent");
        let lock_root = root.join("locks");
        let store = Store::default();
        let held =
            NamespaceLock::acquire_in(&lock_root, "synthetic", "device", Duration::from_secs(1))
                .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let mut threads = Vec::new();
        for _ in 0..2 {
            let store = store.clone();
            let lock_root = lock_root.clone();
            let dir = root.join("legacy");
            let tx = tx.clone();
            let barrier = barrier.clone();
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                let _lock = NamespaceLock::acquire_in(
                    &lock_root,
                    "synthetic",
                    "device",
                    Duration::from_secs(2),
                )
                .unwrap();
                tx.send(load_with_store(&dir, &store, "synthetic", "device").unwrap())
                    .unwrap();
            }));
        }
        barrier.wait();
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(held);
        let a = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let b = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(a.1, b.1);
        assert_eq!(a.0.expose_bytes(), b.0.expose_bytes());
        let loaded = load_with_store(&root.join("legacy"), &store, "synthetic", "device").unwrap();
        assert_eq!(loaded.1, a.1);
        assert_eq!(loaded.0.expose_bytes(), a.0.expose_bytes());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn production_wrappers_are_inert_in_unit_tests() {
        assert!(load_or_create_device_dek().is_err());
        assert!(rotate_device_dek().is_err());
        let (key, id) = mint_dek();
        assert!(install_device_dek(&key, &id).is_err());
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "lumen-vpkey-{}-{}-{}",
            std::process::id(),
            tag,
            Uuid::new_v4()
        ));
        p
    }

    #[test]
    fn creates_then_reloads_the_same_key_and_id() {
        let dir = tmp_dir("stable");
        let (dek1, id1) = load_or_create_device_dek_in(&dir).unwrap();
        install_device_dek_in(&dir, &dek1, &id1).unwrap();
        let (dek2, id2) = load_or_create_device_dek_in(&dir).unwrap();
        assert_eq!(id1, id2, "dek_key_id is stable across reloads");

        let sealed = seal_voiceprint(&dek1, "p", "m", b"voiceprint-bytes").unwrap();
        let opened = open_voiceprint(&dek2, "p", "m", &sealed).unwrap();
        assert_eq!(opened, b"voiceprint-bytes", "reloaded DEK opens the blob");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn distinct_devices_get_distinct_keys() {
        let a = tmp_dir("a");
        let b = tmp_dir("b");
        let (_, id_a) = load_or_create_device_dek_in(&a).unwrap();
        let (dek_b, id_b) = load_or_create_device_dek_in(&b).unwrap();
        assert_ne!(id_a, id_b, "a fresh device mints its own DEK id");

        let (dek_a, _) = load_or_create_device_dek_in(&a).unwrap();
        let sealed = seal_voiceprint(&dek_a, "p", "m", b"secret").unwrap();
        assert!(open_voiceprint(&dek_b, "p", "m", &sealed).is_err());

        std::fs::remove_dir_all(&a).ok();
        std::fs::remove_dir_all(&b).ok();
    }

    #[test]
    fn corrupt_key_length_is_rejected() {
        let dir = tmp_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(DEK_FILE), b"too-short").unwrap();
        std::fs::write(dir.join(DEK_ID_FILE), "some-id").unwrap();
        assert!(matches!(
            load_or_create_device_dek_in(&dir),
            Err(VoiceprintKeyError::Corrupt)
        ));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn file_dek_is_written_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp_dir("perms");
        let _ = load_or_create_device_dek_in(&dir).unwrap();
        let mode = std::fs::metadata(dir.join(DEK_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "fallback DEK file must be 0600");
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::*;

    #[test]
    fn rotation_mints_a_fresh_dek_and_id() {
        let dir = std::env::temp_dir().join(format!("lumen-dek-rot-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (dek1, id1) = load_or_create_device_dek_in(&dir).unwrap();
        rotate_device_dek_in(&dir).unwrap();
        let (dek2, id2) = load_or_create_device_dek_in(&dir).unwrap();
        assert_ne!(id1, id2, "re-grant must seal under a NEW dek_key_id");
        // Key material rotated: a blob sealed under the old DEK must not open
        // under the new one.
        let sealed =
            crate::crypto::voiceprint::seal_voiceprint(&dek1, "p", "tag", b"payload").unwrap();
        assert!(crate::crypto::voiceprint::open_voiceprint(&dek2, "p", "tag", &sealed).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
