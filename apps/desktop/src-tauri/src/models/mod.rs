//! Whisper-model download manager.
//!
//! Streams faster-whisper model files from HuggingFace
//! (`Systran/faster-whisper-<size>`) directly into `<LUMEN_MODEL_DIR>/<size>/`,
//! which the sidecar's [`_resolve_model_path`](../../sidecar/lumen_ai/api/transcribe.py)
//! checks before falling back to the HuggingFace cache. Emits a
//! `model-download-progress` Tauri event every ~250 ms so the React first-run
//! wizard can render a real progress bar.
//!
//! HTTP `Range` resume: if a target file already exists at a smaller size than
//! the server reports, we issue `Range: bytes=<existing>-` and append. This
//! turns a flaky 1.5 GB download from a "start over" into a "resume from where
//! you stopped".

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

/// Files the sidecar needs to load a faster-whisper model from a local
/// directory. `tokenizer.json` is the modern HF tokenizer; `vocabulary.txt`
/// covers older repos. We download whichever the repo has and skip 404s on
/// the ones it doesn't.
const REQUIRED_FILES: &[&str] = &[
    "config.json",
    "model.bin",
    "preprocessor_config.json",
    "tokenizer.json",
];
const OPTIONAL_FILES: &[&str] = &["vocabulary.txt", "vocabulary.json"];

/// Whisper model sizes the user can pick. Names match the short faster-whisper
/// identifiers and the suffix on `Systran/faster-whisper-<name>`.
const SUPPORTED_MODELS: &[&str] =
    &["tiny", "base", "small", "medium", "large-v3"];

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub model: String,
    pub file: String,
    pub downloaded: u64,
    pub total: u64,
    /// EMA-smoothed throughput, in bytes/sec, of the active stream.
    /// Zero on the immediate-feedback / terminal events.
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

/// Cancel flag — `cancel_whisper_download` flips this and the read loop in
/// `download_file` notices it. Reset at the start of every `run_download` so
/// a stale cancel from a previous invocation doesn't kill the next one.
static CANCEL_FLAG: AtomicBool = AtomicBool::new(false);

fn models_root() -> PathBuf {
    if let Ok(p) = std::env::var("LUMEN_MODEL_DIR") {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".lumen").join("models")
}

fn hf_url(model: &str, file: &str) -> String {
    format!("https://huggingface.co/Systran/faster-whisper-{model}/resolve/main/{file}")
}

/// Concurrent-download guard: one Whisper model at a time. Two parallel
/// downloads of `large-v3` would consume 6 GB and saturate the home connection
/// — the wizard already serializes via UI, but enforcing it here avoids
/// surprises for any future caller.
static DOWNLOAD_LOCK: Mutex<()> = Mutex::new(());

#[tauri::command]
pub fn download_whisper_model(
    app: tauri::AppHandle,
    name: String,
) -> Result<(), String> {
    if !SUPPORTED_MODELS.contains(&name.as_str()) {
        return Err(format!("unsupported model '{name}'"));
    }
    // Don't block the IPC dispatcher — kick off the actual work on a fresh
    // thread and return immediately. The React side drives its UI off the
    // `model-download-progress` events; the final `Complete` / `Error` event
    // tells it when we're done. This was the root cause of the spinning
    // beachball: a sync command holding the worker for many seconds while
    // huggingface's CDN handshakes.
    if DOWNLOAD_LOCK.try_lock().is_err() {
        return Err("a download is already in progress".to_string());
    }

    let app_clone = app.clone();
    std::thread::spawn(move || {
        run_download(app_clone, name);
    });
    Ok(())
}

fn run_download(app: tauri::AppHandle, name: String) {
    // Re-acquire the lock for the duration of the actual work.
    let _guard = match DOWNLOAD_LOCK.lock() {
        Ok(g) => g,
        Err(_) => {
            emit_error(&app, &name, "download lock poisoned");
            return;
        }
    };
    CANCEL_FLAG.store(false, Ordering::SeqCst);

    eprintln!("[lumen] download start: {name}");

    let dest_dir = models_root().join(&name);
    if let Err(e) = fs::create_dir_all(&dest_dir) {
        emit_error(&app, &name, &format!("mkdir {dest_dir:?}: {e}"));
        return;
    }

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60 * 30))
        .connect_timeout(Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            emit_error(&app, &name, &e.to_string());
            return;
        }
    };

    let result = (|| -> Result<(), String> {
        for file in REQUIRED_FILES {
            download_file(&app, &client, &name, file, &dest_dir, /*required=*/ true)?;
        }
        for file in OPTIONAL_FILES {
            match download_file(&app, &client, &name, file, &dest_dir, /*required=*/ false) {
                Ok(true) => break,
                Ok(false) => {}
                Err(e) => return Err(e),
            }
        }
        fs::write(dest_dir.join(".complete"), "")
            .map_err(|e| format!("write .complete marker: {e}"))?;
        Ok(())
    })();

    match result {
        Err(e) if e == CANCELLED_MSG => {
            eprintln!("[lumen] download cancelled: {name}");
            let _ = app.emit(
                "model-download-progress",
                ModelDownloadProgress {
                    model: name.clone(),
                    file: String::new(),
                    downloaded: 0,
                    total: 0,
                    bytes_per_sec: 0,
                    state: ProgressState::Cancelled,
                },
            );
        }
        Err(e) => {
            eprintln!("[lumen] download FAILED ({name}): {e}");
            emit_error(&app, &name, &e);
        }
        Ok(()) => {
            eprintln!("[lumen] download done: {name}");
            let _ = app.emit(
                "model-download-progress",
                ModelDownloadProgress {
                    model: name.clone(),
                    file: String::new(),
                    downloaded: 0,
                    total: 0,
                    bytes_per_sec: 0,
                    state: ProgressState::Complete,
                },
            );
        }
    }
}

const CANCELLED_MSG: &str = "__cancelled__";

#[tauri::command]
pub fn cancel_whisper_download() {
    eprintln!("[lumen] cancel requested");
    CANCEL_FLAG.store(true, Ordering::SeqCst);
}

fn emit_error(app: &tauri::AppHandle, name: &str, _msg: &str) {
    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            model: name.to_string(),
            file: String::new(),
            downloaded: 0,
            total: 0,
            bytes_per_sec: 0,
            state: ProgressState::Error,
        },
    );
}

/// Downloads one file with HTTP `Range` resume + throttled progress events.
///
/// **Crash-safe**: writes to `<file>.partial` and renames to `<file>` only
/// after the byte count matches what the server promised. This is what stops
/// a dropped connection from leaving a truncated `model.bin` on disk.
///
/// Returns `Ok(true)` on success, `Ok(false)` if the file is missing on the
/// server (404) and `required` was false, `Err` for everything else.
fn download_file(
    app: &tauri::AppHandle,
    client: &reqwest::blocking::Client,
    model: &str,
    file: &str,
    dest_dir: &std::path::Path,
    required: bool,
) -> Result<bool, String> {
    let url = hf_url(model, file);
    let dest = dest_dir.join(file);
    let partial = dest_dir.join(format!("{file}.partial"));

    // If we already have a fully-downloaded final file, skip.
    if dest.is_file() {
        let existing = dest.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = app.emit(
            "model-download-progress",
            ModelDownloadProgress {
                model: model.to_string(),
                file: file.to_string(),
                downloaded: existing,
                total: existing,
                bytes_per_sec: 0,
                state: ProgressState::Downloading,
            },
        );
        return Ok(true);
    }

    // Immediate-feedback event: HEAD + GET-start can take 1–5 s on a slow
    // link. Emitting `total: 0` lets the UI render an indeterminate bar;
    // the next emit (after HEAD returns) supplies the real total.
    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            model: model.to_string(),
            file: file.to_string(),
            downloaded: 0,
            total: 0,
            bytes_per_sec: 0,
            state: ProgressState::Downloading,
        },
    );

    eprintln!("[lumen]   HEAD {url}");
    let head = client
        .head(&url)
        .send()
        .map_err(|e| format!("HEAD {url}: {e}"))?;
    eprintln!("[lumen]   HEAD ok status={}", head.status());

    if head.status().as_u16() == 404 {
        if required {
            return Err(format!("required file '{file}' missing on HuggingFace ({url})"));
        }
        return Ok(false);
    }
    if !head.status().is_success() {
        return Err(format!("HEAD {url} returned {}", head.status()));
    }

    // `Response::content_length()` returns the value from the *final* response
    // after redirects (HF redirects everything to a CDN), so it's the right
    // source of truth — not the manual header parse on the redirecting hop.
    let mut total = head.content_length().unwrap_or(0);

    // Resume into the .partial if one exists from a previous interrupted run.
    let partial_existing: u64 = partial.metadata().map(|m| m.len()).unwrap_or(0);
    let append = partial_existing > 0 && total > 0 && partial_existing < total;

    let mut req = client.get(&url);
    if append {
        req = req.header(reqwest::header::RANGE, format!("bytes={partial_existing}-"));
    }

    eprintln!("[lumen]   GET (range={}) total={}", append, total);
    let mut resp = req.send().map_err(|e| format!("GET {url}: {e}"))?;
    eprintln!("[lumen]   GET ok status={}", resp.status());
    if !resp.status().is_success() {
        return Err(format!("GET {url} returned {}", resp.status()));
    }

    // HEAD on HuggingFace's 307 redirect often returns the redirect body's
    // Content-Length (258 bytes), not the actual file size. Use the GET
    // response as the authoritative source when HEAD gave us nothing useful.
    if total == 0 {
        total = resp.content_length().unwrap_or(0);
        eprintln!("[lumen]   total from GET response: {total}");
    }

    // If we requested a Range but the server returned 200 (full body), the
    // partial is now stale — start over from byte 0.
    let resume_supported = append && resp.status().as_u16() == 206;
    let mut downloaded = if resume_supported { partial_existing } else { 0 };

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
        out.write_all(&buf[..n]).map_err(|e| format!("write {partial:?}: {e}"))?;
        downloaded += n as u64;
        let elapsed = last_emit.elapsed();
        if elapsed >= Duration::from_millis(250) {
            // EMA-smooth the bytes/sec rate over recent intervals — TCP
            // bursts otherwise produce jittery numbers in the UI.
            let dt = elapsed.as_secs_f64().max(0.001);
            let inst_bps = (downloaded - last_emit_bytes) as f64 / dt;
            smoothed_bps = if smoothed_bps == 0.0 {
                inst_bps
            } else {
                0.7 * smoothed_bps + 0.3 * inst_bps
            };
            let _ = app.emit(
                "model-download-progress",
                ModelDownloadProgress {
                    model: model.to_string(),
                    file: file.to_string(),
                    downloaded,
                    total,
                    bytes_per_sec: smoothed_bps as u64,
                    state: ProgressState::Downloading,
                },
            );
            last_emit = Instant::now();
            last_emit_bytes = downloaded;
        }
    }
    // Make sure the OS-level write cache is flushed *before* the rename so a
    // crash between rename and shutdown can't leave a zero-byte final file.
    out.flush().map_err(|e| format!("flush {partial:?}: {e}"))?;
    drop(out);

    // Validate the byte count. This is the bug that caused the CTranslate2
    // crash: previous code accepted a short read as success.
    if total > 0 && downloaded != total {
        return Err(format!(
            "incomplete download for {file}: got {downloaded} / {total} bytes"
        ));
    }

    fs::rename(&partial, &dest)
        .map_err(|e| format!("rename {partial:?} → {dest:?}: {e}"))?;
    eprintln!("[lumen]   ✓ {file} ({downloaded} bytes)");
    Ok(true)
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

fn is_model_installed(root: &std::path::Path, name: &str) -> bool {
    // Preferred: our new flat layout with the atomic .complete marker.
    if root.join(name).join(".complete").is_file() {
        return true;
    }
    // Backwards-compat: the HuggingFace-cache layout that faster-whisper
    // wrote into when the sidecar's earlier code triggered an on-demand
    // download. faster-whisper still loads these via `WhisperModel(name,
    // download_root=root)`, so they count as "installed".
    let hf_repo = root.join(format!("models--Systran--faster-whisper-{name}"));
    let snapshots = hf_repo.join("snapshots");
    let Ok(entries) = std::fs::read_dir(&snapshots) else {
        return false;
    };
    for entry in entries.flatten() {
        if entry.path().join("model.bin").is_file() {
            return true;
        }
    }
    false
}

#[tauri::command]
pub fn supported_whisper_models() -> Vec<String> {
    SUPPORTED_MODELS.iter().map(|s| s.to_string()).collect()
}
