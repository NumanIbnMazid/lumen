//! In-process ASR via whisper-rs (brief 0007).
//!
//! Replaces the HTTP-to-sidecar `/transcribe` call with direct Metal-accelerated
//! whisper.cpp inference. The sidecar is still used for diarization + summarization.
//!
//! ## Model path convention
//! GGML files live at `<LUMEN_MODEL_DIR>/<name>/ggml-<name>-<quant>.bin`.
//! The downloader (brief 0007 task 5) writes them there. If the GGML file is
//! absent, `transcribe()` returns an error — the caller should surface this to
//! the UI (wizard/lock).
//!
//! ## Thread safety
//! `WhisperContext` is `Send + Sync` (read-only after load). `WhisperState` is
//! created fresh per `transcribe()` call so inference does not need external
//! locking. The model cache is guarded by a `Mutex<HashMap>`.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Segment {
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
    pub language: String,
}

// ---------------------------------------------------------------------------
// Backend
// ---------------------------------------------------------------------------

pub struct WhisperBackend {
    cache: Mutex<HashMap<String, Arc<WhisperContext>>>,
}

impl WhisperBackend {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Transcribe `samples` (i16 mono at `native_rate` Hz) using the named model.
    ///
    /// Resamples to 16 kHz internally. Returns an empty `Vec` for silent/noise
    /// chunks (VAD is implicit — whisper skips segments below its confidence
    /// threshold). Returns `Err` if the model file is not on disk yet.
    pub fn transcribe(
        &self,
        samples: &[i16],
        native_rate: u32,
        language: Option<&str>,
        model_name: &str,
    ) -> Result<Vec<Segment>, String> {
        let ctx = self.get_or_load(model_name)?;
        let mut state = ctx.create_state().map_err(|e| e.to_string())?;

        let pcm = resample_to_16k(samples, native_rate);

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(language);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // Each /transcribe call is an independent 1.5 s chunk — don't let a
        // wrong word in one chunk prime the next (mirrors condition_on_previous_text=False
        // in the Python sidecar).
        params.set_no_context(true);

        state.full(params, &pcm).map_err(|e| e.to_string())?;

        let lang_id = state.full_lang_id_from_state();
        let detected = whisper_rs::get_lang_str(lang_id).unwrap_or("en").to_string();

        let n = state.full_n_segments();
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let Some(seg) = state.get_segment(i) else {
                continue;
            };
            let text = seg.to_string().trim().to_string();
            if text.is_empty() {
                continue;
            }
            out.push(Segment {
                text,
                // whisper.cpp timestamps are in centiseconds (hundredths of a second).
                start_s: seg.start_timestamp() as f64 / 100.0,
                end_s: seg.end_timestamp() as f64 / 100.0,
                language: detected.clone(),
            });
        }
        Ok(out)
    }

    fn get_or_load(&self, name: &str) -> Result<Arc<WhisperContext>, String> {
        let mut cache = self.cache.lock().unwrap();
        if let Some(ctx) = cache.get(name) {
            return Ok(Arc::clone(ctx));
        }
        let path = ggml_model_path(name).ok_or_else(|| {
            format!(
                "Whisper model '{name}' not downloaded. \
                 Open Settings → Whisper Model and click Download."
            )
        })?;
        eprintln!(
            "[lumen] loading whisper-rs model '{}' from {} …",
            name,
            path.display()
        );
        let mut ctx_params = WhisperContextParameters::default();
        ctx_params.use_gpu(true);
        let path_str = path
            .to_str()
            .ok_or_else(|| format!("model path for '{name}' is not valid UTF-8"))?;
        let ctx = WhisperContext::new_with_params(path_str, ctx_params)
            .map_err(|e| format!("failed to load model '{name}': {e}"))?;
        eprintln!("[lumen] whisper-rs model '{name}' ready.");
        let arc = Arc::new(ctx);
        cache.insert(name.to_string(), Arc::clone(&arc));
        Ok(arc)
    }
}

// ---------------------------------------------------------------------------
// GGML model path resolver
// ---------------------------------------------------------------------------

/// Maps a short model name to its quantized GGML filename.
/// Naming verified against `ggerganov/whisper.cpp` on HuggingFace (2025-05):
/// tiny/base/small use q5_1; medium/large-v3 use q5_0.
pub fn ggml_filename(name: &str) -> Option<&'static str> {
    match name {
        "tiny" => Some("ggml-tiny-q5_1.bin"),
        "base" => Some("ggml-base-q5_1.bin"),
        "small" => Some("ggml-small-q5_1.bin"),
        "medium" => Some("ggml-medium-q5_0.bin"),
        "large-v3" => Some("ggml-large-v3-q5_0.bin"),
        _ => None,
    }
}

/// Returns the on-disk path if the GGML binary exists, `None` otherwise.
pub fn ggml_model_path(name: &str) -> Option<PathBuf> {
    let filename = ggml_filename(name)?;
    let model_dir = if let Ok(p) = std::env::var("LUMEN_MODEL_DIR") {
        PathBuf::from(p)
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(".lumen").join("models")
    };
    let path = model_dir.join(name).join(filename);
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Resampling
// ---------------------------------------------------------------------------

/// Resample mono i16 samples from `native_rate` Hz to 16 000 Hz (f32 output).
///
/// Uses linear interpolation — sufficient for voice at 16 kHz (human speech
/// content above 8 kHz is minimal; Whisper's acoustic model is not sensitive
/// to high-frequency aliasing in this range). Can be upgraded to a sinc
/// resampler if quality regressions are observed.
pub fn resample_to_16k(samples: &[i16], native_rate: u32) -> Vec<f32> {
    const TARGET: u32 = 16_000;
    let as_f32 = |s: i16| s as f32 / 32_768.0;

    if native_rate == TARGET {
        return samples.iter().map(|&s| as_f32(s)).collect();
    }

    let out_len = (samples.len() as f64 * TARGET as f64 / native_rate as f64).ceil() as usize;
    let mut out = Vec::with_capacity(out_len);
    let step = native_rate as f64 / TARGET as f64;
    let mut pos = 0.0_f64;
    let n = samples.len();

    while pos < (n - 1) as f64 {
        let i = pos as usize;
        let frac = (pos - i as f64) as f32;
        let a = as_f32(samples[i]);
        let b = as_f32(samples[i + 1]);
        out.push(a + frac * (b - a));
        pos += step;
    }
    out
}

// ---------------------------------------------------------------------------
// IPC helpers — surface device info to the React settings panel
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrInfo {
    /// "metal" | "cpu" | "cuda" — whichever backend whisper-rs selected.
    pub backend: String,
    /// true if a GGML file exists on disk for the given model name.
    pub model_ready: bool,
}

#[tauri::command]
pub fn get_asr_info(model: String) -> AsrInfo {
    AsrInfo {
        // Our Cargo.toml enables the `metal` feature for whisper-rs only on
        // macOS, so the target_os check is the reliable backend indicator.
        backend: if cfg!(target_os = "macos") {
            "metal".to_string()
        } else {
            "cpu".to_string()
        },
        model_ready: ggml_model_path(&model).is_some(),
    }
}
