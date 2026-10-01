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

/// The level floor in force: [`EMBED_SILENCE_FLOOR_RMS`].
#[cfg(not(test))]
fn silence_floor() -> f32 {
    EMBED_SILENCE_FLOOR_RMS
}

/// The level floor in force. A test build reads `LUMEN_EMBED_SILENCE_FLOOR`, so the replay legs
/// can measure another floor without a rebuild (LUM-0312).
#[cfg(test)]
fn silence_floor() -> f32 {
    static FLOOR: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *FLOOR.get_or_init(|| {
        std::env::var("LUMEN_EMBED_SILENCE_FLOOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(EMBED_SILENCE_FLOOR_RMS)
    })
}

/// Frame length, in samples @ 16 kHz, for [`has_speech_envelope`] (100 ms):
/// long enough that a frame's RMS is a stable estimate, short enough to
/// resolve the syllable-scale loudness changes real speech has.
const SPEECH_ENVELOPE_FRAME_SAMPLES: usize = 1_600;

/// Second half of "is anyone speaking here" (LUM-0235), for a turn that
/// already cleared [`EMBED_SILENCE_FLOOR_RMS`] on level alone.
///
/// 30 s of uniform LCG dither at -49.4 dBFS — the level
/// [`crate::transcription::live_vendor_conditions`]'s near-silence leg
/// uses, chosen 5.5 dB *above* the floor above so a vendor's own VAD sees a
/// real signal — clears that floor and used to originate a speaker cluster
/// on its very first turn: an empty room with the mic on, minting a
/// participant nobody spoke as. pyannote's own segmenter correctly marks
/// zero speech frames in that same dither (verified in
/// `degenerate_audio.rs`), so the model upstream is not the false
/// positive; production still embedded it because nothing downstream of
/// the level check ever asked whether the *shape* of the loudness over
/// time looks like speech.
///
/// [`has_speech_envelope`] asks exactly that: real speech alternates
/// vowels, consonants, and inter-word gaps, so its per-frame RMS swings
/// well above its own mean; stationary dither (or a tone, or hum) does
/// not. The measure is the envelope's coefficient of variation — stddev of
/// per-frame RMS over mean — which is scale-invariant, so turning a real
/// voice down does not move this number the way it moves plain RMS.
///
/// Measured, not guessed. `degenerate_audio.rs`'s regression tests pin the
/// exact 12 s window `embed_turn_16k` truncates to, plus seven 1.2 s
/// windows spread across the full 30 s buffer, all below this bar.
/// Calibrating the margin went further: at the 100 ms frame length above,
/// across the pinned windows, 100 more 1.2 s windows spanning the same
/// buffer, 500 independently-seeded 1.2 s draws, and 30 independently-
/// seeded 12 s draws of the same generator, the dither's CV never
/// exceeded 0.017. 21 real-speech sources —
/// `spikes/whisper_rs_metal/jfk.wav` plus all 20 registered LibriSpeech
/// readers (`fixtures/audio/librispeech/`) — sliced at both the 1.2 s
/// embedding floor and out to the 12 s ceiling, at gains from 1.0 down to
/// 0.1 (so a quiet-but-real voice is on the record, not only a
/// full-volume one), never measured below 0.57 (also pinned as a
/// regression test). [`MIN_SPEECH_ENVELOPE_CV`] sits at roughly 9x the
/// measured dither ceiling and roughly 4x below the measured real-speech
/// floor — margin on both sides, not a line drawn through the middle of
/// overlapping data, because the two distributions did not overlap.
///
/// Matching an existing voice is untouched: this only gates
/// [`SpeakerEmbedder::embed_turn_16k`], which every acoustic path —
/// origination and recognition alike — reads its evidence from. Nothing
/// downstream ever sees a degenerate window at all, so there is no
/// separate "recognise but do not originate" door to build for it (the
/// asymmetry LUM-0192 uses for a padded turn is a different situation: that
/// audio is undisputedly real speech, just not all of it this turn's own).
pub const MIN_SPEECH_ENVELOPE_CV: f32 = 0.15;

/// True when `samples` carries the loudness variation real speech has —
/// see [`MIN_SPEECH_ENVELOPE_CV`]. Only meaningful for audio that already
/// cleared [`EMBED_SILENCE_FLOOR_RMS`]; this is not a second silence check,
/// it is a shape check.
///
/// `pub(crate)` so `degenerate_audio.rs` can assert this directly against
/// synthetic dither and the committed speech fixtures without needing the
/// on-disk ONNX models — those tests run in every default `cargo test`,
/// not only `--ignored`.
pub(crate) fn has_speech_envelope(samples: &[f32]) -> bool {
    let frames: Vec<f32> = samples
        .chunks(SPEECH_ENVELOPE_FRAME_SAMPLES)
        .filter(|c| c.len() == SPEECH_ENVELOPE_FRAME_SAMPLES)
        .map(|frame| (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt())
        .collect();
    if frames.len() < 2 {
        // Too few frames to measure a shape at all. `embed_turn_16k` never
        // reaches here below `MIN_EMBED_SAMPLES` (19_200, i.e. 12 whole
        // frames), so this is unreached in production; a direct test
        // calling this with a shorter slice gets the level/length gates'
        // verdict, not a manufactured second opinion from too few samples.
        return true;
    }
    let mean = frames.iter().sum::<f32>() / frames.len() as f32;
    let variance = frames.iter().map(|f| (f - mean).powi(2)).sum::<f32>() / frames.len() as f32;
    (variance.sqrt() / mean) >= MIN_SPEECH_ENVELOPE_CV
}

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
        self.embed_samples_16k(samples, MIN_EMBED_SAMPLES)
    }

    /// [`Self::embed_turn_16k`] with the length floor supplied by the caller.
    ///
    /// The 1.2 s default exists to stop a lone short vector originating a
    /// phantom participant in the *online* path, where a new observation may
    /// have to found a speaker. A caller that structurally cannot originate
    /// from short audio does not need that protection and pays real accuracy
    /// for it: `row_attribution` refuses to let a short row found a cluster at
    /// all, and on the `dominant-live` fixture the ten rows under the floor are
    /// refused for length alone and every one is identified correctly once
    /// embedded (LUM-0286).
    ///
    /// Every other guard is unchanged — level floor, speech envelope, the
    /// 25-frame model minimum, CMN, L2 — so this widens *what may be asked*,
    /// never *what counts as an answer*.
    pub fn embed_samples_16k(
        &self,
        samples: &[f32],
        min_samples: usize,
    ) -> Result<Option<Vec<f32>>, String> {
        self.embed_samples_16k_at(samples, min_samples, silence_floor())
    }

    /// [`Self::embed_samples_16k`] with the level floor supplied by the caller. Only row
    /// attribution's quiet rows use a lower one, and only to be recognised into a group the
    /// meeting has already established (LUM-0312); every other guard is unchanged.
    pub fn embed_samples_16k_at(
        &self,
        samples: &[f32],
        min_samples: usize,
        level_floor: f32,
    ) -> Result<Option<Vec<f32>>, String> {
        if samples.len() < min_samples {
            return Ok(None);
        }
        let samples = if samples.len() > MAX_EMBED_SAMPLES {
            &samples[samples.len() - MAX_EMBED_SAMPLES..]
        } else {
            samples
        };
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        if rms < level_floor {
            return Ok(None);
        }
        // LUM-0235: above the level floor is not the same claim as "someone
        // spoke" — see `has_speech_envelope`.
        if !has_speech_envelope(samples) {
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
