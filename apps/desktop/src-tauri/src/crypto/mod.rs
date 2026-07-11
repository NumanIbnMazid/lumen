/// Voiceprint cross-device sync crypto (LUM-0073b): DEK-based AEAD + Argon2id
/// escrow, distinct from the device-local file key above. Crypto core only —
/// DB/sync/keychain wiring lands in later slices.
pub mod voiceprint;

/// Device-DEK persistence + the voiceprint-sync feature gate (LUM-0076).
pub mod voiceprint_key;

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use rand::RngCore;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use thiserror::Error;
use uuid::Uuid;

/// Stage labels surfaced to the UI for the playback-decrypt progress bar.
///
/// AES-256-GCM is authenticated, so we cannot stream-decrypt safely (the tag
/// must be verified over the whole ciphertext before any plaintext is
/// trusted). The decrypt phase therefore reports as a single jump; the read
/// and write phases are chunked so the user sees real progress on large files.
#[derive(Clone, Copy, Debug)]
pub enum DecryptStage {
    Reading,
    Decrypting,
    Writing,
}

impl DecryptStage {
    pub fn as_str(self) -> &'static str {
        match self {
            DecryptStage::Reading => "reading",
            DecryptStage::Decrypting => "decrypting",
            DecryptStage::Writing => "writing",
        }
    }
}

/// Callback invoked with monotonically-increasing percent values (0..=100) and
/// the current stage. Implementers should emit a UI event or update a state.
pub type DecryptProgressFn<'a> = &'a (dyn Fn(u8, DecryptStage) + Send + Sync);

/// Read / write chunk size used by the progress-aware decrypt path. 4 MiB
/// keeps the number of progress callbacks bounded (≤ ~250 for a 1 GiB file)
/// while staying small enough that the UI sees motion on a slow disk.
const DECRYPT_CHUNK_BYTES: usize = 4 * 1024 * 1024;

/// Stage budgets — each phase contributes a fraction of the total progress
/// bar. Read + write are chunked and can report real percentages within their
/// budgets; the decrypt phase is one-shot (AES-GCM tag covers whole file, no
/// streaming) and snaps to `READ_BUDGET + DECRYPT_BUDGET` once complete.
///
/// Rationale for the split:
/// - Read gets 60 %: the largest visible phase; user sees real per-chunk motion.
/// - Decrypt gets 5 %: one-shot, but the frontend spins an indeterminate ring
///   so the exact budget here just sets the "landing" point after it finishes.
/// - Write gets 35 % implicitly: writes to OS page-cache and completes in <100 ms,
///   but the 600 ms CSS dashoffset transition makes the final fill look smooth.
const READ_BUDGET_PCT: u32 = 60;
const DECRYPT_BUDGET_PCT: u32 = 5;
// Implicit: WRITE_BUDGET_PCT = 100 - READ_BUDGET_PCT - DECRYPT_BUDGET_PCT = 35.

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
const NONCE_LEN: usize = ring::aead::NONCE_LEN; // 12 — matches AES-256-GCM spec
const AES_GCM_TAG_LEN: usize = 16; // ring::aead::AES_256_GCM.tag_len()

/// Load or create the dev key at `~/.lumen/dev.key`.
/// In Phase 3 this is replaced with OS keychain storage.
fn load_or_create_key() -> Result<[u8; KEY_LEN], CryptoError> {
    let key_path = dev_key_path()?;
    migrate_legacy_dev_key_if_needed(&key_path)?;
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
        rand::rngs::OsRng.fill_bytes(&mut key);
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

fn make_cipher(key_bytes: &[u8; KEY_LEN]) -> Result<LessSafeKey, CryptoError> {
    UnboundKey::new(&AES_256_GCM, key_bytes)
        .map(LessSafeKey::new)
        .map_err(|_| CryptoError::KeyLength)
}

fn dev_key_path() -> Result<PathBuf, CryptoError> {
    let base = dirs::home_dir().unwrap_or_else(|| {
        std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
    });
    Ok(base.join(".lumen").join("dev.key"))
}

/// Legacy Windows/macOS dev builds stored the key under `$HOME/.lumen` when `HOME` was unset.
fn legacy_dev_key_path(canonical: &std::path::Path) -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let legacy = PathBuf::from(home.trim()).join(".lumen").join("dev.key");
    if legacy == canonical {
        None
    } else {
        Some(legacy)
    }
}

fn migrate_legacy_dev_key_if_needed(canonical: &Path) -> Result<(), CryptoError> {
    if canonical.exists() {
        return Ok(());
    }
    let Some(legacy) = legacy_dev_key_path(canonical) else {
        return Ok(());
    };
    if !legacy.is_file() {
        return Ok(());
    }
    if let Some(parent) = canonical.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(&legacy, canonical).map_err(|e| {
        CryptoError::Io(std::io::Error::new(
            e.kind(),
            format!("copy legacy dev.key from {}: {e}", legacy.display()),
        ))
    })?;
    Ok(())
}

/// Encrypt `src` with AES-256-GCM; write ciphertext to `src.enc` and return that path.
/// Format: [12-byte nonce][ciphertext+16-byte tag]
///
/// Uses `seal_in_place_append_tag` so the plaintext buffer is reused as the
/// ciphertext output — avoids allocating a second full-file Vec.
pub fn encrypt_file(src: &Path) -> Result<PathBuf, CryptoError> {
    let key_bytes = load_or_create_key()?;
    let cipher = make_cipher(&key_bytes)?;

    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::try_assume_unique_for_key(&nonce_bytes).map_err(|_| CryptoError::Encrypt)?;

    // Read plaintext, seal in place (ring appends the 16-byte tag automatically).
    let mut buf = std::fs::read(src)?;
    cipher
        .seal_in_place_append_tag(nonce, Aad::empty(), &mut buf)
        .map_err(|_| CryptoError::Encrypt)?;

    // Write [nonce || ciphertext+tag] in one pass.
    let enc_path = src.with_extension("wav.enc");
    let mut out = Vec::with_capacity(NONCE_LEN + buf.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&buf);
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
    decrypt_to_temp_with_progress(src, meeting_id, None::<DecryptProgressFn>)
}

/// Same as [`decrypt_to_temp`] but forwards a progress callback to the
/// underlying chunked decrypt. Used by the background playback decrypt thread
/// so the UI can show a real percentage instead of an indeterminate spinner.
pub fn decrypt_to_temp_with_progress(
    src: &Path,
    meeting_id: &str,
    on_progress: Option<DecryptProgressFn>,
) -> Result<PathBuf, CryptoError> {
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
    decrypt_file_with_progress(src, &dst, on_progress)?;
    Ok(dst)
}

/// Decrypt `src` (must have been created by `encrypt_file`) and write plaintext to `dst`.
#[allow(dead_code)]
pub fn decrypt_file(src: &Path, dst: &Path) -> Result<(), CryptoError> {
    decrypt_file_with_progress(src, dst, None::<DecryptProgressFn>)
}

/// Same as [`decrypt_file`] but reports progress via `on_progress` (if some).
///
/// Three stages are reported: `Reading` (chunked file → memory), `Decrypting`
/// (single AES-GCM block — emits at the end of the phase only), and `Writing`
/// (chunked plaintext → temp file). The reported percent is monotonically
/// non-decreasing in `0..=100`.
///
/// ## Memory layout
///
/// The old path allocated two full-file buffers: one for the raw ciphertext
/// (`data`) and one for the decrypted plaintext (`plaintext` returned by
/// `Aead::decrypt`). For a 30-min recording (~173 MB) that meant ~350 MB peak
/// plus an extra full memcpy of the ciphertext.
///
/// The optimised path reads the nonce (12 bytes) first, then reads the
/// ciphertext+tag directly into a single `payload` Vec with pre-set capacity.
/// `AeadInPlace::decrypt_in_place` authenticates and decrypts that Vec in
/// place, shrinking it by the 16-byte GCM tag. Peak memory is ~1× file size
/// and the ciphertext is never duplicated.
pub fn decrypt_file_with_progress(
    src: &Path,
    dst: &Path,
    on_progress: Option<DecryptProgressFn>,
) -> Result<(), CryptoError> {
    use std::io::Read as _;

    let key_bytes = load_or_create_key()?;
    let cipher = make_cipher(&key_bytes)?;

    let emit = |pct: u8, stage: DecryptStage| {
        if let Some(cb) = on_progress {
            (cb)(pct.min(100), stage);
        }
    };

    // ── Stage 1: Reading (0 % .. READ_BUDGET_PCT) ────────────────────────
    // Read nonce (12 bytes) into a stack array, then read ciphertext+tag
    // directly into `payload` in DECRYPT_CHUNK_BYTES slices — one kernel→user
    // copy only; no intermediate 4 MiB bounce buffer.
    emit(0, DecryptStage::Reading);
    let total = std::fs::metadata(src)?.len() as usize;
    if total < NONCE_LEN + AES_GCM_TAG_LEN {
        return Err(CryptoError::KeyLength);
    }
    let payload_len = total - NONCE_LEN; // ciphertext + 16-byte tag

    let nonce_bytes: [u8; NONCE_LEN];
    let mut payload: Vec<u8>;
    {
        let mut file = std::fs::File::open(src)?;

        let mut nb = [0u8; NONCE_LEN];
        file.read_exact(&mut nb)?;
        nonce_bytes = nb;

        // Allocate the exact size needed; read directly into the Vec slices so
        // every byte is copied exactly once (kernel page-cache → payload).
        payload = vec![0u8; payload_len];
        let mut offset = 0usize;
        let mut last_pct: u8 = 0;
        while offset < payload_len {
            let end = (offset + DECRYPT_CHUNK_BYTES).min(payload_len);
            file.read_exact(&mut payload[offset..end])?;
            offset = end;
            let pct = ((offset as u64 * READ_BUDGET_PCT as u64) / payload_len as u64)
                .min(READ_BUDGET_PCT as u64) as u8;
            if pct > last_pct {
                last_pct = pct;
                emit(pct, DecryptStage::Reading);
            }
        }
    } // file handle dropped — OS can release its buffer-cache pin
    emit(READ_BUDGET_PCT as u8, DecryptStage::Reading);

    // ── Stage 2: Decrypting in-place (READ_BUDGET .. READ+DECRYPT) ───────
    // ring's open_in_place authenticates the GCM tag and decrypts the payload
    // in place using parallel AES-NI/PMULL — no extra allocation.
    // It returns a slice of the plaintext (payload_len minus the 16-byte tag).
    emit(READ_BUDGET_PCT as u8, DecryptStage::Decrypting);
    let nonce = Nonce::try_assume_unique_for_key(&nonce_bytes).map_err(|_| CryptoError::Decrypt)?;
    let plaintext_len = cipher
        .open_in_place(nonce, Aad::empty(), &mut payload)
        .map_err(|_| CryptoError::Decrypt)?
        .len();
    payload.truncate(plaintext_len);
    let after_decrypt = (READ_BUDGET_PCT + DECRYPT_BUDGET_PCT) as u8;
    emit(after_decrypt, DecryptStage::Decrypting);

    // ── Stage 3: Writing (after_decrypt .. 100) ──────────────────────────
    {
        let file = std::fs::File::create(dst)?;
        let mut writer = std::io::BufWriter::with_capacity(DECRYPT_CHUNK_BYTES, file);
        let total_plain = payload.len();
        let write_budget = 100u32 - READ_BUDGET_PCT - DECRYPT_BUDGET_PCT;
        let mut written: usize = 0;
        let mut last_pct: u8 = after_decrypt;
        for chunk in payload.chunks(DECRYPT_CHUNK_BYTES) {
            writer.write_all(chunk)?;
            written += chunk.len();
            if total_plain > 0 {
                let progress = (written as u64 * write_budget as u64) / total_plain as u64;
                let pct = (after_decrypt as u64 + progress).min(100) as u8;
                if pct > last_pct {
                    last_pct = pct;
                    emit(pct, DecryptStage::Writing);
                }
            }
        }
        writer.flush()?;
    }
    emit(100, DecryptStage::Writing);
    Ok(())
}

#[cfg(test)]
mod decrypt_progress_tests {
    //! Round-trip a small payload through `encrypt_file` + the new chunked,
    //! progress-aware decrypt path. Verifies that:
    //!
    //!   - the plaintext is recovered byte-for-byte,
    //!   - the progress callback is invoked at least once per stage,
    //!   - reported percent values are monotonically non-decreasing and end at
    //!     exactly 100 in the `Writing` stage.
    use super::{decrypt_file_with_progress, encrypt_file, DecryptStage};
    use std::sync::Mutex;

    fn tmp_path(suffix: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "lumen-crypto-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            suffix
        ));
        p
    }

    #[test]
    fn decrypt_with_progress_round_trips_and_emits_each_stage() {
        let src = tmp_path("plain.wav");
        let plaintext: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&src, &plaintext).expect("write plaintext");

        let enc = encrypt_file(&src).expect("encrypt");
        let _ = std::fs::remove_file(&src);

        let dst = tmp_path("recovered.wav");
        let samples = Mutex::new(Vec::<(u8, &'static str)>::new());
        decrypt_file_with_progress(
            &enc,
            &dst,
            Some(&|pct, stage| {
                samples.lock().unwrap().push((pct, stage.as_str()));
            }),
        )
        .expect("decrypt");

        let recovered = std::fs::read(&dst).expect("read recovered");
        assert_eq!(recovered, plaintext, "byte-for-byte round trip");

        let s = samples.lock().unwrap();
        assert!(!s.is_empty(), "expected progress callbacks");
        let stages: std::collections::HashSet<_> = s.iter().map(|(_, st)| *st).collect();
        for expected in [
            DecryptStage::Reading.as_str(),
            DecryptStage::Decrypting.as_str(),
            DecryptStage::Writing.as_str(),
        ] {
            assert!(stages.contains(expected), "missing stage: {expected}");
        }

        // Percent is monotonic.
        let mut last = 0u8;
        for (pct, _) in s.iter() {
            assert!(*pct >= last, "non-monotonic progress: {last} → {pct}");
            last = *pct;
        }
        assert_eq!(last, 100, "final progress should be 100%");

        let _ = std::fs::remove_file(&enc);
        let _ = std::fs::remove_file(&dst);
    }

    /// Correctness check for a realistic-sized payload (4 MB ≈ ~20 s of 48 kHz mono i16).
    /// Exercises the pre-allocated read path and in-place decrypt without O(n²) allocation.
    #[test]
    fn round_trip_large_payload() {
        let src = tmp_path("large.wav");
        let plaintext: Vec<u8> = (0..4_000_000u32)
            .map(|i| {
                i.wrapping_mul(1_664_525u32)
                    .wrapping_add(1_013_904_223u32)
                    .wrapping_shr(24) as u8
            })
            .collect();
        std::fs::write(&src, &plaintext).expect("write");

        let enc = encrypt_file(&src).expect("encrypt");
        let _ = std::fs::remove_file(&src);

        let dst = tmp_path("large_out.wav");
        decrypt_file_with_progress(&enc, &dst, None).expect("decrypt");

        let recovered = std::fs::read(&dst).expect("read");
        assert_eq!(recovered, plaintext, "byte-for-byte round trip");

        let _ = std::fs::remove_file(&enc);
        let _ = std::fs::remove_file(&dst);
    }
}
