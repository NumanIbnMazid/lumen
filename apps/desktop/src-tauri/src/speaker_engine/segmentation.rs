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
//!
//! Inside ONE window, though, the index is hard evidence about who is who, and
//! it used to be spent on padding and then dropped — clustering re-derived the
//! same relation from bare embeddings, or failed to. It is the common case, not
//! a corner: a live local-first job is a 2-8 s context zero-padded into exactly
//! one window, so all of its sub-turns are mutually comparable, and the AMI
//! slice changes speaker inside most contexts (23 changes in 120 s, LUM-0206).
//! So each turn now leaves here with its [`TurnOrigin`], and callers ask
//! [`TurnOrigin::same_speaker_as`]. That is evidence FOR the downstream
//! decision, never a substitute for it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ort::session::Session;
use ort::value::Tensor;
use sha2::{Digest, Sha256};

pub const SEG_MODEL_FILE: &str = "pyannote-segmentation-3.0.onnx";
/// Token-free source: a `.tar.bz2` containing `model.onnx` (5.7 MB) — the live
/// path (LUM-0068) downloads + extracts it; the eval harness loads the already-
/// extracted file. MIT-licensed.
pub const SEG_MODEL_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2";
pub const SEG_MODEL_SHA256: &str =
    "220ad67ca923bef2fa91f2390c786097bf305bceb5e261d4af67b38e938e1079";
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

/// One single-speaker turn, with the audio to embed kept separate from the
/// audio it speaks for (LUM-0192).
///
/// Short turns used to be discarded outright: a run under [`MIN_TURN_SAMPLES`]
/// produced no embedding, so nothing could ever attribute it and the row read
/// "Unknown speaker" for the rest of the meeting. Measured on the
/// meeting-shaped fixture (`scripts/der-meeting-turn-benchmark.sh`), that was
/// 21.8% of all reference speech.
///
/// Recovering them means giving the embedder enough audio without letting the
/// turn claim time it did not speak. So a short run is embedded from a window
/// padded out to the floor, while `start..end` — what the turn is allowed to
/// own on the local speaker timeline — stays exactly the speech pyannote found.
/// Padding both would hand a one-second interjection up to a second of its
/// neighbour's audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeakerTurn {
    /// True single-speaker run: what this turn may own.
    pub start: usize,
    pub end: usize,
    /// Audio fed to the embedder — equal to `start..end` unless the run was
    /// shorter than the embedding floor.
    pub embed_start: usize,
    pub embed_end: usize,
    /// True when [`embedding_window`] could not reach the embedding floor by
    /// borrowing only silence or this run's own local speaker, and fell back
    /// to a symmetric window with no mask check (LUM-0265). That fallback can
    /// hand the embedder audio that pyannote itself marked as a DIFFERENT
    /// local speaker, which is a stronger contamination than the ordinary
    /// same-speaker/silence padding [`Self::is_padded`] already allows for —
    /// see `embedding_window`'s doc comment. Always `false` when
    /// [`Self::is_padded`] is `false`.
    pub embed_crossed_speaker: bool,
}

impl SpeakerTurn {
    /// True when the embedding window had to be widened past the real speech,
    /// so part of what the embedder saw belongs to somebody else.
    pub fn is_padded(&self) -> bool {
        self.embed_start != self.start || self.embed_end != self.end
    }
}

/// Exact frame support for saved attribution. Silence, overlap, and tiny solo
/// runs remain explicit; no padding or continuity across another mask is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StrictMaskRun {
    pub start: usize,
    pub end: usize,
    pub mask: u8,
}

/// One window of audio as the row passes read it (LUM-0303, LUM-0311): the model's
/// single-speaker turns, and how many voices it heard in every frame as strict runs.
/// One run of the model gives both.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ContextReading {
    pub turns: Vec<SegmentedTurn>,
    pub voices: Vec<StrictMaskRun>,
}

/// [`PyannoteSegmenter::read_context`] after the model: the turns
/// [`PyannoteSegmenter::speaker_turn_spans_with_origin`] cuts from one window and the runs
/// [`PyannoteSegmenter::strict_frame_support`] reports for it.
fn context_reading_from_masks(masks: &[u8], samples: usize) -> ContextReading {
    let valid = (samples / FRAME_SHIFT).min(masks.len());
    let mut turns = Vec::new();
    turns_from_masks(&mut turns, 0, &masks[..valid], samples);
    ContextReading {
        turns,
        voices: strict_runs_from_masks(masks, samples),
    }
}

fn strict_runs_from_masks(masks: &[u8], samples: usize) -> Vec<StrictMaskRun> {
    let frames = (samples / FRAME_SHIFT).min(masks.len());
    let mut runs: Vec<StrictMaskRun> = Vec::new();
    for (frame, &mask) in masks[..frames].iter().enumerate() {
        let end = (frame + 1) * FRAME_SHIFT;
        if let Some(last) = runs.last_mut().filter(|run| run.mask == mask) {
            last.end = end;
        } else {
            runs.push(StrictMaskRun {
                start: frame * FRAME_SHIFT,
                end,
                mask,
            });
        }
    }
    runs
}

/// Which of pyannote's LOCAL speakers a turn is, and the window that decided it.
///
/// The index alone means nothing: the model resolves up to three speakers per
/// 10 s window and renumbers them freely between windows. It means something
/// only beside another index from the SAME window, so the window travels with
/// it — that pairing is what makes the comparison safe to hand to a caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnOrigin {
    /// 0-based ordinal of the 10 s window this turn was cut from.
    pub window: usize,
    /// The single-bit [`POWERSET`] mask (0b001 / 0b010 / 0b100) pyannote gave
    /// this run's solo frames. Frames inside a survived brief interjection
    /// carry this speaker plus the interjector; the run's identity is still
    /// its solo voice.
    pub local_speaker: u8,
}

impl TurnOrigin {
    /// pyannote's own verdict on whether two turns are the same person, or
    /// `None` where it has no opinion.
    ///
    /// `Some(true)` is a must-link and `Some(false)` a cannot-link, and both are
    /// free — the segmentation pass has already run. `None` across windows does
    /// not mean "probably different": the two indices are unrelated there, and
    /// comparing them anyway would manufacture contradictions out of noise.
    pub fn same_speaker_as(self, other: Self) -> Option<bool> {
        (self.window == other.window).then_some(self.local_speaker == other.local_speaker)
    }
}

/// A turn plus what pyannote already knew about who spoke it.
///
/// [`SpeakerTurn`] is what the rest of the app has always consumed. The origin
/// is the part that used to be computed, spent on choosing safe padding frames,
/// and then discarded at the end of [`push_turn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentedTurn {
    pub turn: SpeakerTurn,
    pub origin: TurnOrigin,
}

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
        let bytes = std::fs::read(&path).map_err(|e| format!("read cached seg model: {e}"))?;
        verify_segmentation_model(&bytes)?;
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
    verify_segmentation_model(&model)?;
    let part = path.with_extension("onnx.part");
    std::fs::write(&part, &model).map_err(|e| format!("write seg model: {e}"))?;
    std::fs::rename(&part, &path).map_err(|e| format!("install seg model: {e}"))?;
    log::info!(
        "[pyannote-seg] segmentation model installed ({} MB)",
        model.len() / (1024 * 1024)
    );
    Ok(path)
}

fn verify_segmentation_model(bytes: &[u8]) -> Result<(), String> {
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != SEG_MODEL_SHA256 {
        return Err("segmentation model checksum mismatch — refusing to load".to_string());
    }
    Ok(())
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

    /// Strict saved-only support for one bounded context. The final model
    /// receptive-field tail has no frame verdict and is never assigned one.
    pub(crate) fn strict_frame_support(&self, pcm: &[f32]) -> Result<Vec<StrictMaskRun>, String> {
        if pcm.len() > WINDOW_SAMPLES {
            return Err("strict_context_too_long".into());
        }
        if pcm.is_empty() {
            return Ok(Vec::new());
        }
        let mut window = vec![0.0; WINDOW_SAMPLES];
        window[..pcm.len()].copy_from_slice(pcm);
        let masks = self.window_masks(&window)?;
        Ok(strict_runs_from_masks(&masks, pcm.len()))
    }

    /// One context of at most one window, read once for both of its uses: the turns
    /// that keep two rows apart and the voice counts that say whether a row was two
    /// people talking at once ([`ContextReading`]).
    pub(crate) fn read_context(&self, pcm16k: &[f32]) -> Result<ContextReading, String> {
        if pcm16k.len() > WINDOW_SAMPLES {
            return Err("context_too_long".into());
        }
        if pcm16k.is_empty() {
            return Ok(ContextReading::default());
        }
        let mut window = vec![0.0; WINDOW_SAMPLES];
        window[..pcm16k.len()].copy_from_slice(pcm16k);
        let masks = self.window_masks(&window)?;
        Ok(context_reading_from_masks(&masks, pcm16k.len()))
    }

    /// Speaker-aware single-speaker turns over `pcm16k`. Non-overlapping 10 s
    /// windows; within each, every maximal run of frames with the SAME single
    /// active speaker (popcount==1) becomes a turn. Overlap (popcount==2) and
    /// silence (0) end the current turn.
    ///
    /// Runs shorter than the embedding floor are **recovered**, not dropped:
    /// see [`SpeakerTurn`] for why the embedding window and the owned span are
    /// tracked separately.
    ///
    /// Drops each turn's [`TurnOrigin`] on the floor. Call
    /// [`Self::speaker_turn_spans_with_origin`] instead when you are deciding
    /// identity — that is where pyannote's answer to "same person?" lives.
    ///
    /// Test-only now that the live worker groups sub-turns by their origin. It
    /// stays because the eval harness scores segmentation itself, where the
    /// origin is not the subject and carrying it would be noise.
    #[cfg(test)]
    pub fn speaker_turn_spans(&self, pcm16k: &[f32]) -> Result<Vec<SpeakerTurn>, String> {
        Ok(self
            .speaker_turn_spans_with_origin(pcm16k)?
            .into_iter()
            .map(|segmented| segmented.turn)
            .collect())
    }

    /// The same turns, each still carrying the local speaker pyannote assigned
    /// it — see [`TurnOrigin`] for why the window ordinal comes with it.
    pub fn speaker_turn_spans_with_origin(
        &self,
        pcm16k: &[f32],
    ) -> Result<Vec<SegmentedTurn>, String> {
        let mut turns = Vec::new();
        let mut win_start = 0usize;
        while win_start < pcm16k.len() {
            // Build a full-length window, zero-padding the tail.
            let end = (win_start + WINDOW_SAMPLES).min(pcm16k.len());
            let mut window = vec![0.0f32; WINDOW_SAMPLES];
            window[..end - win_start].copy_from_slice(&pcm16k[win_start..end]);
            let masks = self.window_masks(&window)?;

            let valid_frames = ((end - win_start) / FRAME_SHIFT).min(masks.len());
            turns_from_masks(&mut turns, win_start, &masks[..valid_frames], pcm16k.len());
            win_start += WINDOW_SAMPLES;
        }
        Ok(turns)
    }

    /// The spans a turn may **own** — what the product writes to the local
    /// speaker timeline, and therefore what the offline harness must score.
    /// Never the embedding window: scoring that would credit the pipeline for
    /// time it does not attribute.
    #[cfg(test)]
    pub fn speaker_turns(&self, pcm16k: &[f32]) -> Result<Vec<(usize, usize)>, String> {
        Ok(self
            .speaker_turn_spans(pcm16k)?
            .into_iter()
            .map(|turn| (turn.start, turn.end))
            .collect())
    }

    /// The **embedding windows**, padded for short runs. Eval-only, and the one
    /// place that deliberately scores the padded extent — kept so
    /// `LUMEN_EVAL_SEG=pyannote-padded` can be compared against `pyannote` to
    /// show how much of a result comes from padding rather than from speech.
    #[cfg(test)]
    pub(crate) fn speaker_turn_candidates_padded(
        &self,
        pcm16k: &[f32],
    ) -> Result<Vec<(usize, usize)>, String> {
        let mut turns: Vec<(usize, usize)> = self
            .speaker_turn_spans(pcm16k)?
            .into_iter()
            .map(|turn| (turn.embed_start, turn.embed_end))
            .collect();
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

/// Cut one window's per-frame masks into turns: every maximal run in which the
/// same single speaker is continuously active. Silence (0) ends a run, and so
/// does overlap that does NOT contain the run's own speaker, or that runs on
/// longer than `MAX_SURVIVED_OVERLAP_FRAMES`.
///
/// Split out of [`PyannoteSegmenter::speaker_turn_spans_with_origin`] so the
/// run-splitting and the local-speaker stamping can be tested from synthetic
/// masks. The window's own inference is the only part that needs the model, and
/// none of the reasoning about who is who lives there.
///
/// How much overlap one interjection may put into a run before it closes.
///
/// Beyond this, two voices together are more likely a handover than an
/// interjection, and extending through a handover credits the wrong speaker.
/// The budget is **per interjection**: it refills when the speaker resumes
/// alone, because "brief" describes each interruption, not the sum of every
/// interruption across the run's lifetime — a cumulative budget silently
/// closed the turn on the second "yeah" of a long monologue. The refill is
/// earned (one budget frame per two solo frames, see `turns_from_masks`), so
/// no single stretch exceeds this constant and the aggregate overlap inside
/// one turn stays under a third of its frames even against an adversarial
/// dropout cadence.
/// Measured on AMI ES2004a with the earned-refill budget (LUM-0192 has the
/// full measurement history): with no survival at all, DER is 27.65%;
/// unbounded, confusion doubles (1.56% -> 3.21%) and time-weighted B3-F1
/// falls 0.973 -> 0.954 — extending through a handover, not an interjection.
/// A smaller bound (11, ~0.101 s) shipped first at DER 26.02%, confusion
/// 1.64%, time-weighted B3-F1 0.969. At THIS bound (23 frames, ~0.388 s), DER
/// is 22.74% — 3.28 points better — while confusion is flat-to-improved
/// (1.57%) and time-weighted B3-F1 is 0.967, clearing the LUM-0192
/// gate-metric floor (`findings/b3-scorer-audit.md`) of 0.960 with room to
/// spare. The turn-counted B3-F1 (0.881 here) is not the gate: LUM-0192's
/// audit found it counts the pipeline's own hypothesis turns, so it is not
/// comparable across segmentation changes — it rewards chopping turns finer
/// and penalizes exactly the legitimate same-speaker merges this bound
/// produces. `der_gate_verdict` asserts the time-weighted score instead.
const MAX_SURVIVED_OVERLAP_FRAMES: usize = (MIN_TURN_SAMPLES / 3) / FRAME_SHIFT;

fn turns_from_masks(turns: &mut Vec<SegmentedTurn>, win_start: usize, masks: &[u8], total: usize) {
    let mut run_mask = 0u8;
    let mut run_start_frame = 0usize;
    let mut overlap_frames = 0usize;
    let mut solo_streak = 0usize;
    let is_single = |m: u8| m.count_ones() == 1;
    for (f, &m) in masks.iter().enumerate() {
        if is_single(m) && m == run_mask {
            // The speaker is alone again, so the survival budget refills —
            // but the refill is EARNED, one frame per two solo frames. A free
            // reset would let one solo frame re-arm the whole budget, and
            // pyannote's powerset argmax drops the second voice for single
            // frames at unvoiced consonants during sustained crosstalk, so a
            // free reset extends a run through a genuinely two-voice stretch
            // one dropout at a time. Earned at 1:2, survival needs the run to
            // be at least two-thirds its own speaker's solo speech; a spaced
            // "yeah" across a monologue still costs nothing.
            solo_streak += 1;
            if solo_streak.is_multiple_of(2) {
                overlap_frames = overlap_frames.saturating_sub(1);
            }
            continue; // extend current run
        }
        // Brief overlap in which this speaker is still active extends the run:
        // they did not stop talking because someone said "yeah" over them.
        // Bounded, because a LONG stretch of two voices is usually the floor
        // changing hands, and extending through a handover credits the wrong
        // speaker.
        if is_single(run_mask) && (m & run_mask) == run_mask {
            solo_streak = 0;
            overlap_frames += 1;
            if overlap_frames <= MAX_SURVIVED_OVERLAP_FRAMES {
                continue;
            }
        } else {
            overlap_frames = 0;
            solo_streak = 0;
        }
        // Close the previous run if it was a single speaker.
        if is_single(run_mask) {
            push_turn(turns, win_start, run_start_frame, f, total, masks, run_mask);
        }
        run_mask = if is_single(m) { m } else { 0 };
        run_start_frame = f;
    }
    if is_single(run_mask) {
        push_turn(
            turns,
            win_start,
            run_start_frame,
            masks.len(),
            total,
            masks,
            run_mask,
        );
    }
}

/// Convert a frame run [f_start, f_end) in the window starting at `win_start`
/// into a [`SegmentedTurn`].
///
/// A run at or above the embedding floor keeps its own audio. A shorter run is
/// recovered by centring a floor-sized embedding window on it while the turn
/// itself still owns only the frames pyannote marked. Runs shorter than a third
/// of the floor are dropped: at that size the padding would be mostly the
/// neighbours' audio, so the embedding would describe them rather than the blip.
fn push_turn(
    turns: &mut Vec<SegmentedTurn>,
    win_start: usize,
    f_start: usize,
    f_end: usize,
    total: usize,
    masks: &[u8],
    run_mask: u8,
) {
    // `run_mask` describes the run's OWN frames, so it survives padding: a
    // recovered interjection borrows a neighbour's audio for the embedder but is
    // still pyannote's assertion about who spoke `start..end`.
    let origin = TurnOrigin {
        // Windows are non-overlapping and advance by exactly WINDOW_SAMPLES, so
        // the start offset names the window.
        window: win_start / WINDOW_SAMPLES,
        local_speaker: run_mask,
    };
    let a = win_start + f_start * FRAME_SHIFT;
    let b = (win_start + f_end * FRAME_SHIFT).min(total);
    if b <= a {
        return;
    }
    if b - a >= MIN_TURN_SAMPLES {
        turns.push(SegmentedTurn {
            turn: SpeakerTurn {
                start: a,
                end: b,
                embed_start: a,
                embed_end: b,
                embed_crossed_speaker: false,
            },
            origin,
        });
        return;
    }
    if b - a < MIN_TURN_SAMPLES / 3 {
        return;
    }
    let (embed_start, embed_end, embed_crossed_speaker) =
        embedding_window(win_start, f_start, f_end, total, masks, run_mask);
    if embed_end.saturating_sub(embed_start) < MIN_TURN_SAMPLES {
        return;
    }
    turns.push(SegmentedTurn {
        turn: SpeakerTurn {
            start: a,
            end: b,
            embed_start,
            embed_end,
            embed_crossed_speaker,
        },
        origin,
    });
}

/// Grow a short run out to the embedding floor, preferring audio that is safe
/// to borrow.
///
/// "Safe" means frames pyannote marked as silence or as the same local speaker.
/// Reaching into a neighbouring voice is what turns a recovered interjection
/// into a misattributed one, so the walk stops at the first frame belonging to
/// someone else.
///
/// **It does not refuse when clean audio runs out.** Two cases end the walk
/// early: a run against the 10 s window edge, where `masks` simply has no more
/// frames to inspect; and an interjection with no silence around it, where both
/// neighbours are other voices — which is the case this whole function exists
/// for. Both fall back to a symmetric window with no mask check, so a recovered
/// turn's embedding can be dominated by whoever spoke either side of it. The
/// caller is told which case happened (the returned `bool`), because a match
/// downstream is only as trustworthy as the audio it was computed from
/// (LUM-0265) — see [`SpeakerTurn::embed_crossed_speaker`].
///
/// That is a deliberate trade, not an oversight. The alternative is dropping the
/// turn, which is a guaranteed "Unknown speaker" row; padding gets it a vote
/// that is usually right. What keeps the trade safe is downstream, not here: a
/// padded turn may recognise an existing voice but may never originate a new
/// one (`SpeakerEngine::attribute_turn_to_known_voice`), so a window dominated
/// by a neighbour costs at most one mislabelled row and can never invent a
/// participant. Measured on the meeting-shaped fixture, recovering these turns
/// left wrong-speaker attribution unchanged at 1.08% — see LUM-0192.
///
/// Returns `(embed_start, embed_end, crossed_speaker)`: `crossed_speaker` is
/// `true` iff the safe walk (silence or this run's own local speaker only)
/// could not alone reach the embedding floor, so the returned window includes
/// audio the mask check never approved.
fn embedding_window(
    win_start: usize,
    f_start: usize,
    f_end: usize,
    total: usize,
    masks: &[u8],
    run_mask: u8,
) -> (usize, usize, bool) {
    let borrowable = |frame: usize| -> bool {
        masks
            .get(frame)
            .is_some_and(|&m| m == 0 || (m == run_mask && m.count_ones() == 1))
    };

    let mut lo = f_start;
    let mut hi = f_end;
    let frames_needed = MIN_TURN_SAMPLES.div_ceil(FRAME_SHIFT);
    // Alternate sides so the run stays roughly centred in its embedding window.
    while hi - lo < frames_needed {
        let grew_right = if borrowable(hi) {
            hi += 1;
            true
        } else {
            false
        };
        let grew_left = if lo > 0 && borrowable(lo - 1) {
            lo -= 1;
            true
        } else {
            false
        };
        if !grew_left && !grew_right {
            break;
        }
    }

    let clean_start = win_start + lo * FRAME_SHIFT;
    let clean_end = (win_start + hi * FRAME_SHIFT).min(total);
    if clean_end.saturating_sub(clean_start) >= MIN_TURN_SAMPLES {
        return (clean_start, clean_end, false);
    }

    let a = win_start + f_start * FRAME_SHIFT;
    let b = (win_start + f_end * FRAME_SHIFT).min(total);
    let missing = MIN_TURN_SAMPLES.saturating_sub(b - a);
    let mut start = a.saturating_sub(missing / 2);
    let end = (start + MIN_TURN_SAMPLES).min(total);
    start = end.saturating_sub(MIN_TURN_SAMPLES);
    (start, end, true)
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
    fn short_run_is_recovered_with_a_padded_embedding_window() {
        let mut turns = Vec::new();
        let masks = vec![0u8; 300];
        push_turn(&mut turns, 0, 100, 140, 80_000, &masks, 0b001);
        assert_eq!(turns.len(), 1);
        let turn = turns[0].turn;
        assert!(turn.is_padded());
        assert!(turn.embed_end - turn.embed_start >= MIN_TURN_SAMPLES);
        // The turn still owns only the speech pyannote found — padding feeds the
        // embedder, it does not hand this turn its neighbour's audio.
        assert_eq!(turn.start, 100 * FRAME_SHIFT);
        assert_eq!(turn.end, 140 * FRAME_SHIFT);
        assert!(turn.embed_start <= turn.start && turn.embed_end >= turn.end);
        assert!(
            !turn.embed_crossed_speaker,
            "padding drawn entirely from silence must not be flagged as contaminated"
        );
    }

    #[test]
    fn a_full_length_run_is_embedded_from_its_own_audio() {
        let mut turns = Vec::new();
        let masks = vec![0b001u8; 300];
        push_turn(&mut turns, 0, 0, 200, 200_000, &masks, 0b001);
        assert_eq!(turns.len(), 1);
        let turn = turns[0].turn;
        assert!(!turn.is_padded());
        assert_eq!((turn.embed_start, turn.embed_end), (turn.start, turn.end));
        assert!(!turn.embed_crossed_speaker);
    }

    #[test]
    fn push_turn_flags_a_recovered_turn_padded_from_a_different_speaker() {
        // Same shape as `padding_falls_back_symmetrically_when_both_neighbours_
        // are_other_voices`, but through `push_turn` end-to-end so the flag
        // that reaches `SpeakerTurn` — what the matching code downstream
        // actually sees — is asserted, not just the helper's raw return.
        let mut turns = Vec::new();
        let mut masks = vec![0b010u8; 300];
        for m in masks.iter_mut().take(140).skip(100) {
            *m = 0b001;
        }
        push_turn(&mut turns, 0, 100, 140, 300 * FRAME_SHIFT, &masks, 0b001);
        assert_eq!(turns.len(), 1);
        let turn = turns[0].turn;
        assert!(turn.is_padded());
        assert!(
            turn.embed_crossed_speaker,
            "recovered from audio pyannote marked as a different speaker on both \
             sides — must be flagged so downstream matching can distrust it"
        );
    }

    #[test]
    fn padding_prefers_same_speaker_and_silence_over_a_neighbouring_voice() {
        // Run of speaker 0b001 at frames 100..140, silence to its right, another
        // voice to its left. Growth must take the silence and refuse the voice.
        let mut masks = vec![0b010u8; 300];
        for m in masks.iter_mut().take(140).skip(100) {
            *m = 0b001;
        }
        for m in masks.iter_mut().take(300).skip(140) {
            *m = 0;
        }
        let (start, end, crossed_speaker) =
            embedding_window(0, 100, 140, 300 * FRAME_SHIFT, &masks, 0b001);
        assert_eq!(
            start,
            100 * FRAME_SHIFT,
            "must not grow left into another voice"
        );
        assert!(end - start >= MIN_TURN_SAMPLES);
        assert!(
            !crossed_speaker,
            "safe walk alone reached the floor — must not be flagged as contaminated"
        );
    }

    #[test]
    fn padding_falls_back_symmetrically_when_both_neighbours_are_other_voices() {
        // The case the function exists for: an interjection with no silence
        // around it. There is no clean audio to borrow, so it pads anyway —
        // documented as a trade, and asserted here so the trade stays visible.
        let mut masks = vec![0b010u8; 300];
        for m in masks.iter_mut().take(140).skip(100) {
            *m = 0b001;
        }
        let (start, end, crossed_speaker) =
            embedding_window(0, 100, 140, 300 * FRAME_SHIFT, &masks, 0b001);
        assert!(end - start >= MIN_TURN_SAMPLES);
        assert!(start < 100 * FRAME_SHIFT, "fallback widens past the run");
        assert!(
            crossed_speaker,
            "the unmasked fallback ran — must be flagged as contaminated"
        );
    }

    #[test]
    fn tiny_blips_are_still_dropped() {
        let mut turns = Vec::new();
        let masks = vec![0u8; 300];
        push_turn(&mut turns, 0, 100, 105, 80_000, &masks, 0b001);
        assert!(turns.is_empty());
    }

    #[test]
    fn a_speaker_change_inside_one_window_leaves_here_as_a_cannot_link() {
        // The shape of most live contexts: one voice, then a different one, both
        // inside the single 10 s window a 2-8 s context is padded into. pyannote
        // has already said these are two people; the turns must say so too, or
        // clustering re-derives it from bare embeddings and joins them on one
        // cosine above threshold.
        let mut masks = vec![0b001u8; 400];
        for m in masks.iter_mut().skip(200) {
            *m = 0b010;
        }
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, 0, &masks, 400 * FRAME_SHIFT);

        assert_eq!(turns.len(), 2, "the speaker change is a boundary");
        assert_eq!(turns[0].origin.local_speaker, 0b001);
        assert_eq!(turns[1].origin.local_speaker, 0b010);
        assert_eq!(
            turns[0].origin.same_speaker_as(turns[1].origin),
            Some(false),
            "two voices in one window must reach the caller as a cannot-link"
        );
    }

    #[test]
    fn a_voice_returning_after_an_interruption_leaves_here_as_a_must_link() {
        // A, B, A within one window. The two A runs are the same person and the
        // model knows it, so a caller can pool them into one observation instead
        // of clustering each short run alone.
        let mut masks = vec![0b001u8; 600];
        for m in masks.iter_mut().take(400).skip(200) {
            *m = 0b010;
        }
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, 0, &masks, 600 * FRAME_SHIFT);

        assert_eq!(turns.len(), 3);
        assert_eq!(
            turns[0].origin.same_speaker_as(turns[2].origin),
            Some(true),
            "the returning voice must be linked to its earlier run"
        );
        assert_eq!(
            turns[0].origin.same_speaker_as(turns[1].origin),
            Some(false)
        );
    }

    #[test]
    fn each_brief_interjection_gets_its_own_survival_budget() {
        // A monologue with two separate full-budget interjections, repaid by
        // long solo stretches between them. A cumulative budget closes the
        // turn on the second one for ANY bound value (2·MAX > MAX);
        // per-interjection with the earned refill, the run survives both.
        let max = MAX_SURVIVED_OVERLAP_FRAMES;
        let mut masks = vec![0b001u8; 300];
        for m in masks.iter_mut().take(100 + max).skip(100) {
            *m = 0b011;
        }
        for m in masks.iter_mut().take(200 + max).skip(200) {
            *m = 0b011;
        }
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, 0, &masks, 300 * FRAME_SHIFT);
        assert_eq!(
            turns.len(),
            1,
            "two brief interjections must not end the speaker's turn"
        );
        assert_eq!(turns[0].turn.start, 0);
        assert_eq!(turns[0].turn.end, 300 * FRAME_SHIFT);
    }

    #[test]
    fn a_long_overlap_still_closes_the_run() {
        // The bound still binds per interjection: a stretch of two voices
        // longer than the budget is a handover, and extending through it
        // would credit the wrong speaker. Spans are pinned so the boundary
        // itself is asserted: the run survives exactly MAX overlap frames and
        // closes on the next one; the voice re-opens on its first solo frame.
        let max = MAX_SURVIVED_OVERLAP_FRAMES;
        let mut masks = vec![0b001u8; 300];
        for m in masks.iter_mut().take(100 + max + 1).skip(100) {
            *m = 0b011;
        }
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, 0, &masks, 300 * FRAME_SHIFT);
        assert_eq!(
            turns.len(),
            2,
            "a handover-length overlap closes the run and the voice re-opens after it"
        );
        assert_eq!(turns[0].turn.end, (100 + max) * FRAME_SHIFT);
        assert_eq!(turns[1].turn.start, (100 + max + 1) * FRAME_SHIFT);
    }

    #[test]
    fn alternating_dropout_frames_cannot_keep_a_run_alive() {
        // pyannote's powerset argmax drops the second voice for single frames
        // at unvoiced consonants, so sustained crosstalk can read as
        // overlap-solo alternation. A free budget reset would extend the run
        // through the whole stretch one dropout at a time; the earned refill
        // (no payback from a lone solo frame) closes it right after the
        // budget is spent — the (MAX+1)th overlap frame, at 100 + 2·MAX.
        let max = MAX_SURVIVED_OVERLAP_FRAMES;
        let mut masks = vec![0b001u8; 300];
        let mut f = 100;
        while f < 100 + 4 * max {
            masks[f] = 0b011;
            f += 2;
        }
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, 0, &masks, 300 * FRAME_SHIFT);
        assert!(
            turns.len() >= 2,
            "sustained alternation must close the run, not extend it forever"
        );
        assert_eq!(turns[0].turn.end, (100 + 2 * max) * FRAME_SHIFT);
    }

    #[test]
    fn a_turn_is_stamped_with_the_window_that_produced_it() {
        let masks = vec![0b001u8; 400];
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, WINDOW_SAMPLES * 2, &masks, WINDOW_SAMPLES * 3);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].origin.window, 2);
    }

    #[test]
    fn indices_from_different_windows_carry_no_verdict_either_way() {
        // Why the window travels with the index at all: pyannote renumbers its
        // speakers every 10 s, so across windows "same index" is not a must-link
        // and "different index" is not a cannot-link. Answering anything but
        // `None` here would invent constraints out of renumbering.
        let first = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let same_index_next_window = TurnOrigin {
            window: 1,
            local_speaker: 0b001,
        };
        assert_eq!(first.same_speaker_as(same_index_next_window), None);
        assert_eq!(
            same_index_next_window.same_speaker_as(TurnOrigin {
                window: 1,
                local_speaker: 0b100,
            }),
            Some(false),
            "within one window it still answers"
        );
    }

    #[test]
    fn a_recovered_short_turn_reports_the_voice_it_owns_not_the_one_it_borrowed() {
        // `embedding_window` may pad an interjection with a neighbour's audio.
        // The index must keep describing the run's own frames, otherwise the
        // evidence would say the interjection IS the neighbour — the exact
        // mislabelling padding was accepted as a trade against.
        let mut masks = vec![0b010u8; 300];
        for m in masks.iter_mut().take(140).skip(100) {
            *m = 0b001;
        }
        let mut turns = Vec::new();
        push_turn(&mut turns, 0, 100, 140, 300 * FRAME_SHIFT, &masks, 0b001);

        assert_eq!(turns.len(), 1);
        assert!(turns[0].turn.is_padded());
        assert_eq!(turns[0].origin.local_speaker, 0b001);
    }
}

#[cfg(test)]
mod strict_support_tests {
    use super::*;
    #[test]
    fn a_reading_ignores_the_frames_past_the_audio() {
        // A context shorter than the model's window: the frames over its zero padding must
        // not become turns or voice runs, whatever the model said there.
        let mut masks = vec![0b001u8; 100];
        masks.extend([0b100u8; 489]);
        let samples = 100 * FRAME_SHIFT;
        let reading = context_reading_from_masks(&masks, samples);
        assert!(reading
            .turns
            .iter()
            .all(|t| t.origin.local_speaker != 0b100 && t.turn.end <= samples));
        assert!(reading
            .voices
            .iter()
            .all(|r| r.mask != 0b100 && r.end <= samples));
        assert!(!reading.turns.is_empty());
    }

    #[test]
    fn one_reading_keeps_the_turns_and_every_frames_voice_count() {
        // LUM-0311: 80 frames of one voice, 20 of two at once, 80 of another.
        let mut masks = vec![0b001u8; 80];
        masks.extend([0b011u8; 20]);
        masks.extend([0b010u8; 80]);
        let samples = masks.len() * FRAME_SHIFT;
        let reading = context_reading_from_masks(&masks, samples);
        let run = |a: usize, b: usize, mask: u8| StrictMaskRun {
            start: a * FRAME_SHIFT,
            end: b * FRAME_SHIFT,
            mask,
        };
        assert_eq!(
            reading.voices,
            vec![run(0, 80, 0b001), run(80, 100, 0b011), run(100, 180, 0b010)]
        );
        let mut turns = Vec::new();
        turns_from_masks(&mut turns, 0, &masks, samples);
        assert_eq!(reading.turns, turns);
        for voice in [0b001, 0b010] {
            assert!(reading
                .turns
                .iter()
                .any(|t| t.origin.local_speaker == voice));
        }
    }
    #[test]
    fn strict_saved_masks_keep_tiny_changes_overlap_and_silence() {
        let masks = [1, 1, 2, 1, 3, 1, 0, 1];
        let runs = strict_runs_from_masks(&masks, 8 * FRAME_SHIFT);
        assert_eq!(
            runs.iter().map(|r| r.mask).collect::<Vec<_>>(),
            vec![1, 2, 1, 3, 1, 0, 1]
        );
        assert_eq!(
            runs[1],
            StrictMaskRun {
                start: 540,
                end: 810,
                mask: 2
            }
        );
        assert_eq!(
            runs.iter().map(|r| r.end - r.start).sum::<usize>(),
            8 * FRAME_SHIFT
        );
    }
    #[test]
    fn strict_saved_masks_never_claim_padding_or_unobserved_tail() {
        assert_eq!(
            strict_runs_from_masks(&[1; 589], 160_000)
                .last()
                .unwrap()
                .end,
            159_030
        );
        assert_eq!(
            strict_runs_from_masks(&[1; 589], 539),
            vec![StrictMaskRun {
                start: 0,
                end: 270,
                mask: 1
            }]
        );
        assert!(strict_runs_from_masks(&[1; 589], 269).is_empty());
    }
}
