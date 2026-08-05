//! Local acoustic speaker-embedding model (LUM-0055).
//!
//! Turns a speech turn (16 kHz mono f32 PCM) into a fixed-length,
//! L2-normalized voice embedding using an ONNX speaker-verification model
//! executed by `ort` (ONNX Runtime). This embedding space is the CANONICAL
//! speaker identity for Lumen — vendor diarization labels are ephemeral
//! session hints only, never identity (owner directive, LUM-0055).
//!
//! Model: WeSpeaker `voxceleb_resnet34_LM` speaker-verification export (256-d)
//! published by the sherpa-onnx project (CC-BY-4.0), chosen by the LUM-0056 DER
//! bakeoff (`docs/audits/speaker-diarization-der-findings-2026-07-10.md`): it
//! gave the best cluster PURITY per compute among commercially-usable models
//! (avg B-cubed F1 0.934 vs CAM++ zh-en 0.896; Bengali 1.000), is trained on
//! VoxCeleb2 (145 nationalities → far better multilingual than CAM++'s
//! Mandarin+English), small (~25 MB), fast, and needs NO HuggingFace token — a
//! plain GitHub release download. It uses the SAME 80-mel kaldi fbank front end
//! ([`super::fbank`]) as the previous CAM++ model, so only the file/URL/dim/tag
//! change. Swapping models later means replacing the file + bumping
//! `EMBEDDING_MODEL_TAG` (old embeddings are invalidated by tag mismatch, never
//! silently cross-compared).
//!
//! All inference is on-device; embeddings never leave the machine
//! un-encrypted (cross-device sync is LUM-0057, E2E-encrypted).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ort::session::Session;
use ort::value::Tensor;
use sha2::{Digest, Sha256};

use super::fbank::{apply_cmn, FbankComputer, NUM_BINS};

/// Where the model lives on disk.
pub const EMBEDDING_MODEL_FILE: &str = "speaker-embedding-wespeaker-resnet34-lm.onnx";
/// Public, token-free download source (sherpa-onnx model zoo release).
pub const EMBEDDING_MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx";
pub const EMBEDDING_MODEL_SHA256: &str =
    "e9848563da86f263117134dfd7ad63c92355b37de492b55e325400c9d9c39012";
/// Persisted next to every stored embedding; embeddings with a different tag
/// are never cosine-compared (one canonical space — LUM-0055 acceptance).
/// Bumped from `campplus-zh-en-advanced-v1` (LUM-0067) — old 192-d centroids
/// are invalidated and re-derived on next session.
pub const EMBEDDING_MODEL_TAG: &str = "wespeaker-resnet34-lm-v1";
/// Expected embedding dimension for the WeSpeaker ResNet34-LM export.
pub const EMBEDDING_DIM: usize = 256;

/// Shortest turn worth embedding, in samples @ 16 kHz (1.2 s) — sub-second turns
/// ("yeah", "mm") carry too little speaker information and pollute centroids.
/// (LUM-0091 iter59: measured 0.8 s and it REGRESSED both short-turn DER
/// 0.800→0.723 AND normal-turn der-real 1.000→0.919 — the 1.2 s floor is
/// correctly calibrated; do not lower it.)
pub const MIN_EMBED_SAMPLES: usize = 19_200;
/// Longest slice fed to the model (12 s @ 16 kHz) — longer turns are
/// truncated from the front; CAM++ accuracy saturates well before this.
pub const MAX_EMBED_SAMPLES: usize = 192_000;

/// Silence gate for [`SpeakerEmbedder::embed_turn_16k`] (≈ -55 dBFS): a turn
/// whose RMS is below this carries no voice and yields no embedding.
///
/// In the `[-1, 1]` sample scale [`crate::audio::resample_to_16k`] produces
/// (`i16 / 32_768`), so a level in i16 counts converts the same way.
///
/// Named rather than inline because it decides which audio can reach the
/// acoustic engine *at all*: below this floor no embedding exists, so the
/// engine cannot originate a speaker whatever it does downstream. Any harness
/// that claims to gate that behaviour has to place its input above this number,
/// and [`crate::transcription::live_vendor_conditions`] asserts exactly that
/// against this constant.
pub const EMBED_SILENCE_FLOOR_RMS: f32 = 0.0018;

/// `~/.lumen/models/<EMBEDDING_MODEL_FILE>`
pub fn embedding_model_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".lumen").join("models").join(EMBEDDING_MODEL_FILE))
}

/// Download the model if it is not on disk yet (blocking; call from a worker
/// thread). Atomic: downloads to a `.part` file, verifies non-trivial size,
/// then renames into place.
pub fn ensure_embedding_model_available() -> Result<PathBuf, String> {
    let path = embedding_model_path().ok_or_else(|| "no home directory".to_string())?;
    if path.is_file() {
        let bytes = std::fs::read(&path).map_err(|e| format!("read cached model: {e}"))?;
        verify_embedding_model(&bytes)?;
        return Ok(path);
    }
    let dir = path
        .parent()
        .ok_or_else(|| "model path has no parent".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create models dir: {e}"))?;
    log::info!("[speaker-embedder] downloading embedding model ({EMBEDDING_MODEL_URL})");
    let resp = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| format!("http client: {e}"))?
        .get(EMBEDDING_MODEL_URL)
        .send()
        .map_err(|e| format!("model download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("model download failed: {e}"))?;
    let bytes = resp
        .bytes()
        .map_err(|e| format!("model download read: {e}"))?;
    verify_embedding_model(&bytes)?;
    let part = path.with_extension("onnx.part");
    std::fs::write(&part, &bytes).map_err(|e| format!("write model: {e}"))?;
    std::fs::rename(&part, &path).map_err(|e| format!("install model: {e}"))?;
    log::info!(
        "[speaker-embedder] embedding model installed ({} MB)",
        bytes.len() / (1024 * 1024)
    );
    Ok(path)
}

fn verify_embedding_model(bytes: &[u8]) -> Result<(), String> {
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != EMBEDDING_MODEL_SHA256 {
        return Err("embedding model checksum mismatch — refusing to load".to_string());
    }
    Ok(())
}

/// ONNX speaker-embedding model + fbank front end. `Session::run` needs
/// `&mut`, so the session sits behind a `Mutex`; turns are embedded one at a
/// time on the embedding worker thread anyway.
pub struct SpeakerEmbedder {
    session: Mutex<Session>,
    fbank: FbankComputer,
}

/// Build + commit an ORT session, selecting the execution provider from
/// `LUMEN_ONNX_EP` (default: CPU). On macOS, `LUMEN_ONNX_EP=coreml` registers the
/// CoreML EP (Apple Neural Engine / GPU) to cut on-device inference latency
/// (LUM-0093 — the embedding worker on CPU can't keep real time, pushing live
/// speaker-ID behind). ORT falls back to CPU per-op for anything CoreML can't
/// run, so this never fails hard. Default stays CPU so the shipped numerical
/// behavior — and the calibrated 0.45 acoustic threshold — is unchanged until
/// CoreML is verified numerically equivalent via the real-audio identity harness.
pub(crate) fn load_onnx_session(model_path: &Path) -> Result<Session, String> {
    let builder = Session::builder().map_err(|e| format!("ort session builder: {e}"))?;
    let want_coreml = std::env::var("LUMEN_ONNX_EP")
        .map(|v| v.eq_ignore_ascii_case("coreml"))
        .unwrap_or(false);
    #[cfg(target_os = "macos")]
    let builder = if want_coreml {
        use ort::execution_providers::coreml::CoreMLExecutionProvider;
        log::info!("[onnx] execution provider: CoreML (LUMEN_ONNX_EP=coreml)");
        builder
            .with_execution_providers([CoreMLExecutionProvider::default().build()])
            .map_err(|e| format!("register CoreML execution provider: {e}"))?
    } else {
        builder
    };
    #[cfg(not(target_os = "macos"))]
    let builder = {
        if want_coreml {
            log::warn!("[onnx] LUMEN_ONNX_EP=coreml ignored — CoreML is macOS-only; using CPU");
        }
        builder
    };
    builder
        .commit_from_file(model_path)
        .map_err(|e| format!("load onnx model {}: {e}", model_path.display()))
}

impl SpeakerEmbedder {
    pub fn load(model_path: &Path) -> Result<Self, String> {
        let session = load_onnx_session(model_path)
            .map_err(|e| format!("load embedding model {}: {e}", model_path.display()))?;
        Ok(Self {
            session: Mutex::new(session),
            fbank: FbankComputer::new(),
        })
    }

    /// Embed one speech turn (16 kHz mono, samples in [-1, 1]).
    /// Returns an L2-normalized `EMBEDDING_DIM` vector, or `None` when the
    /// turn is too short / too quiet to carry a reliable voice signature.
    pub fn embed_turn_16k(&self, samples: &[f32]) -> Result<Option<Vec<f32>>, String> {
        if samples.len() < MIN_EMBED_SAMPLES {
            return Ok(None);
        }
        let samples = if samples.len() > MAX_EMBED_SAMPLES {
            &samples[samples.len() - MAX_EMBED_SAMPLES..]
        } else {
            samples
        };
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        if rms < EMBED_SILENCE_FLOOR_RMS {
            return Ok(None);
        }

        let mut feats = self.fbank.compute(samples);
        let frames = feats.len() / NUM_BINS;
        if frames < 25 {
            return Ok(None);
        }
        apply_cmn(&mut feats);

        let input = Tensor::from_array(([1usize, frames, NUM_BINS], feats))
            .map_err(|e| format!("build input tensor: {e}"))?;
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session
            .run(ort::inputs![input])
            .map_err(|e| format!("embedding inference: {e}"))?;
        let (_, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("read embedding output: {e}"))?;
        if data.is_empty() {
            return Err("embedding model returned an empty tensor".into());
        }
        // A model swap that changes the output dimension must fail loudly here,
        // not silently poison the voice library with vectors that can never be
        // cosine-compared against the stored 192-d centroids.
        if data.len() != EMBEDDING_DIM {
            return Err(format!(
                "embedding model returned {} dims, expected {EMBEDDING_DIM} — wrong model?",
                data.len()
            ));
        }
        let mut emb = data.to_vec();
        let norm = emb.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm <= 0.0 {
            return Ok(None);
        }
        for x in emb.iter_mut() {
            *x /= norm;
        }
        Ok(Some(emb))
    }
}
