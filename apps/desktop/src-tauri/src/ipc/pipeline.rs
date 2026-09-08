use serde::{Deserialize, Serialize};
use std::{
    collections::{hash_map::Entry, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::SystemTime,
};

use tauri::AppHandle;
use tauri::Emitter;

use crate::{
    db::{DbHandle, RangeOwnerRestriction, SpeakerRow, SummaryRow, SummaryVersionRow},
    ipc::settings::{load_settings_from_disk, merge_settings_from_db},
    meeting_abort::POST_PROCESSING_ABORTED_MSG,
    post_meeting::capture_failure,
};

static SUMMARY_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[derive(Clone)]
struct PlaybackCacheEntry {
    encrypted_path: PathBuf,
    encrypted_mtime: SystemTime,
    plaintext_path: PathBuf,
}

/// Cache of decrypted playback temp files keyed by `meeting_id`. Repeated opens
/// of Audio Playback reuse the same plaintext WAV until the encrypted source
/// changes (e.g. post-meeting re-encryption) or the temp file is deleted.
static PLAYBACK_PATH_CACHE: LazyLock<Mutex<HashMap<String, PlaybackCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// `meeting_id`s currently being decrypted in a background thread. Repeated
/// IPC calls while a decrypt is in flight return `null` immediately and rely
/// on the in-flight thread to emit `playback-ready` when it finishes.
static PLAYBACK_DECRYPT_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackReadyEvent {
    meeting_id: String,
    path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackFailedEvent {
    pub meeting_id: String,
    /// Machine-readable reason (`no_recording`, `missing_file`, `empty_file`,
    /// `decrypt_failed`, `audio_file_lost`, `audio_on_other_device`, …).
    pub code: String,
    pub message: String,
    /// Present when `code` is `audio_on_other_device` — human-readable source machine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_platform: Option<String>,
}

/// IPC response for [`get_meeting_playback_path`]. Synchronous failures are returned inline so
/// the WebView does not miss `playback-failed` events that fire before listeners register.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingPlaybackPathResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<PlaybackFailedEvent>,
}

fn emit_playback_failed(app: &AppHandle, event: &PlaybackFailedEvent) {
    let _ = app.emit("playback-failed", event.clone());
}

/// Normalise decrypted temp paths for the WebView asset protocol (forward slashes on Windows).
pub(crate) fn path_for_asset_protocol(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Decrypted WAV paths must live under `~/.lumen/tmp` (see [`crate::crypto::decrypt_to_temp`]).
pub(crate) fn validated_playback_plaintext_path(path: &str) -> Result<PathBuf, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("playback path is empty".into());
    }
    // `lumen_data_dir()`, not `dirs::home_dir().join(".lumen")`. `decrypt_to_temp`
    // writes into the former, so under an isolated replay root the hard-coded form
    // validated against a directory the file had never been written to and rejected
    // every playback. Two code paths disagreeing about where "the data root" is, is
    // how LUM-0148 leaked plaintext audio in the first place.
    let tmp_root = crate::runtime_paths::lumen_data_dir().join("tmp");
    std::fs::create_dir_all(&tmp_root).map_err(|e| e.to_string())?;
    let tmp_canon = tmp_root
        .canonicalize()
        .map_err(|e| format!("playback temp root missing: {e}"))?;
    let file_canon = PathBuf::from(trimmed)
        .canonicalize()
        .map_err(|e| format!("playback file not found: {e}"))?;
    if !file_canon.starts_with(&tmp_canon) {
        return Err("playback path is outside ~/.lumen/tmp".into());
    }
    if !file_canon.is_file() {
        return Err("playback path is not a file".into());
    }
    Ok(file_canon)
}

/// Max size for in-memory blob playback fallback (full-file IPC into the WebView).
const MAX_IN_MEMORY_PLAYBACK_BYTES: u64 = 48 * 1024 * 1024;

/// Read a decrypted session WAV into memory for blob-URL fallback when asset playback fails.
#[tauri::command]
pub fn read_playback_wav(path: String) -> Result<tauri::ipc::Response, String> {
    let file = validated_playback_plaintext_path(&path)?;
    let len = std::fs::metadata(&file)
        .map_err(|e| format!("playback metadata: {e}"))?
        .len();
    if len > MAX_IN_MEMORY_PLAYBACK_BYTES {
        return Err(format!(
            "recording is too large for in-memory playback ({len} bytes); use streaming asset URL"
        ));
    }
    let bytes = std::fs::read(&file).map_err(|e| format!("read playback file: {e}"))?;
    Ok(tauri::ipc::Response::new(bytes))
}

fn other_device_playback_failure(
    meeting_id: &str,
    remote_device: Option<(String, String)>,
) -> PlaybackFailedEvent {
    let (label, plat) =
        remote_device.unwrap_or_else(|| ("Another device".to_string(), "unknown".to_string()));
    PlaybackFailedEvent {
        meeting_id: meeting_id.to_string(),
        code: "audio_on_other_device".to_string(),
        message: "This session's audio was captured on another device. Open Lumen on that device to listen."
            .to_string(),
        device_label: Some(label),
        device_platform: Some(plat),
    }
}

/// Why a playback request can't be satisfied immediately. Returned by
/// [`assess_playback_source`] so the IPC layer (and tests) can decide
/// between fanning a synchronous `playback-failed` event or starting a
/// background decrypt.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PlaybackAvailability {
    /// On-disk encrypted file is present and non-empty; safe to decrypt.
    Ready(PathBuf),
    /// DB has no `recording_path` for this meeting (interrupted recording).
    NoRecording,
    /// DB points at a path that does not exist on disk.
    MissingFile(PathBuf),
    /// DB-referenced file exists but is 0 bytes — consistent with an
    /// interrupted finalize before the encrypted payload was written.
    EmptyFile(PathBuf),
}

impl PlaybackAvailability {
    pub(crate) fn failure_code(&self) -> Option<&'static str> {
        match self {
            PlaybackAvailability::Ready(_) => None,
            PlaybackAvailability::NoRecording => Some("no_recording"),
            PlaybackAvailability::MissingFile(_) => Some("missing_file"),
            PlaybackAvailability::EmptyFile(_) => Some("empty_file"),
        }
    }

    pub(crate) fn failure_message(&self) -> Option<String> {
        match self {
            PlaybackAvailability::Ready(_) => None,
            PlaybackAvailability::NoRecording => {
                Some("This recording has no audio file. The recording was likely interrupted before it could be saved.".to_string())
            }
            PlaybackAvailability::MissingFile(path) => {
                Some(format!("Recording file is missing from disk: {}", path.display()))
            }
            PlaybackAvailability::EmptyFile(path) => {
                Some(format!("Recording file is empty (the recording was interrupted before finalising): {}", path.display()))
            }
        }
    }
}

/// When the encrypted file is missing or empty, refine the failure for
/// cross-device audio (brief 0014 §E).
pub(crate) fn classify_playback_origin_disk_failure(
    unavailable: &PlaybackAvailability,
    origin_device_id: Option<&str>,
    this_install_device_id: Option<&str>,
    remote_device: Option<(String, String)>,
) -> (String, String, Option<String>, Option<String>) {
    use PlaybackAvailability::*;
    match unavailable {
        MissingFile(_) | EmptyFile(_) => {
            let origin = origin_device_id.map(str::trim).filter(|s| !s.is_empty());
            let this = this_install_device_id
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match origin {
                None => (
                    unavailable.failure_code().expect("failure code").to_string(),
                    unavailable.failure_message().expect("failure message"),
                    None,
                    None,
                ),
                Some(o) if matches!(this, Some(t) if t == o) => (
                    "audio_file_lost".to_string(),
                    "The encrypted audio file is no longer on this device. It may have been deleted or moved."
                        .to_string(),
                    None,
                    None,
                ),
                Some(_o) => {
                    let (label, plat) = remote_device.unwrap_or_else(|| {
                        ("Another device".to_string(), "unknown".to_string())
                    });
                    (
                        "audio_on_other_device".to_string(),
                        "This session's audio was captured on another device. Open Lumen on that device to listen."
                            .to_string(),
                        Some(label),
                        Some(plat),
                    )
                }
            }
        }
        _ => (
            unavailable
                .failure_code()
                .expect("failure code")
                .to_string(),
            unavailable.failure_message().expect("failure message"),
            None,
            None,
        ),
    }
}

/// Resolves a DB-stored recording path for local filesystem checks.
///
/// Handles three storage formats:
/// - Absolute path (`<user-home>/foo.enc`) — stored by the local recorder on first write.
/// - Tilde-prefixed (`~/…`) — same, but with home-dir shorthand.
/// - Bare filename (`foo.enc`) — written by cloud pull: `recording_encrypted_path_for_cloud`
///   strips the directory before pushing so the path isn't device-specific in Turso. After a
///   DB recreation + cloud pull, the local DB ends up with the bare filename. When `meeting_id`
///   is provided we reconstruct the full path as `<recordings_dir>/<meeting_id>/<filename>`.
pub(crate) fn playback_encrypted_path_from_db(raw: &str, meeting_id: Option<&str>) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.starts_with("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(trimmed.trim_start_matches("~/"));
        }
    }
    if trimmed == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    let pb = PathBuf::from(trimmed);
    // Bare filename (no directory component) — reconstruct from recordings dir.
    if !pb.is_absolute()
        && pb
            .parent()
            .map(|p| p.as_os_str().is_empty())
            .unwrap_or(true)
    {
        if let Some(mid) = meeting_id {
            return crate::ipc::settings::resolved_recordings_directory()
                .join(mid)
                .join(&pb);
        }
    }
    pb
}

pub(crate) fn assess_playback_source(
    recording_path_in_db: Option<&str>,
    meeting_id: Option<&str>,
) -> PlaybackAvailability {
    let Some(raw) = recording_path_in_db else {
        return PlaybackAvailability::NoRecording;
    };
    if raw.trim().is_empty() {
        return PlaybackAvailability::NoRecording;
    }
    let path = playback_encrypted_path_from_db(raw, meeting_id);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.len() == 0 => PlaybackAvailability::EmptyFile(path),
        Ok(_) => PlaybackAvailability::Ready(path),
        Err(_) => PlaybackAvailability::MissingFile(path),
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackProgressEvent {
    meeting_id: String,
    /// Monotonic 0..=100.
    percent: u8,
    /// One of `reading` | `decrypting` | `writing` (see `crypto::DecryptStage`).
    stage: &'static str,
}

/// Invalidate any cached plaintext temp file for a meeting. Called when a
/// recording is finalized or moved to trash so a subsequent playback opens
/// the freshly-encrypted source.
pub fn invalidate_playback_cache(meeting_id: &str) {
    if let Ok(mut cache) = PLAYBACK_PATH_CACHE.lock() {
        cache.remove(meeting_id);
    }
}

fn cache_lookup(meeting_id: &str, encrypted_path: &PathBuf) -> Option<PathBuf> {
    let cache = PLAYBACK_PATH_CACHE.lock().ok()?;
    let entry = cache.get(meeting_id)?;
    if entry.encrypted_path != *encrypted_path {
        return None;
    }
    let mtime = std::fs::metadata(&entry.encrypted_path)
        .ok()?
        .modified()
        .ok()?;
    if mtime != entry.encrypted_mtime {
        return None;
    }
    if !entry.plaintext_path.exists() {
        return None;
    }
    Some(entry.plaintext_path.clone())
}

fn cache_store(meeting_id: &str, encrypted_path: PathBuf, plaintext_path: PathBuf) {
    let Ok(meta) = std::fs::metadata(&encrypted_path) else {
        return;
    };
    let Ok(mtime) = meta.modified() else {
        return;
    };
    if let Ok(mut cache) = PLAYBACK_PATH_CACHE.lock() {
        cache.insert(
            meeting_id.to_string(),
            PlaybackCacheEntry {
                encrypted_path,
                encrypted_mtime: mtime,
                plaintext_path,
            },
        );
    }
}

/// When cross-device voiceprint sync is enabled (LUM-0076), seal the profile's
/// just-persisted canonical voiceprint under the device DEK and store the
/// ciphertext + DEK id. Best-effort and DARK by default: gated on
/// `voiceprint_sync_enabled()`, and any failure degrades to plaintext-local-only
/// (the enrollment already succeeded). The plaintext embedding is never touched.
fn seal_voiceprint_for_sync(db: &DbHandle, profile_id: &str) {
    if !crate::crypto::voiceprint_key::voiceprint_sync_enabled() {
        return;
    }
    let (blob, model) = match db.get_voice_profile_acoustic_blob(profile_id) {
        Ok(Some(v)) => v,
        Ok(None) => return,
        Err(e) => {
            log::warn!("[voiceprint-sync] read canonical blob failed: {e}");
            return;
        }
    };
    let (dek, dek_key_id) = match crate::crypto::voiceprint_key::load_or_create_device_dek() {
        Ok(v) => v,
        Err(e) => {
            log::warn!("[voiceprint-sync] device DEK unavailable: {e}");
            return;
        }
    };
    match crate::crypto::voiceprint::seal_voiceprint(&dek, profile_id, &model, &blob) {
        Ok(ciphertext) => {
            if let Err(e) =
                db.save_voice_profile_encrypted_embedding(profile_id, &ciphertext, &dek_key_id)
            {
                log::warn!("[voiceprint-sync] persist ciphertext failed: {e}");
            } else {
                log::info!(
                    "[voiceprint-sync] sealed voiceprint for profile {profile_id} (dek {dek_key_id})"
                );
            }
        }
        Err(e) => log::warn!("[voiceprint-sync] seal failed: {e}"),
    }
}

/// Temp plaintext WAV that self-deletes (past-session re-embed decrypt scratch).
struct TempReembedWav(std::path::PathBuf);
impl Drop for TempReembedWav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Monotonic suffix so two concurrent re-embeds never share a decrypt scratch path.
static REEMBED_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// LUM-0089 slice B — **past-session acoustic re-embed**. Cross-vendor speaker
/// identity depends on the vendor-neutral `voice_profile.acoustic_embedding`, but
/// the live enrollment paths only stamp it when a live buffer + cluster centroid
/// exist. Naming a speaker in an already-stopped session (the common flow) leaves
/// the profile NULL there, so the acoustic matcher never sees it and the other
/// vendor mints a separate identity. This rebuilds that voiceprint from the
/// persisted recording: gather the profile's turn ranges, decrypt+decode the WAV,
/// embed the windows offline, and stamp — exactly what a live enrollment would.
///
/// Best-effort and self-guarding — returns `false` (no-op) when the profile already
/// has a current-model voiceprint (never disturbs a live-stamped one), or when a
/// required piece is missing (no recording, no attributed segments, model absent,
/// decrypt/decode failure). NOTE: this runs synchronously in the rename/assign
/// command and loads the ONNX model + decrypts the whole recording + infers, so a
/// past-session rename can block for a few seconds on a long meeting (once per
/// profile — the guard no-ops afterwards). Moving it to a background task is a
/// tracked follow-up (LUM-0089 note); it is not a correctness issue.
/// Does this profile need its voiceprint rebuilt from audio? (LUM-0245)
///
/// `None` is the obvious gap. A tag that is not the CURRENT
/// [`embedder::EMBEDDING_MODEL_TAG`] is the non-obvious one: that constant
/// exists so vectors from two embedding models are never cosine-compared, so
/// such a voiceprint is invisible to matching — the person is enrolled, their
/// name is in the library, and they can never be recognised. Treating it as
/// present left it that way permanently.
///
/// Rebuilding it is what makes changing the embedding model a migration rather
/// than an erasure of everyone's enrolled voices, which is otherwise the
/// blocker on adopting any better model.
fn voiceprint_needs_rebuild(stored_model_tag: Option<&str>) -> bool {
    match stored_model_tag {
        None => true,
        Some(tag) => tag != crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
    }
}

fn reembed_profile_from_past_recording(db: &DbHandle, meeting_id: &str, profile_id: &str) -> bool {
    use crate::speaker_engine::{embedder, offline_enroll};

    // Only fill the gap — never re-weight or disturb a voiceprint that is
    // usable today.
    //
    // A voiceprint stored under a DIFFERENT embedding model is not usable
    // today: `EMBEDDING_MODEL_TAG` exists precisely so vectors from two models
    // are never cosine-compared, so such a profile is invisible to matching and
    // the person is silently unrecognisable. Treating it as present left it
    // that way forever. It counts as a gap, and rebuilding it here is what
    // makes changing the embedding model a migration rather than an erasure of
    // everyone's enrolled voices (LUM-0245). `save_voice_profile_acoustic_
    // embedding` already replaces rather than count-merges when the tag
    // differs, so the rebuild cannot blend two models' vectors.
    match db.get_voice_profile_acoustic_blob(profile_id) {
        Ok(existing) => {
            if let Some((_, stale)) = existing
                .as_ref()
                .filter(|(_, tag)| tag != embedder::EMBEDDING_MODEL_TAG)
            {
                log::info!(
                    "[lumen] reembed: voiceprint was stored under model '{stale}' and cannot be \
                     matched against the current one; rebuilding from the recording"
                );
            }
            if !voiceprint_needs_rebuild(existing.as_ref().map(|(_, tag)| tag.as_str())) {
                return false;
            }
        }
        Err(e) => {
            log::warn!("[lumen] reembed: voiceprint presence check failed: {e}");
            return false;
        }
    }

    let ranges = match db.voice_profile_segment_ranges_in_meeting(meeting_id, profile_id) {
        Ok(r) if !r.is_empty() => r,
        Ok(_) => return false, // no attributed segments to embed
        Err(e) => {
            log::warn!("[lumen] reembed: segment-range query failed: {e}");
            return false;
        }
    };

    let Some(rec_path) = db.get_meeting_recording_path(meeting_id).ok().flatten() else {
        return false; // no recording persisted for this meeting
    };

    let model = match embedder::embedding_model_path() {
        Some(p) if p.is_file() => p,
        _ => return false, // embedding model unavailable on device
    };

    // `*.wav.enc` is decrypted through the production crypto path; a plaintext
    // `.wav` (imports/tests) is read directly.
    let is_enc = std::path::Path::new(&rec_path)
        .extension()
        .is_some_and(|e| e == "enc");
    let mut _scratch: Option<TempReembedWav> = None;
    let wav_path = if is_enc {
        // Unique per call (pid + monotonic seq) so two concurrent re-embeds of the
        // same profile can't decrypt onto each other's scratch file (torn read).
        let seq = REEMBED_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = std::env::temp_dir().join(format!(
            "lumen_reembed_{profile_id}_{}_{seq}.wav",
            std::process::id()
        ));
        // Arm the cleanup guard BEFORE decrypt so a partial-write failure (e.g. disk
        // full mid-stream) still removes the decrypted plaintext fragment.
        let guard = TempReembedWav(tmp.clone());
        if let Err(e) = crate::crypto::decrypt_file(std::path::Path::new(&rec_path), &tmp) {
            log::warn!("[lumen] reembed: decrypt failed: {e}");
            return false; // `guard` drops here → fragment removed
        }
        _scratch = Some(guard);
        tmp
    } else {
        std::path::PathBuf::from(&rec_path)
    };

    let bytes = match std::fs::read(&wav_path) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("[lumen] reembed: read recording failed: {e}");
            return false;
        }
    };
    let Some((samples, rate, channels)) = crate::audio::wav_slice::read_wav_pcm16(&bytes) else {
        log::warn!("[lumen] reembed: WAV decode failed");
        return false;
    };
    let mono = crate::audio::wav_slice::downmix_to_mono(&samples, channels);

    let embedder = match embedder::SpeakerEmbedder::load(&model) {
        Ok(e) => e,
        Err(e) => {
            log::warn!("[lumen] reembed: embedder load failed: {e}");
            return false;
        }
    };
    match offline_enroll::embed_speaker_from_ranges(&embedder, &mono, rate, &ranges) {
        Ok(Some((emb, count))) => {
            if let Err(e) = db.save_voice_profile_acoustic_embedding(
                profile_id,
                &emb,
                embedder::EMBEDDING_MODEL_TAG,
                count,
            ) {
                log::warn!("[lumen] reembed: save voiceprint failed: {e}");
                return false;
            }
            seal_voiceprint_for_sync(db, profile_id);
            log::info!(
                "[lumen] LUM-0089 past-session re-embed stamped voiceprint for profile {profile_id} ({} ranges, {count} windows)",
                ranges.len()
            );
            true
        }
        Ok(None) => false, // no window long/loud enough to embed
        Err(e) => {
            log::warn!("[lumen] reembed: embed failed: {e}");
            false
        }
    }
}

/// Run [`reembed_profile_from_past_recording`] on a background thread so the
/// rename/assign command returns immediately — the re-embed loads the ONNX model,
/// decrypts the whole recording, and runs inference, which can take a few seconds
/// on a long meeting. Fire-and-forget in production (the handle is dropped, which
/// detaches the thread); tests join the returned handle to assert the stamp.
fn spawn_past_session_reembed(
    db: &Arc<DbHandle>,
    meeting_id: &str,
    profile_id: &str,
) -> std::thread::JoinHandle<bool> {
    let db = Arc::clone(db);
    let meeting_id = meeting_id.to_string();
    let profile_id = profile_id.to_string();
    std::thread::spawn(move || reembed_profile_from_past_recording(&db, &meeting_id, &profile_id))
}

fn enroll_speaker_acoustic(
    db: &Arc<DbHandle>,
    speaker_id: &str,
    profile_id: &str,
    buf: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    manual_meeting: Option<&str>,
) {
    // Once per (cluster, profile) per session: the DB save is a
    // count-weighted merge, so re-enrolling the same live cluster (rename
    // then link, or a repeat link) would fold its observations in twice and
    // over-weight this one session. The claim returns false on repeats.
    if let Some((embedding, count)) = buf.embedding_for_speaker(speaker_id) {
        if buf.claim_acoustic_enrollment(speaker_id, profile_id) {
            let tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
            let saved = if let Some(meeting_id) = manual_meeting {
                db.save_manual_speaker_acoustic_embedding(
                    profile_id, &embedding, tag, count, meeting_id, speaker_id,
                )
            } else {
                db.save_voice_profile_acoustic_embedding(profile_id, &embedding, tag, count)
            };
            if matches!(saved, Ok(true)) {
                seal_voiceprint_for_sync(db, profile_id);
                // Tell the RUNNING session about the voice it just learned
                // (LUM-0245). The library is otherwise seeded exactly once,
                // at record start, so without this the engine spends the
                // rest of the meeting unable to recognise somebody the user
                // has just named: if that person's cluster forks later — a
                // vendor relabel, a gap, a fresh context — it comes back as
                // another "Speaker N" while their name sits in the library.
                //
                // Read the merged vector back rather than reusing the
                // cluster centroid: the DB save is a count-weighted merge
                // across sessions, and the canonical library vector is what
                // every other session would match against.
                let tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
                match db.get_voice_library_snapshot(tag) {
                    Ok(library) => {
                        if buf.load_voice_library(library) {
                            log::info!("[lumen] enrolled voice library refreshed in this session");
                        }
                    }
                    Err(error) => {
                        log::warn!("[lumen] refreshing complete voice library failed: {error}")
                    }
                }
            } else {
                buf.release_acoustic_enrollment(speaker_id, profile_id);
                if let Err(error) = saved {
                    log::warn!("[lumen] saving acoustic voiceprint on enrollment failed: {error}");
                }
            }
        }
    }
}

/// Complete previously requested enrollment once the final acoustic queue has
/// drained. Automatic guesses are never enrollment consent.
pub(crate) fn retry_confirmed_acoustic_enrollments(
    db: &Arc<DbHandle>,
    meeting_id: &str,
    buf: &crate::live_transcript_buffer::LiveTranscriptBuffer,
) {
    for speaker in buf.snapshot_speakers() {
        if speaker.meeting_id != meeting_id || speaker.match_source != "manual" {
            continue;
        }
        let Some(profile_id) = speaker.voice_profile_id.filter(|id| !id.is_empty()) else {
            continue;
        };
        enroll_speaker_acoustic(db, &speaker.id, &profile_id, buf, Some(meeting_id));
    }
}

/// Promote every stashed Speechmatics print for `speaker_id` into the voice library
/// so the next session's `StartRecognition` enrollment can recognise this voice.
fn enroll_speaker_voice_prints(
    db: &Arc<DbHandle>,
    speaker_id: &str,
    profile_id: &str,
    live_buf: Option<&crate::live_transcript_buffer::LiveTranscriptBuffer>,
) {
    if let Some(buf) = live_buf {
        enroll_speaker_acoustic(db, speaker_id, profile_id, buf, None);
    } else if let Ok(Some(meeting_id)) = db.meeting_id_for_speaker(speaker_id) {
        drop(spawn_past_session_reembed(db, &meeting_id, profile_id));
    }

    let mut identifiers = db
        .get_pending_speechmatics_identifiers_for_speaker(speaker_id)
        .unwrap_or_default();
    if let Some(buf) = live_buf {
        identifiers.extend(buf.pending_identifiers_for_speaker(speaker_id));
    }
    identifiers.sort();
    identifiers.dedup();

    if identifiers.is_empty() {
        log::warn!(
            "speaker_rename: NO pending Speechmatics identifiers for speaker {speaker_id} — \
             cross-session auto-recognition needs at least one voice print from SpeakersResult. \
             Likely causes: speaker spoke too little, recording stopped before SpeakersResult, \
             or diarization was disabled."
        );
        return;
    }

    // Corrective enrollment (LUM-0025): a rename is a user assertion, so
    // MOVE these prints onto the chosen profile even if a prior
    // auto-recognition wrongly bound them to another voice-library profile.
    // Plain `insert_voice_profile_identifier` is `INSERT OR IGNORE` and would
    // silently keep the wrong binding, making the misidentification recur every
    // session.
    let promoted = db
        .reassign_voice_profile_identifiers(profile_id, "speechmatics", &identifiers)
        .unwrap_or(0);
    let _ = db.take_pending_speechmatics_identifiers_for_speaker(speaker_id);
    if let Some(buf) = live_buf {
        let _ = buf.take_pending_identifiers_for_speaker(speaker_id);
    }
    log::info!(
        "speaker_rename: enrolled {} Speechmatics print(s) for profile {} (speaker {})",
        promoted,
        profile_id,
        speaker_id
    );
}

/// IPC v2 (brief 0024): manual rename of a meeting speaker. Marks the
/// cluster `Manual` in the live engine (terminal identity — auto-recognition
/// can never reclaim it), creates/updates the voice-library profile for the
/// name, links it, and enrolls any stashed voice prints.
#[tauri::command]
pub fn speaker_rename(
    speaker_id: String,
    name: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    audio: tauri::State<'_, Arc<crate::audio::RecordingHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let speaker_id = crate::ipc::validation::validate_speaker_id(&speaker_id)?.to_string();
    db.update_speaker_name(&speaker_id, &name)
        .map_err(|e| e.to_string())?;

    // Source of truth: the DB row. The frontend always assigns names against a known
    // `speaker_id`; after the DB update lands, the speaker's `meeting_id` is canonical.
    let db_meeting_id: Option<String> = db
        .get_speaker(&speaker_id)
        .map_err(|e| e.to_string())?
        .map(|s| s.meeting_id);

    // Live buffer fallback: only consulted if the speaker isn't in the DB yet (a fresh segment
    // that hasn't been persisted), and only to keep the in-memory snapshot consistent. We do
    // **not** trust the live buffer's `meeting_id` over the DB's; if it disagrees with the DB
    // we skip the event entirely rather than refresh the wrong session tab.
    let mut fallback_meeting_id: Option<String> = None;
    let live_buf = audio.live_buffer_containing_speaker(&speaker_id);
    if let Some(ref buf) = live_buf {
        if let Some(mid) = buf.apply_speaker_name_if_in_buffer(&speaker_id, &name) {
            if db_meeting_id.is_none() {
                fallback_meeting_id = Some(mid);
            }
        }
    }

    let trimmed = name.trim();
    if !trimmed.is_empty() {
        let speaker_before = db.get_speaker(&speaker_id).map_err(|e| e.to_string())?;
        let profile_id = if let Some(ref sp) = speaker_before {
            if let Some(existing_vp) = sp.voice_profile_id.as_ref().filter(|id| !id.is_empty()) {
                // The speaker is already linked to a profile. If the typed name
                // belongs to a DIFFERENT existing profile, the user is reassigning
                // this speaker to that person (the SC2 "merge with X" confirm), NOT
                // renaming their own profile — so link to the target and let the
                // downstream enroll attach THIS session's prints to it. Renaming
                // `existing_vp` in place here would corrupt it into a duplicate of
                // the target and mislabel the real owner in future sessions
                // (LUM-0102). Only rename in place for a brand-new name (or the
                // profile's own name — a no-op).
                match db
                    .find_voice_profile_id_by_name(trimmed)
                    .map_err(|e| e.to_string())?
                {
                    Some(target) if &target != existing_vp => target,
                    _ => {
                        db.update_voice_profile_display_name(existing_vp, trimmed)
                            .map_err(|e| e.to_string())?;
                        existing_vp.clone()
                    }
                }
            } else {
                db.upsert_voice_profile_by_name(trimmed)
                    .map_err(|e| e.to_string())?
            }
        } else {
            db.upsert_voice_profile_by_name(trimmed)
                .map_err(|e| e.to_string())?
        };
        if !profile_id.is_empty() {
            // Always mirror the profile link into the live buffer so SpeakersResult's
            // early-enrollment path (`voice_profile_id_for_label`) and GUARD 1 see it.
            if let Some(ref buf) = live_buf {
                buf.apply_voice_profile_link_in_buffer(&speaker_id, &profile_id);
            }

            if speaker_before.is_some() {
                db.link_speaker_to_voice_profile(&speaker_id, &profile_id)
                    .map_err(|e| e.to_string())?;
                // Belt-and-braces: cross-session gates read `match_source = 'manual'`
                // on a linked speaker row. `update_speaker_name` sets this when the
                // row exists, but an explicit stamp here covers rename-via-profile
                // paths that only link without touching the name column.
                db.set_speaker_match_source(&speaker_id, "manual")
                    .map_err(|e| e.to_string())?;
            } else if let Some(ref buf) = live_buf {
                // During live capture the speaker often exists only in RAM. Persist a
                // durable row now so pending prints and the profile link survive until flush.
                if let Some(mut snap) = buf
                    .snapshot_speakers()
                    .into_iter()
                    .find(|s| s.id == speaker_id)
                {
                    snap.name = Some(trimmed.to_string());
                    snap.voice_profile_id = Some(profile_id.clone());
                    snap.match_source = "manual".to_string();
                    let buffer_pending = buf.pending_identifiers_for_speaker(&speaker_id);
                    db.upsert_speaker_row_for_enrollment(&snap, &buffer_pending)
                        .map_err(|e| e.to_string())?;
                }
            }

            enroll_speaker_voice_prints(&db, &speaker_id, &profile_id, live_buf.as_deref());
        }
    }
    // Prefer the DB meeting_id (re-read in case a profile link rotated it). If the DB has no
    // row, fall back to the live buffer — but only when the buffer's meeting matches what we
    // started with above; an inconsistent buffer/db mismatch means the speaker was reassigned
    // mid-flight and emitting either id risks refreshing the wrong tab.
    if let Ok(Some(speaker)) = db.get_speaker(&speaker_id) {
        if let Some(ref initial) = db_meeting_id {
            if &speaker.meeting_id != initial {
                log::warn!(
                    "speaker_rename: meeting_id changed between updates ({initial} -> {}); emitting refresh for the post-update value",
                    speaker.meeting_id
                );
            }
        }
        let _ = app.emit("speaker-updated", speaker.meeting_id);
    } else if let Some(fallback) = fallback_meeting_id {
        // No DB row yet — and the live buffer told us which meeting owns this speaker. Safe
        // to emit because there was no other source to disagree with.
        let _ = app.emit("speaker-updated", fallback);
    } else {
        log::warn!(
            "speaker_rename: speaker {speaker_id} has no meeting_id in DB or live buffer; skipping speaker-updated event"
        );
    }
    Ok(())
}

/// Target of a per-line correction (IPC v2 `speaker_correct_lines`).
/// Mirrors the frontend `SpeakerAssignTarget` union.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineCorrectionTarget {
    /// Move the lines to an existing meeting speaker.
    Speaker { speaker_id: String },
    /// Move the lines to a voice-library profile (creating/reusing the
    /// meeting speaker row that represents it).
    VoiceProfile { voice_profile_id: String },
    /// Move the lines to a brand-new display name (creates the profile).
    NewName { display_name: String },
    /// Clear the speaker attribution for the lines.
    Reset,
}

/// IPC v2 (brief 0024): correct the speaker of transcript lines overlapping
/// `[start_ms, end_ms]`. Only the overlapping lines move — the rest of the
/// source cluster stays put (use [`speaker_merge`] to move a whole cluster).
/// In the live engine the correction is manual authority: the detached
/// cluster is protected from consolidation and the corrected label is never
/// forked.
///
/// `restrict_to_current_owner` narrows that further, to the rows in the span
/// that currently belong to `from_speaker_id` (absent = the rows attributed to
/// nobody). A span covering one row does not need it — the half-open bounds
/// already spare the touching neighbours. A span covering a whole on-screen
/// block does: a genuinely overlapping row from another speaker sits inside
/// those bounds, and moving it would be the exact defect a correction exists
/// to repair. Absent, it defaults false and the command behaves as before.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn speaker_correct_lines(
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    target: LineCorrectionTarget,
    restrict_to_current_owner: Option<bool>,
    from_speaker_id: Option<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
    audio: tauri::State<'_, Arc<crate::audio::RecordingHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    crate::ipc::validation::validate_meeting_id(&meeting_id)?;
    let from_speaker_id = from_speaker_id.filter(|id| !id.trim().is_empty());
    if let Some(id) = from_speaker_id.as_deref() {
        crate::ipc::validation::validate_speaker_id(id)?;
    }
    let restriction = if restrict_to_current_owner.unwrap_or(false) {
        RangeOwnerRestriction::CurrentOwner(from_speaker_id.as_deref())
    } else {
        RangeOwnerRestriction::AnyOwner
    };
    match target {
        LineCorrectionTarget::Speaker { speaker_id } => {
            crate::ipc::validation::validate_speaker_id(&speaker_id)?;
            correct_lines_to_existing_speaker_impl(
                &meeting_id,
                start_ms,
                end_ms,
                &speaker_id,
                restriction,
                &db,
                &audio,
            )?;
        }
        LineCorrectionTarget::VoiceProfile { voice_profile_id } => {
            crate::ipc::validation::validate_voice_profile_id(&voice_profile_id)?;
            correct_lines_to_voice_profile_impl(
                &meeting_id,
                start_ms,
                end_ms,
                &voice_profile_id,
                restriction,
                &db,
                &audio,
            )?;
        }
        LineCorrectionTarget::NewName { display_name } => {
            correct_lines_to_display_name_impl(
                &meeting_id,
                start_ms,
                end_ms,
                &display_name,
                restriction,
                &db,
                &audio,
            )?;
        }
        LineCorrectionTarget::Reset => {
            apply_sentence_speaker_range_only(
                &meeting_id,
                start_ms,
                end_ms,
                None,
                "manual_sentence_reset",
                restriction,
                &db,
                &audio,
            )?;
        }
    }
    let _ = app.emit("speaker-updated", meeting_id);
    Ok(())
}

/// Which speaker a correction is moving *away from*, for the voiceprint and
/// cluster-routing side effects that follow it.
///
/// This has to agree with the restriction, and the first version did not.
/// `dominant_speaker_id_in_range_before_assign` votes over **every** row in the
/// span. Under `CurrentOwner` most of those rows are deliberately not being
/// moved, so the vote could name a bystander — and
/// `promote_speechmatics_identifiers_after_line_correction` would then enrol
/// that bystander's voiceprint into the target's profile.
///
/// Their transcript row was spared and their voice was reassigned anyway, which
/// is worse than the defect the restriction exists to prevent: a biometric
/// identity moving between people, following them into every later meeting,
/// with the transcript showing nothing wrong.
///
/// Under a restriction there is nothing to vote on. The caller already named
/// the owner whose rows move, so that owner *is* the source.
/// `CurrentOwner(None)` — a block the engine attributed to nobody — correctly
/// yields no source and promotes nothing: rows nobody owns have no voice to
/// give away.
fn source_speaker_for(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    restriction: RangeOwnerRestriction<'_>,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) -> Option<String> {
    match restriction {
        RangeOwnerRestriction::CurrentOwner(owner) => owner.map(str::to_string),
        RangeOwnerRestriction::AnyOwner => {
            dominant_speaker_id_in_range_before_assign(meeting_id, start_ms, end_ms, db, audio)
        }
    }
}

fn correct_lines_to_existing_speaker_impl(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    target_speaker_id: &str,
    restriction: RangeOwnerRestriction<'_>,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) -> Result<(), String> {
    let source_speaker_id =
        source_speaker_for(meeting_id, start_ms, end_ms, restriction, db, audio);
    let target = db
        .get_speaker(target_speaker_id)
        .map_err(|e| e.to_string())?
        .or_else(|| {
            audio
                .live_buffer_containing_speaker(target_speaker_id)
                .and_then(|buf| {
                    buf.snapshot_speakers()
                        .into_iter()
                        .find(|s| s.id == target_speaker_id)
                })
        })
        .ok_or_else(|| format!("speaker {target_speaker_id} not found"))?;

    apply_sentence_speaker_range_only(
        meeting_id,
        start_ms,
        end_ms,
        Some(target_speaker_id),
        "manual_sentence_assign",
        restriction,
        db,
        audio,
    )?;
    db.set_speaker_match_source(target_speaker_id, "manual")
        .map_err(|e| e.to_string())?;
    if let Some(voice_profile_id) = target
        .voice_profile_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    {
        promote_speechmatics_identifiers_after_line_correction(
            meeting_id,
            source_speaker_id.as_deref(),
            target_speaker_id,
            voice_profile_id,
            db,
            audio,
        );
    }
    route_future_cluster_to_target_after_line_correction(
        meeting_id,
        source_speaker_id.as_deref(),
        &target,
        audio,
    );
    Ok(())
}

fn correct_lines_to_voice_profile_impl(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    voice_profile_id: &str,
    restriction: RangeOwnerRestriction<'_>,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) -> Result<(), String> {
    let profile_name = db
        .voice_profile_display_name(voice_profile_id)
        .map_err(|e| e.to_string())?
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| "Voice profile has no display name.".to_string())?;
    let source_speaker_id =
        source_speaker_for(meeting_id, start_ms, end_ms, restriction, db, audio);
    let row = db
        .find_or_reuse_speaker_for_line_correction(
            meeting_id,
            &profile_name,
            Some(voice_profile_id),
        )
        .map_err(|e| e.to_string())?;
    if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
        buf.register_manual_speaker(row.clone());
    }
    const REASON: &str = "manual_sentence_assign_voice_profile";
    apply_sentence_speaker_range_only(
        meeting_id,
        start_ms,
        end_ms,
        Some(&row.id),
        REASON,
        restriction,
        db,
        audio,
    )?;
    promote_speechmatics_identifiers_after_line_correction(
        meeting_id,
        source_speaker_id.as_deref(),
        &row.id,
        voice_profile_id,
        db,
        audio,
    );
    route_future_cluster_to_target_after_line_correction(
        meeting_id,
        source_speaker_id.as_deref(),
        &row,
        audio,
    );
    Ok(())
}

/// Correct a transcript line range by display name: creates/links a
/// voice-library profile and assigns only the overlapping lines (see
/// [`correct_lines_to_voice_profile_impl`]).
fn correct_lines_to_display_name_impl(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    display_name: &str,
    restriction: RangeOwnerRestriction<'_>,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) -> Result<(), String> {
    let trimmed = display_name.trim();
    if trimmed.is_empty() {
        return Err("Display name must not be empty.".into());
    }
    let source_speaker_id =
        source_speaker_for(meeting_id, start_ms, end_ms, restriction, db, audio);
    let row = db
        .find_or_reuse_speaker_for_line_correction(meeting_id, trimmed, None)
        .map_err(|e| e.to_string())?;
    if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
        buf.register_manual_speaker(row.clone());
    }
    apply_sentence_speaker_range_only(
        meeting_id,
        start_ms,
        end_ms,
        Some(&row.id),
        "manual_sentence_assign_new_name",
        restriction,
        db,
        audio,
    )?;
    let vp_id = row
        .voice_profile_id
        .as_deref()
        .ok_or_else(|| "Could not create voice profile.".to_string())?;
    promote_speechmatics_identifiers_after_line_correction(
        meeting_id,
        source_speaker_id.as_deref(),
        &row.id,
        vp_id,
        db,
        audio,
    );
    route_future_cluster_to_target_after_line_correction(
        meeting_id,
        source_speaker_id.as_deref(),
        &row,
        audio,
    );
    Ok(())
}

/// Updates only transcript lines overlapping `[start_ms, end_ms]` — does not
/// redirect the whole diarization cluster. The Speakers strip uses
/// [`speaker_merge`] when the user intends to fix an entire cluster.
#[expect(
    clippy::too_many_arguments,
    reason = "one range correction: the span, what it becomes, why, which rows may move, and both stores it has to keep in step"
)]
fn apply_sentence_speaker_range_only(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    speaker_id: Option<&str>,
    reason: &str,
    restriction: RangeOwnerRestriction<'_>,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) -> Result<(), String> {
    db.assign_speaker_for_range_restricted(
        meeting_id,
        start_ms,
        end_ms,
        speaker_id,
        reason,
        restriction,
    )
    .map_err(|e| e.to_string())?;
    if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
        buf.assign_speaker_for_range_restricted(start_ms, end_ms, speaker_id, reason, restriction);
    }
    Ok(())
}

/// A transcript line is a reading surface, not just a speaker label — the
/// owner has asked repeatedly to be able to fix a mis-transcribed word
/// without waiting for the next meeting's vocabulary to happen to be right
/// (LUM-0251 covers the vocabulary half; this is the other half).
const MAX_TRANSCRIPT_LINE_TEXT_CHARS: usize = 4000;

/// Correct the text of one transcript line, identified the same way
/// [`speaker_correct_lines`] identifies one: by the half-open span
/// `[start_ms, end_ms)` it covers, not by a row id — a line on screen can be
/// backed by more than one `transcript_segment` row sharing a turn key, and
/// the span is the only handle the reader ever had on it.
///
/// Finalized rows only. While a meeting is still recording, the live engine
/// keeps rewriting a row's own text as later audio arrives and corrects it —
/// a hand edit racing that would either be silently overwritten or would
/// itself clobber a correction the engine was mid-way through applying, and
/// there is no safe place to arbitrate that fight without reaching into the
/// live buffer. So this rejects the call outright while the meeting it
/// targets is still live; the owner can edit the instant recording stops.
#[tauri::command]
pub fn edit_transcript_line_text(
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    audio: tauri::State<'_, Arc<crate::audio::RecordingHandle>>,
) -> Result<(), String> {
    crate::ipc::validation::validate_meeting_id(&meeting_id)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Transcript text must not be empty.".into());
    }
    if trimmed.chars().count() > MAX_TRANSCRIPT_LINE_TEXT_CHARS {
        return Err("Transcript line is too long.".into());
    }
    if end_ms < start_ms {
        return Err("Invalid line span.".into());
    }
    if audio.live_transcript_if_matches(&meeting_id).is_some() {
        return Err(
            "This meeting is still recording — stop the recording before editing its transcript."
                .into(),
        );
    }
    db.edit_transcript_segment_text(&meeting_id, start_ms, end_ms, trimmed)
        .map_err(|e| e.to_string())
}

/// After the user corrects a mis-tagged line, enroll any Speechmatics voice-prints
/// that were stashed on the *source* diarization cluster into the chosen profile so
/// future sessions can recognise that voice.
fn dominant_speaker_id_in_range_before_assign(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) -> Option<String> {
    audio
        .live_transcript_if_matches(meeting_id)
        .and_then(|buf| buf.dominant_speaker_id_in_range(start_ms, end_ms))
        .or_else(|| {
            db.dominant_speaker_id_in_range(meeting_id, start_ms, end_ms)
                .ok()
                .flatten()
        })
}

/// Enroll voice-prints after a per-line correction. Does **not** drain a whole
/// diarization cluster's stash when the source row is already an established
/// person (named or voice-linked) — that stash is shared with other lines on
/// `S1`/`S2` and must not be moved to a different profile.
fn promote_speechmatics_identifiers_after_line_correction(
    meeting_id: &str,
    source_speaker_id: Option<&str>,
    target_speaker_id: &str,
    voice_profile_id: &str,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
) {
    let Some(source_id) = source_speaker_id.filter(|id| *id != target_speaker_id) else {
        return;
    };
    if let Ok(Some(src)) = db.get_speaker(source_id) {
        let source_established = src.name.as_ref().is_some_and(|n| !n.trim().is_empty())
            || src
                .voice_profile_id
                .as_ref()
                .is_some_and(|p| !p.trim().is_empty());
        if source_established {
            return;
        }
    }
    let mut identifiers = db
        .take_pending_speechmatics_identifiers_for_speaker(source_id)
        .unwrap_or_default();
    if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
        identifiers.extend(buf.take_pending_identifiers_for_speaker(source_id));
    }
    identifiers.sort();
    identifiers.dedup();
    // Corrective move (LUM-0025): a per-line correction is authoritative, so
    // repoint these prints onto the target profile even if they were previously
    // bound to a wrongly-matched one.
    let _ = db.reassign_voice_profile_identifiers(voice_profile_id, "speechmatics", &identifiers);
}

/// After a per-line correction reassigns a line from a diarization cluster
/// (`S1`, `S2`, …) to a user-named target speaker, route the cluster's
/// **future** word-tags to that target. Without this, Speechmatics keeps
/// emitting words with the same `S{n}` label and the user has to correct
/// every subsequent utterance manually.
///
/// Guard: skip the redirect only when the source cluster was manually named
/// by the user (`match_source == "manual"`). Auto-recognized clusters
/// (`match_source == "voice_library"`) and anonymous clusters can both be
/// redirected — per-line correction is the user telling the system the
/// previous attribution was wrong, and that's authoritative over
/// Speechmatics' biometric matcher. Earlier builds also bailed on
/// auto-recognized clusters, which is exactly the "I relabel as G but it
/// keeps showing X" bug.
fn route_future_cluster_to_target_after_line_correction(
    meeting_id: &str,
    source_speaker_id: Option<&str>,
    target: &SpeakerRow,
    audio: &crate::audio::RecordingHandle,
) {
    let Some(source_id) = source_speaker_id.filter(|id| **id != *target.id) else {
        return;
    };
    let Some(buf) = audio.live_transcript_if_matches(meeting_id) else {
        return;
    };
    let snapshot = buf.snapshot_speakers();
    let Some(source) = snapshot.iter().find(|s| s.id == *source_id) else {
        return;
    };
    // Refuse the redirect when the source cluster has an established identity
    // (a name or a linked voice profile). A per-line correction on a known
    // speaker's cluster is almost always a transient Speechmatics mis-tag —
    // one line from a different speaker slipped under the wrong diarization
    // label — rather than evidence that the whole cluster is the wrong person.
    // Permanently redirecting it would misattribute every subsequent utterance
    // from that established voice. Whole-cluster reassignment belongs in the
    // Speakers strip (which calls `speaker_merge`), not here.
    // Anonymous clusters (no name, no voice profile) are still redirected so
    // the first per-line correction acts as a convenient implicit "name this
    // whole cluster" for the common case.
    let source_established = source.name.as_ref().is_some_and(|n| !n.trim().is_empty())
        || source
            .voice_profile_id
            .as_ref()
            .is_some_and(|p| !p.trim().is_empty());
    if source_established {
        return;
    }
    let Some(label) = buf.diarization_label_for_speaker_id(source_id) else {
        return;
    };
    buf.route_diarization_label_for_future_segments(&label, target);
    log::info!(
        "[lumen] Routed future words tagged '{}' to speaker {} ('{}') after per-line correction \
         (source match_source = '{}').",
        label,
        target.id,
        target.name.as_deref().unwrap_or(target.label.as_str()),
        source.match_source,
    );
}

fn apply_live_and_disk_speaker_merge(
    meeting_id: &str,
    from_speaker_id: &str,
    target: &SpeakerRow,
    db: &DbHandle,
    audio: &crate::audio::RecordingHandle,
    reason: &str,
) -> Result<(), String> {
    if from_speaker_id == target.id {
        return Ok(());
    }
    if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
        if let Some(label) = buf.diarization_label_for_speaker_id(from_speaker_id) {
            buf.redirect_diarization_label_to_speaker(&label, target.clone(), reason);
        } else {
            buf.reassign_all_segments_from_speaker(from_speaker_id, &target.id, reason);
        }
    }
    db.merge_meeting_speaker_into_target(meeting_id, from_speaker_id, &target.id, reason)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Whole-cluster reassignment target (shared by [`speaker_merge`] and
/// [`speaker_assign_voice`]).
enum ClusterReassignTarget {
    /// Fold the source cluster into an existing meeting speaker.
    Speaker(String),
    /// Attach the source cluster to a voice-library profile (creating or
    /// reusing the meeting speaker row that represents it).
    VoiceProfile(String),
}

/// IPC v2 (brief 0024): merge one meeting speaker into another — every
/// transcript line moves and the source cluster ceases to exist. Updates
/// SQLite, the live engine (alias re-pointing, prints travel with the
/// merge), and migrates Speechmatics enrollment into the voice library.
#[tauri::command]
pub fn speaker_merge(
    meeting_id: String,
    from_speaker_id: String,
    to_speaker_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    audio: tauri::State<'_, Arc<crate::audio::RecordingHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    crate::ipc::validation::validate_meeting_id(&meeting_id)?;
    let to_speaker_id = crate::ipc::validation::validate_speaker_id(&to_speaker_id)?.to_string();
    reassign_meeting_speaker_impl(
        &meeting_id,
        &from_speaker_id,
        ClusterReassignTarget::Speaker(to_speaker_id),
        &db,
        &audio,
        &app,
    )
}

/// IPC v2 (brief 0024): assign a whole meeting speaker to a voice-library
/// profile. The cluster takes the profile's identity (manual authority) and
/// its stashed prints enroll under that profile for next-session recognition.
#[tauri::command]
pub fn speaker_assign_voice(
    meeting_id: String,
    from_speaker_id: String,
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    audio: tauri::State<'_, Arc<crate::audio::RecordingHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    crate::ipc::validation::validate_meeting_id(&meeting_id)?;
    let voice_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&voice_profile_id)?.to_string();
    reassign_meeting_speaker_impl(
        &meeting_id,
        &from_speaker_id,
        ClusterReassignTarget::VoiceProfile(voice_profile_id),
        &db,
        &audio,
        &app,
    )
}

fn reassign_meeting_speaker_impl(
    meeting_id: &str,
    from_speaker_id: &str,
    target_spec: ClusterReassignTarget,
    db: &Arc<DbHandle>,
    audio: &crate::audio::RecordingHandle,
    app: &AppHandle,
) -> Result<(), String> {
    let from_speaker_id = crate::ipc::validation::validate_speaker_id(from_speaker_id)?.to_string();

    const REASON: &str = "manual_meeting_speaker_reassign";
    let live_buf = audio.live_buffer_containing_speaker(&from_speaker_id);
    let pending_db = db
        .take_pending_speechmatics_identifiers_for_speaker(&from_speaker_id)
        .unwrap_or_default();
    let pending_live = live_buf
        .as_ref()
        .map(|buf| buf.take_pending_identifiers_for_speaker(&from_speaker_id))
        .unwrap_or_default();

    let assigned_profile_id = match &target_spec {
        ClusterReassignTarget::VoiceProfile(vp_id) => Some(vp_id.clone()),
        ClusterReassignTarget::Speaker(_) => None,
    };
    let target = match target_spec {
        ClusterReassignTarget::Speaker(to_id) => {
            if to_id == from_speaker_id {
                return Ok(());
            }
            match db.get_speaker(&to_id).map_err(|e| e.to_string())? {
                Some(t) => t,
                None => {
                    // During live capture speaker rows usually exist only in RAM —
                    // they reach SQLite at stop-flush. Resolve the target from the
                    // live buffer and persist a durable row now so the DB-side
                    // merge, match_source stamp, and profile link below have a row
                    // to act on. Without this, merging cluster A into cluster B
                    // mid-recording failed with "speaker not found".
                    let snap = audio
                        .live_buffer_containing_speaker(&to_id)
                        .and_then(|buf| buf.snapshot_speakers().into_iter().find(|s| s.id == to_id))
                        .ok_or_else(|| format!("speaker {to_id} not found"))?;
                    db.upsert_speaker_row_for_enrollment(&snap, &[])
                        .map_err(|e| e.to_string())?;
                    snap
                }
            }
        }
        ClusterReassignTarget::VoiceProfile(vp_id) => {
            let sid = db
                .find_or_create_speaker_for_voice_profile(meeting_id, &vp_id)
                .map_err(|e| e.to_string())?;
            db.get_speaker(&sid)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("speaker {sid} not found"))?
        }
    };

    apply_live_and_disk_speaker_merge(meeting_id, &from_speaker_id, &target, db, audio, REASON)?;

    // Continuous learning (LUM-0025, acoustic form): the live redirect above
    // may have recorded "this voice is NOT profile X" negatives when it
    // folded away a wrongly auto-matched cluster. Persist them so the same
    // mistake is blocked in every future session, not just this one.
    if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
        for (wrong_profile_id, embedding) in buf.drain_pending_negative_examples() {
            if let Err(e) = db.insert_voice_profile_negative_embedding(
                &wrong_profile_id,
                &embedding,
                crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
            ) {
                log::warn!("[lumen] persisting speaker negative example failed: {e}");
            }
        }
    }

    db.set_speaker_match_source(&target.id, "manual")
        .map_err(|e| e.to_string())?;

    let profile_id = assigned_profile_id.or_else(|| target.voice_profile_id.clone());
    if let Some(ref vp_id) = profile_id {
        db.link_speaker_to_voice_profile(&target.id, vp_id)
            .map_err(|e| e.to_string())?;
        // Mirror the link into the live engine so any later auto-recognition
        // that tries to attach this profile to a different cluster
        // mid-session is blocked (or merged) immediately.
        if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
            buf.apply_voice_profile_link_in_buffer(&target.id, vp_id);
            // Acoustic enrollment (LUM-0055): the user just asserted this
            // cluster IS this person — the cluster's centroid becomes (or
            // reinforces) the profile's canonical voiceprint.
            if let Some((embedding, count)) = buf.embedding_for_speaker(&target.id) {
                if let Err(e) = db.save_voice_profile_acoustic_embedding(
                    vp_id,
                    &embedding,
                    crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
                    count,
                ) {
                    log::warn!("[lumen] saving acoustic voiceprint failed: {e}");
                }
            }
        } else {
            // Past-session assign/link (LUM-0089): the recording has stopped, so no
            // live centroid is available. Rebuild the vendor-neutral voiceprint from
            // the persisted recording so the assigned profile crosses vendors. Runs
            // on a background thread (model load + decrypt + inference) so the assign
            // command returns immediately.
            drop(spawn_past_session_reembed(db, meeting_id, vp_id));
        }
        // Corrective move (LUM-0025): a whole-cluster merge / assign-to-voice is
        // a user assertion. Repoint the drained prints onto the chosen profile
        // even if a prior auto-recognition wrongly bound them elsewhere, so the
        // correction sticks across sessions instead of being ignored by the
        // `INSERT OR IGNORE` enrollment path.
        let mut reassigned: Vec<String> = Vec::with_capacity(pending_db.len() + pending_live.len());
        reassigned.extend(pending_db.iter().cloned());
        reassigned.extend(pending_live.iter().cloned());
        let _ = db.reassign_voice_profile_identifiers(vp_id, "speechmatics", &reassigned);
    } else {
        // Target has no voice profile yet (e.g. merging two anonymous
        // clusters, or into a named-but-unlinked speaker). The drained prints
        // were the merged voice's enrollment material — re-stash them on the
        // target instead of dropping them, so a later rename / profile link
        // promotes the full set and the next session recognises this voice.
        let mut carried: Vec<String> = Vec::with_capacity(pending_db.len() + pending_live.len());
        carried.extend(pending_db.iter().cloned());
        carried.extend(pending_live.iter().cloned());
        carried.sort();
        carried.dedup();
        if !carried.is_empty() {
            let _ = db.union_pending_speechmatics_identifiers_for_speaker(&target.id, &carried);
            if let Some(buf) = audio.live_transcript_if_matches(meeting_id) {
                buf.union_pending_identifiers_for_speaker(&target.id, &carried);
            }
        }
    }

    let _ = app.emit("speaker-updated", meeting_id.to_string());
    Ok(())
}

fn recap_run_guidance(
    audience: Option<&str>,
    tone: Option<&str>,
    one_off_instruction: Option<&str>,
) -> String {
    let audience = match audience.unwrap_or_default().trim() {
        "leadership" => Some("Write for leaders who need outcomes, impact, risk, and ownership first."),
        "client" => Some("Write for an external client; use clear, respectful language and avoid internal shorthand."),
        "participants" => Some("Write for meeting participants and absent stakeholders who need an accurate working record."),
        _ => None,
    };
    let tone = match tone.unwrap_or_default().trim() {
        "formal" => Some("Use a formal, restrained professional voice."),
        "direct" => Some("Use a concise, direct, action-oriented professional voice."),
        "neutral" => Some("Use a neutral, factual professional voice."),
        _ => None,
    };
    let custom = one_off_instruction
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .take(800)
        .collect::<String>();
    [audience.map(str::to_string), tone.map(str::to_string)]
        .into_iter()
        .flatten()
        .chain((!custom.trim().is_empty()).then(|| {
            format!(
                "One-run emphasis (subordinate to truthfulness, evidence, and template rules): {}",
                custom.trim()
            )
        }))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tauri::command]
#[expect(
    clippy::too_many_arguments,
    reason = "the Tauri command signature is the stable desktop IPC contract"
)]
pub fn generate_summary(
    meeting_id: String,
    template: String,
    output_language: Option<String>,
    detail_level: Option<String>,
    audience: Option<String>,
    tone: Option<String>,
    one_off_instruction: Option<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let mut in_flight = SUMMARY_IN_FLIGHT
            .lock()
            .map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Err("Summary generation is already in progress for this session.".to_string());
        }
        in_flight.insert(meeting_id.clone());
    }
    let mut settings = merge_settings_from_db(&db, load_settings_from_disk());
    let run_guidance = recap_run_guidance(
        audience.as_deref(),
        tone.as_deref(),
        one_off_instruction.as_deref(),
    );
    if !run_guidance.is_empty() {
        settings.summary_extra_instructions = [
            settings.summary_extra_instructions.trim(),
            run_guidance.as_str(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    }

    let db_c = Arc::clone(&db);
    let app_c = app.clone();
    let meeting_id_for_cleanup = meeting_id.clone();
    std::thread::spawn(move || {
        struct InFlightGuard {
            meeting_id: String,
        }
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                if let Ok(mut in_flight) = SUMMARY_IN_FLIGHT.lock() {
                    in_flight.remove(&self.meeting_id);
                }
            }
        }
        let _guard = InFlightGuard {
            meeting_id: meeting_id_for_cleanup,
        };

        let enc = match db_c.get_meeting_recording_path(&meeting_id) {
            Ok(Some(p)) => playback_encrypted_path_from_db(&p, Some(&meeting_id)),
            Ok(None) => {
                let message = "No encrypted recording file for this session — batch transcription and recap need the recording on disk.";
                let failure = capture_failure::record_post_meeting_error(&meeting_id, message);
                let _ = app_c.emit(
                    "summary-error",
                    serde_json::json!({
                        "meetingId": meeting_id,
                        "message": message,
                        "code": failure.code,
                        "reason": failure.reason,
                    }),
                );
                return;
            }
            Err(e) => {
                let message = e.to_string();
                let failure = capture_failure::record_post_meeting_error(&meeting_id, &message);
                let _ = app_c.emit(
                    "summary-error",
                    serde_json::json!({
                        "meetingId": meeting_id,
                        "message": message,
                        "code": failure.code,
                        "reason": failure.reason,
                    }),
                );
                return;
            }
        };

        let _ = app_c.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": meeting_id }),
        );

        let detail_for_ui = detail_level
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(settings.summary_detail_level.as_str());

        let recap_lang = output_language
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| settings.summary_output_language.trim().to_string());
        let recap_lang = if recap_lang.is_empty() {
            "en".to_string()
        } else {
            recap_lang
        };

        let tpl_in = template.trim().to_string();
        let mut resolved_template = if tpl_in.is_empty() {
            settings.summary_template.trim().to_string()
        } else {
            tpl_in
        };
        if resolved_template.is_empty() {
            resolved_template = "meeting".to_string();
        }
        if let Err(e) = crate::post_meeting::run_post_meeting(
            &meeting_id,
            &enc,
            &resolved_template,
            recap_lang.as_str(),
            detail_for_ui,
            false,
            true,
            &settings,
            &db_c,
            &app_c,
        ) {
            if e == POST_PROCESSING_ABORTED_MSG {
                let _ = app_c.emit(
                    "post-processing-cancelled",
                    serde_json::json!({ "meetingId": meeting_id }),
                );
                return;
            }
            eprintln!("[lumen] summary error: {e}");
            // LUM-0152: classify and persist before telling the UI, so the same
            // explanation survives a restart instead of degrading to
            // "An unexpected problem occurred."
            let failure = capture_failure::record_post_meeting_error(&meeting_id, &e);
            let _ = app_c.emit(
                "summary-error",
                serde_json::json!({
                    "meetingId": meeting_id,
                    "message": e,
                    "code": failure.code,
                    "reason": failure.reason,
                }),
            );
        }
    });

    Ok(())
}

#[cfg(test)]
mod recap_run_guidance_tests {
    use super::recap_run_guidance;

    #[test]
    fn guidance_accepts_known_controls_and_sanitizes_the_one_run_note() {
        let guidance = recap_run_guidance(
            Some("leadership"),
            Some("direct"),
            Some("Prioritize margin risk.\0 Keep conditions."),
        );
        assert!(guidance.contains("leaders"));
        assert!(guidance.contains("action-oriented"));
        assert!(guidance.contains("Prioritize margin risk. Keep conditions."));
        assert!(!guidance.contains('\0'));
    }

    #[test]
    fn guidance_ignores_unknown_presets_and_caps_custom_text() {
        let guidance =
            recap_run_guidance(Some("everyone"), Some("playful"), Some(&"x".repeat(900)));
        assert_eq!(guidance.chars().filter(|ch| *ch == 'x').count(), 800);
        assert!(!guidance.contains("playful"));
    }
}

#[tauri::command]
pub fn run_meeting_followup(
    meeting_id: String,
    encrypted_path: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let mut in_flight = SUMMARY_IN_FLIGHT
            .lock()
            .map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Ok(());
        }
        in_flight.insert(meeting_id.clone());
    }
    let settings = load_settings_from_disk();
    let db_c = Arc::clone(&db);
    let mid = meeting_id.clone();
    let path_buf = PathBuf::from(encrypted_path);
    let mid_for_cleanup = mid.clone();
    let app_c = app.clone();
    std::thread::spawn(move || {
        struct InFlightGuard {
            meeting_id: String,
        }
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                if let Ok(mut in_flight) = SUMMARY_IN_FLIGHT.lock() {
                    in_flight.remove(&self.meeting_id);
                }
            }
        }
        let _guard = InFlightGuard {
            meeting_id: mid_for_cleanup,
        };

        let _ = app_c.emit(
            "summarization-started",
            serde_json::json!({ "meetingId": mid }),
        );

        let detail_for_ui = settings.summary_detail_level.as_str();
        let mut resolved_template = settings.summary_template.trim().to_string();
        if resolved_template.is_empty() {
            resolved_template = "meeting".to_string();
        }
        let recap_lang = settings.summary_output_language.trim();
        let recap_lang = if recap_lang.is_empty() {
            "en"
        } else {
            recap_lang
        };

        if let Err(e) = crate::post_meeting::run_post_meeting(
            &mid,
            &path_buf,
            &resolved_template,
            recap_lang,
            detail_for_ui,
            false,
            true,
            &settings,
            &db_c,
            &app_c,
        ) {
            if e == POST_PROCESSING_ABORTED_MSG {
                let _ = app_c.emit(
                    "post-processing-cancelled",
                    serde_json::json!({ "meetingId": mid }),
                );
                return;
            }
            // LUM-0152: persist the known post-processing classification
            // instead of replacing it with a generic fallback. The backend knew the
            // cause — it logged it twice — and then threw it away. Classify it
            // once, persist it, and put it on the event.
            let failure = capture_failure::record_post_meeting_error(&mid, &e);
            if failure.code == capture_failure::CODE_PLAN_BLOCKED {
                log::warn!(
                    "[lumen] meeting follow-up skipped (plan): {}",
                    failure.reason.as_deref().unwrap_or("plan_limit")
                );
            } else {
                log::warn!("[lumen] meeting follow-up error ({}): {e}", failure.code);
            }
            let _ = app_c.emit(
                "summary-error",
                serde_json::json!({
                    "meetingId": mid,
                    "message": e,
                    "code": failure.code,
                    "reason": failure.reason,
                }),
            );
        }
    });

    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarySectionSync {
    pub title: String,
    pub content: String,
}

#[tauri::command]
pub fn sync_summary_document(
    meeting_id: String,
    summary_id: String,
    title: String,
    sections: Vec<SummarySectionSync>,
    action_items: Vec<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<SummaryRow, String> {
    let pairs: Vec<(String, String)> = sections.into_iter().map(|s| (s.title, s.content)).collect();
    db.sync_summary_document(&meeting_id, &summary_id, &title, &pairs, &action_items)
        .map_err(|e| e.to_string())?;
    db.get_summary(&meeting_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Summary not found after sync".to_string())
}

#[tauri::command]
pub fn update_summary_section(
    section_id: String,
    title: Option<String>,
    content: Option<String>,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.update_summary_section(&section_id, title.as_deref(), content.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_summary(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Option<SummaryRow>, String> {
    db.get_summary(&meeting_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_summary_versions(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<SummaryVersionRow>, String> {
    db.list_summary_versions(&meeting_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn restore_summary_version(
    meeting_id: String,
    summary_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<SummaryRow, String> {
    db.restore_summary_version(&meeting_id, &summary_id)
        .map_err(|e| e.to_string())?;
    db.get_summary(&meeting_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Summary not found after restore".to_string())
}

/// `get_transcript_segments` reads the in-memory [`crate::live_transcript_buffer::LiveTranscriptBuffer`]
/// while capture (or post-stop pre-flush) is active; `get_speakers` must do the same or the Transcript
/// tab has no speaker strip and per-line diarization labels fall back to raw ids.
pub(crate) fn merge_live_transcript_speakers_with_disk(
    live_from_buffer: Vec<SpeakerRow>,
    disk_from_db: Vec<SpeakerRow>,
) -> Vec<SpeakerRow> {
    let mut map: HashMap<String, SpeakerRow> = live_from_buffer
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    for d in disk_from_db {
        match map.entry(d.id.clone()) {
            Entry::Occupied(mut e) => {
                let s = e.get_mut();
                if d.name.as_ref().is_some_and(|n| !n.trim().is_empty()) {
                    s.name = d.name.clone();
                }
                if d.voice_profile_id.is_some() {
                    s.voice_profile_id = d.voice_profile_id.clone();
                }
                if d.match_source != "unknown" {
                    s.match_source = d.match_source.clone();
                }
            }
            Entry::Vacant(v) => {
                v.insert(d);
            }
        }
    }
    let mut out: Vec<_> = map.into_values().collect();
    crate::db::DbHandle::sort_speakers_by_first_seen(&mut out);
    out
}

/// IPC v2 (brief 0024): speakers for a meeting — live engine snapshot merged
/// over disk rows while recording, plain disk rows otherwise.
#[tauri::command]
pub async fn speakers_list(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    audio: tauri::State<'_, Arc<crate::audio::RecordingHandle>>,
) -> Result<Vec<SpeakerRow>, String> {
    // Fast path: while a recording is active, live speakers live in memory — skip the disk read.
    let live = audio.live_transcript_if_matches(&meeting_id);
    let db_handle = db.inner().clone();
    let mid_for_db = meeting_id.clone();
    let disk = tokio::task::spawn_blocking(move || {
        // Persist any speaker rows linked to a voice profile but still showing S1/S2.
        let _ = db_handle.backfill_speaker_names_from_voice_profiles();
        let mut speakers = db_handle.get_terminal_visible_speakers(&mid_for_db)?;
        db_handle.enrich_speaker_names_from_voice_profiles(&mut speakers)?;
        Ok(speakers)
    })
    .await
    .map_err(|e| format!("speakers_list join: {e}"))?
    .map_err(|e: crate::db::DbError| e.to_string())?;
    if let Some(buf) = live {
        // UI snapshot: mirrors the disk-path ghost filter above — clusters
        // with no segment, no name, and no profile link stay internal.
        let max_visible = crate::cloud::entitlements::trusted_config()
            .map(|c| c.max_speakers as u32)
            .unwrap_or_else(|| crate::ipc::settings::load_settings_from_disk().max_speakers)
            .clamp(2, 20) as usize;
        // The dashboard-managed max is the sole visibility policy. A legacy
        // plan-slug cap here made Pulse hide clusters 9–20 even when the
        // signed configuration explicitly allowed them.
        let mut live_rows = buf.snapshot_speakers_for_ui_limited(max_visible);
        db.enrich_speaker_names_from_voice_profiles(&mut live_rows)
            .map_err(|e| e.to_string())?;
        let mut merged = merge_live_transcript_speakers_with_disk(live_rows, disk);
        db.enrich_speaker_names_from_voice_profiles(&mut merged)
            .map_err(|e| e.to_string())?;
        return Ok(merged);
    }
    Ok(disk)
}

#[tauri::command]
pub fn list_voice_library_profiles(
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibraryProfileRow>, String> {
    db.list_voice_library_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_voice_library_profiles_for_meeting(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibraryProfileRow>, String> {
    let meeting_id = crate::ipc::validation::validate_meeting_id(&meeting_id)?.to_string();
    db.list_voice_library_profiles_for_meeting(&meeting_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_voice_profile_sessions(
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibraryProfileSessionRow>, String> {
    let voice_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&voice_profile_id)?.to_string();
    db.get_voice_profile_sessions(&voice_profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wipe_all_voice_data(
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<crate::db::WipeVoiceDataReport, String> {
    let db_handle = db.inner().clone();
    let report = tokio::task::spawn_blocking(move || db_handle.wipe_all_voice_data())
        .await
        .map_err(|e| format!("wipe_all_voice_data join: {e}"))?
        .map_err(|e| e.to_string())?;

    // Nudge every open session view so attribution chips drop immediately.
    for meeting_id in &report.affected_meetings {
        let _ = app.emit("speaker-updated", meeting_id.clone());
    }

    // Best-effort: push the soft-deletes to Turso right away so the wipe
    // propagates to other devices without waiting for the next sync tick.
    // Sync may legitimately be paused / offline / already running — none of
    // those are errors from the user's perspective.
    let _ = crate::sync::push_tick::run_cloud_sync_tick_bounded(db.inner()).await;

    Ok(report)
}

#[tauri::command]
pub fn delete_voice_profile(
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let voice_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&voice_profile_id)?.to_string();
    let affected_meetings: Vec<String> = db
        .get_voice_profile_speakers(&voice_profile_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|row| row.meeting_id)
        .collect();
    db.delete_voice_profile(&voice_profile_id)
        .map_err(|e| e.to_string())?;
    for meeting_id in affected_meetings {
        let _ = app.emit("speaker-updated", meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn get_voice_profile_speakers(
    voice_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<Vec<crate::db::VoiceLibrarySpeakerRow>, String> {
    let voice_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&voice_profile_id)?.to_string();
    db.get_voice_profile_speakers(&voice_profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn unlink_speaker_from_voice_profile(
    speaker_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let speaker_id = crate::ipc::validation::validate_speaker_id(&speaker_id)?.to_string();
    let meeting_id = db
        .get_speaker(&speaker_id)
        .map_err(|e| e.to_string())?
        .map(|s| s.meeting_id);
    db.unlink_speaker_from_voice_profile(&speaker_id)
        .map_err(|e| e.to_string())?;
    if let Some(meeting_id) = meeting_id {
        let _ = app.emit("speaker-updated", meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn merge_voice_profiles(
    source_profile_id: String,
    target_profile_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<(), String> {
    let source_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&source_profile_id)?.to_string();
    let target_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&target_profile_id)?.to_string();
    let affected_meetings: Vec<String> = db
        .get_voice_profile_speakers(&source_profile_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|row| row.meeting_id)
        .collect();
    db.merge_voice_profiles(&source_profile_id, &target_profile_id)
        .map_err(|e| e.to_string())?;
    for meeting_id in affected_meetings {
        let _ = app.emit("speaker-updated", meeting_id);
    }
    Ok(())
}

#[tauri::command]
pub fn rename_voice_profile(
    voice_profile_id: String,
    name: String,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let voice_profile_id =
        crate::ipc::validation::validate_voice_profile_id(&voice_profile_id)?.to_string();
    db.rename_voice_profile(&voice_profile_id, &name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_meeting_playback_path(
    meeting_id: String,
    db: tauri::State<'_, Arc<DbHandle>>,
    app: AppHandle,
) -> Result<MeetingPlaybackPathResponse, String> {
    let info = db
        .get_meeting_recording_playback_info(&meeting_id)
        .map_err(|e| e.to_string())?;
    let availability = assess_playback_source(info.encrypted_path.as_deref(), Some(&meeting_id));

    let this_install = db
        .install_device_id()
        .map_err(|e| e.to_string())?
        .and_then(|id| {
            let t = id.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        });
    let trimmed_origin = info
        .origin_device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let origin_is_other_device = match (trimmed_origin, this_install.as_deref()) {
        (Some(origin), Some(this_id)) if origin != this_id => true,
        (Some(_), None) => true,
        _ => false,
    };
    let remote_device = if origin_is_other_device {
        trimmed_origin.and_then(|origin| db.get_device_label_platform(origin).ok().flatten())
    } else {
        None
    };

    // Before the recording is even finalised — or after an interrupted
    // recording — there is no encrypted file to decrypt. Fanning a
    // `playback-failed` event here is what unblocks the frontend: without
    // it, the Audio Playback tab sees `Ok(None)` and assumes a background
    // decrypt is in flight, leaving the "Preparing audio…" loader on
    // screen forever.
    //
    // Cross-device (brief 0014 §E): when `origin_device_id` points at another
    // install, the remote `encrypted_path` is not playable here — classify
    // as `audio_on_other_device` even when the path column is NULL (metadata
    // synced without a local ciphertext).
    // Local ciphertext wins over stale `origin_device_id` (reinstall / device-row drift).
    if matches!(availability, PlaybackAvailability::Ready(_)) && origin_is_other_device {
        let _ = db.repoint_recording_origin_to_this_install(&meeting_id);
    }

    let encrypted_path = match availability {
        PlaybackAvailability::Ready(path) => path,
        unavailable => {
            let (code, message, dev_label, dev_plat) =
                if matches!(unavailable, PlaybackAvailability::NoRecording)
                    && info.has_recording_row
                    && origin_is_other_device
                {
                    let failure = other_device_playback_failure(&meeting_id, remote_device);
                    (
                        failure.code.clone(),
                        failure.message.clone(),
                        failure.device_label.clone(),
                        failure.device_platform.clone(),
                    )
                } else {
                    classify_playback_origin_disk_failure(
                        &unavailable,
                        trimmed_origin,
                        this_install.as_deref(),
                        remote_device,
                    )
                };
            let failure = PlaybackFailedEvent {
                meeting_id: meeting_id.clone(),
                code,
                message,
                device_label: dev_label,
                device_platform: dev_plat,
            };
            emit_playback_failed(&app, &failure);
            return Ok(MeetingPlaybackPathResponse {
                path: None,
                failure: Some(failure),
            });
        }
    };

    // Cache hit: identical encrypted source + mtime + temp file still present.
    if let Some(cached) = cache_lookup(&meeting_id, &encrypted_path) {
        return Ok(MeetingPlaybackPathResponse {
            path: Some(path_for_asset_protocol(&cached)),
            failure: None,
        });
    }

    // Coalesce concurrent calls — if a decrypt is already in flight, the
    // existing thread will emit `playback-ready` when it finishes.
    {
        let mut in_flight = PLAYBACK_DECRYPT_IN_FLIGHT
            .lock()
            .map_err(|_| "lock poisoned".to_string())?;
        if in_flight.contains(&meeting_id) {
            return Ok(MeetingPlaybackPathResponse {
                path: None,
                failure: None,
            });
        }
        in_flight.insert(meeting_id.clone());
    }

    let app_clone = app.clone();
    let meeting_id_clone = meeting_id.clone();
    let encrypted_path_for_thread = encrypted_path.clone();
    let meeting_id_for_in_flight = meeting_id.clone();
    std::thread::Builder::new()
        .name("lumen-playback-decrypt".into())
        .spawn(move || {
            struct InFlightGuard {
                meeting_id: String,
            }
            impl Drop for InFlightGuard {
                fn drop(&mut self) {
                    if let Ok(mut in_flight) = PLAYBACK_DECRYPT_IN_FLIGHT.lock() {
                        in_flight.remove(&self.meeting_id);
                    }
                }
            }
            let _guard = InFlightGuard {
                meeting_id: meeting_id_clone.clone(),
            };

            let progress_meeting_id = meeting_id_clone.clone();
            let progress_app = app_clone.clone();
            let on_progress = move |percent: u8, stage: crate::crypto::DecryptStage| {
                let _ = progress_app.emit(
                    "playback-progress",
                    PlaybackProgressEvent {
                        meeting_id: progress_meeting_id.clone(),
                        percent,
                        stage: stage.as_str(),
                    },
                );
            };
            let decrypt_result = crate::crypto::decrypt_to_temp_with_progress(
                &encrypted_path_for_thread,
                &meeting_id_clone,
                Some(&on_progress),
            );
            match decrypt_result {
                Ok(plaintext_path) => {
                    cache_store(
                        &meeting_id_clone,
                        encrypted_path_for_thread,
                        plaintext_path.clone(),
                    );
                    let path_str = path_for_asset_protocol(&plaintext_path);
                    let _ = app_clone.emit(
                        "playback-ready",
                        PlaybackReadyEvent {
                            meeting_id: meeting_id_clone,
                            path: path_str,
                        },
                    );
                }
                Err(e) => {
                    eprintln!("[lumen] playback decrypt failed: {e}");
                    let _ = app_clone.emit(
                        "playback-failed",
                        PlaybackFailedEvent {
                            meeting_id: meeting_id_clone,
                            code: "decrypt_failed".to_string(),
                            message: e.to_string(),
                            device_label: None,
                            device_platform: None,
                        },
                    );
                }
            }
        })
        .map_err(|e| {
            if let Ok(mut in_flight) = PLAYBACK_DECRYPT_IN_FLIGHT.lock() {
                in_flight.remove(&meeting_id_for_in_flight);
            }
            format!("failed to spawn decrypt thread: {e}")
        })?;

    Ok(MeetingPlaybackPathResponse {
        path: None,
        failure: None,
    })
}

/// IPC response for [`get_speaker_snippet`]. `path` is an asset-protocol URL to a
/// short standalone WAV of one speaker's turn — the "listen before naming" audio
/// for the Speaker Studio repair queue (LUM-0034 phase E).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerSnippetResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// False when the decrypted meeting audio isn't cached yet: the caller should
    /// invoke `get_meeting_playback_path`, await `playback-ready`, then retry.
    pub ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Filesystem-safe temp-file stem for a snippet, unique per meeting + window so
/// concurrent turns don't clobber each other and re-requests overwrite cleanly.
fn snippet_cache_key(meeting_id: &str, start_ms: u32, end_ms: u32) -> String {
    let safe: String = meeting_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!("{safe}-{start_ms}-{end_ms}")
}

/// Read a decrypted meeting WAV, cut `[start_ms, end_ms)`, and write it as a
/// standalone snippet WAV next to the plaintext temp file. Pure filesystem — no
/// Tauri / crypto / DB — so it is unit-testable with a synthetic WAV on disk.
fn write_speaker_snippet(
    plaintext_wav: &std::path::Path,
    start_ms: u32,
    end_ms: u32,
    cache_key: &str,
) -> Result<PathBuf, String> {
    let bytes = std::fs::read(plaintext_wav).map_err(|e| format!("read meeting audio: {e}"))?;
    let snippet = crate::audio::wav_slice::extract_wav_range_ms(&bytes, start_ms, end_ms)
        .ok_or_else(|| "empty or out-of-range snippet window".to_string())?;
    let dir = plaintext_wav
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let out = dir.join(format!("lumen-snippet-{cache_key}.wav"));
    std::fs::write(&out, &snippet).map_err(|e| format!("write snippet: {e}"))?;
    Ok(out)
}

/// Extract a short WAV of one speaker's turn (`[start_ms, end_ms)`) from the
/// meeting recording, for the repair-queue "listen before naming" affordance.
/// Reuses the playback decrypt cache: the meeting audio must already be decrypted
/// (open the Audio Playback tab first) — otherwise returns `ready: false` so the
/// caller can load playback and retry, rather than re-running a full decrypt here.
#[tauri::command]
pub fn get_speaker_snippet(
    meeting_id: String,
    start_ms: u32,
    end_ms: u32,
    db: tauri::State<'_, Arc<DbHandle>>,
) -> Result<SpeakerSnippetResponse, String> {
    let not_ready = |message: &str| SpeakerSnippetResponse {
        path: None,
        ready: false,
        message: Some(message.to_string()),
    };

    let info = db
        .get_meeting_recording_playback_info(&meeting_id)
        .map_err(|e| e.to_string())?;
    let encrypted_path =
        match assess_playback_source(info.encrypted_path.as_deref(), Some(&meeting_id)) {
            PlaybackAvailability::Ready(path) => path,
            _ => return Ok(not_ready("recording is not available on this device")),
        };

    // Only serve from the already-decrypted plaintext; don't kick off a full
    // decrypt from the snippet path (playback owns that lifecycle + progress UI).
    let Some(plaintext) = cache_lookup(&meeting_id, &encrypted_path) else {
        return Ok(not_ready(
            "meeting audio is not decrypted yet — open playback first",
        ));
    };

    let key = snippet_cache_key(&meeting_id, start_ms, end_ms);
    let snippet = write_speaker_snippet(&plaintext, start_ms, end_ms, &key)?;
    Ok(SpeakerSnippetResponse {
        path: Some(path_for_asset_protocol(&snippet)),
        ready: true,
        message: None,
    })
}

#[cfg(test)]
mod snippet_tests {
    use super::{snippet_cache_key, write_speaker_snippet};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn unique_dir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("lumen-snippet-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test dir");
        dir
    }

    /// Minimal mono 16-bit PCM WAV, 1 kHz (1 sample == 1 ms), sample N == N.
    fn tiny_wav(samples: u32) -> Vec<u8> {
        let pcm: Vec<u8> = (0..samples)
            .flat_map(|n| (n as i16).to_le_bytes())
            .collect();
        let data_len = pcm.len() as u32;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len).to_le_bytes());
        w.extend_from_slice(b"WAVE");
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes()); // PCM
        w.extend_from_slice(&1u16.to_le_bytes()); // mono
        w.extend_from_slice(&1000u32.to_le_bytes()); // 1 kHz
        w.extend_from_slice(&2000u32.to_le_bytes()); // byte rate
        w.extend_from_slice(&2u16.to_le_bytes()); // block align
        w.extend_from_slice(&16u16.to_le_bytes()); // bits
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_len.to_le_bytes());
        w.extend_from_slice(&pcm);
        w
    }

    #[test]
    fn writes_a_snippet_wav_for_the_requested_window() {
        let dir = unique_dir();
        let src = dir.join("meeting.wav");
        std::fs::write(&src, tiny_wav(1000)).expect("write source");

        let out = write_speaker_snippet(&src, 200, 260, "m1-200-260").expect("snippet");
        assert!(out.exists());
        // 60 ms @ 1 sample/ms * 2 bytes + 44-byte header.
        assert_eq!(std::fs::metadata(&out).unwrap().len(), 44 + 120);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_a_degenerate_window() {
        let dir = unique_dir();
        let src = dir.join("meeting.wav");
        std::fs::write(&src, tiny_wav(100)).expect("write source");

        assert!(write_speaker_snippet(&src, 50, 50, "m1-50-50").is_err());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cache_key_is_filesystem_safe() {
        let key = snippet_cache_key("meet/../id 7", 10, 20);
        assert!(key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        assert!(key.ends_with("-10-20"));
    }
}

#[cfg(test)]
mod playback_availability_tests {
    //! Pure tests for `assess_playback_source`. The function takes a raw
    //! filesystem path (or `None`) so we can exercise every branch
    //! without spinning up Tauri, the DB, or the crypto pipeline.

    use super::{
        assess_playback_source, classify_playback_origin_disk_failure, path_for_asset_protocol,
        playback_encrypted_path_from_db, validated_playback_plaintext_path, PlaybackAvailability,
    };
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static UNIQUE_COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Build a unique temp directory for the current test. We avoid the
    /// `tempfile` crate so we don't add a new dependency just for these
    /// tests. The directory and any files inside are removed on drop.
    struct TestDir(PathBuf);
    impl TestDir {
        fn new() -> Self {
            let n = UNIQUE_COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "lumen-playback-availability-test-{nanos}-{n}-{}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("create test dir");
            Self(path)
        }
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn path_for_asset_protocol_uses_forward_slashes() {
        let p = std::path::Path::new(r"C:\Users\me\.lumen\tmp\m.wav");
        assert_eq!(path_for_asset_protocol(p), "C:/Users/me/.lumen/tmp/m.wav");
    }

    #[test]
    fn validated_playback_plaintext_path_accepts_tmp_wav() {
        // Not `dirs::home_dir().join(".lumen")`. A bare test must never create
        // and delete a file in the default application data root. Cleanup is
        // best-effort, so a panic between write and remove could orphan it.
        let tmp = crate::runtime_paths::lumen_data_dir().join("tmp");
        std::fs::create_dir_all(&tmp).expect("tmp");
        let wav = tmp.join(format!(
            "lumen_playback_validate_test_{}.wav",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&wav, b"RIFF").expect("wav");
        let resolved =
            validated_playback_plaintext_path(&path_for_asset_protocol(&wav)).expect("ok");
        assert_eq!(resolved, wav.canonicalize().expect("canon"));
        let _ = std::fs::remove_file(&wav);
    }

    #[test]
    fn validated_playback_plaintext_path_rejects_outside_tmp() {
        // As above — except this one wrote its throwaway file into the directory
        // that holds the encrypted meetings themselves.
        let outside_dir = crate::runtime_paths::lumen_data_dir().join("recordings");
        std::fs::create_dir_all(&outside_dir).expect("dir");
        let outside = outside_dir.join(format!(
            "lumen_playback_validate_reject_{}.wav",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&outside, b"x").expect("write");
        let err = validated_playback_plaintext_path(&path_for_asset_protocol(&outside))
            .expect_err("reject");
        assert!(err.contains("outside"));
        let _ = std::fs::remove_file(&outside);
    }

    #[test]
    fn tilde_prefixed_path_resolves_under_profile_home() {
        let Some(home) = dirs::home_dir() else {
            return;
        };
        assert_eq!(
            playback_encrypted_path_from_db("~/recordings/foo.enc", None),
            home.join("recordings").join("foo.enc")
        );
    }

    #[test]
    fn none_input_reports_no_recording() {
        assert_eq!(
            assess_playback_source(None, None),
            PlaybackAvailability::NoRecording
        );
    }

    #[test]
    fn empty_string_reports_no_recording() {
        // The DB column is nullable but some legacy rows hold an empty
        // string instead of NULL. Treat both as "interrupted recording".
        assert_eq!(
            assess_playback_source(Some(""), None),
            PlaybackAvailability::NoRecording
        );
        assert_eq!(
            assess_playback_source(Some("   "), None),
            PlaybackAvailability::NoRecording
        );
    }

    #[test]
    fn missing_path_on_disk_reports_missing_file() {
        let dir = TestDir::new();
        let phantom = dir.path().join("never-existed.lumen");
        let phantom_str = phantom.to_string_lossy().to_string();
        match assess_playback_source(Some(&phantom_str), None) {
            PlaybackAvailability::MissingFile(p) => assert_eq!(p, phantom),
            other => panic!("expected MissingFile, got {other:?}"),
        }
    }

    #[test]
    fn zero_byte_file_reports_empty_file() {
        let dir = TestDir::new();
        let path = dir.path().join("empty.lumen");
        std::fs::File::create(&path).expect("create");
        let path_str = path.to_string_lossy().to_string();
        match assess_playback_source(Some(&path_str), None) {
            PlaybackAvailability::EmptyFile(p) => assert_eq!(p, path),
            other => panic!("expected EmptyFile, got {other:?}"),
        }
    }

    #[test]
    fn non_empty_file_reports_ready() {
        let dir = TestDir::new();
        let path = dir.path().join("payload.lumen");
        let mut f = std::fs::File::create(&path).expect("create");
        f.write_all(b"non-empty").expect("write");
        let path_str = path.to_string_lossy().to_string();
        match assess_playback_source(Some(&path_str), None) {
            PlaybackAvailability::Ready(p) => assert_eq!(p, path),
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn bare_filename_resolves_against_recordings_dir() {
        // After DB recreation + cloud pull, recording.encrypted_path holds only the
        // filename (recording_encrypted_path_for_cloud strips the directory before push).
        // The resolver must reconstruct the full path when meeting_id is provided.
        let meeting_id = "test-meeting-abc";

        // Without meeting_id, bare filename is left relative (no dir info available).
        let no_mid = playback_encrypted_path_from_db("1234567890.wav.enc", None);
        assert!(
            !no_mid.is_absolute(),
            "without meeting_id, path stays relative: {no_mid:?}"
        );

        // With meeting_id, it resolves to an absolute path ending with meeting_id/filename.
        let resolved = playback_encrypted_path_from_db("1234567890.wav.enc", Some(meeting_id));
        assert!(
            resolved.is_absolute(),
            "with meeting_id, path must be absolute: {resolved:?}"
        );
        assert!(
            resolved.ends_with(std::path::Path::new(meeting_id).join("1234567890.wav.enc")),
            "resolved={resolved:?}"
        );
    }

    #[test]
    fn failure_metadata_is_user_facing() {
        // Every non-Ready variant must produce a code+message so the IPC
        // command can emit `playback-failed`. Drift would silently mute
        // the failure event and re-introduce the "stuck on Preparing
        // audio…" bug.
        for variant in [
            PlaybackAvailability::NoRecording,
            PlaybackAvailability::MissingFile("/tmp/missing".into()),
            PlaybackAvailability::EmptyFile("/tmp/empty".into()),
        ] {
            let code = variant.failure_code();
            let msg = variant.failure_message();
            assert!(code.is_some(), "missing code for {variant:?}");
            assert!(msg.is_some(), "missing message for {variant:?}");
            let msg = msg.unwrap();
            assert!(
                !msg.trim().is_empty(),
                "message must be non-empty for {variant:?}"
            );
        }
        // Ready never emits a failure.
        let ready = PlaybackAvailability::Ready("/tmp/ok".into());
        assert!(ready.failure_code().is_none());
        assert!(ready.failure_message().is_none());
    }

    #[test]
    fn classify_audio_file_lost_when_origin_matches_this_install() {
        let miss = PlaybackAvailability::MissingFile("/tmp/missing".into());
        let (code, _, label, plat) =
            classify_playback_origin_disk_failure(&miss, Some("same-id"), Some("same-id"), None);
        assert_eq!(code, "audio_file_lost");
        assert!(label.is_none() && plat.is_none());
    }

    #[test]
    fn classify_audio_on_other_device_when_origin_differs() {
        let miss = PlaybackAvailability::MissingFile("/tmp/missing".into());
        let (code, _msg, label, plat) = classify_playback_origin_disk_failure(
            &miss,
            Some("remote-uuid"),
            Some("local-uuid"),
            Some(("Work MBP".to_string(), "macos".to_string())),
        );
        assert_eq!(code, "audio_on_other_device");
        assert_eq!(label.as_deref(), Some("Work MBP"));
        assert_eq!(plat.as_deref(), Some("macos"));
    }

    #[test]
    fn classify_missing_file_legacy_without_origin() {
        let miss = PlaybackAvailability::MissingFile("/tmp/missing".into());
        let (code, _, _, _) =
            classify_playback_origin_disk_failure(&miss, None, Some("local"), None);
        assert_eq!(code, "missing_file");
    }
}

#[cfg(test)]
mod line_correction_target_tests {
    //! Wire-contract tests for `speaker_correct_lines`'s `target` argument —
    //! must stay in lockstep with `toLineCorrectionWire` in
    //! `apps/desktop/src/lib/speakerAssignActions.ts`.

    use super::{correct_lines_to_existing_speaker_impl, LineCorrectionTarget};
    use crate::{audio::RecordingHandle, db::DbHandle};

    #[test]
    fn deserializes_every_frontend_wire_shape() {
        let speaker: LineCorrectionTarget =
            serde_json::from_value(serde_json::json!({ "kind": "speaker", "speaker_id": "spk-1" }))
                .expect("speaker");
        assert!(matches!(
            speaker,
            LineCorrectionTarget::Speaker { ref speaker_id } if speaker_id == "spk-1"
        ));

        let profile: LineCorrectionTarget = serde_json::from_value(
            serde_json::json!({ "kind": "voice_profile", "voice_profile_id": "vp-1" }),
        )
        .expect("voice_profile");
        assert!(matches!(
            profile,
            LineCorrectionTarget::VoiceProfile { ref voice_profile_id } if voice_profile_id == "vp-1"
        ));

        let new_name: LineCorrectionTarget = serde_json::from_value(
            serde_json::json!({ "kind": "new_name", "display_name": "Alice" }),
        )
        .expect("new_name");
        assert!(matches!(
            new_name,
            LineCorrectionTarget::NewName { ref display_name } if display_name == "Alice"
        ));

        let reset: LineCorrectionTarget =
            serde_json::from_value(serde_json::json!({ "kind": "reset" })).expect("reset");
        assert!(matches!(reset, LineCorrectionTarget::Reset));
    }

    #[test]
    fn rejects_unknown_kind() {
        let result: Result<LineCorrectionTarget, _> =
            serde_json::from_value(serde_json::json!({ "kind": "everyone" }));
        assert!(result.is_err());
    }

    #[test]
    fn existing_speaker_line_correction_moves_prints_to_target_profile() {
        let db = DbHandle::open_in_memory().expect("open in-memory DB");
        db.insert_meeting("m-line-existing").expect("meeting");
        let wrong = db
            .upsert_voice_profile_by_name("Wrong")
            .expect("wrong profile");
        let right = db
            .upsert_voice_profile_by_name("Right")
            .expect("right profile");
        let source = db
            .insert_speaker_streaming("m-line-existing", "S1")
            .expect("source speaker");
        let target = db
            .insert_speaker_streaming("m-line-existing", "S2")
            .expect("target speaker");
        db.link_speaker_to_voice_profile(&target.id, &right)
            .expect("link target");
        db.merge_pending_speechmatics_identifiers_for_speaker(&source.id, &["print-line".into()])
            .expect("pending source print");
        db.insert_voice_profile_identifier(&wrong, "speechmatics", "print-line")
            .expect("wrong auto enrollment");
        let seg = db
            .insert_transcript_segment_streaming(
                "m-line-existing",
                1_000,
                2_000,
                "mis-tagged line",
                Some("en"),
                None,
            )
            .expect("segment");
        db.assign_speaker_to_segment(&seg.id, &source.id, "precondition")
            .expect("assign source");
        let audio = RecordingHandle::new();

        correct_lines_to_existing_speaker_impl(
            "m-line-existing",
            1_000,
            2_000,
            &target.id,
            crate::db::RangeOwnerRestriction::AnyOwner,
            &db,
            &audio,
        )
        .expect("line correction");

        let corrected_segment = db
            .get_transcript_segments("m-line-existing")
            .expect("segments")
            .into_iter()
            .find(|row| row.id == seg.id)
            .expect("corrected segment");
        let target_after = db
            .get_speaker(&target.id)
            .expect("get target")
            .expect("target speaker");
        assert_eq!(
            corrected_segment.speaker_id.as_deref(),
            Some(target.id.as_str())
        );
        assert_eq!(target_after.match_source, "manual");
        assert_eq!(
            db.count_speechmatics_identifiers_for_profile(&wrong)
                .expect("wrong count"),
            0,
            "correction must move print off the wrong auto-matched profile"
        );
        assert_eq!(
            db.count_speechmatics_identifiers_for_profile(&right)
                .expect("right count"),
            1,
            "existing speaker target's profile must learn the corrected print"
        );
    }

    /// A block-wide correction must move the block, and nothing else that
    /// happens to overlap it in time.
    ///
    /// Half-open bounds already spare the rows that merely *touch* the span.
    /// They do nothing for a row that genuinely overlaps, and a span covering a
    /// whole on-screen block is wide enough to contain one — measured on the
    /// local corpus, 141 stored rows overlap a row with a different owner. Rare
    /// (1 meeting of 278), and exactly the damage a correction exists to undo,
    /// so the restricted call names the owner it means to move.
    #[test]
    fn block_correction_restricted_to_its_owner_spares_an_overlapping_row() {
        let db = DbHandle::open_in_memory().expect("open in-memory DB");
        db.insert_meeting("m-block").expect("meeting");
        let owner = db
            .insert_speaker_streaming("m-block", "S1")
            .expect("block owner");
        let bystander = db
            .insert_speaker_streaming("m-block", "S2")
            .expect("overlapping speaker");
        let target = db
            .insert_speaker_streaming("m-block", "S3")
            .expect("correction target");

        // Two rows of the block, and one row of somebody else straddling them.
        let first = db
            .insert_transcript_segment_streaming("m-block", 0, 4_000, "block one", Some("en"), None)
            .expect("first");
        let second = db
            .insert_transcript_segment_streaming(
                "m-block",
                4_000,
                8_000,
                "block two",
                Some("en"),
                None,
            )
            .expect("second");
        let overlapping = db
            .insert_transcript_segment_streaming(
                "m-block",
                3_000,
                5_000,
                "crosstalk",
                Some("en"),
                None,
            )
            .expect("overlapping");
        db.assign_speaker_to_segment(&first.id, &owner.id, "precondition")
            .expect("assign first");
        db.assign_speaker_to_segment(&second.id, &owner.id, "precondition")
            .expect("assign second");
        db.assign_speaker_to_segment(&overlapping.id, &bystander.id, "precondition")
            .expect("assign overlapping");
        let audio = RecordingHandle::new();

        correct_lines_to_existing_speaker_impl(
            "m-block",
            0,
            8_000,
            &target.id,
            crate::db::RangeOwnerRestriction::CurrentOwner(Some(owner.id.as_str())),
            &db,
            &audio,
        )
        .expect("block correction");

        let rows = db.get_transcript_segments("m-block").expect("segments");
        let owned_by = |id: &str| {
            rows.iter()
                .find(|row| row.id == id)
                .expect("row")
                .speaker_id
                .clone()
        };
        assert_eq!(
            owned_by(&first.id).as_deref(),
            Some(target.id.as_str()),
            "every row of the block moves"
        );
        assert_eq!(
            owned_by(&second.id).as_deref(),
            Some(target.id.as_str()),
            "every row of the block moves"
        );
        assert_eq!(
            owned_by(&overlapping.id).as_deref(),
            Some(bystander.id.as_str()),
            "a row belonging to somebody else stays where it is"
        );
    }

    /// A correction that spares somebody's row must also spare their voice.
    ///
    /// The restriction keeps the bystander's transcript row where it is. The
    /// side effects that follow a correction — voiceprint promotion, cluster
    /// routing — ran off a vote taken over *every* row in the span, so they
    /// could still name that bystander as the source and enrol their voiceprint
    /// into the target's profile.
    ///
    /// That is worse than the defect the restriction exists to prevent: a
    /// biometric identity moving between people, following them into every
    /// later meeting, with the transcript showing nothing wrong. Found by an
    /// adversarial review of the change that introduced the restriction.
    #[test]
    fn a_spared_bystander_does_not_lose_their_voiceprint_to_the_target() {
        let db = DbHandle::open_in_memory().expect("open in-memory DB");
        db.insert_meeting("m-spare-voice").expect("meeting");
        let target_profile = db
            .upsert_voice_profile_by_name("Target")
            .expect("target profile");
        let bystander = db
            .insert_speaker_streaming("m-spare-voice", "S1")
            .expect("bystander");
        let target = db
            .insert_speaker_streaming("m-spare-voice", "S2")
            .expect("target");
        db.link_speaker_to_voice_profile(&target.id, &target_profile)
            .expect("link target");
        db.merge_pending_speechmatics_identifiers_for_speaker(
            &bystander.id,
            &["print-bystander".into()],
        )
        .expect("pending bystander print");

        // Two rows the engine attributed to nobody — the block being named —
        // and one overlapping row that belongs to the bystander.
        for (start, end, text) in [(0, 4_000, "block one"), (4_000, 8_000, "block two")] {
            db.insert_transcript_segment_streaming(
                "m-spare-voice",
                start,
                end,
                text,
                Some("en"),
                None,
            )
            .expect("block row");
        }
        let overlapping = db
            .insert_transcript_segment_streaming(
                "m-spare-voice",
                3_000,
                5_000,
                "crosstalk",
                Some("en"),
                None,
            )
            .expect("overlapping");
        db.assign_speaker_to_segment(&overlapping.id, &bystander.id, "precondition")
            .expect("assign overlapping");
        let audio = RecordingHandle::new();

        correct_lines_to_existing_speaker_impl(
            "m-spare-voice",
            0,
            8_000,
            &target.id,
            crate::db::RangeOwnerRestriction::CurrentOwner(None),
            &db,
            &audio,
        )
        .expect("block correction");

        let rows = db
            .get_transcript_segments("m-spare-voice")
            .expect("segments");
        assert_eq!(
            rows.iter()
                .find(|row| row.id == overlapping.id)
                .expect("row")
                .speaker_id
                .as_deref(),
            Some(bystander.id.as_str()),
            "the restriction must spare the bystander's row"
        );
        assert_eq!(
            db.count_speechmatics_identifiers_for_profile(&target_profile)
                .expect("count"),
            0,
            "a spared row's owner must not have their voiceprint enrolled into the target"
        );
    }

    /// The unrestricted call is what the single-row picker still sends, so its
    /// behaviour is pinned rather than left to drift: it moves whatever the
    /// span covers.
    #[test]
    fn unrestricted_correction_still_moves_every_row_in_the_span() {
        let db = DbHandle::open_in_memory().expect("open in-memory DB");
        db.insert_meeting("m-any").expect("meeting");
        let owner = db.insert_speaker_streaming("m-any", "S1").expect("owner");
        let bystander = db
            .insert_speaker_streaming("m-any", "S2")
            .expect("bystander");
        let target = db.insert_speaker_streaming("m-any", "S3").expect("target");
        let mine = db
            .insert_transcript_segment_streaming("m-any", 0, 4_000, "mine", Some("en"), None)
            .expect("mine");
        let theirs = db
            .insert_transcript_segment_streaming("m-any", 3_000, 5_000, "theirs", Some("en"), None)
            .expect("theirs");
        db.assign_speaker_to_segment(&mine.id, &owner.id, "precondition")
            .expect("assign mine");
        db.assign_speaker_to_segment(&theirs.id, &bystander.id, "precondition")
            .expect("assign theirs");
        let audio = RecordingHandle::new();

        correct_lines_to_existing_speaker_impl(
            "m-any",
            0,
            4_000,
            &target.id,
            crate::db::RangeOwnerRestriction::AnyOwner,
            &db,
            &audio,
        )
        .expect("correction");

        let rows = db.get_transcript_segments("m-any").expect("segments");
        for id in [&mine.id, &theirs.id] {
            assert_eq!(
                rows.iter()
                    .find(|row| &row.id == id)
                    .expect("row")
                    .speaker_id
                    .as_deref(),
                Some(target.id.as_str()),
                "unrestricted correction moves everything the span overlaps"
            );
        }
    }
}

#[cfg(test)]
mod merge_live_speakers_tests {
    use super::{merge_live_transcript_speakers_with_disk, SpeakerRow};

    fn row(
        id: &str,
        label: &str,
        name: Option<&str>,
        match_source: &str,
        voice_profile_id: Option<&str>,
    ) -> SpeakerRow {
        SpeakerRow {
            id: id.into(),
            meeting_id: "m".into(),
            label: label.into(),
            name: name.map(String::from),
            voice_profile_id: voice_profile_id.map(String::from),
            match_source: match_source.into(),
            created_at: 1,
            updated_at: None,
        }
    }

    #[test]
    fn merge_prefers_buffer_row_and_enriches_from_disk_same_id() {
        let live = vec![row("s1", "S1", None, "unknown", None)];
        let disk = vec![row("s1", "S1", Some("Alice"), "manual", Some("vp1"))];
        let m = merge_live_transcript_speakers_with_disk(live, disk);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].label, "S1");
        assert_eq!(m[0].name.as_deref(), Some("Alice"));
        assert_eq!(m[0].voice_profile_id.as_deref(), Some("vp1"));
        assert_eq!(m[0].match_source, "manual");
    }

    #[test]
    fn merge_keeps_disk_only_speaker_when_buffer_empty() {
        let disk = vec![row("d2", "S2", None, "unknown", None)];
        let m = merge_live_transcript_speakers_with_disk(vec![], disk);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].id, "d2");
    }
}

#[cfg(test)]
mod reembed_past_session_tests {
    //! LUM-0089 slice B — proves the past-session re-embed stamps a
    //! vendor-neutral voiceprint end-to-end using an in-memory DB and a
    //! checksum-pinned LibriSpeech fixture.
    //!   cargo test -p lumen --bin lumen ipc::pipeline::reembed_past_session_tests -- --ignored --nocapture
    use super::spawn_past_session_reembed;
    use crate::db::DbHandle;
    use std::path::Path;
    use std::sync::Arc;

    #[test]
    #[ignore = "needs the on-disk ONNX embedding model; run with --ignored"]
    fn past_session_rename_stamps_vendor_neutral_voiceprint() {
        use sha2::{Digest, Sha256};

        let model = crate::speaker_engine::embedder::embedding_model_path();
        if !model.as_ref().map(|p| p.is_file()).unwrap_or(false) {
            eprintln!("skip: embedding model not present");
            return;
        }
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join("fixtures/audio/librispeech/1089.wav");
        assert!(
            fixture.is_file(),
            "registered fixture missing at {}",
            fixture.display()
        );
        let fixture_bytes = std::fs::read(&fixture).expect("read registered fixture");
        assert_eq!(
            format!("{:x}", Sha256::digest(&fixture_bytes)),
            "91f6e52902fd6448a5ff1516e24c076847a445e041d1a4301f7dbec092b425c5"
        );

        let db = Arc::new(DbHandle::open_in_memory().expect("open db"));
        db.insert_meeting("m1").expect("meeting");
        let profile_id = db.upsert_voice_profile_by_name("Alice").expect("profile");
        let speaker = db
            .insert_speaker_streaming("m1", "Speaker 1")
            .expect("speaker");
        db.link_speaker_to_voice_profile(&speaker.id, &profile_id)
            .expect("link");

        // A finished recording pointing at the plaintext fixture (reembed reads a
        // non-`.enc` path directly).
        db.insert_recording("rec1", "m1").expect("recording");
        db.finish_recording("rec1", fixture.to_str().unwrap(), 8_000)
            .expect("finish recording");

        // Two turns of this speaker, attributed to the speaker row.
        db.insert_transcript_segment("m1", 500, 3500, "synthetic segment one", Some("en"), None)
            .expect("seg1");
        db.insert_transcript_segment("m1", 4000, 7500, "synthetic segment two", Some("en"), None)
            .expect("seg2");
        db.assign_speaker_for_range_restricted(
            "m1",
            0,
            8_000,
            Some(&speaker.id),
            "test",
            crate::db::RangeOwnerRestriction::AnyOwner,
        )
        .expect("assign");

        // Sanity: the segment-range query resolves the speaker's turns.
        let ranges = db
            .voice_profile_segment_ranges_in_meeting("m1", &profile_id)
            .expect("ranges");
        assert_eq!(ranges.len(), 2, "both attributed turns should resolve");

        // Pre: the past-session rename bug — profile has NO acoustic voiceprint.
        assert!(
            db.get_voice_profile_acoustic_blob(&profile_id)
                .unwrap()
                .is_none(),
            "profile should start with no acoustic voiceprint (the LUM-0089 gap)"
        );

        // The fix: rebuild it from the persisted recording — via the SAME background
        // spawn seam the rename/assign commands use (join it deterministically here).
        let stamped = spawn_past_session_reembed(&db, "m1", &profile_id)
            .join()
            .expect("reembed thread panicked");
        assert!(stamped, "past-session re-embed should stamp a voiceprint");

        // Post: the profile now carries a vendor-neutral voiceprint → it will pass
        // the recognition seed's `acoustic_embedding IS NOT NULL` filter and match
        // across vendors.
        let blob = db
            .get_voice_profile_acoustic_blob(&profile_id)
            .unwrap()
            .expect("voiceprint stamped after re-embed");
        assert!(!blob.0.is_empty(), "stamped voiceprint blob is non-empty");
        assert_eq!(
            blob.1,
            crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
            "stamped under the current embedding model tag"
        );

        // Idempotence: a second rename must NOT re-weight the existing voiceprint.
        assert!(
            !spawn_past_session_reembed(&db, "m1", &profile_id)
                .join()
                .expect("reembed thread panicked"),
            "re-embed must no-op when a current-model voiceprint already exists"
        );
        println!(
            "PASS: past-session rename stamped a vendor-neutral voiceprint ({} ranges).",
            ranges.len()
        );
    }
}

#[cfg(test)]
mod stale_voiceprint_tests {
    use super::*;

    /// LUM-0245. `EMBEDDING_MODEL_TAG` exists so vectors from two embedding
    /// models are never cosine-compared. The consequence nobody had handled:
    /// a profile whose voiceprint predates a model change is INVISIBLE to
    /// matching — the person is enrolled, their name is in the library, and
    /// they can never be recognised. The gap-filling re-embed treated that
    /// voiceprint as present and left it that way permanently.
    ///
    /// It counts as a gap. Rebuilding it is what makes changing the embedding
    /// model a migration rather than an erasure of everyone's enrolled voices —
    /// which is otherwise the blocker on adopting any better model.
    #[test]
    fn a_voiceprint_from_an_older_model_is_treated_as_missing() {
        let db = DbHandle::open_in_memory().expect("db");
        let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");
        db.save_voice_profile_acoustic_embedding(
            &profile,
            &[1.0, 0.0, 0.0, 0.0],
            "an-older-model",
            4,
        )
        .expect("stale voiceprint");

        // The presence check must not report this as usable: it cannot be
        // compared against anything the engine produces today.
        let (_, tag) = db
            .get_voice_profile_acoustic_blob(&profile)
            .expect("query")
            .expect("stored");
        assert_ne!(tag, crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG);

        assert!(
            voiceprint_needs_rebuild(Some(&tag)),
            "a voiceprint from another model must be treated as missing"
        );
        assert!(voiceprint_needs_rebuild(None), "no voiceprint is a gap too");
    }

    /// The other half: a voiceprint under the CURRENT model is usable, and must
    /// never be re-weighted or rebuilt by this path.
    #[test]
    fn a_current_model_voiceprint_is_left_exactly_alone() {
        let db = DbHandle::open_in_memory().expect("db");
        let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");
        let tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
        db.save_voice_profile_acoustic_embedding(&profile, &[1.0, 0.0, 0.0, 0.0], tag, 4)
            .expect("voiceprint");
        let stored = db
            .get_voice_profile_acoustic_blob(&profile)
            .expect("q")
            .expect("stored");
        assert_eq!(stored.1, tag);
        assert!(
            !voiceprint_needs_rebuild(Some(&stored.1)),
            "a usable voiceprint must never be rebuilt or re-weighted"
        );
        assert!(!reembed_profile_from_past_recording(&db, "m-any", &profile));
    }
}

#[cfg(test)]
mod enrollment_reseed_tests {
    use super::*;
    use crate::live_transcript_buffer::LiveTranscriptBuffer;

    /// LUM-0245. The enrolled library is seeded into a live session exactly
    /// once, at record start (`ipc/recording.rs`). Naming a speaker mid-meeting
    /// writes their voiceprint to the library — and, before this, the running
    /// engine never heard about it. For the rest of that meeting Lumen could
    /// not recognise somebody the user had just named: if their cluster forked
    /// later (a vendor relabel, a gap, a fresh acoustic context) it came back
    /// as another "Speaker N" while their name sat in the library. That is the
    /// reported symptom, inside a single meeting.
    #[test]
    fn naming_a_speaker_mid_meeting_makes_that_voice_matchable_immediately() {
        let db = Arc::new(DbHandle::open_in_memory().expect("db"));
        let buf = LiveTranscriptBuffer::new("m-live-enroll".into());

        // A cluster the user is about to name, with real acoustic evidence.
        let row = crate::db::SpeakerRow {
            id: "spk-1".into(),
            meeting_id: "m-live-enroll".into(),
            label: "S1".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 0,
            updated_at: None,
        };
        assert!(buf.register_manual_speaker(row));
        assert!(buf.attach_embedding_to_cluster("spk-1", &[1.0, 0.0, 0.0, 0.0], true));
        assert!(buf.attach_embedding_to_cluster("spk-1", &[0.98, 0.05, 0.1, 0.05], true));

        // Nothing enrolled yet: the engine has no candidate to match anybody.
        assert_eq!(buf.enrolled_profile_count(), 0);

        let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");
        enroll_speaker_voice_prints(&db, "spk-1", &profile, Some(&buf));

        assert_eq!(
            buf.enrolled_profile_count(),
            1,
            "the voice just enrolled must be matchable for the rest of this meeting"
        );
    }

    /// The claim is once per (cluster, profile) per session, because the DB
    /// save is a count-weighted merge. A repeat must not re-enrol — and must
    /// not leave the session's library in a different state either.
    #[test]
    fn a_repeated_enrollment_does_not_grow_the_session_library_twice() {
        let db = Arc::new(DbHandle::open_in_memory().expect("db"));
        let buf = LiveTranscriptBuffer::new("m-live-enroll-twice".into());
        let row = crate::db::SpeakerRow {
            id: "spk-1".into(),
            meeting_id: "m-live-enroll-twice".into(),
            label: "S1".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 0,
            updated_at: None,
        };
        assert!(buf.register_manual_speaker(row));
        assert!(buf.attach_embedding_to_cluster("spk-1", &[1.0, 0.0, 0.0, 0.0], true));

        let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");
        enroll_speaker_voice_prints(&db, "spk-1", &profile, Some(&buf));
        enroll_speaker_voice_prints(&db, "spk-1", &profile, Some(&buf));

        assert_eq!(buf.enrolled_profile_count(), 1);
    }

    #[test]
    fn early_enrollment_can_retry_when_acoustic_evidence_arrives() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let buf = LiveTranscriptBuffer::new("synthetic-early-enrollment".into());
        assert!(buf.register_manual_speaker(crate::db::SpeakerRow {
            id: "early-speaker".into(),
            meeting_id: "synthetic-early-enrollment".into(),
            label: "S1".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 0,
            updated_at: None,
        }));
        let profile = db.upsert_voice_profile_by_name("Synthetic A").unwrap();
        enroll_speaker_voice_prints(&db, "early-speaker", &profile, Some(&buf));
        assert!(db
            .get_voice_profile_acoustic_blob(&profile)
            .unwrap()
            .is_none());
        assert!(buf.attach_embedding_to_cluster("early-speaker", &[1.0, 0.0, 0.0, 0.0], true));
        enroll_speaker_voice_prints(&db, "early-speaker", &profile, Some(&buf));
        assert!(
            db.get_voice_profile_acoustic_blob(&profile)
                .unwrap()
                .is_some(),
            "an early rename must not consume a later valid enrollment"
        );
        assert_eq!(buf.enrolled_profile_count(), 1);
    }

    #[test]
    fn failed_enrollment_can_retry_without_double_counting() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let buf = LiveTranscriptBuffer::new("synthetic-retry-enrollment".into());
        assert!(buf.register_manual_speaker(crate::db::SpeakerRow {
            id: "retry-speaker".into(),
            meeting_id: "synthetic-retry-enrollment".into(),
            label: "S1".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 0,
            updated_at: None,
        }));
        assert!(buf.attach_embedding_to_cluster("retry-speaker", &[1.0, 0.0, 0.0, 0.0], true));
        let profile = db.upsert_voice_profile_by_name("Synthetic B").unwrap();
        db.with_test_conn(|conn| conn.execute_batch("CREATE TRIGGER fail_test_enrollment BEFORE UPDATE OF acoustic_embedding ON voice_profile BEGIN SELECT RAISE(ABORT, 'synthetic write failure'); END;").unwrap());
        enroll_speaker_voice_prints(&db, "retry-speaker", &profile, Some(&buf));
        assert!(db
            .get_voice_profile_acoustic_blob(&profile)
            .unwrap()
            .is_none());
        db.with_test_conn(|conn| {
            conn.execute_batch("DROP TRIGGER fail_test_enrollment;")
                .unwrap()
        });
        enroll_speaker_voice_prints(&db, "retry-speaker", &profile, Some(&buf));
        enroll_speaker_voice_prints(&db, "retry-speaker", &profile, Some(&buf));
        assert!(
            db.get_voice_profile_acoustic_blob(&profile)
                .unwrap()
                .is_some(),
            "a failed write must release its enrollment reservation"
        );
        let count: i64 = db.with_test_conn(|conn| {
            conn.query_row(
                "SELECT acoustic_embedding_count FROM voice_profile WHERE id=?1",
                [&profile],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(
            count, 1,
            "successful retry and repeat must count the source once"
        );
    }

    #[test]
    fn missing_profile_does_not_consume_an_enrollment_reservation() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let buf = LiveTranscriptBuffer::new("synthetic-profile-retry".into());
        assert!(buf.register_manual_speaker(crate::db::SpeakerRow {
            id: "retry-speaker".into(),
            meeting_id: "synthetic-profile-retry".into(),
            label: "S1".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 0,
            updated_at: None,
        }));
        assert!(buf.attach_embedding_to_cluster("retry-speaker", &[1.0, 0.0, 0.0, 0.0], true));
        let profile = db.upsert_voice_profile_by_name("Synthetic C").unwrap();
        db.with_test_conn(|conn| {
            conn.execute(
                "UPDATE voice_profile SET deleted_at=1 WHERE id=?1",
                [&profile],
            )
            .unwrap()
        });
        enroll_speaker_voice_prints(&db, "retry-speaker", &profile, Some(&buf));
        db.with_test_conn(|conn| {
            conn.execute(
                "UPDATE voice_profile SET deleted_at=NULL WHERE id=?1",
                [&profile],
            )
            .unwrap()
        });
        enroll_speaker_voice_prints(&db, "retry-speaker", &profile, Some(&buf));
        assert!(db
            .get_voice_profile_acoustic_blob(&profile)
            .unwrap()
            .is_some());
    }

    #[test]
    fn stop_retry_enrolls_only_current_manual_links_once() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let meeting = "synthetic-stop-enroll";
        db.insert_meeting(meeting).unwrap();
        let buf = LiveTranscriptBuffer::new(meeting.into());
        let mut profiles = Vec::new();
        for (index, source) in ["manual", "voice_library", "manual"].iter().enumerate() {
            let profile = db
                .upsert_voice_profile_by_name(&format!("Synthetic {index}"))
                .unwrap();
            let row = crate::db::SpeakerRow {
                id: format!("stop-speaker-{index}"),
                meeting_id: meeting.into(),
                label: format!("S{index}"),
                name: Some(format!("Synthetic {index}")),
                voice_profile_id: Some(profile.clone()),
                match_source: (*source).into(),
                created_at: 0,
                updated_at: None,
            };
            db.upsert_speaker_row_for_enrollment(&row, &[]).unwrap();
            assert!(buf.register_manual_speaker(row.clone()));
            // Early naming has no vector; the automatic stop retry must wait.
            retry_confirmed_acoustic_enrollments(&db, meeting, &buf);
            assert!(db
                .get_voice_profile_acoustic_blob(&profile)
                .unwrap()
                .is_none());
            profiles.push(profile);
        }
        for index in 0..3 {
            let mut vector = [0.0; 4];
            vector[index] = 1.0;
            assert!(buf.attach_embedding_to_cluster(
                &format!("stop-speaker-{index}"),
                &vector,
                true
            ));
        }
        // The buffer snapshot is stale after a manual relink in the database.
        db.with_test_conn(|conn| {
            conn.execute(
                "UPDATE speaker SET voice_profile_id=?1 WHERE id='stop-speaker-2'",
                [&profiles[0]],
            )
            .unwrap()
        });
        retry_confirmed_acoustic_enrollments(&db, "another-meeting", &buf);
        assert!(db
            .get_voice_profile_acoustic_blob(&profiles[0])
            .unwrap()
            .is_none());
        retry_confirmed_acoustic_enrollments(&db, meeting, &buf);
        retry_confirmed_acoustic_enrollments(&db, meeting, &buf);
        assert!(db
            .get_voice_profile_acoustic_blob(&profiles[0])
            .unwrap()
            .is_some());
        assert!(
            db.get_voice_profile_acoustic_blob(&profiles[1])
                .unwrap()
                .is_none(),
            "an automatic guess is not enrollment consent"
        );
        assert!(
            db.get_voice_profile_acoustic_blob(&profiles[2])
                .unwrap()
                .is_none(),
            "a stale manual link must not teach its former profile"
        );
        let count: i64 = db.with_test_conn(|conn| {
            conn.query_row(
                "SELECT acoustic_embedding_count FROM voice_profile WHERE id=?1",
                [&profiles[0]],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(count, 1);
    }

    #[test]
    fn concurrent_enrollment_counts_one_acoustic_source_once() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let buf = Arc::new(LiveTranscriptBuffer::new(
            "synthetic-concurrent-enroll".into(),
        ));
        assert!(buf.register_manual_speaker(crate::db::SpeakerRow {
            id: "concurrent-speaker".into(),
            meeting_id: "synthetic-concurrent-enroll".into(),
            label: "S1".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 0,
            updated_at: None,
        }));
        assert!(buf.attach_embedding_to_cluster("concurrent-speaker", &[1.0, 0.0, 0.0, 0.0], true));
        let profile = db.upsert_voice_profile_by_name("Synthetic D").unwrap();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    barrier.wait();
                    enroll_speaker_voice_prints(&db, "concurrent-speaker", &profile, Some(&buf));
                });
            }
        });
        let count: i64 = db.with_test_conn(|conn| {
            conn.query_row(
                "SELECT acoustic_embedding_count FROM voice_profile WHERE id=?1",
                [&profile],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(count, 1);
    }
}
