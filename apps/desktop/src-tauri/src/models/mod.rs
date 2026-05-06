//! Whisper-model download manager (brief 0007 — GGML format).
//!
//! Streams a single quantized GGML binary from `ggerganov/whisper.cpp` on
//! HuggingFace into `<LUMEN_MODEL_DIR>/<name>/<filename>`, which is exactly
//! where `asr::ggml_model_path()` looks.
//!
//! File naming is delegated to `crate::asr::ggml_filename()`:
//!   tiny/base/small → q5_1, medium/large-v3 → q5_0.
//!
//! Download safety: writes to `<file>.partial`, renames atomically on success,
//! writes a `.complete` marker so `installed_whisper_models()` only counts
//! fully-written binaries. HTTP Range resume is supported; cancel is via a
//! static AtomicBool.

use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::Emitter;

use crate::asr::ggml_filename;

const SUPPORTED_MODELS: &[&str] = &["tiny", "base", "small", "medium", "large-v3"];

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub model: String,
    pub file: String,
    pub downloaded: u64,
    pub total: u64,
    /// EMA-smoothed throughput in bytes/sec. Zero on immediate-feedback /
    /// terminal events.
    pub bytes_per_sec: u64,
    pub state: ProgressState,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgressState {
    Downloading,
    Complete,
    Error,
    Cancelled,
}

static CANCEL_FLAG: AtomicBool = AtomicBool::new(false);
static DOWNLOAD_LOCK: Mutex<()> = Mutex::new(());

fn models_root() -> PathBuf {
    if let Ok(p) = std::env::var("LUMEN_MODEL_DIR") {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".lumen").join("models")
}

fn hf_url(filename: &str) -> String {
    format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{filename}")
}

// ---------------------------------------------------------------------------
// IPC commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn download_whisper_model(app: tauri::AppHandle, name: String) -> Result<(), String> {
    if !SUPPORTED_MODELS.contains(&name.as_str()) {
        return Err(format!("unsupported model '{name}'"));
    }
    if DOWNLOAD_LOCK.try_lock().is_err() {
        return Err("a download is already in progress".to_string());
    }
    let app_clone = app.clone();
    std::thread::spawn(move || run_download(app_clone, name));
    Ok(())
}

#[tauri::command]
pub fn cancel_whisper_download() {
    eprintln!("[lumen] cancel requested");
    CANCEL_FLAG.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub fn installed_whisper_models() -> Vec<String> {
    let root = models_root();
    SUPPORTED_MODELS
        .iter()
        .filter(|name| is_model_installed(&root, name))
        .map(|s| s.to_string())
        .collect()
}

#[tauri::command]
pub fn supported_whisper_models() -> Vec<String> {
    SUPPORTED_MODELS.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------
// Download worker
// ---------------------------------------------------------------------------

fn run_download(app: tauri::AppHandle, name: String) {
    let _guard = match DOWNLOAD_LOCK.lock() {
        Ok(g) => g,
        Err(_) => {
            emit_terminal(&app, &name, ProgressState::Error);
            return;
        }
    };
    CANCEL_FLAG.store(false, Ordering::SeqCst);

    let Some(filename) = ggml_filename(&name) else {
        eprintln!("[lumen] download: no GGML mapping for model '{name}'");
        emit_terminal(&app, &name, ProgressState::Error);
        return;
    };

    eprintln!("[lumen] download start: {name} ({filename})");

    let dest_dir = models_root().join(&name);
    if let Err(e) = fs::create_dir_all(&dest_dir) {
        eprintln!("[lumen] mkdir {dest_dir:?}: {e}");
        emit_terminal(&app, &name, ProgressState::Error);
        return;
    }

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60 * 30))
        .connect_timeout(Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[lumen] reqwest build: {e}");
            emit_terminal(&app, &name, ProgressState::Error);
            return;
        }
    };

    let result = download_file(&app, &client, &name, filename, &dest_dir);

    match result {
        Err(e) if e == CANCELLED_MSG => {
            eprintln!("[lumen] download cancelled: {name}");
            emit_terminal(&app, &name, ProgressState::Cancelled);
        }
        Err(e) => {
            eprintln!("[lumen] download FAILED ({name}): {e}");
            emit_terminal(&app, &name, ProgressState::Error);
        }
        Ok(()) => {
            // Write the completion marker only after the binary is fully on disk.
            if let Err(e) = fs::write(dest_dir.join(".complete"), "") {
                eprintln!("[lumen] write .complete marker: {e}");
                emit_terminal(&app, &name, ProgressState::Error);
                return;
            }
            eprintln!("[lumen] download done: {name}");
            emit_terminal(&app, &name, ProgressState::Complete);
        }
    }
}

const CANCELLED_MSG: &str = "__cancelled__";

// ---------------------------------------------------------------------------
// Core streaming downloader
// ---------------------------------------------------------------------------

/// Stream one GGML binary from HuggingFace.
///
/// Writes to `<filename>.partial`, renames to `<filename>` on success.
/// Validates downloaded == content-length to catch truncated transfers.
fn download_file(
    app: &tauri::AppHandle,
    client: &reqwest::blocking::Client,
    model: &str,
    filename: &str,
    dest_dir: &std::path::Path,
) -> Result<(), String> {
    let url = hf_url(filename);
    let dest = dest_dir.join(filename);
    let partial = dest_dir.join(format!("{filename}.partial"));

    if dest.is_file() {
        let sz = dest.metadata().map(|m| m.len()).unwrap_or(0);
        emit_progress(app, model, filename, sz, sz, 0);
        return Ok(());
    }

    // Immediate-feedback: indeterminate bar while HEAD round-trip completes.
    emit_progress(app, model, filename, 0, 0, 0);

    eprintln!("[lumen]   HEAD {url}");
    let head = client
        .head(&url)
        .send()
        .map_err(|e| format!("HEAD {url}: {e}"))?;
    eprintln!("[lumen]   HEAD ok status={}", head.status());

    if !head.status().is_success() {
        return Err(format!("HEAD {url} returned {}", head.status()));
    }

    let mut total = head.content_length().unwrap_or(0);

    let partial_existing: u64 = partial.metadata().map(|m| m.len()).unwrap_or(0);
    let append = partial_existing > 0 && total > 0 && partial_existing < total;

    let mut req = client.get(&url);
    if append {
        req = req.header(reqwest::header::RANGE, format!("bytes={partial_existing}-"));
    }

    eprintln!("[lumen]   GET (range={append}) total={total}");
    let mut resp = req.send().map_err(|e| format!("GET {url}: {e}"))?;
    eprintln!("[lumen]   GET ok status={}", resp.status());
    if !resp.status().is_success() {
        return Err(format!("GET {url} returned {}", resp.status()));
    }

    // HEAD via the 307 redirect hop returns the redirect body's length, not
    // the file size. Use the GET response as authoritative when HEAD gave 0.
    if total == 0 {
        total = resp.content_length().unwrap_or(0);
        eprintln!("[lumen]   total from GET: {total}");
    }

    let resume_supported = append && resp.status().as_u16() == 206;
    let mut downloaded = if resume_supported {
        partial_existing
    } else {
        0
    };

    let mut out = if resume_supported {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(&partial)
            .map_err(|e| format!("open {partial:?}: {e}"))?;
        f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        f
    } else {
        fs::File::create(&partial).map_err(|e| format!("create {partial:?}: {e}"))?
    };

    let mut buf = vec![0u8; 64 * 1024];
    let mut last_emit = Instant::now();
    let mut last_emit_bytes = downloaded;
    let mut smoothed_bps: f64 = 0.0;

    loop {
        if CANCEL_FLAG.load(Ordering::SeqCst) {
            return Err(CANCELLED_MSG.to_string());
        }
        let n = match resp.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return Err(format!("read {url}: {e}")),
        };
        out.write_all(&buf[..n])
            .map_err(|e| format!("write {partial:?}: {e}"))?;
        downloaded += n as u64;

        let elapsed = last_emit.elapsed();
        if elapsed >= Duration::from_millis(250) {
            let dt = elapsed.as_secs_f64().max(0.001);
            let inst_bps = (downloaded - last_emit_bytes) as f64 / dt;
            smoothed_bps = if smoothed_bps == 0.0 {
                inst_bps
            } else {
                0.7 * smoothed_bps + 0.3 * inst_bps
            };
            emit_progress(app, model, filename, downloaded, total, smoothed_bps as u64);
            last_emit = Instant::now();
            last_emit_bytes = downloaded;
        }
    }

    out.flush().map_err(|e| format!("flush {partial:?}: {e}"))?;
    drop(out);

    if total > 0 && downloaded != total {
        return Err(format!(
            "incomplete: got {downloaded} / {total} bytes for {filename}"
        ));
    }

    fs::rename(&partial, &dest).map_err(|e| format!("rename {partial:?} → {dest:?}: {e}"))?;
    eprintln!("[lumen]   ✓ {filename} ({downloaded} bytes)");
    Ok(())
}

// ---------------------------------------------------------------------------
// Installed-models check
// ---------------------------------------------------------------------------

fn is_model_installed(root: &std::path::Path, name: &str) -> bool {
    // Only count models that were fully written by this downloader (the
    // .complete marker is written only after the GGML binary is validated).
    // The old CT2 HuggingFace-cache layout is no longer recognised — those
    // files cannot be used by whisper-rs.
    root.join(name).join(".complete").is_file()
        && ggml_filename(name)
            .map(|f| root.join(name).join(f).is_file())
            .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Emit helpers
// ---------------------------------------------------------------------------

fn emit_progress(
    app: &tauri::AppHandle,
    model: &str,
    file: &str,
    downloaded: u64,
    total: u64,
    bytes_per_sec: u64,
) {
    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            model: model.to_string(),
            file: file.to_string(),
            downloaded,
            total,
            bytes_per_sec,
            state: ProgressState::Downloading,
        },
    );
}

fn emit_terminal(app: &tauri::AppHandle, model: &str, state: ProgressState) {
    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            model: model.to_string(),
            file: String::new(),
            downloaded: 0,
            total: 0,
            bytes_per_sec: 0,
            state,
        },
    );
}
