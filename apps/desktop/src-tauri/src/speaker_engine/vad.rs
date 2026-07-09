//! Silero VAD v5 (ONNX) speech front-end (LUM-0056 leverage #3).
//!
//! Today the acoustic engine has NO voice-activity detection — it leans on the
//! vendor's turn boundaries, so on a label-less vendor (ElevenLabs) or a weak
//! one it has nothing clean to embed. This adds a real, vendor-independent
//! speech segmenter: Silero VAD v5 (MIT, ~2 MB ONNX) run through the same `ort`
//! runtime as the CAM++ embedder. Given 16 kHz mono PCM it returns
//! utterance-like `[start,end)` sample ranges, the natural unit to embed and
//! cluster — a strict upgrade over "trust the vendor stream / fixed windows".
//!
//! The model is a fixed-frame streaming graph: exactly 512 new samples (32 ms)
//! per call at 16 kHz, prepended with a rolling 64-sample context, plus a
//! carried `[2,1,128]` LSTM state. `speech_timestamps` drives it frame-by-frame
//! over a whole buffer and applies the reference `get_speech_timestamps`
//! hysteresis (onset 0.5 / offset 0.35, min-speech 250 ms, min-silence 100 ms,
//! 30 ms pad). Contract verified against snakers4/silero-vad utils_vad.py.

// Transitional: the offline eval harness (der_eval) is the first consumer; the
// live turn path is wired in a follow-up. Remove once that lands.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ort::session::Session;
use ort::value::Tensor;

/// Where the model lives on disk (next to the embedding model).
pub const SILERO_VAD_MODEL_FILE: &str = "silero_vad_v5.onnx";
/// Token-free source — the reference weights the Python wrapper + the mainstream
/// Rust crate drive (battle-tested contract). MIT-licensed weights.
pub const SILERO_VAD_MODEL_URL: &str =
    "https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx";
/// Bump to invalidate a cached model after a version change.
pub const SILERO_VAD_MODEL_TAG: &str = "silero-v5";

/// v5 @ 16 kHz: 512 new samples per frame (32 ms) …
const FRAME_SAMPLES: usize = 512;
/// … prepended with a rolling 64-sample context → the model input is 576 wide.
const CONTEXT_SAMPLES: usize = 64;
/// Combined LSTM state shape is `[2, 1, 128]`.
const STATE_LEN: usize = 2 * 1 * 128;
const SAMPLE_RATE: i64 = 16_000;

/// `~/.lumen/models/<SILERO_VAD_MODEL_FILE>`
pub fn vad_model_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".lumen").join("models").join(SILERO_VAD_MODEL_FILE))
}

/// Download the model if absent (blocking; call from a worker thread). Atomic:
/// downloads to `.part`, size-checks, renames into place. Mirrors the embedder.
pub fn ensure_vad_model_available() -> Result<PathBuf, String> {
    let path = vad_model_path().ok_or_else(|| "no home directory".to_string())?;
    if path.is_file() {
        return Ok(path);
    }
    let dir = path
        .parent()
        .ok_or_else(|| "model path has no parent".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create models dir: {e}"))?;
    log::info!("[silero-vad] downloading VAD model ({SILERO_VAD_MODEL_URL})");
    let resp = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("http client: {e}"))?
        .get(SILERO_VAD_MODEL_URL)
        .send()
        .map_err(|e| format!("vad model download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("vad model download failed: {e}"))?;
    let bytes = resp.bytes().map_err(|e| format!("vad model read: {e}"))?;
    if bytes.len() < 1_000_000 {
        return Err(format!(
            "vad model download suspiciously small ({} bytes) — refusing to install",
            bytes.len()
        ));
    }
    let part = path.with_extension("onnx.part");
    std::fs::write(&part, &bytes).map_err(|e| format!("write vad model: {e}"))?;
    std::fs::rename(&part, &path).map_err(|e| format!("install vad model: {e}"))?;
    log::info!(
        "[silero-vad] VAD model installed ({} KB)",
        bytes.len() / 1024
    );
    Ok(path)
}

/// Segment-extraction parameters (reference `get_speech_timestamps` defaults).
#[derive(Debug, Clone, Copy)]
pub struct SpeechOpts {
    pub threshold: f32,
    pub min_speech_ms: u32,
    pub min_silence_ms: u32,
    pub speech_pad_ms: u32,
}

impl Default for SpeechOpts {
    fn default() -> Self {
        Self {
            threshold: 0.5,
            min_speech_ms: 250,
            min_silence_ms: 100,
            speech_pad_ms: 30,
        }
    }
}

/// Silero VAD session. The `ort` session needs `&mut` to run, so it sits behind
/// a `Mutex`; recurrent state + context are per-inference-run, not stored here.
pub struct SileroVad {
    session: Mutex<Session>,
}

impl SileroVad {
    pub fn load(model_path: &Path) -> Result<Self, String> {
        let session = Session::builder()
            .map_err(|e| format!("ort session builder: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| format!("load vad model {}: {e}", model_path.display()))?;
        Ok(Self {
            session: Mutex::new(session),
        })
    }

    /// Per-frame speech probabilities over `pcm16k` (one per 512-sample frame),
    /// threading the 64-sample context and `[2,1,128]` state across frames.
    fn frame_probs(&self, pcm16k: &[f32]) -> Result<Vec<f32>, String> {
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = vec![0.0f32; STATE_LEN];
        let mut context = vec![0.0f32; CONTEXT_SAMPLES];
        let nframes = pcm16k.len() / FRAME_SAMPLES;
        let mut probs = Vec::with_capacity(nframes);

        for f in 0..nframes {
            let frame = &pcm16k[f * FRAME_SAMPLES..(f + 1) * FRAME_SAMPLES];
            // input = context(64) ++ frame(512) = 576
            let mut input = Vec::with_capacity(CONTEXT_SAMPLES + FRAME_SAMPLES);
            input.extend_from_slice(&context);
            input.extend_from_slice(frame);

            let input_t =
                Tensor::from_array(([1usize, CONTEXT_SAMPLES + FRAME_SAMPLES], input.clone()))
                    .map_err(|e| format!("vad input tensor: {e}"))?;
            let state_t = Tensor::from_array(([2usize, 1, 128], state.clone()))
                .map_err(|e| format!("vad state tensor: {e}"))?;
            let sr_t = Tensor::from_array(([1usize], vec![SAMPLE_RATE]))
                .map_err(|e| format!("vad sr tensor: {e}"))?;

            let outputs = session
                .run(ort::inputs!["input" => input_t, "state" => state_t, "sr" => sr_t])
                .map_err(|e| format!("vad inference: {e}"))?;

            let (_, prob) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("read vad prob: {e}"))?;
            probs.push(prob.first().copied().unwrap_or(0.0));

            let (_, next_state) = outputs[1]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("read vad state: {e}"))?;
            if next_state.len() == STATE_LEN {
                state.copy_from_slice(next_state);
            }
            // Next context = last 64 samples of this frame.
            context.copy_from_slice(&frame[FRAME_SAMPLES - CONTEXT_SAMPLES..]);
        }
        Ok(probs)
    }

    /// Speech segments as `[start, end)` sample ranges in `pcm16k`, via the
    /// reference `get_speech_timestamps` hysteresis + padding.
    pub fn speech_timestamps(
        &self,
        pcm16k: &[f32],
        opts: SpeechOpts,
    ) -> Result<Vec<(usize, usize)>, String> {
        let probs = self.frame_probs(pcm16k)?;
        Ok(segments_from_probs(&probs, pcm16k.len(), opts))
    }
}

/// Faithful reimplementation of snakers4/silero-vad `get_speech_timestamps`
/// (batch/whole-buffer form). `probs[i]` covers absolute samples `512*i..`.
fn segments_from_probs(probs: &[f32], audio_len: usize, opts: SpeechOpts) -> Vec<(usize, usize)> {
    let sr = SAMPLE_RATE as usize;
    let neg_threshold = (opts.threshold - 0.15).max(0.01);
    let min_speech = sr * opts.min_speech_ms as usize / 1000;
    let min_silence = sr * opts.min_silence_ms as usize / 1000;
    let pad = sr * opts.speech_pad_ms as usize / 1000;

    let mut speeches: Vec<(usize, usize)> = Vec::new();
    let mut triggered = false;
    let mut cur_start = 0usize;
    let mut temp_end = 0usize;

    for (i, &p) in probs.iter().enumerate() {
        let cur = FRAME_SAMPLES * i;
        if p >= opts.threshold && temp_end != 0 {
            temp_end = 0;
        }
        if p >= opts.threshold && !triggered {
            triggered = true;
            cur_start = cur;
            continue;
        }
        if p < neg_threshold && triggered {
            if temp_end == 0 {
                temp_end = cur;
            }
            if cur.saturating_sub(temp_end) < min_silence {
                continue;
            }
            let end = temp_end;
            if end.saturating_sub(cur_start) > min_speech {
                speeches.push((cur_start, end));
            }
            temp_end = 0;
            triggered = false;
        }
    }
    // Tail: close a segment still open at end of audio.
    if triggered && audio_len.saturating_sub(cur_start) > min_speech {
        speeches.push((cur_start, audio_len));
    }

    // Padding pass (hangover): pad each side, halving the gap when neighbours
    // are within 2×pad so segments never overlap.
    let n = speeches.len();
    for i in 0..n {
        if i == 0 {
            speeches[i].0 = speeches[i].0.saturating_sub(pad);
        }
        if i != n - 1 {
            let silence = speeches[i + 1].0.saturating_sub(speeches[i].1);
            if silence < 2 * pad {
                speeches[i].1 += silence / 2;
                speeches[i + 1].0 = speeches[i + 1].0.saturating_sub(silence / 2);
            } else {
                speeches[i].1 = (speeches[i].1 + pad).min(audio_len);
                speeches[i + 1].0 = speeches[i + 1].0.saturating_sub(pad);
            }
        } else {
            speeches[i].1 = (speeches[i].1 + pad).min(audio_len);
        }
    }
    speeches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_from_probs_basic_hysteresis() {
        // 100 frames: silence, a speech burst, a brief dip (should NOT split),
        // then silence. threshold 0.5 / neg 0.35, min_silence 100ms (~3 frames),
        // min_speech 250ms (~7 frames).
        let mut probs = vec![0.0f32; 100];
        for p in probs.iter_mut().take(40).skip(10) {
            *p = 0.9; // frames 10..40 speech (30 frames ≈ 960ms)
        }
        probs[25] = 0.1; // single-frame dip inside the burst
        let segs = segments_from_probs(&probs, 100 * FRAME_SAMPLES, SpeechOpts::default());
        assert_eq!(segs.len(), 1, "a one-frame dip must not split the segment");
        // Onset near frame 10 (minus pad), offset near frame 40 (plus pad).
        assert!(segs[0].0 <= 10 * FRAME_SAMPLES);
        assert!(segs[0].1 >= 39 * FRAME_SAMPLES);
    }

    #[test]
    fn segments_from_probs_drops_too_short() {
        // A 3-frame blip (~96ms) is below min_speech (250ms) → dropped.
        let mut probs = vec![0.0f32; 60];
        for p in probs.iter_mut().take(23).skip(20) {
            *p = 0.9;
        }
        let segs = segments_from_probs(&probs, 60 * FRAME_SAMPLES, SpeechOpts::default());
        assert!(segs.is_empty(), "sub-min-speech blip must be dropped");
    }
}
