//! pyannote `segmentation-3.0` speaker-aware turn segmentation (LUM-0068).
//!
//! DER measurement proved SEGMENTATION is the #1 speaker-quality lever
//! (`docs/audits/speaker-diarization-der-findings-2026-07-10.md`): a segment
//! that straddles a speaker change blends two voices into one embedding that no
//! threshold or clustering can rescue. Silero VAD ([`super::vad`]) only finds
//! speech-vs-silence; this finds SPEAKER-change + overlap boundaries inside
//! speech, producing single-speaker turns to embed.
//!
//! Model: pyannote/segmentation-3.0 exported to ONNX by sherpa-onnx (MIT,
//! token-free, 5.7 MB), run through the same `ort` runtime as the embedder.
//! Contract: input `x` f32 `[1,1,160000]` (10 s @ 16 kHz raw PCM), output `y`
//! f32 `[1,589,7]` per-frame POWERSET logits over up to 3 LOCAL speakers; frame
//! hop 270/16000 = 16.875 ms.
//!
//! Local speaker indices are NOT stable across 10 s windows (that is what global
//! clustering solves), so we process each window independently and emit each
//! maximal single-local-speaker run as a turn — speaker changes within a window
//! become boundaries, window-edge splits are harmless (the WeSpeaker embedder +
//! clustering re-join a speaker's sub-turns). Identity is decided downstream,
//! never from these local indices.

// Transitional: the offline eval harness (der_eval) is the first consumer; the
// live turn path is wired next within LUM-0068. Remove once that lands.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ort::session::Session;
use ort::value::Tensor;

pub const SEG_MODEL_FILE: &str = "pyannote-segmentation-3.0.onnx";
/// Token-free source: a `.tar.bz2` containing `model.onnx` (5.7 MB) — the live
/// path (LUM-0068) downloads + extracts it; the eval harness loads the already-
/// extracted file. MIT-licensed.
pub const SEG_MODEL_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2";
pub const SEG_MODEL_TAG: &str = "pyannote-segmentation-3.0";

/// 10 s @ 16 kHz — the fixed window the model expects.
const WINDOW_SAMPLES: usize = 160_000;
/// Per-window frame count for the 160000-sample window (conv receptive field).
const FRAMES_PER_WINDOW: usize = 589;
/// Frame hop in samples (270 @ 16 kHz = 16.875 ms).
const FRAME_SHIFT: usize = 270;
/// Powerset classes: {}, {s0}, {s1}, {s2}, {s0,s1}, {s0,s2}, {s1,s2}.
const POWERSET: [u8; 7] = [0b000, 0b001, 0b010, 0b100, 0b011, 0b101, 0b110];
const NUM_CLASSES: usize = 7;
/// Shortest turn worth embedding (1.2 s @ 16 kHz) — mirrors the embedder gate.
const MIN_TURN_SAMPLES: usize = 19_200;

pub fn segmentation_model_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".lumen").join("models").join(SEG_MODEL_FILE))
}

/// pyannote segmentation session (behind a `Mutex`; `Session::run` needs `&mut`).
pub struct PyannoteSegmenter {
    session: Mutex<Session>,
}

impl PyannoteSegmenter {
    pub fn load(model_path: &Path) -> Result<Self, String> {
        let session = Session::builder()
            .map_err(|e| format!("ort builder: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| format!("load segmentation model {}: {e}", model_path.display()))?;
        Ok(Self {
            session: Mutex::new(session),
        })
    }

    /// Per-frame active-speaker bitmask for one 160000-sample window.
    /// `window` must be exactly [`WINDOW_SAMPLES`] (zero-pad the last chunk).
    fn window_masks(&self, window: &[f32]) -> Result<Vec<u8>, String> {
        debug_assert_eq!(window.len(), WINDOW_SAMPLES);
        let input = Tensor::from_array(([1usize, 1, WINDOW_SAMPLES], window.to_vec()))
            .map_err(|e| format!("seg input tensor: {e}"))?;
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session
            .run(ort::inputs![input])
            .map_err(|e| format!("seg inference: {e}"))?;
        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("read seg output: {e}"))?;
        // shape = [1, frames, 7]; frames is 589 for a full window.
        let frames = if shape.len() == 3 {
            shape[1] as usize
        } else {
            data.len() / NUM_CLASSES
        };
        let mut masks = Vec::with_capacity(frames);
        for f in 0..frames {
            let row = &data[f * NUM_CLASSES..(f + 1) * NUM_CLASSES];
            // argmax over the 7 powerset classes → local active-speaker set.
            let mut best = 0usize;
            let mut best_v = f32::NEG_INFINITY;
            for (c, &v) in row.iter().enumerate() {
                if v > best_v {
                    best_v = v;
                    best = c;
                }
            }
            masks.push(POWERSET[best]);
        }
        Ok(masks)
    }

    /// Speaker-aware single-speaker turns as `[start,end)` sample ranges over
    /// `pcm16k`. Non-overlapping 10 s windows; within each, every maximal run of
    /// frames with the SAME single active speaker (popcount==1) becomes a turn.
    /// Overlap (popcount==2) and silence (0) end the current turn.
    pub fn speaker_turns(&self, pcm16k: &[f32]) -> Result<Vec<(usize, usize)>, String> {
        let mut turns = Vec::new();
        let mut win_start = 0usize;
        while win_start < pcm16k.len() {
            // Build a full-length window, zero-padding the tail.
            let end = (win_start + WINDOW_SAMPLES).min(pcm16k.len());
            let mut window = vec![0.0f32; WINDOW_SAMPLES];
            window[..end - win_start].copy_from_slice(&pcm16k[win_start..end]);
            let masks = self.window_masks(&window)?;

            // Walk frames; a turn = run of identical single-speaker mask.
            let valid_frames = ((end - win_start) / FRAME_SHIFT).min(masks.len());
            let mut run_mask = 0u8;
            let mut run_start_frame = 0usize;
            let is_single = |m: u8| m.count_ones() == 1;
            for f in 0..valid_frames {
                let m = masks[f];
                if is_single(m) && m == run_mask {
                    continue; // extend current run
                }
                // Close the previous run if it was a single speaker.
                if is_single(run_mask) {
                    push_turn(&mut turns, win_start, run_start_frame, f, pcm16k.len());
                }
                run_mask = if is_single(m) { m } else { 0 };
                run_start_frame = f;
            }
            if is_single(run_mask) {
                push_turn(
                    &mut turns,
                    win_start,
                    run_start_frame,
                    valid_frames,
                    pcm16k.len(),
                );
            }
            win_start += WINDOW_SAMPLES;
        }
        Ok(turns)
    }
}

/// Convert a frame run [f_start, f_end) in the window starting at `win_start`
/// into an absolute sample range, keeping it only if >= MIN_TURN_SAMPLES.
fn push_turn(
    turns: &mut Vec<(usize, usize)>,
    win_start: usize,
    f_start: usize,
    f_end: usize,
    total: usize,
) {
    let a = win_start + f_start * FRAME_SHIFT;
    let b = (win_start + f_end * FRAME_SHIFT).min(total);
    if b > a && b - a >= MIN_TURN_SAMPLES {
        turns.push((a, b));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powerset_table_is_consistent() {
        // Class popcounts: 0 speakers, then three 1-speaker, then three 2-speaker.
        let pops: Vec<u32> = POWERSET.iter().map(|m| m.count_ones()).collect();
        assert_eq!(pops, vec![0, 1, 1, 1, 2, 2, 2]);
    }

    #[test]
    fn constants_match_contract() {
        // 10 s @ 16 kHz, 270-sample hop → 589 frames (floor((160000-991)/270)+1).
        assert_eq!(WINDOW_SAMPLES, 160_000);
        assert_eq!((WINDOW_SAMPLES - 991) / FRAME_SHIFT + 1, FRAMES_PER_WINDOW);
    }
}
