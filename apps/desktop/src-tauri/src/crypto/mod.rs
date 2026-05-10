use std::path::{Path, PathBuf};

use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use rand::RngCore;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("aes-gcm encryption failed")]
    Encrypt,
    #[error("aes-gcm decryption failed")]
    #[allow(dead_code)]
    Decrypt,
    #[error("key file corrupt (expected 32 bytes)")]
    KeyLength,
}

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

/// Load or create the dev key at `~/.lumen/dev.key`.
/// In Phase 3 this is replaced with OS keychain storage.
fn load_or_create_key() -> Result<[u8; KEY_LEN], CryptoError> {
    let key_path = dev_key_path()?;
    if key_path.exists() {
        let bytes = std::fs::read(&key_path)?;
        if bytes.len() != KEY_LEN {
            return Err(CryptoError::KeyLength);
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(&bytes);
        Ok(key)
    } else {
        if let Some(parent) = key_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut key = [0u8; KEY_LEN];
        OsRng.fill_bytes(&mut key);
        std::fs::write(&key_path, key)?;
        // Restrict permissions on Unix.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(key)
    }
}

fn dev_key_path() -> Result<PathBuf, CryptoError> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    Ok(PathBuf::from(home).join(".lumen").join("dev.key"))
}

/// Encrypt `src` with AES-256-GCM; write ciphertext to `src.enc` and return that path.
/// Format: [12-byte nonce][ciphertext+16-byte tag]
pub fn encrypt_file(src: &Path) -> Result<PathBuf, CryptoError> {
    let key_bytes = load_or_create_key()?;
    let cipher = Aes256Gcm::new(key_bytes.as_slice().into());

    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let plaintext = std::fs::read(src)?;
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_slice())
        .map_err(|_| CryptoError::Encrypt)?;

    let enc_path = src.with_extension("wav.enc");
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    std::fs::write(&enc_path, &out)?;

    Ok(enc_path)
}

/// Decrypt `src` into a unique file under `~/.lumen/tmp/` and return that path.
///
/// **Never reuse a deterministic path per meeting:** post-meeting batch STT (`run_post_meeting`)
/// and in-app playback both decrypt the same ciphertext; overwriting one shared `.wav` while the
/// WebView `<audio>` element streams another copy corrupts decoding (duration collapses to 0).
///
/// Each call writes `{meeting_id}_{uuid}.wav`. Old files are left on disk until optional cleanup later.
///
/// Uses [`dirs::home_dir`] (not only `$HOME`) so Windows resolves `%USERPROFILE%` — paths stay under
/// `.lumen/` and match Tauri `assetProtocol.scope` (`$HOME/.lumen/**`).
pub fn decrypt_to_temp(src: &Path, meeting_id: &str) -> Result<PathBuf, CryptoError> {
    let base = dirs::home_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let tmp_dir = base.join(".lumen").join("tmp");
    std::fs::create_dir_all(&tmp_dir)?;

    let safe_prefix: String = meeting_id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(160)
        .collect();
    let prefix = if safe_prefix.is_empty() {
        "meeting".to_string()
    } else {
        safe_prefix
    };

    let dst = tmp_dir.join(format!("{}_{}.wav", prefix, Uuid::new_v4()));
    decrypt_file(src, &dst)?;
    Ok(dst)
}

/// Decrypt `src` (must have been created by `encrypt_file`) and write plaintext to `dst`.
#[allow(dead_code)]
pub fn decrypt_file(src: &Path, dst: &Path) -> Result<(), CryptoError> {
    let key_bytes = load_or_create_key()?;
    let cipher = Aes256Gcm::new(key_bytes.as_slice().into());

    let data = std::fs::read(src)?;
    if data.len() < NONCE_LEN {
        return Err(CryptoError::KeyLength);
    }
    let (nonce_bytes, ciphertext) = data.split_at(NONCE_LEN);
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| CryptoError::Decrypt)?;
    std::fs::write(dst, &plaintext)?;
    Ok(())
}
