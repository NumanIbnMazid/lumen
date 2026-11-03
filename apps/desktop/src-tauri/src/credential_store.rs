//! Protected-only credential operations. No filesystem fallback lives here.
//! Each native operation opens a new entry; tests cannot compile the OS adapter.
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CredentialError {
    #[error("credential store is locked or access was denied")]
    Locked,
    #[error("protected credential storage is unavailable")]
    Unavailable,
    #[error("credential record is invalid or ambiguous")]
    Invalid,
    #[error("credential persistence could not be verified")]
    VerificationFailed,
}

pub trait CredentialStore {
    /// None means confirmed absence, never a locked or unavailable store.
    fn get(&self, service: &str, user: &str) -> Result<Option<Zeroizing<String>>, CredentialError>;
    fn set(&self, service: &str, user: &str, value: &str) -> Result<(), CredentialError>;
    fn delete(&self, service: &str, user: &str) -> Result<(), CredentialError>;
}

pub fn set_verified(
    store: &impl CredentialStore,
    service: &str,
    user: &str,
    value: &str,
) -> Result<(), CredentialError> {
    store.set(service, user, value)?;
    match store.get(service, user)? {
        Some(saved) if saved.as_str() == value => Ok(()),
        _ => Err(CredentialError::VerificationFailed),
    }
}

pub fn delete_verified(
    store: &impl CredentialStore,
    service: &str,
    user: &str,
) -> Result<(), CredentialError> {
    store.delete(service, user)?;
    if store.get(service, user)?.is_some() {
        return Err(CredentialError::VerificationFailed);
    }
    Ok(())
}

/// Cross-process exclusion for a complete credential read/modify/verify sequence.
/// The lockfile contains no credential material and must remain in place.
pub struct NamespaceLock(std::fs::File);
impl NamespaceLock {
    #[cfg(not(test))]
    pub fn for_credential(service: &str, user: &str) -> Result<Self, CredentialError> {
        let root = dirs::data_local_dir()
            .ok_or(CredentialError::Unavailable)?
            .join("app.lumen.desktop")
            .join("credential-locks");
        Self::acquire_in(&root, service, user, std::time::Duration::from_secs(5))
    }

    pub fn acquire_in(
        root: &std::path::Path,
        service: &str,
        user: &str,
        timeout: std::time::Duration,
    ) -> Result<Self, CredentialError> {
        use fs4::fs_std::FileExt;
        use sha2::{Digest, Sha256};
        std::fs::create_dir_all(root).map_err(|_| CredentialError::Unavailable)?;
        if !std::fs::symlink_metadata(root)
            .map_err(|_| CredentialError::Unavailable)?
            .is_dir()
        {
            return Err(CredentialError::Invalid);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| CredentialError::Unavailable)?;
        }
        let mut digest = Sha256::new();
        digest.update(service.as_bytes());
        digest.update([0]);
        digest.update(user.as_bytes());
        let path = root.join(format!("{:x}.lock", digest.finalize()));
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_file() => return Err(CredentialError::Invalid),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(CredentialError::Unavailable),
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(&path)
            .map_err(|_| CredentialError::Unavailable)?;
        let path_meta =
            std::fs::symlink_metadata(&path).map_err(|_| CredentialError::Unavailable)?;
        if !path_meta.is_file() {
            return Err(CredentialError::Invalid);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let opened = file.metadata().map_err(|_| CredentialError::Unavailable)?;
            if opened.dev() != path_meta.dev()
                || opened.ino() != path_meta.ino()
                || opened.nlink() != 1
            {
                return Err(CredentialError::Invalid);
            }
            file.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(|_| CredentialError::Unavailable)?;
        }
        let start = std::time::Instant::now();
        loop {
            match file.try_lock_exclusive() {
                Ok(()) => return Ok(Self(file)),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < timeout =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    return Err(CredentialError::Locked)
                }
                Err(_) => return Err(CredentialError::Unavailable),
            }
        }
    }
}
impl Drop for NamespaceLock {
    fn drop(&mut self) {
        let _ = fs4::fs_std::FileExt::unlock(&self.0);
    }
}

#[cfg(not(test))]
pub struct NativeStore;

// Unsupported platforms never call keyring's default (which would be a mock).
#[cfg(all(
    not(test),
    feature = "secure_token_storage",
    any(target_os = "macos", target_os = "windows")
))]
mod native {
    use super::*;

    fn error(error: keyring::Error) -> CredentialError {
        match error {
            keyring::Error::NoStorageAccess(_) => CredentialError::Locked,
            keyring::Error::BadEncoding(mut bytes) => {
                zeroize::Zeroize::zeroize(&mut bytes);
                CredentialError::Invalid
            }
            keyring::Error::Invalid(_, _)
            | keyring::Error::TooLong(_, _)
            | keyring::Error::Ambiguous(_) => CredentialError::Invalid,
            _ => CredentialError::Unavailable,
        }
    }
    fn entry(service: &str, user: &str) -> Result<keyring::Entry, CredentialError> {
        // Bind to the concrete persistent backend, not the mutable default builder.
        #[cfg(target_os = "macos")]
        let credential =
            keyring::macos::MacCredential::new_with_target(None, service, user).map_err(error)?;
        #[cfg(target_os = "windows")]
        let credential =
            keyring::windows::WinCredential::new_with_target(None, service, user).map_err(error)?;
        Ok(keyring::Entry::new_with_credential(Box::new(credential)))
    }

    impl CredentialStore for NativeStore {
        fn get(
            &self,
            service: &str,
            user: &str,
        ) -> Result<Option<Zeroizing<String>>, CredentialError> {
            let entry = entry(service, user)?;
            match entry.get_password() {
                Ok(value) => Ok(Some(Zeroizing::new(value))),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(e) => Err(error(e)),
            }
        }
        fn set(&self, service: &str, user: &str, value: &str) -> Result<(), CredentialError> {
            entry(service, user)?.set_password(value).map_err(error)
        }
        fn delete(&self, service: &str, user: &str) -> Result<(), CredentialError> {
            match entry(service, user)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(error(e)),
            }
        }
    }
}

#[cfg(all(
    not(test),
    not(all(
        feature = "secure_token_storage",
        any(target_os = "macos", target_os = "windows")
    ))
))]
impl CredentialStore for NativeStore {
    fn get(&self, _: &str, _: &str) -> Result<Option<Zeroizing<String>>, CredentialError> {
        Err(CredentialError::Unavailable)
    }
    fn set(&self, _: &str, _: &str, _: &str) -> Result<(), CredentialError> {
        Err(CredentialError::Unavailable)
    }
    fn delete(&self, _: &str, _: &str) -> Result<(), CredentialError> {
        Err(CredentialError::Unavailable)
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    type Records = Arc<Mutex<HashMap<(String, String), Zeroizing<String>>>>;

    #[derive(Default, Clone)]
    pub struct Store {
        pub values: Records,
        pub read_error: Option<CredentialError>,
        pub write_error: Option<CredentialError>,
        pub read_error_after_write: Option<CredentialError>,
        pub wrong_after_write: bool,
        pub delete_error: Option<CredentialError>,
        pub volatile: bool,
        pub wrong_readback: bool,
        pub retain_on_delete: bool,
    }
    impl CredentialStore for Store {
        fn get(
            &self,
            service: &str,
            user: &str,
        ) -> Result<Option<Zeroizing<String>>, CredentialError> {
            if let Some(e) = self.read_error {
                return Err(e);
            }
            if !self.values.lock().unwrap().is_empty() {
                if let Some(e) = self.read_error_after_write {
                    return Err(e);
                }
                if self.wrong_after_write {
                    return Ok(Some(Zeroizing::new("synthetic-wrong-value".into())));
                }
            }
            if self.wrong_readback {
                return Ok(Some(Zeroizing::new("synthetic-wrong-value".into())));
            }
            Ok(self
                .values
                .lock()
                .unwrap()
                .get(&(service.into(), user.into()))
                .cloned())
        }
        fn set(&self, service: &str, user: &str, value: &str) -> Result<(), CredentialError> {
            if let Some(e) = self.write_error {
                return Err(e);
            }
            if !self.volatile {
                self.values
                    .lock()
                    .unwrap()
                    .insert((service.into(), user.into()), Zeroizing::new(value.into()));
            }
            Ok(())
        }
        fn delete(&self, service: &str, user: &str) -> Result<(), CredentialError> {
            if let Some(e) = self.delete_error {
                return Err(e);
            }
            if !self.retain_on_delete {
                self.values
                    .lock()
                    .unwrap()
                    .remove(&(service.into(), user.into()));
            }
            Ok(())
        }
    }

    #[test]
    fn namespace_lock_subprocess_probe() {
        let Some(root) = std::env::var_os("LUMEN_TEST_CREDENTIAL_LOCK_ROOT") else {
            return;
        };
        let acquired = NamespaceLock::acquire_in(
            std::path::Path::new(&root),
            "synthetic",
            "account",
            std::time::Duration::from_millis(30),
        );
        let expect_locked = std::env::var("LUMEN_TEST_CREDENTIAL_EXPECT_LOCKED").unwrap() == "yes";
        assert_eq!(
            matches!(acquired, Err(CredentialError::Locked)),
            expect_locked
        );
        if !expect_locked {
            assert!(acquired.is_ok());
        }
    }

    #[test]
    fn namespace_lock_excludes_another_process_and_reopens_after_release() {
        let root =
            std::env::temp_dir().join(format!("lumen-credential-lock-{}", uuid::Uuid::new_v4()));
        let guard = NamespaceLock::acquire_in(
            &root,
            "synthetic",
            "account",
            std::time::Duration::from_secs(1),
        )
        .unwrap();
        let probe = |locked: &str| {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "credential_store::testing::namespace_lock_subprocess_probe",
                ])
                .env_clear()
                .env("LUMEN_TEST_CREDENTIAL_LOCK_ROOT", &root)
                .env("LUMEN_TEST_CREDENTIAL_EXPECT_LOCKED", locked)
                .output()
                .unwrap();
            assert!(output.status.success(), "synthetic lock probe failed");
        };
        probe("yes");
        drop(guard);
        probe("no");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = std::fs::read_dir(&root).unwrap().next().unwrap().unwrap();
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn namespace_lock_rejects_symlink_or_hardlink_without_changing_target() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = std::env::temp_dir().join(format!("lumen-lock-links-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("target");
        std::fs::write(&target, b"synthetic sentinel").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
        let locks = root.join("locks");
        let guard =
            NamespaceLock::acquire_in(&locks, "synthetic", "account", std::time::Duration::ZERO)
                .unwrap();
        drop(guard);
        let lock = std::fs::read_dir(&locks)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::remove_file(&lock).unwrap();
        for hardlink in [false, true] {
            if hardlink {
                std::fs::hard_link(&target, &lock).unwrap();
            } else {
                symlink(&target, &lock).unwrap();
            }
            assert!(matches!(
                NamespaceLock::acquire_in(
                    &locks,
                    "synthetic",
                    "account",
                    std::time::Duration::ZERO
                ),
                Err(CredentialError::Invalid)
            ));
            assert_eq!(std::fs::read(&target).unwrap(), b"synthetic sentinel");
            assert_eq!(
                std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
                0o640
            );
            std::fs::remove_file(&lock).unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn protected_contract_reopens_and_verifies_without_any_file_fallback() {
        let store = Store::default();
        assert!(store.get("synthetic", "account").unwrap().is_none());
        set_verified(&store, "synthetic", "account", "synthetic-token").unwrap();
        let reopened = store.clone();
        assert_eq!(
            reopened
                .get("synthetic", "account")
                .unwrap()
                .unwrap()
                .as_str(),
            "synthetic-token"
        );
        delete_verified(&reopened, "synthetic", "account").unwrap();
        assert!(store.get("synthetic", "account").unwrap().is_none());
    }

    #[test]
    fn volatile_wrong_locked_and_failed_deletion_are_not_success() {
        for store in [
            Store {
                volatile: true,
                ..Store::default()
            },
            Store {
                wrong_readback: true,
                ..Store::default()
            },
        ] {
            assert_eq!(
                set_verified(&store, "synthetic", "account", "token"),
                Err(CredentialError::VerificationFailed)
            );
        }
        for error in [
            CredentialError::Locked,
            CredentialError::Unavailable,
            CredentialError::Invalid,
        ] {
            let store = Store {
                read_error: Some(error),
                ..Store::default()
            };
            assert_eq!(store.get("synthetic", "account").err(), Some(error));
            assert_eq!(
                set_verified(&store, "synthetic", "account", "token"),
                Err(error)
            );
            let store = Store {
                delete_error: Some(error),
                ..Store::default()
            };
            assert_eq!(delete_verified(&store, "synthetic", "account"), Err(error));
        }
        let store = Store {
            retain_on_delete: true,
            ..Store::default()
        };
        set_verified(&store, "synthetic", "account", "token").unwrap();
        assert_eq!(
            delete_verified(&store, "synthetic", "account"),
            Err(CredentialError::VerificationFailed)
        );
    }
}
