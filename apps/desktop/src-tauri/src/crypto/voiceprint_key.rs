//! Device DEK persistence for voiceprint cross-device sync (LUM-0076, Track B/1).
//!
//! The DEK (from [`super::voiceprint::Dek`]) encrypts every voiceprint blob. This
//! module owns the DEK's on-device lifetime: generate once, persist, reload.
//!
//! Slice-1 posture: the DEK is a 0600 file under `~/.lumen` (mirroring the
//! existing recording key `dev.key`, which likewise notes "OS keychain in a
//! later phase"). Wrapping the DEK in the OS keychain (`keyring`, design D2) is a
//! hardening follow-up on this track; the Argon2id **escrow** that actually
//! protects cross-device recovery already lives in [`super::voiceprint`]. Kept
//! file-based here so the round-trip is unit-testable without an OS keychain.

use std::path::{Path, PathBuf};

use rand::rngs::OsRng;
use rand::RngCore;
use uuid::Uuid;
use zeroize::Zeroize;

use super::voiceprint::Dek;

const KEY_LEN: usize = 32;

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

fn lumen_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| {
            std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
        })
        .join(".lumen")
}

/// Load the device DEK + its id, minting both on first use. The id (`dek_key_id`)
/// is persisted alongside so every ciphertext can name the key that sealed it.
pub fn load_or_create_device_dek() -> Result<(Dek, String), VoiceprintKeyError> {
    load_or_create_device_dek_in(&lumen_dir())
}

/// Directory-injected core, for tests (no dependence on the real `$HOME`).
pub fn load_or_create_device_dek_in(dir: &Path) -> Result<(Dek, String), VoiceprintKeyError> {
    let key_path = dir.join("voiceprint.dek");
    let id_path = dir.join("voiceprint.dek.id");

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

    std::fs::create_dir_all(dir)?;
    let mut raw = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut raw);
    let id = Uuid::new_v4().to_string();
    std::fs::write(&key_path, raw)?;
    std::fs::write(&id_path, &id)?;
    restrict_permissions(&key_path)?;
    restrict_permissions(&id_path)?;
    let dek = Dek::from_bytes(raw);
    raw.zeroize();
    Ok((dek, id))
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

        // Functional key equality: seal with the first, open with the reloaded.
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

        // A blob sealed by device A's DEK must not open under device B's DEK.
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
        std::fs::write(dir.join("voiceprint.dek"), b"too-short").unwrap();
        std::fs::write(dir.join("voiceprint.dek.id"), "some-id").unwrap();
        assert!(matches!(
            load_or_create_device_dek_in(&dir),
            Err(VoiceprintKeyError::Corrupt)
        ));
        std::fs::remove_dir_all(&dir).ok();
    }
}
