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
/// Model version tag (parallels the embedder's — for future cache invalidation).
#[allow(dead_code)]
pub const SEG_MODEL_TAG: &str = "pyannote-segmentation-3.0";

/// 10 s @ 16 kHz — the fixed window the model expects.
const WINDOW_SAMPLES: usize = 160_000;
/// Per-window frame count for the 160000-sample window (conv receptive field).
/// Documents the contract + asserted in tests.
#[allow(dead_code)]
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

/// Download + extract the segmentation model if absent (blocking; call from a
/// worker thread). The sherpa asset is a `.tar.bz2`; we decompress (pure-Rust
/// bzip2) and untar `model.onnx` into place atomically. Mirrors the embedder's
/// download story but with an extract step.
pub fn ensure_segmentation_model_available() -> Result<PathBuf, String> {
    use std::io::Read as _;

    let path = segmentation_model_path().ok_or_else(|| "no home directory".to_string())?;
    if path.is_file() {
        return Ok(path);
    }
    let dir = path
        .parent()
        .ok_or_else(|| "model path has no parent".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create models dir: {e}"))?;
    log::info!("[pyannote-seg] downloading segmentation model ({SEG_MODEL_URL})");
    let resp = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("http client: {e}"))?
        .get(SEG_MODEL_URL)
        .send()
        .map_err(|e| format!("seg model download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("seg model download failed: {e}"))?;
    let bytes = resp.bytes().map_err(|e| format!("seg model read: {e}"))?;

    // .tar.bz2 → bzip2 decode → tar → find model.onnx.
    let mut decoder = bzip2_rs::DecoderReader::new(std::io::Cursor::new(&bytes[..]));
    let mut tar_bytes = Vec::new();
    decoder
        .read_to_end(&mut tar_bytes)
        .map_err(|e| format!("bzip2 decode: {e}"))?;
    let mut archive = tar::Archive::new(std::io::Cursor::new(tar_bytes));
    let mut model: Option<Vec<u8>> = None;
    for entry in archive.entries().map_err(|e| format!("tar entries: {e}"))? {
        let mut entry = entry.map_err(|e| format!("tar entry: {e}"))?;
        let is_model = entry
            .path()
            .map(|p| p.file_name().is_some_and(|n| n == "model.onnx"))
            .unwrap_or(false);
        if is_model {
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("read model.onnx from tar: {e}"))?;
            model = Some(buf);
            break;
        }
    }
    let model = model.ok_or("model.onnx not found in segmentation tarball")?;
    if model.len() < 1_000_000 {
        return Err(format!(
            "extracted segmentation model suspiciously small ({} bytes)",
            model.len()
        ));
    }
    let part = path.with_extension("onnx.part");
    std::fs::write(&part, &model).map_err(|e| format!("write seg model: {e}"))?;
    std::fs::rename(&part, &path).map_err(|e| format!("install seg model: {e}"))?;
    log::info!(
        "[pyannote-seg] segmentation model installed ({} MB)",
        model.len() / (1024 * 1024)
    );
    Ok(path)
}

/// pyannote segmentation session (behind a `Mutex`; `Session::run` needs `&mut`).
pub struct PyannoteSegmenter {
    session: Mutex<Session>,
}

impl PyannoteSegmenter {
    pub fn load(model_path: &Path) -> Result<Self, String> {
        // Shares the execution-provider selection (LUMEN_ONNX_EP → CoreML on
        // macOS) with the embedder — segmentation is the heavier of the two
        // models, so it benefits most from getting off the CPU (LUM-0093).
        let session = super::embedder::load_onnx_session(model_path)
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

    /// Test/eval-only LUM-0103 instrumentation (W8): every maximal run of an
    /// IDENTICAL powerset mask in `pcm16k`, as `(start, end, mask)` — with the
    /// [`MIN_TURN_SAMPLES`] floor NOT applied and with silence (`mask == 0`)
    /// and overlap (`mask.count_ones() >= 2`) runs retained.
    ///
    /// [`Self::speaker_turns`] keeps only single-speaker runs and silently
    /// drops every one under the floor, so two populations are invisible to any
    /// offline analysis: speech the floor discarded, and audio where pyannote
    /// never produced a single-speaker run at all. Both are needed to attribute
    /// an unattributed transcript row to a cause rather than guess at one.
    /// `mask` is pyannote's per-window local speaker bitset — stable only
    /// WITHIN one 10 s window, never across windows.
    #[cfg(test)]
    pub(crate) fn mask_runs_unfiltered(
        &self,
        pcm16k: &[f32],
    ) -> Result<Vec<(usize, usize, u8)>, String> {
        let mut runs: Vec<(usize, usize, u8)> = Vec::new();
        let mut win_start = 0usize;
        while win_start < pcm16k.len() {
            let end = (win_start + WINDOW_SAMPLES).min(pcm16k.len());
            let mut window = vec![0.0f32; WINDOW_SAMPLES];
            window[..end - win_start].copy_from_slice(&pcm16k[win_start..end]);
            let masks = self.window_masks(&window)?;
            let valid_frames = ((end - win_start) / FRAME_SHIFT).min(masks.len());
            let mut run_mask = masks.first().copied().unwrap_or(0);
            let mut run_start_frame = 0usize;
            let mut push = |f_start: usize, f_end: usize, mask: u8| {
                let a = win_start + f_start * FRAME_SHIFT;
                let b = (win_start + f_end * FRAME_SHIFT).min(pcm16k.len());
                if b > a {
                    runs.push((a, b, mask));
                }
            };
            for f in 0..valid_frames {
                let m = masks[f];
                if m == run_mask {
                    continue;
                }
                push(run_start_frame, f, run_mask);
                run_mask = m;
                run_start_frame = f;
            }
            if valid_frames > 0 {
                push(run_start_frame, valid_frames, run_mask);
            }
            win_start += WINDOW_SAMPLES;
        }
        Ok(runs)
    }

    /// Test/eval-only LUM-0103 spike: keep the production pyannote turn shape,
    /// but when pyannote emits a short single-local-speaker run, pad it to the
    /// calibrated embedding floor instead of dropping it. This is deliberately
    /// unavailable to product builds until the recovered VoxConverse gates prove
    /// the evidence is useful and safe.
    #[cfg(test)]
    pub(crate) fn speaker_turn_candidates_padded(
        &self,
        pcm16k: &[f32],
    ) -> Result<Vec<(usize, usize)>, String> {
        let mut turns = Vec::new();
        let mut win_start = 0usize;
        while win_start < pcm16k.len() {
            let end = (win_start + WINDOW_SAMPLES).min(pcm16k.len());
            let mut window = vec![0.0f32; WINDOW_SAMPLES];
            window[..end - win_start].copy_from_slice(&pcm16k[win_start..end]);
            let masks = self.window_masks(&window)?;
            let valid_frames = ((end - win_start) / FRAME_SHIFT).min(masks.len());
            let mut run_mask = 0u8;
            let mut run_start_frame = 0usize;
            let is_single = |m: u8| m.count_ones() == 1;
            for f in 0..valid_frames {
                let m = masks[f];
                if is_single(m) && m == run_mask {
                    continue;
                }
                if is_single(run_mask) {
                    push_padded_candidate(&mut turns, win_start, run_start_frame, f, pcm16k.len());
                }
                run_mask = if is_single(m) { m } else { 0 };
                run_start_frame = f;
            }
            if is_single(run_mask) {
                push_padded_candidate(
                    &mut turns,
                    win_start,
                    run_start_frame,
                    valid_frames,
                    pcm16k.len(),
                );
            }
            win_start += WINDOW_SAMPLES;
        }
        turns.sort_unstable();
        turns.dedup();
        Ok(turns)
    }

    /// Test/eval-only LUM-0103 spike: padded pyannote candidates plus a dense
    /// subwindow scan inside long pyannote runs. This tests whether a missed
    /// interjection was present acoustically inside a dominant-speaker run
    /// (CQFMJ spk02 at ~103 s) without changing product code.
    #[cfg(test)]
    pub(crate) fn speaker_turn_candidates_padded_dense(
        &self,
        pcm16k: &[f32],
    ) -> Result<Vec<(usize, usize)>, String> {
        let mut turns = self.speaker_turn_candidates_padded(pcm16k)?;
        let base = self.speaker_turns(pcm16k)?;
        const LONG_RUN: usize = 4 * 16_000;
        const WIN: usize = MIN_TURN_SAMPLES;
        const HOP: usize = 400 * 16; // 400 ms
        for (start, end) in base {
            if end.saturating_sub(start) < LONG_RUN {
                continue;
            }
            let mut s = start;
            while s + WIN <= end {
                turns.push((s, s + WIN));
                s += HOP;
            }
        }
        turns.sort_unstable();
        turns.dedup();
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
fn push_padded_candidate(
    turns: &mut Vec<(usize, usize)>,
    win_start: usize,
    f_start: usize,
    f_end: usize,
    total: usize,
) {
    let a = win_start + f_start * FRAME_SHIFT;
    let b = (win_start + f_end * FRAME_SHIFT).min(total);
    if b <= a {
        return;
    }
    if b - a >= MIN_TURN_SAMPLES {
        turns.push((a, b));
        return;
    }
    // Ignore tiny blips; padding a few frames of speech mostly embeds context.
    if b - a < MIN_TURN_SAMPLES / 3 {
        return;
    }
    let missing = MIN_TURN_SAMPLES - (b - a);
    let left = missing / 2;
    let mut start = a.saturating_sub(left);
    let end = (start + MIN_TURN_SAMPLES).min(total);
    start = end.saturating_sub(MIN_TURN_SAMPLES);
    if end > start && end - start >= MIN_TURN_SAMPLES {
        turns.push((start, end));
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

    #[test]
    fn padded_candidate_expands_short_single_speaker_run_to_embed_floor() {
        let mut turns = Vec::new();
        push_padded_candidate(&mut turns, 0, 100, 140, 80_000);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].1 - turns[0].0, MIN_TURN_SAMPLES);
    }

    #[test]
    fn padded_candidate_rejects_tiny_blips() {
        let mut turns = Vec::new();
        push_padded_candidate(&mut turns, 0, 100, 105, 80_000);
        assert!(turns.is_empty());
    }
}
