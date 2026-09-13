/// Voiceprint cross-device sync crypto (LUM-0073b): DEK-based AEAD + Argon2id
/// escrow, distinct from the device-local file key above. Crypto core only —
/// DB/sync/keychain wiring lands in later slices.
pub mod voiceprint;

/// Sealed transcript bodies for cloud sync (LUM-0269): the versioned envelope
/// that lets a transcript leave the device without the sync service being able
/// to read it.
pub mod transcript_seal;

/// The account-scoped transcript library key (LUM-0269): one DEK per account,
/// recovered on a new device rather than minted there.
pub mod transcript_key;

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
        // Was `fs::write` + `chmod` (LUM-0148): that publishes the AES-256
        // master key at 0644 for the interval between the two syscalls, which
        // is the one file in the product where a race window is unarguable.
        write_private_file(&key_path, &key)?;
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
    // The ciphertext is only as private as the file holding it, and the key
    // lives in the same directory tree — so a loose mode here meaningfully
    // weakens the whole scheme (LUM-0148). Created at 0600 rather than
    // chmod'd afterwards so there is no interval at 0644.
    write_private_file(&enc_path, &out)?;

    Ok(enc_path)
}

/// Create (or truncate) `path` for writing with mode **0600 at creation time**,
/// not after.
///
/// The distinction is the whole of LUM-0148. `File::create`, `fs::write` and
/// `hound::WavWriter::create` all open with mode 0666 masked by the process
/// umask — commonly 0644 — and a `chmod` afterwards leaves a
/// window in which the file is world-readable. For a meeting recording that
/// window is the entire meeting; for the decrypt cache it is the whole decrypt;
/// for `dev.key` it is the moment the AES-256 master key is generated.
///
/// `OpenOptions::mode` hands the mode to `open(2)` itself, so the file never
/// exists at any other mode. umask can only *clear* bits and 0600 has none to
/// clear, so the result is exactly 0600 under any umask.
///
/// A pre-existing file keeps its own mode — `open(2)` ignores `mode` unless it
/// creates the file — so that case gets an explicit tighten instead. Only the
/// creation path carries the guarantee, and only the creation path matters:
/// every caller here writes to a fresh, uniquely-named path.
pub(crate) fn create_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let pre_existing = path.exists();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        if pre_existing {
            restrict_permissions_0600(path);
        }
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        let file = std::fs::File::create(path)?;
        restrict_permissions_0600(path);
        Ok(file)
    }
}

/// [`std::fs::write`] with [`create_private_file`]'s mode guarantee.
pub(crate) fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = create_private_file(path)?;
    file.write_all(bytes)?;
    file.flush()
}

/// `create_dir_all` at mode 0700 for directories this call actually creates.
///
/// A 0700 parent stops a traversal before the file mode is even consulted, so
/// it is the cheaper half of the defence. Pre-existing directories are left
/// alone deliberately — `~/.lumen` itself is shared with non-secret state and
/// tightening it under the user's feet is not this function's call to make.
pub(crate) fn create_private_dir_all(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(path)
    }
}

/// Best-effort `chmod 0600`. Non-fatal: failing to tighten a mode must never
/// turn into a lost recording.
pub(crate) fn restrict_permissions_0600(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
            log::warn!(
                "[crypto] could not restrict {} to 0600: {e}",
                path.display()
            );
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Outcome of one orphaned-recording sweep (LUM-0148).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OrphanSweepReport {
    /// Plaintext WAVs found with no sibling ciphertext.
    pub found: usize,
    /// Successfully encrypted to `.wav.enc`; plaintext then removed.
    pub encrypted: usize,
    /// Found but could not be encrypted — left untouched on disk.
    pub failed: usize,
    /// Too recently written to be certain they are not a live recording.
    /// Tightened to 0600 and otherwise left completely alone.
    pub skipped_recent: usize,
    /// Plaintext sitting **beside** a valid `.wav.enc` — not a crash orphan.
    /// `scripts/decrypt-recording.mjs` produces exactly this, by design, and
    /// tells the user to go play the file. Secured to 0600, never removed: the
    /// user asked for it and may be listening to it right now.
    pub secured_redundant: usize,
    /// `.wav.enc` files tightened to 0600. `encrypt_file` only started doing
    /// this recently, so recordings finalized before that may still be 0644.
    /// The key lives in the same tree, so there is no reason to leave a
    /// mismatched mode behind.
    pub secured_ciphertext: usize,
}

/// Outcome of one decrypt-cache sweep of `~/.lumen/tmp` (LUM-0148).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DecryptCacheSweepReport {
    /// Plaintext WAVs seen in the cache.
    pub found: usize,
    /// Tightened to 0600. Every found file is counted here — the mode fix is
    /// never age-gated, only the reclaim is.
    pub secured: usize,
    /// Deleted: provably redundant (source ciphertext still on disk) and older
    /// than the retention window.
    pub reclaimed: usize,
    /// Bytes freed by `reclaimed`.
    pub reclaimed_bytes: u64,
    /// Would have been deleted under [`Reclaim::Delete`], but the sweep is in
    /// [`Reclaim::ReportOnly`]. These files are secured to 0600 and kept.
    pub reclaimable: usize,
    /// Bytes that [`Reclaim::Delete`] would free.
    pub reclaimable_bytes: u64,
    /// Kept: either too recent, or **no ciphertext counterpart could be found**,
    /// which means this copy might be the only one left. Secured, never deleted.
    pub retained: usize,
}

/// How long a decrypted copy may sit in the cache before it is reclaimed.
///
/// The mode fix is immediate and unconditional; this only bounds *lifetime*.
/// One day is chosen so that no plausible in-flight playback or batch-STT run
/// can still hold a handle (the sweep runs before this process opens anything,
/// so the only exposure is a second Lumen instance), while still bounding
/// "how long does decrypted meeting audio live on disk" to a statable number.
pub const DECRYPT_CACHE_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// A plaintext WAV touched more recently than this may still be the WAV of a
/// live recording, which the orphan sweep must never encrypt-and-delete.
///
/// `hound` writes through an 8 KiB `BufWriter`; at 16 kHz mono i16 (32 kB/s)
/// that flushes ~4x/second, so a recording in progress always has a fresh
/// mtime. Five minutes is far beyond any flush interval and still leaves a
/// crash orphan swept on the very next launch.
pub const LIVE_RECORDING_GRACE: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Whether the decrypt-cache sweep may actually delete.
///
/// The sweep does two things and they carry very different risk. Tightening a file to
/// 0600 is cheap, reversible and destroys nothing — that is the actual privacy fix and it
/// always runs. **Deleting is irreversible** and may reclaim a large cache
/// before the user has reviewed it. The default therefore reports the number
/// instead of acting. The privacy exposure is closed either way by the 0600 half.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reclaim {
    /// Secure and count, delete nothing. The shipped default.
    ReportOnly,
    /// Secure and delete provably-redundant, aged-out copies.
    Delete,
}

/// Opt-in for the destructive half of the sweep.
///
/// Env-gated rather than a setting because `ipc/settings.rs` is not the right place for a
/// one-shot disk-reclaim toggle and the read happens before the settings store is up. The
/// follow-up is to surface the reported number in Settings with a button — see LUM-0148.
fn reclaim_policy_from_env() -> Reclaim {
    match std::env::var("LUMEN_RECLAIM_DECRYPT_CACHE").ok().as_deref() {
        Some("1") | Some("true") => Reclaim::Delete,
        _ => Reclaim::ReportOnly,
    }
}

/// Both halves of the LUM-0148 sweep, so callers get one number to log.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PlaintextSweepReport {
    pub orphans: OrphanSweepReport,
    pub cache: DecryptCacheSweepReport,
}

/// Age of `path` right now, or `None` if the filesystem will not say.
///
/// An unreadable or future-dated mtime returns `None`, and every caller treats
/// `None` as "too recent to touch". Unknown age must never license deletion.
/// `Some(true)`/`Some(false)` if the mode could be read, `None` otherwise.
/// Used only to avoid a pointless `chmod` syscall per already-correct file.
fn is_mode_0600(path: &Path) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .ok()
            .map(|m| m.permissions().mode() & 0o777 == 0o600)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

fn file_age(path: &Path) -> Option<std::time::Duration> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| std::time::SystemTime::now().duration_since(t).ok())
}

/// Encrypt meeting audio that a crash left in plaintext (LUM-0148).
///
/// Recording writes a plain `<epoch>.wav` and only encrypts it at finalize, so
/// any session that dies before finalize — crash, force-quit, OS kill — can
/// leave its audio unencrypted and world-readable. A zeroed RIFF size field is
/// the fingerprint of a header that was never finalized.
///
/// This closes the exposure **without destroying recoverable audio**: each
/// orphan is encrypted in place to `.wav.enc` — the same artifact the normal
/// finalize path produces, and the same one `der_eval` and playback already
/// know how to decrypt — and the plaintext is removed only after the ciphertext
/// is confirmed written and non-empty. Nothing is deleted that was not first
/// preserved. A file that fails to encrypt is left exactly as it was.
///
/// Idempotent: a WAV that already has a sibling `.wav.enc` is skipped, so this
/// is safe to run on every startup.
///
/// NOTE for the recovery workstream: these WAVs have a **zero-length RIFF size
/// field**. Decrypting one yields bytes a strict WAV parser may reject until
/// the header is repaired; the PCM payload itself is intact.
///
/// `grace` protects a **live recording**, which on disk is indistinguishable
/// from a crash orphan: a `.wav` with no sibling `.wav.enc`. Wiring this sweep
/// without that guard would let it encrypt and delete the WAV of a meeting in
/// progress. See [`LIVE_RECORDING_GRACE`].
pub fn sweep_orphaned_plaintext_recordings(
    recordings_dir: &Path,
    grace: std::time::Duration,
) -> OrphanSweepReport {
    let mut report = OrphanSweepReport::default();
    let Ok(meetings) = std::fs::read_dir(recordings_dir) else {
        return report;
    };
    for meeting in meetings.flatten() {
        let Ok(files) = std::fs::read_dir(meeting.path()) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|s| s.to_str()) == Some("enc") {
                if is_mode_0600(&path) == Some(false) {
                    restrict_permissions_0600(&path);
                    report.secured_ciphertext += 1;
                }
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("wav") {
                continue;
            }
            // Ciphertext already exists beside it. Either a finalize is in
            // flight, or `scripts/decrypt-recording.mjs` was run and wrote a
            // plaintext copy here on purpose. Both cases must keep their bytes
            // — but neither has any business being world-readable, and the
            // sweep is the only thing that will ever look at the script's
            // output again.
            if path.with_extension("wav.enc").exists() {
                report.secured_redundant += 1;
                restrict_permissions_0600(&path);
                continue;
            }
            // Might be a recording in progress. Tighten the mode — that part is
            // always safe and is the exposure that matters — but do not touch
            // the bytes.
            if file_age(&path).is_none_or(|age| age < grace) {
                report.skipped_recent += 1;
                restrict_permissions_0600(&path);
                continue;
            }
            report.found += 1;
            match encrypt_file(&path) {
                Ok(enc) => {
                    let sealed = std::fs::metadata(&enc)
                        .map(|m| m.len() > 0)
                        .unwrap_or(false);
                    if sealed {
                        if let Err(e) = std::fs::remove_file(&path) {
                            log::warn!(
                                "[crypto] sealed orphan {} but could not remove plaintext: {e}",
                                path.display()
                            );
                        }
                        report.encrypted += 1;
                        log::info!(
                            "[crypto] sealed orphaned plaintext recording {}",
                            enc.display()
                        );
                    } else {
                        // Ciphertext missing or empty — keep the plaintext.
                        report.failed += 1;
                        log::warn!(
                            "[crypto] orphan encrypt produced no ciphertext for {}; keeping plaintext",
                            path.display()
                        );
                    }
                }
                Err(e) => {
                    report.failed += 1;
                    log::warn!(
                        "[crypto] could not seal orphaned recording {}: {e}",
                        path.display()
                    );
                }
            }
        }
    }
    if report.found > 0
        || report.skipped_recent > 0
        || report.secured_redundant > 0
        || report.secured_ciphertext > 0
    {
        log::warn!(
            "[crypto] orphaned plaintext recordings: {} found, {} sealed, {} left in place, \
             {} too recent to touch, {} secured beside existing ciphertext, \
             {} pre-existing .wav.enc tightened",
            report.found,
            report.encrypted,
            report.failed,
            report.skipped_recent,
            report.secured_redundant,
            report.secured_ciphertext
        );
    }
    report
}

/// Secure — and bound the lifetime of — the plaintext decrypt cache (LUM-0148).
///
/// `decrypt_to_temp` writes a **fully decrypted copy of a meeting** to
/// `~/.lumen/tmp/{meeting_id}_{uuid}.wav` on every playback and every
/// post-meeting batch STT run. Older builds did not remove or restrict these
/// files, so the cache can accumulate plaintext even during successful use.
///
/// Two separate actions, deliberately gated differently:
///
/// 1. **Secure — always, every file.** `chmod 0600`. Cheap, reversible,
///    destroys nothing.
/// 2. **Reclaim — only when provably redundant.** Delete only if the source
///    ciphertext is still on disk *and* the copy is older than `max_age`.
///
/// The redundancy check is the load-bearing part. A cache entry whose
/// `.wav.enc` has vanished might be the **last copy of a real meeting**, and
/// deleting the only copy of someone's meeting is a worse outcome than leaving
/// it at 0644. Those are secured and retained, loudly.
///
/// Cache entries are never re-discovered across launches — the consumer only
/// ever sees a path handed back from a decrypt in the same process, and the
/// filename carries a fresh v4 UUID — so a reclaimed file cannot be referenced
/// by anything.
pub fn sweep_decrypt_cache(
    cache_dir: &Path,
    recordings_dir: &Path,
    max_age: std::time::Duration,
    reclaim: Reclaim,
) -> DecryptCacheSweepReport {
    let mut report = DecryptCacheSweepReport::default();
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return report;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("wav") {
            continue;
        }
        report.found += 1;
        restrict_permissions_0600(&path);
        report.secured += 1;

        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let old_enough = file_age(&path).is_some_and(|age| age >= max_age);
        if !old_enough {
            report.retained += 1;
            continue;
        }
        if !ciphertext_exists_for_cache_entry(&path, recordings_dir) {
            report.retained += 1;
            log::warn!(
                "[crypto] decrypt-cache entry {} has no ciphertext counterpart; \
                 securing to 0600 but NOT deleting (may be the only copy)",
                path.display()
            );
            continue;
        }
        if reclaim == Reclaim::ReportOnly {
            // User-gated: securing is done (the file is 0600 above), but deletion is
            // irreversible. Report the reclaimable total without deleting.
            // Count what *would* go so the number can be shown, and delete nothing.
            report.reclaimable += 1;
            report.reclaimable_bytes += size;
            report.retained += 1;
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                report.reclaimed += 1;
                report.reclaimed_bytes += size;
            }
            Err(e) => {
                report.retained += 1;
                log::warn!(
                    "[crypto] could not reclaim decrypt-cache entry {}: {e}",
                    path.display()
                );
            }
        }
    }
    if report.found > 0 {
        log::info!(
            "[crypto] decrypt cache: {} found, {} secured to 0600, {} reclaimed ({:.1} MiB), {} retained",
            report.found,
            report.secured,
            report.reclaimed,
            report.reclaimed_bytes as f64 / (1024.0 * 1024.0),
            report.retained
        );
    }
    report
}

/// Does the meeting behind a `{meeting_id}_{uuid}.wav` cache entry still have
/// ciphertext on disk?
///
/// Split on the **last** `_` because `decrypt_to_temp` sanitises the meeting id
/// (non-alphanumerics become `_`) but appends a v4 UUID, which never contains
/// one. Anything that does not parse, or whose meeting directory holds no
/// `.wav.enc`, answers `false` — i.e. "cannot prove it is redundant", which
/// routes the file to retain-and-secure rather than delete.
fn ciphertext_exists_for_cache_entry(cache_entry: &Path, recordings_dir: &Path) -> bool {
    let Some(stem) = cache_entry.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let Some((meeting_id, _uuid)) = stem.rsplit_once('_') else {
        return false;
    };
    if meeting_id.is_empty() {
        return false;
    }
    let Ok(files) = std::fs::read_dir(recordings_dir.join(meeting_id)) else {
        return false;
    };
    files.flatten().any(|f| {
        f.path()
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".wav.enc"))
    })
}

/// The LUM-0148 startup sweep: both halves, one call, one log line.
///
/// Must run **before the app can start a recording or open a playback**. In
/// `main.rs` that means inside Tauri's `setup` closure, which completes before
/// the event loop dispatches any IPC — so the "is this a live recording?"
/// question has a guaranteed answer for this process, and
/// [`LIVE_RECORDING_GRACE`] only has to cover a second Lumen instance.
///
/// Synchronous on purpose. It is metadata work plus (rarely) encrypting a
/// crash orphan; representative synthetic fixtures seal in milliseconds.
/// Backgrounding it would trade that for a race against the first recording.
pub fn sweep_plaintext_at_startup(recordings_dir: &Path, cache_dir: &Path) -> PlaintextSweepReport {
    let started = std::time::Instant::now();
    let report = PlaintextSweepReport {
        orphans: sweep_orphaned_plaintext_recordings(recordings_dir, LIVE_RECORDING_GRACE),
        cache: sweep_decrypt_cache(
            cache_dir,
            recordings_dir,
            DECRYPT_CACHE_MAX_AGE,
            reclaim_policy_from_env(),
        ),
    };
    if report.cache.reclaimable > 0 {
        log::warn!(
            "[crypto] {} decrypted cache copies ({:.1} MiB) are provably redundant and could be \
             removed. They are secured to 0600 and RETAINED — deleting is irreversible, so it is \
             opt-in. Set LUMEN_RECLAIM_DECRYPT_CACHE=1 to reclaim the space.",
            report.cache.reclaimable,
            report.cache.reclaimable_bytes as f64 / (1024.0 * 1024.0)
        );
    }
    let touched = report.orphans.found + report.orphans.skipped_recent + report.cache.found;
    if touched > 0 {
        log::info!(
            "[crypto] LUM-0148 startup plaintext sweep finished in {} ms: {:?}",
            started.elapsed().as_millis(),
            report
        );
    }
    report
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
    // `lumen_data_dir()`, NOT `dirs::home_dir().join(".lumen")`. They are the same path
    // in production, but the hard-coded form ignored `LUMEN_TEST_DATA_DIR` — so a QA
    // replay running in an "isolated" root still wrote fully decrypted meeting audio
    // into the default application temp root, and the startup sweep pointed at the
    // isolated root never saw it. Isolation that leaks the one thing it exists to
    // contain is worse than no isolation, because it is trusted. (LUM-0148)
    let tmp_dir = crate::runtime_paths::lumen_data_dir().join("tmp");
    create_private_dir_all(&tmp_dir)?;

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
        // LUM-0148: `File::create` here used to publish every decrypted meeting
        // for the whole write and indefinitely afterward. Use 0600 from the
        // first byte.
        let file = create_private_file(dst)?;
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

/// A concurrent `stat` loop, used to test that a file is **never observable**
/// at a mode other than 0600 — as opposed to merely ending up at 0600.
///
/// Unit tests normally assert the end state, which is exactly the assertion
/// that would have passed on the pre-LUM-0148 code: `create` then `chmod` also
/// finishes at 0600. The window is the defect, so the test has to watch.
///
/// This is a sampling detector, not a proof — a window narrower than the
/// scheduler's granularity could hide from it. It is therefore always used
/// alongside a **control arm running the old create-then-chmod pattern**: if
/// the control does not trip the detector, the detector is blind and the
/// experiment is void. The actual proof of absence is structural (the mode is
/// an argument to `open(2)`); this measures that the structure holds.
#[cfg(all(test, unix))]
pub(crate) mod mode_watch {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };

    pub(crate) struct ModeObserver {
        path: std::path::PathBuf,
        stop: Arc<AtomicBool>,
        seen: Arc<Mutex<Vec<u32>>>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl ModeObserver {
        /// Start watching `path` before it exists.
        pub(crate) fn watch(path: &std::path::Path) -> Self {
            let watched_path = path.to_path_buf();
            let stop = Arc::new(AtomicBool::new(false));
            let seen = Arc::new(Mutex::new(Vec::new()));
            let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(0);
            let (p, s, sn) = (path.to_path_buf(), stop.clone(), seen.clone());
            let handle = std::thread::spawn(move || {
                use std::os::unix::fs::PermissionsExt;
                // Do not return the observer until its sampling thread is
                // actually running. Without this rendezvous, a fast decrypt
                // can create and close the file before the new thread gets
                // its first scheduler slice, producing an empty observation
                // and a misleading privacy-test failure under parallel load.
                let _ = ready_tx.send(());
                while !s.load(Ordering::Relaxed) {
                    if let Ok(meta) = std::fs::symlink_metadata(&p) {
                        let mode = meta.permissions().mode() & 0o777;
                        let mut guard = sn.lock().unwrap();
                        if !guard.contains(&mode) {
                            guard.push(mode);
                        }
                    }
                    std::thread::yield_now();
                }
            });
            ready_rx
                .recv()
                .expect("mode observer thread exited before becoming ready");
            Self {
                path: watched_path,
                stop,
                seen,
                handle: Some(handle),
            }
        }

        /// Stop watching and return every distinct mode observed, in first-seen
        /// order. Empty means the file was never seen at all.
        pub(crate) fn finish(mut self) -> Vec<u32> {
            // Capture the durable end state before asking the sampler to
            // stop. The background loop remains responsible for transient
            // modes; this final sample prevents scheduler timing from making
            // a successfully created file look as though it never existed.
            if let Ok(meta) = std::fs::symlink_metadata(&self.path) {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode() & 0o777;
                let mut guard = self.seen.lock().unwrap();
                if !guard.contains(&mode) {
                    guard.push(mode);
                }
            }
            self.stop.store(true, Ordering::Relaxed);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            let modes = self.seen.lock().unwrap().clone();
            modes
        }
    }
}

#[cfg(all(test, unix))]
mod plaintext_exposure_tests {
    //! LUM-0148. Three separate claims, tested separately:
    //!
    //!   1. a file created through [`create_private_file`] is 0600 at every
    //!      instant it exists, not merely once writing finishes;
    //!   2. the orphan sweep never destroys audio it cannot first preserve,
    //!      and never touches a recording that may still be live;
    //!   3. the decrypt-cache sweep secures everything but only deletes copies
    //!      it can prove are redundant.

    use super::*;
    use crate::crypto::mode_watch::ModeObserver;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, SystemTime};

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-lum0148-{}-{}-{}",
            tag,
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    fn mode_of(path: &Path) -> u32 {
        std::fs::metadata(path).expect("stat").permissions().mode() & 0o777
    }

    fn age_file(path: &Path, by: Duration) {
        let file = std::fs::File::options()
            .write(true)
            .open(path)
            .expect("reopen to age");
        let when = SystemTime::now() - by;
        file.set_times(std::fs::FileTimes::new().set_modified(when))
            .expect("set mtime");
    }

    /// Write `chunks` slices with a 1 ms pause between them, so both arms of
    /// the race experiment hold the file open for the same measurable span and
    /// the comparison is fair.
    fn write_slowly(file: &mut std::fs::File, chunks: usize) {
        let block = vec![0u8; 64 * 1024];
        for _ in 0..chunks {
            file.write_all(&block).expect("write chunk");
            std::thread::sleep(Duration::from_millis(1));
        }
        file.flush().expect("flush");
    }

    #[test]
    fn private_file_is_0600_the_instant_it_exists() {
        let dir = scratch("create");
        let path = dir.join("secret.bin");
        let file = create_private_file(&path).expect("create");
        // Stat before a single byte is written.
        assert_eq!(mode_of(&path), 0o600, "mode is set by open(2), not later");
        drop(file);
        assert_eq!(mode_of(&path), 0o600, "and stays 0600 after close");

        // Negative control: the same directory, the stdlib primitive the old
        // code used. If this is already 0600 the ambient umask is restrictive
        // and the discrimination above proves nothing — so assert that we are
        // in fact running under a permissive umask.
        let loose = dir.join("loose.bin");
        drop(std::fs::File::create(&loose).expect("control create"));
        assert_ne!(
            mode_of(&loose),
            0o600,
            "ambient umask is already restrictive ({:o}); this test cannot \
             discriminate on this machine and its result is not evidence",
            mode_of(&loose)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_observable_window_at_a_looser_mode_than_0600() {
        let dir = scratch("race");

        // ── Control arm: the pre-fix pattern (create at umask, chmod after).
        // Its job is to prove the observer can see a window at all.
        let control = dir.join("control.bin");
        let watcher = ModeObserver::watch(&control);
        {
            let mut f = std::fs::File::create(&control).expect("control create");
            write_slowly(&mut f, 32);
        }
        restrict_permissions_0600(&control);
        let control_modes = watcher.finish();
        assert!(
            control_modes.iter().any(|m| *m != 0o600),
            "detector is blind — the create-then-chmod control never showed a \
             non-0600 mode, so a clean result on the fixed path means nothing. \
             observed: {control_modes:?}"
        );

        // ── Fixed arm: identical timing, mode passed to open(2).
        let fixed = dir.join("fixed.bin");
        let watcher = ModeObserver::watch(&fixed);
        {
            let mut f = create_private_file(&fixed).expect("fixed create");
            write_slowly(&mut f, 32);
        }
        let fixed_modes = watcher.finish();
        assert!(
            !fixed_modes.is_empty(),
            "observer never saw the file; the experiment did not run"
        );
        assert_eq!(
            fixed_modes,
            vec![0o600],
            "file was observable at a mode other than 0600 at some instant"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decrypted_output_is_never_world_readable() {
        // The plaintext-cache exposure: `decrypt_file_with_progress` used to
        // `File::create` the plaintext.
        let dir = scratch("decrypt");
        let src = dir.join("clip.wav");
        std::fs::write(&src, vec![7u8; 300_000]).expect("seed plaintext");
        let enc = encrypt_file(&src).expect("encrypt");
        assert_eq!(mode_of(&enc), 0o600, "ciphertext is 0600");

        let dst = dir.join("out.wav");
        let watcher = ModeObserver::watch(&dst);
        decrypt_file_with_progress(&enc, &dst, None).expect("decrypt");
        let modes = watcher.finish();
        assert_eq!(
            modes,
            vec![0o600],
            "decrypted meeting audio was observable at {modes:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── Orphan sweep ────────────────────────────────────────────────────

    /// Builds the four cases the sweep has to tell apart.
    fn orphan_fixture() -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
        let root = scratch("orphans");
        let recordings = root.join("recordings");

        // (a) orphan that already has a ciphertext counterpart — leave alone.
        let paired_dir = recordings.join("meeting-paired");
        std::fs::create_dir_all(&paired_dir).unwrap();
        let paired = paired_dir.join("100.wav");
        std::fs::write(&paired, b"RIFFpaired").unwrap();
        let paired_enc = paired_dir.join("100.wav.enc");
        std::fs::write(&paired_enc, b"ciphertext").unwrap();
        // Recordings finalized before `encrypt_file` learned to tighten modes
        // may still be 0644.
        std::fs::set_permissions(&paired_enc, std::fs::Permissions::from_mode(0o644)).unwrap();
        age_file(&paired, Duration::from_secs(3 * 3600));

        // (b) orphan that is the only copy — must be preserved by encrypting.
        let lone_dir = recordings.join("meeting-lone");
        std::fs::create_dir_all(&lone_dir).unwrap();
        let lone = lone_dir.join("200.wav");
        std::fs::write(&lone, b"RIFFthe-only-copy-of-a-real-meeting").unwrap();
        age_file(&lone, Duration::from_secs(3 * 3600));

        // (c) a recording being written right now — fresh mtime, untouched.
        let live_dir = recordings.join("meeting-live");
        std::fs::create_dir_all(&live_dir).unwrap();
        let live = live_dir.join("300.wav");
        std::fs::write(&live, b"RIFFstill-recording").unwrap();

        // (d) content that is not a meeting recording at all: a stray file at
        // the recordings root (no meeting dir), and a non-wav inside one.
        let stray = recordings.join("stray.wav");
        std::fs::write(&stray, b"not-in-a-meeting-dir").unwrap();
        age_file(&stray, Duration::from_secs(3 * 3600));
        let notes = lone_dir.join("notes.txt");
        std::fs::write(&notes, b"unrelated").unwrap();
        age_file(&notes, Duration::from_secs(3 * 3600));

        (recordings, paired, lone, live, stray)
    }

    #[test]
    fn orphan_sweep_preserves_before_it_deletes_and_spares_live_recordings() {
        let (recordings, paired, lone, live, stray) = orphan_fixture();
        let lone_bytes = std::fs::read(&lone).unwrap();

        let report = sweep_orphaned_plaintext_recordings(&recordings, LIVE_RECORDING_GRACE);

        // (b) the only copy: sealed, and the ciphertext really decrypts back to
        // the original bytes before the plaintext was allowed to go.
        assert_eq!(report.found, 1, "only the lone orphan is a sweep candidate");
        assert_eq!(report.encrypted, 1);
        assert_eq!(report.failed, 0);
        assert!(!lone.exists(), "plaintext removed after sealing");
        let sealed = lone.with_extension("wav.enc");
        assert!(sealed.exists(), "ciphertext written in its place");
        assert_eq!(mode_of(&sealed), 0o600);
        let recovered = scratch("recover").join("back.wav");
        decrypt_file(&sealed, &recovered).expect("sealed orphan decrypts");
        assert_eq!(
            std::fs::read(&recovered).unwrap(),
            lone_bytes,
            "the audio survived the sweep byte-for-byte"
        );

        // (c) the live recording is not encrypted, not deleted, only secured.
        assert_eq!(report.skipped_recent, 1);
        assert!(live.exists(), "a live recording must never be swept");
        assert_eq!(std::fs::read(&live).unwrap(), b"RIFFstill-recording");
        assert!(
            !live.with_extension("wav.enc").exists(),
            "a live recording must not be sealed mid-write"
        );
        assert_eq!(mode_of(&live), 0o600, "but it is still taken out of 0644");

        // (a) plaintext beside ciphertext: this is what
        // `scripts/decrypt-recording.mjs` leaves behind. Bytes untouched — the
        // user may be playing it — but taken out of 0644.
        assert_eq!(report.secured_redundant, 1);
        assert!(paired.exists(), "a paired wav is never deleted");
        assert_eq!(std::fs::read(&paired).unwrap(), b"RIFFpaired");
        assert_eq!(mode_of(&paired), 0o600, "but it is secured");

        // Legacy ciphertext written before `encrypt_file` tightened modes.
        assert_eq!(report.secured_ciphertext, 1);
        assert_eq!(mode_of(&paired.with_extension("wav.enc")), 0o600);

        // (d) nothing outside a meeting directory is considered.
        assert!(stray.exists(), "a file at the recordings root is not swept");

        let _ = std::fs::remove_dir_all(recordings.parent().unwrap());
    }

    #[test]
    fn orphan_sweep_is_idempotent() {
        let (recordings, _, _, _, _) = orphan_fixture();
        let first = sweep_orphaned_plaintext_recordings(&recordings, LIVE_RECORDING_GRACE);
        let second = sweep_orphaned_plaintext_recordings(&recordings, LIVE_RECORDING_GRACE);
        assert_eq!(first.encrypted, 1);
        assert_eq!(second.found, 0, "second pass finds nothing left to seal");
        assert_eq!(second.encrypted, 0);
        let _ = std::fs::remove_dir_all(recordings.parent().unwrap());
    }

    // ── Decrypt-cache sweep ─────────────────────────────────────────────

    #[test]
    fn cache_sweep_secures_everything_but_only_deletes_provable_duplicates() {
        let root = scratch("cache");
        let recordings = root.join("recordings");
        let cache = root.join("tmp");
        std::fs::create_dir_all(&cache).unwrap();

        // A meeting whose ciphertext is still on disk.
        let kept_meeting = "aaaaaaaa-1111-2222-3333-444444444444";
        std::fs::create_dir_all(recordings.join(kept_meeting)).unwrap();
        std::fs::write(
            recordings.join(kept_meeting).join("1.wav.enc"),
            b"ciphertext",
        )
        .unwrap();

        // (1) old + ciphertext present  -> reclaim
        let redundant = cache.join(format!("{kept_meeting}_{}.wav", Uuid::new_v4()));
        std::fs::write(&redundant, vec![1u8; 4096]).unwrap();
        age_file(&redundant, Duration::from_secs(48 * 3600));

        // (2) old + ciphertext GONE -> may be the only copy, retain
        let orphaned_copy = cache.join(format!(
            "bbbbbbbb-0000-0000-0000-000000000000_{}.wav",
            Uuid::new_v4()
        ));
        std::fs::write(&orphaned_copy, vec![2u8; 4096]).unwrap();
        age_file(&orphaned_copy, Duration::from_secs(48 * 3600));

        // (3) recent -> could be an in-flight playback, retain
        let recent = cache.join(format!("{kept_meeting}_{}.wav", Uuid::new_v4()));
        std::fs::write(&recent, vec![3u8; 4096]).unwrap();

        // (4) unparseable name -> cannot prove redundancy, retain
        let odd = cache.join("no-uuid-suffix.wav");
        std::fs::write(&odd, vec![4u8; 4096]).unwrap();
        age_file(&odd, Duration::from_secs(48 * 3600));

        // (5) not a wav -> ignored entirely
        let other = cache.join("scratch.json");
        std::fs::write(&other, b"{}").unwrap();
        age_file(&other, Duration::from_secs(48 * 3600));

        // Report-only first: this is the SHIPPED default, and it must secure everything
        // while deleting nothing. Reclaiming user files is an explicit decision;
        // securing to 0600 is the privacy fix and needs no permission.
        let dry = sweep_decrypt_cache(
            &cache,
            &recordings,
            DECRYPT_CACHE_MAX_AGE,
            Reclaim::ReportOnly,
        );
        assert_eq!(dry.found, 4);
        assert_eq!(
            dry.secured, 4,
            "securing is never gated on the reclaim policy"
        );
        assert_eq!(dry.reclaimed, 0, "report-only must delete nothing");
        assert_eq!(dry.reclaimed_bytes, 0);
        assert_eq!(dry.reclaimable, 1, "but it must still count what could go");
        assert_eq!(dry.reclaimable_bytes, 4096);
        assert_eq!(dry.retained, 4, "including the reclaimable one");
        for p in [&redundant, &orphaned_copy, &recent, &odd] {
            assert!(p.exists(), "report-only deleted a file: {p:?}");
            assert_eq!(mode_of(p), 0o600, "report-only still secures: {p:?}");
        }

        let report =
            sweep_decrypt_cache(&cache, &recordings, DECRYPT_CACHE_MAX_AGE, Reclaim::Delete);

        assert_eq!(report.found, 4, "four wavs, the json is not touched");
        assert_eq!(report.secured, 4, "the mode fix is never age-gated");
        assert_eq!(report.reclaimed, 1, "only the provable duplicate goes");
        assert_eq!(report.reclaimed_bytes, 4096);
        assert_eq!(
            report.reclaimable, 0,
            "delete mode acts instead of counting"
        );
        assert_eq!(report.retained, 3);

        assert!(!redundant.exists(), "provable duplicate reclaimed");
        assert!(
            orphaned_copy.exists(),
            "a copy with no ciphertext counterpart must survive — it may be \
             the only copy of a real meeting"
        );
        assert!(recent.exists(), "a recent copy may be in use");
        assert!(
            odd.exists(),
            "an unparseable name is not proof of redundancy"
        );
        assert!(other.exists(), "non-wav files are out of scope");

        for p in [&orphaned_copy, &recent, &odd] {
            assert_eq!(mode_of(p), 0o600, "every retained copy is secured: {p:?}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn startup_sweep_runs_both_halves() {
        let root = scratch("startup");
        let recordings = root.join("recordings");
        let cache = root.join("tmp");
        std::fs::create_dir_all(&cache).unwrap();
        let meeting_dir = recordings.join("meeting-x");
        std::fs::create_dir_all(&meeting_dir).unwrap();

        let orphan = meeting_dir.join("900.wav");
        std::fs::write(&orphan, b"RIFForphan").unwrap();
        age_file(&orphan, Duration::from_secs(3 * 3600));

        let cached = cache.join(format!("meeting-x_{}.wav", Uuid::new_v4()));
        std::fs::write(&cached, vec![9u8; 2048]).unwrap();

        let report = sweep_plaintext_at_startup(&recordings, &cache);
        assert_eq!(report.orphans.encrypted, 1);
        assert_eq!(report.cache.secured, 1);
        assert_eq!(mode_of(&cached), 0o600);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sweeps_are_silent_when_the_directories_do_not_exist() {
        let missing = std::env::temp_dir().join(format!("lumen-absent-{}", Uuid::new_v4()));
        let report = sweep_plaintext_at_startup(&missing, &missing);
        assert_eq!(report, PlaintextSweepReport::default());
    }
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
