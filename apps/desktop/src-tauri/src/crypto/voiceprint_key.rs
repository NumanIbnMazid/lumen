//! Device DEK persistence for voiceprint cross-device sync (LUM-0076, Track B/1 + C2).
//!
//! The DEK (from [`super::voiceprint::Dek`]) encrypts every voiceprint blob. This
//! module owns the DEK's on-device lifetime: generate once, persist, reload.
//!
//! Storage (GDPR condition C2, mirrors `sync::supabase_auth`): with the default
//! `secure_token_storage` feature the **OS keychain** is the source of truth; once
//! the keychain holds the DEK the plaintext `~/.lumen/voiceprint.dek` file is
//! purged. A 0600 file is used only as a degraded fallback when the keychain is
//! unavailable (feature off, or a keychain error — e.g. a dev rebuild that flips
//! the macOS signing identity and revokes the ACL). Cross-device recovery of a
//! lost DEK rides the Argon2id **escrow** in [`super::voiceprint`], not the file.

use std::path::{Path, PathBuf};

use rand::rngs::OsRng;
use rand::RngCore;
use uuid::Uuid;
use zeroize::Zeroize;

use super::voiceprint::Dek;

const KEY_LEN: usize = 32;
const DEK_FILE: &str = "voiceprint.dek";
const DEK_ID_FILE: &str = "voiceprint.dek.id";

/// OS keychain coordinates for the device DEK (kept distinct from the Supabase
/// token row so it's greppable in Keychain Access / Credential Manager).
#[cfg(feature = "secure_token_storage")]
const KEYCHAIN_SERVICE: &str = "app.lumen.desktop";
#[cfg(feature = "secure_token_storage")]
const KEYCHAIN_USER: &str = "voiceprint_device_dek";

#[derive(Debug, thiserror::Error)]
pub enum VoiceprintKeyError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("device DEK file corrupt")]
    Corrupt,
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

/// Destroys the device DEK (LUM-0122 withdrawal): keychain entry + files. The
/// next `load_or_create_device_dek` mints a FRESH key, so a later re-grant
/// re-seals under a new `dek_key_id` and the old escrow/ciphertext are
/// permanently unusable even if a copy survived somewhere.
pub fn rotate_device_dek() -> Result<(), VoiceprintKeyError> {
    rotate_device_dek_in(&lumen_dir())
}

pub fn rotate_device_dek_in(dir: &Path) -> Result<(), VoiceprintKeyError> {
    #[cfg(feature = "secure_token_storage")]
    {
        if let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER) {
            let _ = entry.delete_credential();
        }
    }
    let _ = std::fs::remove_file(dir.join(DEK_FILE));
    let _ = std::fs::remove_file(dir.join(DEK_ID_FILE));
    Ok(())
}

fn lumen_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| {
            std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
        })
        .join(".lumen")
}

/// A fresh random DEK + id (id names the key that seals each ciphertext).
fn mint_dek() -> (Dek, String) {
    let mut raw = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut raw);
    let id = Uuid::new_v4().to_string();
    let dek = Dek::from_bytes(raw);
    raw.zeroize();
    (dek, id)
}

/// Load the device DEK + its id, minting both on first use.
///
/// Keychain-primary when `secure_token_storage` is on (the default): a keychain
/// hit returns immediately; a miss adopts a legacy 0600 file (migration) or mints
/// fresh, writes the keychain, and purges the plaintext file (C2). A keychain
/// error degrades to the 0600 file so sync keeps working. Without the feature,
/// the file is the only surface.
pub fn load_or_create_device_dek() -> Result<(Dek, String), VoiceprintKeyError> {
    #[cfg(feature = "secure_token_storage")]
    {
        match read_keychain_dek() {
            Ok(Some(v)) => return Ok(v),
            Ok(None) => {} // create/migrate below
            Err(e) => {
                log::warn!("[voiceprint] DEK keychain read failed ({e}); degrading to 0600 file");
                return load_or_create_device_dek_in(&lumen_dir());
            }
        }
        let dir = lumen_dir();
        // Adopt a pre-keychain file DEK if present, else mint fresh.
        let (dek, id) = if dir.join(DEK_FILE).exists() {
            load_or_create_device_dek_in(&dir)?
        } else {
            mint_dek()
        };
        match write_keychain_dek(&dek, &id) {
            Ok(()) => {
                // C2: keychain now holds the DEK — remove the plaintext file at rest.
                let _ = std::fs::remove_file(dir.join(DEK_FILE));
                let _ = std::fs::remove_file(dir.join(DEK_ID_FILE));
            }
            Err(e) => {
                log::warn!("[voiceprint] DEK keychain write failed ({e}); keeping 0600 file");
                write_file_dek(&dir, &dek, &id)?;
            }
        }
        Ok((dek, id))
    }
    #[cfg(not(feature = "secure_token_storage"))]
    {
        load_or_create_device_dek_in(&lumen_dir())
    }
}

/// File surface: the fallback storage and the directory-injected core used by
/// tests (no dependence on the real `$HOME` or the OS keychain).
pub fn load_or_create_device_dek_in(dir: &Path) -> Result<(Dek, String), VoiceprintKeyError> {
    let key_path = dir.join(DEK_FILE);
    let id_path = dir.join(DEK_ID_FILE);

    if key_path.exists() && id_path.exists() {
        let bytes = std::fs::read(&key_path)?;
        if bytes.len() != KEY_LEN {
            return Err(VoiceprintKeyError::Corrupt);
        }
        let mut k = [0u8; KEY_LEN];
        k.copy_from_slice(&bytes);
        let id = std::fs::read_to_string(&id_path)?.trim().to_string();
        if id.is_empty() {
            k.zeroize();
            return Err(VoiceprintKeyError::Corrupt);
        }
        return Ok((Dek::from_bytes(k), id));
    }

    let (dek, id) = mint_dek();
    write_file_dek(dir, &dek, &id)?;
    Ok((dek, id))
}

/// Installs a RECOVERED DEK (LUM-0079 new-device restore): keychain-primary
/// like the create path, 0600 file fallback. Overwrites any existing device
/// DEK — restore is an explicit, user-driven act.
pub fn install_device_dek(dek: &Dek, id: &str) -> Result<(), VoiceprintKeyError> {
    #[cfg(feature = "secure_token_storage")]
    {
        if write_keychain_dek(dek, id).is_ok() {
            let dir = lumen_dir();
            let _ = std::fs::remove_file(dir.join(DEK_FILE));
            let _ = std::fs::remove_file(dir.join(DEK_ID_FILE));
            return Ok(());
        }
        log::warn!("[voiceprint] DEK keychain write failed on restore; degrading to 0600 file");
    }
    install_device_dek_in(&lumen_dir(), dek, id)
}

pub fn install_device_dek_in(dir: &Path, dek: &Dek, id: &str) -> Result<(), VoiceprintKeyError> {
    write_file_dek(dir, dek, id)
}

/// Persist the DEK to the 0600 fallback file (raw bytes) + its id.
fn write_file_dek(dir: &Path, dek: &Dek, id: &str) -> Result<(), VoiceprintKeyError> {
    std::fs::create_dir_all(dir)?;
    let key_path = dir.join(DEK_FILE);
    let id_path = dir.join(DEK_ID_FILE);
    std::fs::write(&key_path, dek.expose_bytes())?;
    std::fs::write(&id_path, id)?;
    restrict_permissions(&key_path)?;
    restrict_permissions(&id_path)?;
    Ok(())
}

/// JSON payload stored in the single keychain entry.
#[cfg(feature = "secure_token_storage")]
#[derive(serde::Serialize, serde::Deserialize)]
struct StoredDek {
    dek: Vec<u8>,
    id: String,
}

#[cfg(feature = "secure_token_storage")]
fn read_keychain_dek() -> Result<Option<(Dek, String)>, String> {
    use keyring::Entry;
    let entry =
        Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER).map_err(|e| format!("keyring entry: {e}"))?;
    match entry.get_password() {
        Ok(json) => {
            let mut stored: StoredDek =
                serde_json::from_str(&json).map_err(|e| format!("parse keychain DEK: {e}"))?;
            if stored.dek.len() != KEY_LEN {
                stored.dek.zeroize();
                return Err("keychain DEK wrong length".to_string());
            }
            let mut k = [0u8; KEY_LEN];
            k.copy_from_slice(&stored.dek);
            stored.dek.zeroize();
            Ok(Some((Dek::from_bytes(k), stored.id)))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("keyring get_password: {e}")),
    }
}

#[cfg(feature = "secure_token_storage")]
fn write_keychain_dek(dek: &Dek, id: &str) -> Result<(), String> {
    use keyring::Entry;
    let entry =
        Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER).map_err(|e| format!("keyring entry: {e}"))?;
    let stored = StoredDek {
        dek: dek.expose_bytes().to_vec(),
        id: id.to_string(),
    };
    let json = serde_json::to_string(&stored).map_err(|e| format!("serialize DEK: {e}"))?;
    entry
        .set_password(&json)
        .map_err(|e| format!("keyring set_password: {e}"))
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<(), VoiceprintKeyError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<(), VoiceprintKeyError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::voiceprint::{open_voiceprint, seal_voiceprint};
    use super::*;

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
