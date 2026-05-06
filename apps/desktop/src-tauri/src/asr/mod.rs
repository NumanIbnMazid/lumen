//! ASR (Automatic Speech Recognition) backends (briefs 0007, 0008).
//!
//! Two backends share a common `TranscriptionBackend` trait:
//! - `WhisperBackend` — in-process Metal-accelerated whisper-rs inference (default).
//! - `VoxtralBackend` — Mistral AI Voxtral cloud API (optional, requires API key).
//!
//! ## Model path convention (Whisper only)
//! GGML files live at `<LUMEN_MODEL_DIR>/<name>/ggml-<name>-<quant>.bin`.
//!
//! ## Thread safety
//! Both backends are `Send + Sync`. `WhisperContext` is read-only after load;
//! `WhisperState` is created fresh per call. `VoxtralBackend` reuses a single
//! `reqwest::blocking::Client` (connection-pool keeps TLS sessions alive).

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
// Backend trait
// ---------------------------------------------------------------------------

pub trait TranscriptionBackend: Send + Sync {
    /// Transcribe `samples` (i16 mono at `native_rate` Hz).
    ///
    /// Returns an empty `Vec` for silent/below-threshold chunks.
    /// Returns `Err` on unrecoverable failures (model missing, API error, etc.).
    fn transcribe(
        &self,
        samples: &[i16],
        native_rate: u32,
        language: Option<&str>,
        model_name: &str,
    ) -> Result<Vec<Segment>, String>;
}

// ---------------------------------------------------------------------------
// WhisperBackend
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

impl TranscriptionBackend for WhisperBackend {
    fn transcribe(
        &self,
        samples: &[i16],
        native_rate: u32,
        language: Option<&str>,
        model_name: &str,
    ) -> Result<Vec<Segment>, String> {
        if is_silent(samples) {
            return Ok(vec![]);
        }
        let ctx = self.get_or_load(model_name)?;
        let mut state = ctx.create_state().map_err(|e| e.to_string())?;

        let pcm = resample_to_16k(samples, native_rate);

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(language);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // Each call is an independent 1.5 s chunk — don't let a wrong word in
        // one chunk prime the next (mirrors condition_on_previous_text=False).
        params.set_no_context(true);

        state.full(params, &pcm).map_err(|e| e.to_string())?;

        let lang_id = state.full_lang_id_from_state();
        let detected = whisper_rs::get_lang_str(lang_id)
            .unwrap_or("en")
            .to_string();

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
                // whisper.cpp timestamps are in centiseconds.
                start_s: seg.start_timestamp() as f64 / 100.0,
                end_s: seg.end_timestamp() as f64 / 100.0,
                language: detected.clone(),
            });
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// VoxtralBackend
// ---------------------------------------------------------------------------

pub struct VoxtralBackend {
    api_key: String,
    client: Arc<reqwest::blocking::Client>,
}

impl VoxtralBackend {
    pub fn new(api_key: String) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_default();
        Self {
            api_key,
            client: Arc::new(client),
        }
    }
}

impl TranscriptionBackend for VoxtralBackend {
    fn transcribe(
        &self,
        samples: &[i16],
        native_rate: u32,
        language: Option<&str>,
        _model_name: &str,
    ) -> Result<Vec<Segment>, String> {
        if is_silent(samples) {
            return Ok(vec![]);
        }

        let chunk_dur_s = samples.len() as f64 / native_rate as f64;

        let pcm = resample_to_16k(samples, native_rate);
        let wav = pcm_f32_to_wav(&pcm);

        let part = reqwest::blocking::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|e| e.to_string())?;

        let mut form = reqwest::blocking::multipart::Form::new()
            .text("model", "voxtral-mini-latest")
            .part("file", part);

        if let Some(lang) = language {
            if lang != "auto" {
                form = form.text("language", lang.to_string());
            }
        }

        let resp = self
            .client
            .post("https://api.mistral.ai/v1/audio/transcriptions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .multipart(form)
            .send()
            .map_err(|e| format!("[lumen] Voxtral request failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            return Err(format!("[lumen] Voxtral API error {status}: {body}"));
        }

        let json: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
        let text = json["text"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() {
            return Ok(vec![]);
        }
        // Voxtral often returns "language": null. Prefer the API value when
        // present, then fall back to whatever the caller passed, then "en".
        let detected_lang = json["language"]
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| language.unwrap_or("en").to_string());

        // Use API segments when non-empty; Voxtral often returns "segments":[]
        // with the full transcript in the top-level "text" field.
        let api_segs = json["segments"].as_array().filter(|s| !s.is_empty());
        if let Some(segs_raw) = api_segs {
            let segs = segs_raw
                .iter()
                .filter_map(|seg| {
                    let t = seg["text"].as_str()?.trim().to_string();
                    if t.is_empty() {
                        return None;
                    }
                    Some(Segment {
                        text: t,
                        start_s: seg["start"].as_f64().unwrap_or(0.0),
                        end_s: seg["end"].as_f64().unwrap_or(chunk_dur_s),
                        language: detected_lang.clone(),
                    })
                })
                .collect();
            Ok(segs)
        } else {
            Ok(vec![Segment {
                text,
                start_s: 0.0,
                end_s: chunk_dur_s,
                language: detected_lang,
            }])
        }
    }
}

// ---------------------------------------------------------------------------
// Silence detection
// ---------------------------------------------------------------------------

/// Returns true when the chunk is below the ambient-noise floor.
/// Threshold is 1.5 % of full scale (RMS < ~492 out of 32 768).
/// Silent chunks skip both local inference and cloud API calls.
fn is_silent(samples: &[i16]) -> bool {
    if samples.is_empty() {
        return true;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    let rms = (sum_sq / samples.len() as f64).sqrt();
    rms < 32_768.0 * 0.015
}

// ---------------------------------------------------------------------------
// WAV helper (Voxtral upload)
// ---------------------------------------------------------------------------

/// Encode f32 PCM (16 kHz mono) as a minimal WAV byte blob.
fn pcm_f32_to_wav(samples: &[f32]) -> Vec<u8> {
    let pcm_i16: Vec<i16> = samples
        .iter()
        .map(|&s| (s * 32767.0).clamp(-32768.0, 32767.0) as i16)
        .collect();
    let data_bytes = (pcm_i16.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&16_000u32.to_le_bytes()); // sample rate
    wav.extend_from_slice(&32_000u32.to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm_i16 {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

// ---------------------------------------------------------------------------
// GGML model path resolver (Whisper only)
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
/// Uses linear interpolation — sufficient for voice at 16 kHz.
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
// IPC helpers — surface ASR info to the React settings panel
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrInfo {
    /// "metal" | "cpu" — whichever backend whisper-rs selected.
    pub backend: String,
    /// true if a GGML file exists on disk for the given model name.
    pub model_ready: bool,
}

#[tauri::command]
pub fn get_asr_info(model: String) -> AsrInfo {
    AsrInfo {
        backend: if cfg!(target_os = "macos") {
            "metal".to_string()
        } else {
            "cpu".to_string()
        },
        model_ready: ggml_model_path(&model).is_some(),
    }
}
