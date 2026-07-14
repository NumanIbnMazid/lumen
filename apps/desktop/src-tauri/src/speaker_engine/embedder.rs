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

use super::fbank::{apply_cmn, FbankComputer, NUM_BINS};

/// Where the model lives on disk.
pub const EMBEDDING_MODEL_FILE: &str = "speaker-embedding-wespeaker-resnet34-lm.onnx";
/// Public, token-free download source (sherpa-onnx model zoo release).
pub const EMBEDDING_MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx";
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
    if bytes.len() < 1_000_000 {
        return Err(format!(
            "model download suspiciously small ({} bytes) — refusing to install",
            bytes.len()
        ));
    }
    let part = path.with_extension("onnx.part");
    std::fs::write(&part, &bytes).map_err(|e| format!("write model: {e}"))?;
    std::fs::rename(&part, &path).map_err(|e| format!("install model: {e}"))?;
    log::info!(
        "[speaker-embedder] embedding model installed ({} MB)",
        bytes.len() / (1024 * 1024)
    );
    Ok(path)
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
/// Intra-op threads per ORT session. Two sessions exist (embedder +
/// segmentation), so this is a per-session budget, not a machine-wide one.
const DEFAULT_ONNX_INTRA_THREADS: usize = 2;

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
    // Bound ORT's CPU footprint (LUM-0107). By default ORT sizes its intra-op
    // pool to every physical core AND spin-waits on it (`allow_spinning=1`), so
    // two sessions (embedder + segmentation) can peg the machine between jobs.
    // That starves anything else on the box — notably a co-located `apps/api`
    // relay, whose `setTimeout`-driven Soniox pump then fires late and stalls
    // the audio uplink, which is the suspected TRIGGER of the caption-lag
    // incident (the 42s plateau itself was the relay's pump policy).
    //
    // This costs us essentially nothing: the repo's own RTF benchmark measures
    // segmentation+embedding at ~0.02x realtime, i.e. ~50x headroom, so 2
    // intra-op threads still finish a job in a small fraction of its audio
    // duration. Serial inter-op (1) because we run one graph at a time.
    // Override with `LUMEN_ONNX_INTRA_THREADS` if a slow device needs more.
    let intra_threads = std::env::var("LUMEN_ONNX_INTRA_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_ONNX_INTRA_THREADS);
    let builder = builder
        .with_intra_threads(intra_threads)
        .map_err(|e| format!("ort intra threads: {e}"))?
        .with_inter_threads(1)
        .map_err(|e| format!("ort inter threads: {e}"))?
        // Spinning keeps worker threads hot on the CPU between runs. We infer
        // at 0.02x realtime, so the pool is idle almost all the time — spinning
        // buys us nothing and burns the cores other processes need.
        .with_intra_op_spinning(false)
        .map_err(|e| format!("ort intra spinning: {e}"))?
        .with_inter_op_spinning(false)
        .map_err(|e| format!("ort inter spinning: {e}"))?;
    log::info!("[onnx] cpu budget: intra_threads={intra_threads}, inter_threads=1, spinning=off");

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
        // Silence gate: RMS below -55 dBFS carries no voice.
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        if rms < 0.0018 {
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
