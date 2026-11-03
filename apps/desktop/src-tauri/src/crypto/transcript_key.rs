//! Account-bound transcript keys. Reading never mints or adopts the old global
//! key: that key has no provable owner and must be recovered from remote escrow.
use super::voiceprint::Dek;
use crate::credential_store::{set_verified, CredentialError, CredentialStore};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

const KEY_LEN: usize = 32;
#[cfg(not(test))]
const KEYCHAIN_SERVICE: &str = "app.lumen.desktop";

#[derive(Debug, thiserror::Error)]
pub enum TranscriptKeyError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid transcript key record")]
    Invalid,
    #[error(transparent)]
    Store(#[from] CredentialError),
}
fn account_name(account: &str) -> Option<String> {
    if account.is_empty() || account.trim() != account || account.len() > 512 {
        return None;
    }
    Some(format!(
        "transcript-library-{:x}",
        Sha256::digest(account.as_bytes())
    ))
}
fn record_path(dir: &Path, account: &str) -> Option<PathBuf> {
    Some(dir.join("transcript-keys").join(account_name(account)?))
}
#[derive(serde::Serialize, serde::Deserialize)]
struct StoredDek {
    account: String,
    id: String,
    dek: Vec<u8>,
}
impl Drop for StoredDek {
    fn drop(&mut self) {
        self.dek.zeroize();
    }
}
fn encode(account: &str, dek: &Dek, id: &str) -> Result<Zeroizing<Vec<u8>>, TranscriptKeyError> {
    if account_name(account).is_none() || id.is_empty() || id.trim() != id || id.len() > 256 {
        return Err(TranscriptKeyError::Invalid);
    }
    serde_json::to_vec(&StoredDek {
        account: account.into(),
        id: id.into(),
        dek: dek.expose_bytes().to_vec(),
    })
    .map(Zeroizing::new)
    .map_err(|_| TranscriptKeyError::Invalid)
}
fn decode(account: &str, bytes: &[u8]) -> Option<(Dek, String)> {
    let stored: StoredDek = serde_json::from_slice(bytes).ok()?;
    if stored.account != account
        || stored.id.is_empty()
        || stored.id.trim() != stored.id
        || stored.id.len() > 256
        || stored.dek.len() != KEY_LEN
    {
        return None;
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&stored.dek);
    Some((Dek::from_bytes(*key), stored.id.clone()))
}
pub fn mint_library_dek() -> (Dek, String) {
    (Dek::generate(), Uuid::new_v4().to_string())
}

/// Compatibility for read-only callers. Setup must use the strict checked API.
pub fn load_library_dek(account: &str) -> Option<(Dek, String)> {
    load_library_dek_checked(account).ok().flatten()
}

#[cfg(not(test))]
pub fn load_library_dek_checked(
    account: &str,
) -> Result<Option<(Dek, String)>, TranscriptKeyError> {
    let name = account_name(account).ok_or(TranscriptKeyError::Invalid)?;
    let _lock = crate::credential_store::NamespaceLock::for_credential(KEYCHAIN_SERVICE, &name)?;
    load_with_store(
        &crate::runtime_paths::lumen_data_dir(),
        account,
        &crate::credential_store::NativeStore,
        KEYCHAIN_SERVICE,
    )
}
#[cfg(test)]
pub fn load_library_dek_checked(_: &str) -> Result<Option<(Dek, String)>, TranscriptKeyError> {
    // Production wrappers never resolve HOME or access the OS store in tests.
    Err(CredentialError::Unavailable.into())
}

fn load_with_store(
    dir: &Path,
    account: &str,
    store: &impl CredentialStore,
    service: &str,
) -> Result<Option<(Dek, String)>, TranscriptKeyError> {
    let name = account_name(account).ok_or(TranscriptKeyError::Invalid)?;
    let file = load_file_checked(dir, account)?;
    let payload = match store.get(service, &name) {
        Ok(value) => value,
        Err(CredentialError::Unavailable) if file.is_some() => return Ok(file),
        Err(e) => return Err(e.into()),
    };
    match payload {
        Some(payload) => {
            if payload.len() > 4096 {
                return Err(TranscriptKeyError::Invalid);
            }
            let protected =
                decode(account, payload.as_bytes()).ok_or(TranscriptKeyError::Invalid)?;
            if let Some((key, id)) = file {
                if id != protected.1 || key.expose_bytes() != protected.0.expose_bytes() {
                    return Err(TranscriptKeyError::Invalid);
                }
            }
            Ok(Some(protected))
        }
        None => Ok(file),
    }
}

#[cfg(test)]
pub fn load_library_dek_in(dir: &Path, account: &str) -> Option<(Dek, String)> {
    load_file_checked(dir, account).ok().flatten()
}
fn load_file_checked(
    dir: &Path,
    account: &str,
) -> Result<Option<(Dek, String)>, TranscriptKeyError> {
    let path = record_path(dir, account).ok_or(TranscriptKeyError::Invalid)?;
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() || meta.len() > 4096 {
        return Err(TranscriptKeyError::Invalid);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(TranscriptKeyError::Invalid);
        }
    }
    decode(account, &Zeroizing::new(std::fs::read(path)?))
        .map(Some)
        .ok_or(TranscriptKeyError::Invalid)
}

#[cfg(not(test))]
pub fn install_library_dek(account: &str, dek: &Dek, id: &str) -> Result<(), TranscriptKeyError> {
    let name = account_name(account).ok_or(TranscriptKeyError::Invalid)?;
    let _lock = crate::credential_store::NamespaceLock::for_credential(KEYCHAIN_SERVICE, &name)?;
    install_with_store(
        &crate::runtime_paths::lumen_data_dir(),
        account,
        dek,
        id,
        &crate::credential_store::NativeStore,
        KEYCHAIN_SERVICE,
    )
}
#[cfg(test)]
pub fn install_library_dek(_: &str, _: &Dek, _: &str) -> Result<(), TranscriptKeyError> {
    Err(CredentialError::Unavailable.into())
}
fn install_with_store(
    dir: &Path,
    account: &str,
    dek: &Dek,
    id: &str,
    store: &impl CredentialStore,
    service: &str,
) -> Result<(), TranscriptKeyError> {
    // Preserve damaged fallback material for recovery, even on explicit restore.
    load_file_checked(dir, account)?;
    let name = account_name(account).ok_or(TranscriptKeyError::Invalid)?;
    if let Some(old) = store.get(service, &name)? {
        if old.len() > 4096 || decode(account, old.as_bytes()).is_none() {
            return Err(TranscriptKeyError::Invalid);
        }
    }
    let payload = encode(account, dek, id)?;
    let value = std::str::from_utf8(&payload).map_err(|_| TranscriptKeyError::Invalid)?;
    set_verified(store, service, &name, value)?;
    if let Some(path) = record_path(dir, account) {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
#[cfg(test)]
pub fn install_library_dek_in(
    dir: &Path,
    account: &str,
    dek: &Dek,
    id: &str,
) -> Result<(), TranscriptKeyError> {
    install_library_dek_in_with_publish(dir, account, dek, id, |_| Ok(()))
}
#[cfg(test)]
fn install_library_dek_in_with_publish(
    dir: &Path,
    account: &str,
    dek: &Dek,
    id: &str,
    before_publish: impl FnOnce(&Path) -> Result<(), TranscriptKeyError>,
) -> Result<(), TranscriptKeyError> {
    load_file_checked(dir, account)?;
    let payload = encode(account, dek, id)?;
    let path = record_path(dir, account).ok_or(TranscriptKeyError::Invalid)?;
    let parent = path.parent().ok_or(TranscriptKeyError::Invalid)?;
    std::fs::create_dir_all(parent)?;
    if std::fs::symlink_metadata(parent)?.file_type().is_symlink() {
        return Err(TranscriptKeyError::Invalid);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
    }
    let temporary = parent.join(format!(".{}.tmp", Uuid::new_v4()));
    let result = (|| -> Result<(), TranscriptKeyError> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // create_new refuses an existing file or symlink. Key and id occupy
        // one owner-only record; rename publishes both, or neither.
        let mut file = options.open(&temporary)?;
        file.write_all(&payload)?;
        file.sync_all()?;
        before_publish(&temporary)?;
        std::fs::rename(&temporary, &path)?;
        #[cfg(unix)]
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    let _ = std::fs::remove_file(temporary);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::transcript_seal::{open_transcript_body, seal_transcript_body};

    #[test]
    fn protected_install_verifies_restart_and_preserves_fallback_on_failure() {
        use crate::credential_store::testing::Store;
        let dir = tmp_dir("protected");
        let (key, id) = mint_library_dek();
        install_library_dek_in(&dir, "account-a", &key, &id).unwrap();
        let path = record_path(&dir, "account-a").unwrap();
        let original = std::fs::read(&path).unwrap();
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
            Store {
                read_error: Some(CredentialError::Unavailable),
                ..Store::default()
            },
        ] {
            assert!(install_with_store(&dir, "account-a", &key, &id, &store, "synthetic").is_err());
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }
        let store = Store::default();
        install_with_store(&dir, "account-a", &key, &id, &store, "synthetic").unwrap();
        assert!(!path.exists());
        let (loaded, loaded_id) = load_with_store(&dir, "account-a", &store.clone(), "synthetic")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.expose_bytes(), key.expose_bytes());
        assert_eq!(loaded_id, id);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_conflicting_and_locked_transcript_state_is_not_absent() {
        use crate::credential_store::testing::Store;
        let dir = tmp_dir("strict");
        let store = Store::default();
        let (key, id) = mint_library_dek();
        install_library_dek_in(&dir, "account-a", &key, &id).unwrap();
        let (other, other_id) = mint_library_dek();
        let json = encode("account-a", &other, &other_id).unwrap();
        store
            .set(
                "synthetic",
                &account_name("account-a").unwrap(),
                std::str::from_utf8(&json).unwrap(),
            )
            .unwrap();
        assert!(load_with_store(&dir, "account-a", &store, "synthetic").is_err());
        let locked = Store {
            read_error: Some(CredentialError::Locked),
            ..Store::default()
        };
        assert!(load_with_store(&dir, "account-a", &locked, "synthetic").is_err());
        let path = record_path(&dir, "account-a").unwrap();
        std::fs::write(&path, b"synthetic-corrupt").unwrap();
        assert!(load_with_store(&dir, "account-a", &store, "synthetic").is_err());
        assert!(install_with_store(&dir, "account-a", &key, &id, &store, "synthetic").is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"synthetic-corrupt");
        assert!(load_library_dek_checked("account-a").is_err());
        assert!(install_library_dek("account-a", &key, &id).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "lumen-tskey-{}-{}-{}",
            tag,
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn a_fresh_device_holds_no_key_and_does_not_invent_one() {
        // The whole point of the module: reading must not mint. If this ever
        // returns Some, a reinstalled machine gets a key that cannot open a
        // single transcript the account already has.
        let dir = tmp_dir("fresh");
        assert!(load_library_dek_in(&dir, "account-a").is_none());
        assert!(!record_path(&dir, "account-a").unwrap().exists());
    }

    #[test]
    fn an_installed_key_round_trips_from_disk() {
        let dir = tmp_dir("install");
        let (dek, id) = mint_library_dek();
        install_library_dek_in(&dir, "account-a", &dek, &id).unwrap();
        let (loaded, loaded_id) =
            load_library_dek_in(&dir, "account-a").expect("key should be present");
        assert_eq!(loaded_id, id);

        // Same key means the body actually opens — the property that matters.
        let body = crate::db::document_codec::gzip_json_bytes(br#"{"schema":1}"#).unwrap();
        let sealed = seal_transcript_body(&dek, "m-1", &body).unwrap();
        assert_eq!(open_transcript_body(&loaded, "m-1", &sealed).unwrap(), body);
    }

    #[test]
    fn the_key_file_is_owner_only() {
        let dir = tmp_dir("mode");
        let (dek, id) = mint_library_dek();
        install_library_dek_in(&dir, "account-a", &dek, &id).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(record_path(&dir, "account-a").unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                mode, 0o600,
                "transcript DEK must not be group/world readable"
            );
        }
    }

    #[test]
    fn two_mints_are_different_keys() {
        let (a, a_id) = mint_library_dek();
        let (b, b_id) = mint_library_dek();
        assert_ne!(a_id, b_id);
        let body = crate::db::document_codec::gzip_json_bytes(br#"{"schema":1}"#).unwrap();
        let sealed = seal_transcript_body(&a, "m-1", &body).unwrap();
        // Which is exactly why a second device must recover, never mint.
        assert!(open_transcript_body(&b, "m-1", &sealed).is_err());
    }

    #[test]
    fn a_corrupt_key_file_reads_as_absent_rather_than_panicking() {
        let dir = tmp_dir("corrupt");
        std::fs::create_dir_all(dir.join("transcript-keys")).unwrap();
        std::fs::write(record_path(&dir, "account-a").unwrap(), b"too short").unwrap();
        std::fs::write(dir.join("transcript.dek.id"), "some-id").unwrap();
        assert!(load_library_dek_in(&dir, "account-a").is_none());
    }

    /// The acceptance criterion, minus the network: a body sealed on one
    /// machine opens on a second machine that has never held the key, given
    /// only the recovery passphrase.
    ///
    /// The two directories ARE the two devices — that is the whole state a
    /// device has here. What this cannot cover is the libSQL transport (this
    /// build has no local-file libsql feature, and pointing a test at a real
    /// tenant is forbidden), so the escrow blob is handed over directly rather
    /// than fetched. That is the part carrying least risk: the blob is opaque
    /// bytes either way, and everything that can actually go wrong — minting
    /// where it should recover, an AAD that does not bind, a passphrase that
    /// silently yields a usable-but-wrong key — is exercised here.
    #[test]
    fn a_second_machine_restores_a_sealed_transcript_from_the_passphrase_alone() {
        let device_a = tmp_dir("device-a");
        let device_b = tmp_dir("device-b");
        let passphrase = "correct horse battery staple";

        // Device A: the account's first key, and a sealed transcript.
        let (dek_a, id_a) = mint_library_dek();
        install_library_dek_in(&device_a, "account-a", &dek_a, &id_a).unwrap();
        let body = crate::db::document_codec::gzip_json_bytes(
            br#"{"schema":1,"segments":[{"id":"s1","text":"what was said"}]}"#,
        )
        .unwrap();
        let sealed = seal_transcript_body(&dek_a, "m-1", &body).unwrap();
        let escrow = crate::crypto::voiceprint::escrow_dek(&dek_a, passphrase).unwrap();

        // Device B, freshly installed: holds nothing, and must not invent
        // anything. This is the state the reinstall left behind.
        assert!(
            load_library_dek_in(&device_b, "account-a").is_none(),
            "a fresh device must not hold a key"
        );

        // The wrong passphrase fails the AEAD tag outright. It can never yield
        // a usable-but-wrong key, which would decrypt to garbage and look like
        // corruption rather than like a typo.
        assert!(
            crate::crypto::voiceprint::recover_dek(&escrow, "not the passphrase").is_err(),
            "a wrong passphrase must fail, not produce a different key"
        );
        assert!(
            load_library_dek_in(&device_b, "account-a").is_none(),
            "and must not install one"
        );

        // The right one restores the account key.
        let recovered = crate::crypto::voiceprint::recover_dek(&escrow, passphrase).unwrap();
        install_library_dek_in(&device_b, "account-a", &recovered, &id_a).unwrap();

        let (dek_b, id_b) =
            load_library_dek_in(&device_b, "account-a").expect("device B now holds the key");
        assert_eq!(id_b, id_a, "both devices must name the same account key");
        assert_eq!(
            open_transcript_body(&dek_b, "m-1", &sealed).unwrap(),
            body,
            "device B must read the transcript device A sealed"
        );
    }

    #[test]
    fn a_second_machine_that_mints_instead_of_recovering_reads_nothing() {
        // Why `load_library_dek` must never mint, stated as a test rather than
        // as a comment. This is the failure the whole module is shaped to
        // prevent: a device that looks healthy, backs up correctly, and cannot
        // open a single thing the account already had.
        let device_a = tmp_dir("mint-a");
        let device_b = tmp_dir("mint-b");
        let (dek_a, id_a) = mint_library_dek();
        install_library_dek_in(&device_a, "account-a", &dek_a, &id_a).unwrap();
        let body = crate::db::document_codec::gzip_json_bytes(br#"{"schema":1}"#).unwrap();
        let sealed = seal_transcript_body(&dek_a, "m-1", &body).unwrap();

        let (dek_b, id_b) = mint_library_dek();
        install_library_dek_in(&device_b, "account-a", &dek_b, &id_b).unwrap();
        assert_ne!(id_b, id_a);
        assert!(
            open_transcript_body(&dek_b, "m-1", &sealed).is_err(),
            "a minted second key must not be able to open the account's transcripts — \
             if this ever passes, minting on read has become safe and the guard is stale"
        );
    }

    #[test]
    fn an_incomplete_record_reads_as_absent() {
        let dir = tmp_dir("noid");
        let (dek, id) = mint_library_dek();
        install_library_dek_in(&dir, "account-a", &dek, &id).unwrap();
        std::fs::write(
            record_path(&dir, "account-a").unwrap(),
            br#"{"account":"account-a"}"#,
        )
        .unwrap();
        assert!(load_library_dek_in(&dir, "account-a").is_none());
    }
    #[test]
    fn accounts_keep_independent_keys_and_do_not_adopt_legacy_records() {
        let dir = tmp_dir("accounts");
        let (a, aid) = mint_library_dek();
        let (b, bid) = mint_library_dek();
        std::fs::write(dir.join("transcript.dek"), a.expose_bytes()).unwrap();
        std::fs::write(dir.join("transcript.dek.id"), &aid).unwrap();
        assert!(load_library_dek_in(&dir, "account-a").is_none());
        assert!(install_library_dek_in(&dir, "", &a, &aid).is_err());
        install_library_dek_in(&dir, "account-a", &a, &aid).unwrap();
        assert!(load_library_dek_in(&dir, "account-b").is_none());
        install_library_dek_in(&dir, "account-b", &b, &bid).unwrap();
        let body = crate::db::document_codec::gzip_json_bytes(b"{}").unwrap();
        let sealed = seal_transcript_body(&a, "synthetic-meeting", &body).unwrap();
        let (loaded_b, _) = load_library_dek_in(&dir, "account-b").unwrap();
        assert!(open_transcript_body(&loaded_b, "synthetic-meeting", &sealed).is_err());
        let (loaded_a, _) = load_library_dek_in(&dir, "account-a").unwrap();
        assert_eq!(
            open_transcript_body(&loaded_a, "synthetic-meeting", &sealed).unwrap(),
            body
        );
        std::fs::copy(
            record_path(&dir, "account-a").unwrap(),
            record_path(&dir, "account-b").unwrap(),
        )
        .unwrap();
        assert!(
            load_library_dek_in(&dir, "account-b").is_none(),
            "record owner must match even at the correct filename"
        );
    }
    #[test]
    fn interrupted_publication_preserves_old_key_and_starts_owner_only() {
        let dir = tmp_dir("interrupt");
        let (old, old_id) = mint_library_dek();
        let (new, new_id) = mint_library_dek();
        install_library_dek_in(&dir, "account-a", &old, &old_id).unwrap();
        let result =
            install_library_dek_in_with_publish(&dir, "account-a", &new, &new_id, |path| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    assert_eq!(
                        std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                        0o600
                    );
                }
                assert_eq!(load_library_dek_in(&dir, "account-a").unwrap().1, old_id);
                Err(TranscriptKeyError::Invalid)
            });
        assert!(result.is_err());
        assert_eq!(load_library_dek_in(&dir, "account-a").unwrap().1, old_id);
        assert_eq!(
            std::fs::read_dir(dir.join("transcript-keys"))
                .unwrap()
                .count(),
            1
        );
    }
    #[cfg(unix)]
    #[test]
    fn publishing_does_not_follow_destination_symlink() {
        let dir = tmp_dir("symlink");
        let (key, id) = mint_library_dek();
        std::fs::create_dir_all(dir.join("transcript-keys")).unwrap();
        let target = dir.join("unrelated");
        std::fs::write(&target, b"unchanged").unwrap();
        std::os::unix::fs::symlink(&target, record_path(&dir, "account-a").unwrap()).unwrap();
        assert!(load_library_dek_in(&dir, "account-a").is_none());
        assert!(install_library_dek_in(&dir, "account-a", &key, &id).is_err());
        assert_eq!(std::fs::read(target).unwrap(), b"unchanged");
        assert!(load_library_dek_in(&dir, "account-a").is_none());
    }
}
