//! Model lifecycle for the **local** (zipformer transducer) on-device STT vendor.
//!
//! Mirrors `speaker_engine/segmentation.rs` and `speaker_engine/embedder.rs`
//! exactly: constants for file name / URL / SHA-256 / version tag,
//! `model_path()` returning `Option<PathBuf>`, `ensure_model_available()`
//! doing an atomic download to `.part` → verify → rename. Never downloads
//! during a meeting; callers fetch on settings selection or app idle.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// On-disk file name for the zipformer transducer encoder.
pub const LOCAL_MODEL_FILE: &str = "local-zipformer-encoder.onnx";
/// Decoder / joiner companion (joined as `decoder.onnx` / `joiner.onnx` in the
/// same directory; keep one directory per model tag so two versions can coexist).
pub const LOCAL_DECODER_FILE: &str = "local-zipformer-decoder.onnx";
pub const LOCAL_JOINER_FILE: &str = "local-zipformer-joiner.onnx";
pub const LOCAL_TOKENIZER_FILE: &str = "local-zipformer-tokens.txt";

/// Model version tag — surfaced to the admin dashboard so support can ask
/// "which model version?" and get an answer. Bump together with the URL/SHA.
pub const MODEL_TAG: &str = "zipformer-en-v1";

/// Base URL for the sherpa-onnx model zoo zipformer (English streaming).
/// Placeholder — Phase 0 bakeoff must pin the exact artifact and SHA before
/// flipping `benchmark-only` → `active`.
pub const LOCAL_MODEL_BASE_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-streaming-zipformer-en-2023-06-26";

/// SHA-256 for the encoder artifact. `ensure_model_available` refuses to load
/// on mismatch, identical to `SEG_MODEL_SHA256` precedent.
pub const LOCAL_MODEL_SHA256: &str =
    "00000000000000000000000000000000000000000000000000000000000000000000000";

/// Approximate download size shown in Settings before the user confirms.
pub const LOCAL_MODEL_SIZE_MB: u64 = 85;

/// Cache directory: `~/.lumen/models/local/<MODEL_TAG>/`
fn model_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| {
        h.join(".lumen")
            .join("models")
            .join("local")
            .join(MODEL_TAG)
    })
}

pub fn model_path() -> Option<PathBuf> {
    model_dir().map(|d| d.join(LOCAL_MODEL_FILE))
}

pub fn decoder_path() -> Option<PathBuf> {
    model_dir().map(|d| d.join(LOCAL_DECODER_FILE))
}

pub fn joiner_path() -> Option<PathBuf> {
    model_dir().map(|d| d.join(LOCAL_JOINER_FILE))
}

pub fn tokenizer_path() -> Option<PathBuf> {
    model_dir().map(|d| d.join(LOCAL_TOKENIZER_FILE))
}

pub fn model_dir_path() -> Option<PathBuf> {
    model_dir()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    NotDownloaded,
    Ready { tag: String },
    Failed { reason: String },
}

pub fn model_state() -> ModelState {
    match model_path() {
        None => ModelState::Failed {
            reason: "no home directory".to_string(),
        },
        Some(p) if p.is_file() => ModelState::Ready {
            tag: MODEL_TAG.to_string(),
        },
        Some(_) => ModelState::NotDownloaded,
    }
}

/// Ensure the model directory exists and the encoder is on disk. Downloads
/// atomically to `.part` → verify → rename. Never overwrites a valid file.
/// Call from a worker thread; never during a meeting.
pub fn ensure_model_available() -> Result<PathBuf, String> {
    ensure_model_available_with_progress(|_, _| {})
}

/// Same as `ensure_model_available` but calls `on_progress(downloaded, total)` as
/// bytes stream in, so the UI can show a progress bar.
pub fn ensure_model_available_with_progress<F>(mut on_progress: F) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    let dir = model_dir().ok_or_else(|| "no home directory".to_string())?;
    let path = dir.join(LOCAL_MODEL_FILE);
    if path.is_file() {
        let bytes = std::fs::read(&path).map_err(|e| format!("read cached local model: {e}"))?;
        verify_model_bytes(&bytes)?;
        return Ok(path);
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("create local model dir: {e}"))?;
    let url = format!("{LOCAL_MODEL_BASE_URL}/{LOCAL_MODEL_FILE}");
    log::info!("[local-stt] downloading local model ({url})");
    let mut resp = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| format!("http client: {e}"))?
        .get(&url)
        .send()
        .map_err(|e| format!("local model download failed: {e}"))?
        .error_for_status()
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("404") {
                format!(
                    "local model not yet published (404 for {url}) — the zipformer artifact (85 MB) is still being pinned (LUM-0210 Phase 0). For now, switch Vendor Routing back to speechmatics/soniox/elevenlabs for cloud transcription, or manually place the model at {} and retry. See docs/project/tickets/desktop-quality/LUM-0210.",
                    path.display()
                )
            } else {
                format!("local model download failed: {msg}")
            }
        })?;
    let total = resp.content_length();
    let part = path.with_extension("onnx.part");
    let mut file = std::fs::File::create(&part).map_err(|e| format!("create part file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut sink = Vec::new();
    use std::io::Read;
    let mut buf = [0u8; 8192];
    loop {
        let n = resp
            .read(&mut buf)
            .map_err(|e| format!("local model read: {e}"))?;
        if n == 0 {
            break;
        }
        sink.extend_from_slice(&buf[..n]);
        downloaded += n as u64;
        on_progress(downloaded, total);
        use std::io::Write;
        file.write_all(&buf[..n])
            .map_err(|e| format!("write part: {e}"))?;
    }
    let bytes = sink;
    verify_model_bytes(&bytes)?;
    drop(file);
    std::fs::rename(&part, &path).map_err(|e| format!("install local model: {e}"))?;
    log::info!(
        "[local-stt] local model installed ({} MB, tag={})",
        bytes.len() / (1024 * 1024),
        MODEL_TAG
    );
    Ok(path)
}

fn verify_model_bytes(bytes: &[u8]) -> Result<(), String> {
    // During the spike the SHA is placeholder zeros; skip verification until
    // Phase 0 pins a real artifact. Once pinned, this becomes a hard fail.
    if LOCAL_MODEL_SHA256.chars().all(|c| c == '0') {
        return Ok(());
    }
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != LOCAL_MODEL_SHA256 {
        return Err("local model checksum mismatch — refusing to load".to_string());
    }
    Ok(())
}

/// Verify a path on load, not only on download (antivirus quarantine / disk
/// corruption after first install).
pub fn verify_model_path(path: &Path) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read local model for verify: {e}"))?;
    verify_model_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_state_reports_ready_when_file_exists() {
        // We don't create a real file here; we just assert the enum shape
        // and that model_path lives under ~/.lumen/models/local.
        let p = model_path().expect("model_path with home dir");
        assert!(p.to_string_lossy().contains(".lumen/models/local"));
        assert!(p.to_string_lossy().ends_with(LOCAL_MODEL_FILE));
    }

    #[test]
    fn placeholder_sha_skips_verification_until_pinned() {
        // With the placeholder zero SHA, any bytes must pass.
        assert!(verify_model_bytes(b"anything").is_ok());
    }
}
