//! Offline speaker-clustering evaluation harness (LUM-0056 DER gate).
//!
//! The acoustic split/merge threshold `gates::MIN_ACOUSTIC_COSINE_FOR_MATCH`
//! ships at 0.45, recalibrated for the ResNet34-LM embedder (LUM-0071) from the
//! CAM++-era 0.70 that this harness measured as 2-15x too high (it needs "real
//! audio through ears" to validate live). This harness
//! closes that gap WITHOUT a live session or human ears: it drives the *exact*
//! production embedder ([`SpeakerEmbedder`]) and the *exact* production
//! clustering ([`SpeakerEngine::assign_turn_acoustically`]) over pre-recorded
//! meetings, then reports the numbers that actually diagnose the threshold.
//!
//! It is `#[ignore]`d so it never runs in CI (it needs the on-disk ONNX model,
//! the machine-bound `~/.lumen/dev.key` to decrypt `*.wav.enc`, and real
//! recordings). Run it explicitly:
//!
//! ```text
//! # one file (plain .wav or machine-encrypted .wav.enc):
//! LUMEN_EVAL_WAV=/path/to/meeting.wav \
//!   cargo test -p lumen speaker_engine::der_eval -- --ignored --nocapture
//!
//! # a Lumen-Recordings directory (scans <dir>/*/<epoch>.wav[.enc]):
//! LUMEN_EVAL_DIR="$HOME/Workspace/Lumen-Recordings" LUMEN_EVAL_MAX_FILES=4 \
//!   cargo test -p lumen speaker_engine::der_eval -- --ignored --nocapture
//! ```
//!
//! ## What it can and cannot tell you
//!
//! It CANNOT compute true DER — these recordings carry no ground-truth "who
//! spoke when" labels. What it CAN do is the label-free signal that pins the
//! threshold: the **pairwise cosine distribution** of a real multi-speaker
//! meeting is bimodal (a high mode = same speaker, a low mode = different
//! speakers). The right threshold sits in the valley between them. Where 0.70
//! lands on that histogram — plus the cluster-count sweep read against the
//! true speaker count the human supplies — says which way 0.70 errs:
//!   * 0.70 above the same-speaker mode  → one voice splits into many `A{n}`.
//!   * 0.70 below the different-speaker mode → distinct voices merge into one.
//!
//! ## Segmentation caveat
//!
//! The live app gets turn boundaries from the vendor stream; offline there are
//! none, so this slices fixed windows (default 3 s, non-overlapping) gated by
//! the embedder's own length/RMS filters. Windows straddling a real speaker
//! change are mixed-voice and slightly depress same-speaker cohesion — a known
//! floor on the numbers, not a bug. It is sufficient to read threshold
//! *direction*; a VAD/RTTM front-end would tighten absolute values later.

#![cfg(test)]

use std::path::{Path, PathBuf};

use std::sync::Mutex;

use ort::session::Session;
use ort::value::Tensor;

use super::embedder::{self, SpeakerEmbedder, MAX_EMBED_SAMPLES, MIN_EMBED_SAMPLES};
use super::fbank::{apply_cmn, FbankComputer, NUM_BINS};
use super::segmentation::{self, PyannoteSegmenter};
use super::vad::{self, SileroVad, SpeechOpts};
use super::{gates, SpeakerEngine};
use crate::audio::resample_to_16k;

/// Drop-in alternative embedder for the model-swap experiment (leverage #2).
/// Reuses the exact 80-mel kaldi front-end + CMN (byte-for-byte the same as the
/// production `SpeakerEmbedder`) but does NOT assert the 192-d output, so a
/// different sherpa-onnx/WeSpeaker model (e.g. ResNet293-LM, 256-d) can be run
/// against the SAME recordings + clustering to compare intra-speaker tightness.
struct AltEmbedder {
    session: Mutex<Session>,
    fbank: FbankComputer,
}

impl AltEmbedder {
    fn load(model_path: &Path) -> Result<Self, String> {
        let session = Session::builder()
            .map_err(|e| format!("ort builder: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| format!("load alt model {}: {e}", model_path.display()))?;
        Ok(Self {
            session: Mutex::new(session),
            fbank: FbankComputer::new(),
        })
    }

    /// Mirror of `SpeakerEmbedder::embed_turn_16k` minus the fixed-dim assert.
    fn embed(&self, samples: &[f32]) -> Result<Option<Vec<f32>>, String> {
        if samples.len() < MIN_EMBED_SAMPLES {
            return Ok(None);
        }
        let samples = if samples.len() > MAX_EMBED_SAMPLES {
            &samples[samples.len() - MAX_EMBED_SAMPLES..]
        } else {
            samples
        };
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
            .map_err(|e| format!("alt input tensor: {e}"))?;
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session
            .run(ort::inputs![input])
            .map_err(|e| format!("alt inference: {e}"))?;
        let (_, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("read alt output: {e}"))?;
        if data.is_empty() {
            return Ok(None);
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

// ---------------------------------------------------------------------------
// Config (env-driven so the same test body serves single-file and dir runs)
// ---------------------------------------------------------------------------

fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Thresholds swept for the cluster-count curve. 0.45 is the shipped const.
const SWEEP: &[f32] = &[
    0.40, 0.45, 0.50, 0.55, 0.60, 0.65, 0.70, 0.75, 0.80, 0.85, 0.90,
];

// ---------------------------------------------------------------------------
// Faithful copy of the production assign loop, parameterized on `threshold`.
// Mirrors `SpeakerEngine::assign_turn_acoustically` (mod.rs) EXACTLY: L2-
// normalize the incoming vector, fold into the nearest centroid whose cosine
// >= threshold via running mean + renormalize, else originate a new cluster.
// A parity assert below proves this reproduces the real engine at its const.
// ---------------------------------------------------------------------------

struct SweepCluster {
    centroid: Vec<f32>,
    count: u32,
}

/// Same as `speaker_engine::l2_normalize` (that fn is private to mod.rs).
fn l2_normalize(v: &mut [f32]) {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

/// Cluster `embeddings` at `threshold`, returning the clusters and, for each
/// input embedding, the index of the cluster it landed in (chronological /
/// online order — the same order the live engine sees turns).
fn cluster(embeddings: &[Vec<f32>], threshold: f32) -> (Vec<SweepCluster>, Vec<usize>) {
    let mut clusters: Vec<SweepCluster> = Vec::new();
    let mut labels: Vec<usize> = Vec::with_capacity(embeddings.len());

    for emb in embeddings {
        // Production guard: empty / all-zero never forms identity.
        if emb.is_empty() || emb.iter().all(|x| *x == 0.0) {
            labels.push(usize::MAX);
            continue;
        }
        let mut incoming = emb.clone();
        l2_normalize(&mut incoming);

        let mut best: Option<(f32, usize)> = None;
        for (i, c) in clusters.iter().enumerate() {
            if c.centroid.len() != incoming.len() {
                continue;
            }
            let cos = gates::cosine_similarity(&c.centroid, &incoming);
            if best.is_none_or(|(b, _)| cos > b) {
                best = Some((cos, i));
            }
        }

        if let Some((cos, i)) = best {
            if cos >= threshold {
                let c = &mut clusters[i];
                let n = c.count as f32;
                for (acc, x) in c.centroid.iter_mut().zip(incoming.iter()) {
                    *acc = (*acc * n + *x) / (n + 1.0);
                }
                l2_normalize(&mut c.centroid);
                c.count = c.count.saturating_add(1);
                labels.push(i);
                continue;
            }
        }
        labels.push(clusters.len());
        clusters.push(SweepCluster {
            centroid: incoming,
            count: 1,
        });
    }
    (clusters, labels)
}

// ---------------------------------------------------------------------------
// Audio load → 16 kHz → fixed-window embeddings
// ---------------------------------------------------------------------------

/// Resolve a recording path to 16 kHz mono f32 PCM, decrypting `*.wav.enc`
/// through the production crypto path (machine-bound `~/.lumen/dev.key`).
pub(super) fn load_16k(path: &Path) -> Result<Vec<f32>, String> {
    let is_enc = path.extension().is_some_and(|e| e == "enc");
    let mut _tmp_guard: Option<TmpFile> = None;
    let wav_path: PathBuf = if is_enc {
        let tmp = std::env::temp_dir().join(format!(
            "lumen_eval_{}.wav",
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("dec")
        ));
        crate::crypto::decrypt_file(path, &tmp)
            .map_err(|e| format!("decrypt {}: {e}", path.display()))?;
        _tmp_guard = Some(TmpFile(tmp.clone()));
        tmp
    } else {
        path.to_path_buf()
    };

    let (mut samples, native_rate, channels) = read_wav_pcm16_tolerant(&wav_path)?;

    // Downmix to mono if needed (recordings are mono; be defensive).
    if channels > 1 {
        samples = samples
            .chunks(channels)
            .map(|f| (f.iter().map(|&s| s as i32).sum::<i32>() / channels as i32) as i16)
            .collect();
    }
    Ok(resample_to_16k(&samples, native_rate))
}

/// Tolerant PCM-16 WAV reader. Lumen's recorder writes the RIFF/`data` chunk
/// SIZE fields as 0 and never back-patches them on close (crash-safe streaming
/// write), so a spec-compliant reader (hound, Python `wave`) sees an empty
/// file. We parse `fmt ` for the format, then read the `data` payload to EOF
/// regardless of its declared size. Returns (i16 samples, sample_rate, channels).
fn read_wav_pcm16_tolerant(path: &Path) -> Result<(Vec<i16>, u32, usize), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read wav bytes: {e}"))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let u16le = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
    let u32le = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);

    // Walk chunks from offset 12 to locate `fmt ` and `data`.
    let (mut fmt_off, mut data_off, mut data_len) = (None, None, 0usize);
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let sz = u32le(pos + 4) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            fmt_off = Some(body);
        } else if id == b"data" {
            data_off = Some(body);
            // Trust the declared size only if it's sane; else read to EOF.
            data_len = if sz == 0 || body + sz > bytes.len() {
                bytes.len() - body
            } else {
                sz
            };
            break; // audio follows; stop walking
        }
        // Chunks are word-aligned; a 0-size non-data chunk would loop forever.
        let advance = if sz == 0 { 0 } else { sz + (sz & 1) };
        if advance == 0 {
            break;
        }
        pos = body + advance;
    }
    let fmt = fmt_off.ok_or("no fmt chunk")?;
    let data = data_off.ok_or("no data chunk")?;
    let audio_fmt = u16le(fmt);
    let channels = u16le(fmt + 2).max(1) as usize;
    let sample_rate = u32le(fmt + 4);
    let bits = u16le(fmt + 14);
    if audio_fmt != 1 || bits != 16 {
        return Err(format!(
            "unsupported WAV (fmt={audio_fmt}, bits={bits}); expected PCM s16"
        ));
    }
    let usable = data_len - (data_len % 2);
    let mut samples = Vec::with_capacity(usable / 2);
    let mut i = data;
    let end = data + usable;
    while i + 2 <= end {
        samples.push(i16::from_le_bytes([bytes[i], bytes[i + 1]]));
        i += 2;
    }
    Ok((samples, sample_rate, channels))
}

struct TmpFile(PathBuf);
impl Drop for TmpFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Fixed non-overlapping (or hopped) windows over `pcm16k`.
fn segments_fixed(pcm16k: &[f32], win_secs: f32, hop_secs: f32) -> Vec<(usize, usize)> {
    let win = ((win_secs * 16_000.0) as usize).max(MIN_EMBED_SAMPLES);
    let hop = ((hop_secs * 16_000.0) as usize).max(1);
    let mut segs = Vec::new();
    let mut start = 0usize;
    while start + win <= pcm16k.len() {
        segs.push((start, start + win));
        start += hop;
    }
    segs
}

/// Energy-VAD segmentation: utterance-like turns split on silence. Far closer
/// to what a vendor emits than fixed windows, so it removes the "a 3 s window
/// straddling one speaker gets fragmented" artifact. Frames of 25 ms; a run of
/// speech frames becomes a turn, broken by >= `min_sil` of silence; turns are
/// clamped to [MIN_EMBED_SAMPLES, MAX_EMBED_SAMPLES] (long turns chopped).
fn segments_vad(pcm16k: &[f32]) -> Vec<(usize, usize)> {
    const FRAME: usize = 400; // 25 ms @16k
    let min_sil_frames = (0.40 * 16_000.0 / FRAME as f32) as usize; // 0.40 s gap ends a turn
    let min_len = MIN_EMBED_SAMPLES;
    let max_len = MAX_EMBED_SAMPLES;

    // Per-frame RMS, then an adaptive floor: max(abs silence floor, 0.35 * median voiced).
    let nframes = pcm16k.len() / FRAME;
    let mut rms = Vec::with_capacity(nframes);
    for f in 0..nframes {
        let s = &pcm16k[f * FRAME..(f + 1) * FRAME];
        rms.push((s.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).sqrt());
    }
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let floor = (0.35 * median).max(0.0018);

    let mut segs = Vec::new();
    let mut in_speech = false;
    let mut seg_start = 0usize;
    let mut sil_run = 0usize;
    for (f, &frame_rms) in rms.iter().enumerate().take(nframes) {
        let voiced = frame_rms >= floor;
        if voiced {
            if !in_speech {
                in_speech = true;
                seg_start = f * FRAME;
            }
            sil_run = 0;
        } else if in_speech {
            sil_run += 1;
            if sil_run >= min_sil_frames {
                let seg_end = (f - sil_run + 1) * FRAME;
                push_clamped(&mut segs, seg_start, seg_end, min_len, max_len);
                in_speech = false;
            }
        }
    }
    if in_speech {
        push_clamped(&mut segs, seg_start, nframes * FRAME, min_len, max_len);
    }
    segs
}

/// Experimental LUM-0103 evidence-generation spike: dense short candidate
/// windows over voiced audio. This intentionally lives only in the ignored eval
/// harness. The hypothesis is that direct candidate extraction around energy
/// changes can surface brief interjection speakers that pyannote's flattened
/// turns absorb before the embedder ever sees them.
fn segments_change_candidates(pcm16k: &[f32]) -> Vec<(usize, usize)> {
    const FRAME: usize = 400; // 25 ms @16k
    const WIN_MS: usize = 1_600;
    const HOP_MS: usize = 400;
    let win = WIN_MS * 16;
    let hop = HOP_MS * 16;
    if pcm16k.len() < win {
        return Vec::new();
    }

    let nframes = pcm16k.len() / FRAME;
    let mut rms = Vec::with_capacity(nframes);
    for f in 0..nframes {
        let s = &pcm16k[f * FRAME..(f + 1) * FRAME];
        rms.push((s.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).sqrt());
    }
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let floor = (0.30 * median).max(0.0018);

    let mut segs = Vec::new();
    let mut start = 0usize;
    while start + win <= pcm16k.len() {
        let frame_a = start / FRAME;
        let frame_b = ((start + win) / FRAME).min(rms.len());
        let voiced = if frame_b > frame_a {
            rms[frame_a..frame_b]
                .iter()
                .filter(|&&v| v >= floor)
                .count()
        } else {
            0
        };
        let total = frame_b.saturating_sub(frame_a).max(1);
        if voiced * 100 / total >= 60 {
            segs.push((start, start + win));
        }
        start += hop;
    }
    segs
}

/// Push [start,end), dropping sub-min turns and chopping over-max turns into
/// <= max_len pieces (each still >= min_len).
fn push_clamped(
    segs: &mut Vec<(usize, usize)>,
    start: usize,
    end: usize,
    min_len: usize,
    max_len: usize,
) {
    let mut s = start;
    while end - s > max_len {
        segs.push((s, s + max_len));
        s += max_len;
    }
    if end - s >= min_len {
        segs.push((s, end));
    }
}

/// Embed each segment with the production embedder (short/quiet drop to `None`).
fn embed_segments(
    embedder: &SpeakerEmbedder,
    pcm16k: &[f32],
    segs: &[(usize, usize)],
) -> Result<Vec<Vec<f32>>, String> {
    let mut out = Vec::new();
    for &(a, b) in segs {
        let b = b.min(pcm16k.len());
        if b <= a {
            continue;
        }
        if let Some(emb) = embedder.embed_turn_16k(&pcm16k[a..b])? {
            out.push(emb);
        }
    }
    Ok(out)
}

/// Order-independent centroid-linkage agglomerative clustering — the reference
/// for what an end-of-turn merge pass would achieve. Repeatedly merges the two
/// clusters whose centroids are most similar while that similarity >= threshold
/// (weighted-mean centroid, L2-renormalized — same fold math as the engine).
/// Returns the final cluster count.
fn agglomerative_count(embeddings: &[Vec<f32>], threshold: f32) -> usize {
    let mut cents: Vec<(Vec<f32>, u32)> = embeddings
        .iter()
        .filter(|e| !e.is_empty() && e.iter().any(|x| *x != 0.0))
        .map(|e| {
            let mut v = e.clone();
            l2_normalize(&mut v);
            (v, 1u32)
        })
        .collect();
    loop {
        let (mut bi, mut bj, mut best) = (0usize, 0usize, threshold);
        let mut found = false;
        for i in 0..cents.len() {
            for j in (i + 1)..cents.len() {
                let c = gates::cosine_similarity(&cents[i].0, &cents[j].0);
                if c >= best {
                    best = c;
                    bi = i;
                    bj = j;
                    found = true;
                }
            }
        }
        if !found {
            break;
        }
        let (cj, nj) = cents.remove(bj);
        let (ci, ni) = &mut cents[bi];
        let (a, b) = (*ni as f32, nj as f32);
        for (x, y) in ci.iter_mut().zip(cj.iter()) {
            *x = (*x * a + *y * b) / (a + b);
        }
        l2_normalize(ci);
        *ni += nj;
    }
    cents.len()
}

/// Proposed production clustering: online greedy assignment at `t_assign`
/// (easy to grow a voice) followed by an authority-gated centroid merge-pass at
/// `t_merge >= t_assign` (hard to fuse two ESTABLISHED voices). The asymmetry is
/// the fix for both failure modes seen in the eval: a low `t_assign` stops a
/// single voice fragmenting, while a conservative `t_merge` + the `min_obs`
/// authority gate stops the centroid-linkage chaining that collapsed distinct
/// speakers in the naive agglomerative prototype (Bengali→1, Eng-short→3).
/// Returns (cluster_count, merges_applied).
/// The sweep clusterer, with production's origination gate in front of it.
///
/// [`cluster`] is the plain greedy assigner: whatever fails to match at the
/// threshold founds a cluster on the spot. Production has not worked that way
/// since LUM-0244. There, a window matching nobody must clear two further bars
/// before it may assert that a new person exists:
///
/// * **distinct** — nearest centroid below
///   [`gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT`] (0.30), which is well under the
///   0.40 match threshold. The band between the two is same-voice drift, and a
///   window landing in it originates nothing.
/// * **corroborated** — an earlier unmatched window that resembles this one,
///   cosine in \[[`gates::MIN_ACOUSTIC_COSINE_FOR_MATCH`],
///   [`gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION`]): they must look alike,
///   and not so alike that a constant signal could corroborate itself. One odd
///   window — a bad boundary, a cough, two people talking at once — cannot
///   invent a participant; somebody really in the room speaks twice.
///
/// Distinct but uncorroborated sightings are remembered and drained at the end
/// exactly as `drain_pending_first_sightings` drains them: decisions frozen
/// against one roster (folding as you go makes each fold move the centroid for
/// the next sighting, which cascades), fold at the single-observation identity
/// bar, originate when still clearly distinct, and leave the 0.30..0.60 band
/// unattributed rather than merging one person into another's cluster.
///
/// One production input this cannot mirror: `cannot_link`, pyannote's own
/// verdict that two runs inside a 10 s window are different local speakers,
/// which stands in for the second sighting. [`segmentation::SpeakerTurn`] does
/// not carry it. So this is a LOWER bound on originations — it can under-count
/// clusters, never over-count them. Worth stating plainly, because the gate it
/// feeds is an upper bound on cluster count and this bias points the friendly
/// way.
///
/// `usize::MAX` labels a turn no cluster claimed, which is the honest outcome
/// for refused evidence and is excluded from the cluster count.
fn cluster_as_shipped(embeddings: &[Vec<f32>], threshold: f32) -> Vec<usize> {
    struct Sweep {
        centroid: Vec<f32>,
        count: f32,
    }
    fn nearest(clusters: &[Sweep], incoming: &[f32]) -> Option<(f32, usize)> {
        let mut best: Option<(f32, usize)> = None;
        for (index, cluster) in clusters.iter().enumerate() {
            if cluster.centroid.len() != incoming.len() {
                continue;
            }
            let cosine = gates::cosine_similarity(&cluster.centroid, incoming);
            if best.is_none_or(|(b, _)| cosine > b) {
                best = Some((cosine, index));
            }
        }
        best
    }
    fn fold(cluster: &mut Sweep, incoming: &[f32]) {
        for (acc, x) in cluster.centroid.iter_mut().zip(incoming.iter()) {
            *acc = (*acc * cluster.count + *x) / (cluster.count + 1.0);
        }
        l2_normalize(&mut cluster.centroid);
        cluster.count += 1.0;
    }

    let mut clusters: Vec<Sweep> = Vec::new();
    let mut labels: Vec<usize> = vec![usize::MAX; embeddings.len()];
    // (embedding, index of the turn it came from) so a sighting that later
    // originates or folds can take its turn's label with it.
    let mut pending: Vec<(Vec<f32>, usize)> = Vec::new();

    for (index, embedding) in embeddings.iter().enumerate() {
        if embedding.is_empty() || embedding.iter().all(|x| *x == 0.0) {
            continue;
        }
        let mut incoming = embedding.clone();
        l2_normalize(&mut incoming);
        let best = nearest(&clusters, &incoming);
        if let Some((cosine, at)) = best {
            if cosine >= threshold {
                fold(&mut clusters[at], &incoming);
                labels[index] = at;
                continue;
            }
        }
        let nearest_cosine = best.map_or(-1.0, |(cosine, _)| cosine);
        if nearest_cosine >= gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT {
            // Same-voice drift. Forgotten outright, not remembered — this is
            // where a second sighting would be somebody's own voice wobbling.
            continue;
        }
        let corroborator = pending.iter().position(|(sighting, _)| {
            sighting.len() == incoming.len()
                && (gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
                    ..gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION)
                    .contains(&gates::cosine_similarity(sighting, &incoming))
        });
        match corroborator {
            Some(at) => {
                let (sighting, sighting_index) = pending.remove(at);
                let born = clusters.len();
                clusters.push(Sweep {
                    centroid: incoming.clone(),
                    count: 1.0,
                });
                // The cluster starts life with both observations, the way the
                // worker folds its corroborating sighting in on origination.
                fold(&mut clusters[born], &sighting);
                labels[index] = born;
                labels[sighting_index] = born;
            }
            None => pending.push((incoming, index)),
        }
    }

    // Stop-time drain, decisions frozen against the roster the run ended with.
    enum Drain {
        Fold(usize),
        Originate,
        Skip,
    }
    let decisions: Vec<Drain> = pending
        .iter()
        .map(|(sighting, _)| match nearest(&clusters, sighting) {
            Some((cosine, at)) if cosine >= gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH => {
                Drain::Fold(at)
            }
            Some((cosine, _)) if cosine < gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT => {
                Drain::Originate
            }
            Some(_) => Drain::Skip,
            None => Drain::Originate,
        })
        .collect();
    for ((sighting, index), decision) in pending.into_iter().zip(decisions) {
        match decision {
            Drain::Fold(at) => {
                fold(&mut clusters[at], &sighting);
                labels[index] = at;
            }
            Drain::Originate => {
                // Decisions are frozen, but the call production makes here is
                // `originate_pending_voice`, which goes through the ordinary
                // assignment path: it matches and folds against the roster as
                // it stands at the moment of the call, and originates only when
                // nothing matches. So a sighting whose person was minted by an
                // earlier sighting in this same drain lands on them rather than
                // beside them. Without this the drain duplicates every voice it
                // creates.
                match nearest(&clusters, &sighting) {
                    Some((cosine, at)) if cosine >= threshold => {
                        fold(&mut clusters[at], &sighting);
                        labels[index] = at;
                    }
                    _ => {
                        labels[index] = clusters.len();
                        clusters.push(Sweep {
                            centroid: sighting,
                            count: 1.0,
                        });
                    }
                }
            }
            Drain::Skip => {}
        }
    }
    labels
}

fn cluster_assign_then_merge(
    embeddings: &[Vec<f32>],
    t_assign: f32,
    t_merge: f32,
    min_obs: u32,
) -> (usize, usize) {
    // Phase 1 — online greedy assignment (identical to production `cluster`).
    let (mut clusters, _labels) = cluster(embeddings, t_assign);

    // Phase 2 — iterative merge-pass. Repeatedly fuse the two most-similar
    // clusters that are BOTH authority-grade and whose centroids clear
    // `t_merge`. Singletons/noise (count < min_obs) can't trigger a merge.
    let mut merges = 0usize;
    loop {
        let mut best: Option<(f32, usize, usize)> = None;
        for i in 0..clusters.len() {
            for j in (i + 1)..clusters.len() {
                if clusters[i].count < min_obs || clusters[j].count < min_obs {
                    continue;
                }
                let c = gates::cosine_similarity(&clusters[i].centroid, &clusters[j].centroid);
                if c >= t_merge && best.is_none_or(|(b, _, _)| c > b) {
                    best = Some((c, i, j));
                }
            }
        }
        let Some((_, i, j)) = best else { break };
        // Weighted-mean merge (same fold math as the engine), then renormalize.
        let (ci, ni) = (clusters[j].centroid.clone(), clusters[j].count);
        let a = clusters[i].count as f32;
        let b = ni as f32;
        for (x, y) in clusters[i].centroid.iter_mut().zip(ci.iter()) {
            *x = (*x * a + *y * b) / (a + b);
        }
        l2_normalize(&mut clusters[i].centroid);
        clusters[i].count += ni;
        clusters.remove(j);
        merges += 1;
    }
    (clusters.len(), merges)
}

// ---------------------------------------------------------------------------
// AS-Norm (adaptive symmetric score normalization) prototype — leverage #1.
// Raw cosine needs a different cutoff per language/speaker (Bengali wants a
// different value than English), which is why a single fixed 0.70 can't win.
// AS-Norm rescales each score against an imposter COHORT so one threshold is
// stable across conditions. Score(x,c) = 0.5*[(cos-μx)/σx + (cos-μc)/σc], where
// (μ,σ) are the top-N cohort-cosine mean/std of x and of the centroid c.
// ---------------------------------------------------------------------------

/// Build an impostor cohort from registered public-labelled recordings.
/// Production would bundle a fixed, versioned cohort.
fn build_cohort(
    embedder: &SpeakerEmbedder,
    dir: &Path,
    n_files: usize,
    per_file_cap: usize,
) -> Vec<Vec<f32>> {
    let files = discover_recordings(dir, n_files);
    let mut cohort = Vec::new();
    for f in &files {
        let Ok(pcm) = load_16k(f) else { continue };
        let segs = segments_vad(&pcm);
        if let Ok(mut embs) = embed_segments(embedder, &pcm, &segs) {
            embs.truncate(per_file_cap);
            for mut e in embs {
                l2_normalize(&mut e);
                cohort.push(e);
            }
        }
    }
    cohort
}

/// Top-N cohort-cosine (mean, std) for an embedding.
fn cohort_stats(x: &[f32], cohort: &[Vec<f32>], topn: usize) -> (f32, f32) {
    let mut sims: Vec<f32> = cohort
        .iter()
        .map(|c| gates::cosine_similarity(x, c))
        .collect();
    sims.sort_by(|a, b| b.partial_cmp(a).unwrap()); // descending
    let k = topn.min(sims.len()).max(1);
    let top = &sims[..k];
    let mean = top.iter().sum::<f32>() / k as f32;
    let var = top.iter().map(|s| (s - mean) * (s - mean)).sum::<f32>() / k as f32;
    (mean, var.sqrt().max(1e-6))
}

fn asnorm_score(cos: f32, sx: (f32, f32), sc: (f32, f32)) -> f32 {
    0.5 * ((cos - sx.0) / sx.1 + (cos - sc.0) / sc.1)
}

/// Online greedy clustering in the AS-Norm score domain. Returns cluster count.
fn cluster_asnorm(
    embeddings: &[Vec<f32>],
    cohort: &[Vec<f32>],
    threshold: f32,
    topn: usize,
) -> usize {
    struct C {
        centroid: Vec<f32>,
        count: u32,
    }
    let mut clusters: Vec<C> = Vec::new();
    let mut cent_stats: Vec<(f32, f32)> = Vec::new();
    for emb in embeddings {
        if emb.is_empty() || emb.iter().all(|x| *x == 0.0) {
            continue;
        }
        let mut incoming = emb.clone();
        l2_normalize(&mut incoming);
        let sx = cohort_stats(&incoming, cohort, topn);
        let mut best: Option<(f32, usize)> = None;
        for (i, c) in clusters.iter().enumerate() {
            let cos = gates::cosine_similarity(&c.centroid, &incoming);
            let s = asnorm_score(cos, sx, cent_stats[i]);
            if best.is_none_or(|(b, _)| s > b) {
                best = Some((s, i));
            }
        }
        if let Some((s, i)) = best {
            if s >= threshold {
                let c = &mut clusters[i];
                let n = c.count as f32;
                for (acc, x) in c.centroid.iter_mut().zip(incoming.iter()) {
                    *acc = (*acc * n + *x) / (n + 1.0);
                }
                l2_normalize(&mut c.centroid);
                c.count += 1;
                cent_stats[i] = cohort_stats(&c.centroid, cohort, topn);
                continue;
            }
        }
        cent_stats.push(cohort_stats(&incoming, cohort, topn));
        clusters.push(C {
            centroid: incoming,
            count: 1,
        });
    }
    clusters.len()
}

/// AS-Norm normalized-threshold sweep (leverage #1 test). Thresholds are in the
/// normalized score domain (roughly z-score units), not cosine.
const ASNORM_SWEEP: &[f32] = &[-0.5, 0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0];

// ---------------------------------------------------------------------------
// Metrics
// ---------------------------------------------------------------------------

/// All i<j pairwise centroid-space cosines across the window embeddings.
fn pairwise_cosines(embeddings: &[Vec<f32>]) -> Vec<f32> {
    let mut v = Vec::with_capacity(embeddings.len().saturating_mul(embeddings.len()) / 2);
    for i in 0..embeddings.len() {
        for j in (i + 1)..embeddings.len() {
            v.push(gates::cosine_similarity(&embeddings[i], &embeddings[j]));
        }
    }
    v
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return f32::NAN;
    }
    let idx = ((p / 100.0) * (sorted.len() - 1) as f32).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// ASCII histogram of pairwise cosines in 0.05 bins over [-0.1, 1.0], with a
/// `<= 0.70 marker` on the bin the threshold falls in.
fn print_cosine_histogram(pairwise: &[f32]) {
    const LO: f32 = -0.1;
    const HI: f32 = 1.0;
    const STEP: f32 = 0.05;
    let nbins = (((HI - LO) / STEP).round()) as usize;
    let mut bins = vec![0usize; nbins];
    for &c in pairwise {
        let mut b = ((c - LO) / STEP).floor() as isize;
        if b < 0 {
            b = 0;
        }
        if b as usize >= nbins {
            b = nbins as isize - 1;
        }
        bins[b as usize] += 1;
    }
    let max = bins.iter().copied().max().unwrap_or(1).max(1);
    let total = pairwise.len().max(1);
    println!("  pairwise cosine histogram ({} pairs):", pairwise.len());
    for (i, &count) in bins.iter().enumerate() {
        let lo = LO + i as f32 * STEP;
        let hi = lo + STEP;
        let bar_len = (count * 40 / max).min(40);
        let bar: String = "#".repeat(bar_len);
        let pct = 100.0 * count as f32 / total as f32;
        let mark = if lo <= 0.70 && 0.70 < hi {
            "  <- 0.70 threshold"
        } else {
            ""
        };
        println!(
            "   [{:+.2},{:+.2}) {:>6} {:>5.1}% {}{}",
            lo, hi, count, pct, bar, mark
        );
    }
}

/// Fraction of pairwise cosines in [MAX_DISTINCT, MATCH) — the "unsure" band
/// between "confidently different" (0.45) and "same voice" (0.70). A heavy
/// mass here means the threshold is slicing through pairs it cannot confidently
/// call, the zone where over-split / under-merge trade off.
fn unsure_band_fraction(pairwise: &[f32]) -> f32 {
    if pairwise.is_empty() {
        return f32::NAN;
    }
    let lo = gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT;
    let hi = gates::MIN_ACOUSTIC_COSINE_FOR_MATCH;
    let n = pairwise.iter().filter(|&&c| c >= lo && c < hi).count();
    n as f32 / pairwise.len() as f32
}

// ---------------------------------------------------------------------------
// Per-file evaluation
// ---------------------------------------------------------------------------

#[expect(
    clippy::too_many_arguments,
    reason = "the offline evaluator keeps its independent model and scoring knobs explicit"
)]
fn evaluate_file(
    embedder: &SpeakerEmbedder,
    path: &Path,
    seg_mode: &str,
    win_secs: f32,
    hop_secs: f32,
    truth: Option<usize>,
    cohort: &[Vec<f32>],
    vad: Option<&SileroVad>,
    alt: Option<&AltEmbedder>,
    seg: Option<&PyannoteSegmenter>,
) {
    println!("\n============================================================");
    println!("FILE: {}", path.display());
    if let Some(t) = truth {
        println!("GROUND TRUTH: {t} speakers");
    }
    println!("============================================================");

    let pcm = match load_16k(path) {
        Ok(p) => p,
        Err(e) => {
            println!("  SKIP — {e}");
            return;
        }
    };
    let dur = pcm.len() as f32 / 16_000.0;
    println!(
        "  duration: {:.1}s  ({:.1} min) @16kHz mono",
        dur,
        dur / 60.0
    );

    let segs = match seg_mode {
        "fixed" => {
            println!(
                "  segmentation: fixed {:.1}s window / {:.1}s hop",
                win_secs, hop_secs
            );
            segments_fixed(&pcm, win_secs, hop_secs)
        }
        "pyannote" | "pyannote-padded" | "pyannote-padded-dense" => {
            let Some(s) = seg else {
                println!("  SKIP — pyannote seg requested but segmenter not loaded");
                return;
            };
            let t = match if seg_mode == "pyannote-padded" {
                s.speaker_turn_candidates_padded(&pcm)
            } else if seg_mode == "pyannote-padded-dense" {
                s.speaker_turn_candidates_padded_dense(&pcm)
            } else {
                s.speaker_turns(&pcm)
            } {
                Ok(t) => t,
                Err(e) => {
                    println!("  SKIP — pyannote segmentation failed: {e}");
                    return;
                }
            };
            let avg = if t.is_empty() {
                0.0
            } else {
                t.iter().map(|(a, b)| (b - a) as f32).sum::<f32>() / t.len() as f32 / 16_000.0
            };
            println!(
                "  segmentation: pyannote-segmentation-3.0 ({}) — {} single-speaker turns, avg {:.1}s",
                if seg_mode == "pyannote-padded" {
                    "short-run padded"
                } else if seg_mode == "pyannote-padded-dense" {
                    "short-run padded + dense long-run scan"
                } else {
                    "production"
                },
                t.len(), avg
            );
            t
        }
        "silero" => {
            let Some(v) = vad else {
                println!("  SKIP — silero seg requested but VAD not loaded");
                return;
            };
            let s = match v.speech_timestamps(&pcm, SpeechOpts::default()) {
                Ok(s) => s,
                Err(e) => {
                    println!("  SKIP — silero VAD failed: {e}");
                    return;
                }
            };
            let avg = if s.is_empty() {
                0.0
            } else {
                s.iter().map(|(a, b)| (b - a) as f32).sum::<f32>() / s.len() as f32 / 16_000.0
            };
            let voiced: f32 = s.iter().map(|(a, b)| (b - a) as f32).sum::<f32>() / 16_000.0;
            println!(
                "  segmentation: Silero VAD v5 — {} turns, avg {:.1}s, {:.0}s voiced / {:.0}s total",
                s.len(),
                avg,
                voiced,
                dur
            );
            s
        }
        "change-candidates" => {
            let s = segments_change_candidates(&pcm);
            let avg = if s.is_empty() {
                0.0
            } else {
                s.iter().map(|(a, b)| (b - a) as f32).sum::<f32>() / s.len() as f32 / 16_000.0
            };
            println!(
                "  segmentation: change-candidates — {} windows, avg {:.1}s",
                s.len(),
                avg
            );
            s
        }
        _ => {
            let s = segments_vad(&pcm);
            let avg = if s.is_empty() {
                0.0
            } else {
                s.iter().map(|(a, b)| (b - a) as f32).sum::<f32>() / s.len() as f32 / 16_000.0
            };
            println!(
                "  segmentation: energy-VAD — {} turns, avg {:.1}s",
                s.len(),
                avg
            );
            s
        }
    };

    let embeddings = {
        let r = if let Some(a) = alt {
            let mut out = Vec::new();
            let mut err = None;
            for &(s, e) in &segs {
                let e = e.min(pcm.len());
                if e <= s {
                    continue;
                }
                match a.embed(&pcm[s..e]) {
                    Ok(Some(emb)) => out.push(emb),
                    Ok(None) => {}
                    Err(msg) => {
                        err = Some(msg);
                        break;
                    }
                }
            }
            match err {
                Some(m) => Err(m),
                None => Ok(out),
            }
        } else {
            embed_segments(embedder, &pcm, &segs)
        };
        match r {
            Ok(e) => e,
            Err(e) => {
                println!("  SKIP — embedding failed: {e}");
                return;
            }
        }
    };
    if let Some(_a) = alt {
        println!(
            "  embedder: ALT ({} dims)",
            embeddings.first().map(|e| e.len()).unwrap_or(0)
        );
    }
    println!(
        "  embeddings: {} voiced turns survived the length/RMS gate",
        embeddings.len()
    );
    if embeddings.len() < 2 {
        println!("  too few embeddings to cluster — likely near-silent or very short.");
        return;
    }

    // ---- Pairwise cosine distribution (the label-free threshold signal) ----
    let mut pw = pairwise_cosines(&embeddings);
    pw.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("\n  -- pairwise cosine distribution --");
    println!(
        "  min {:.3} | p10 {:.3} | p25 {:.3} | median {:.3} | p75 {:.3} | p90 {:.3} | max {:.3}",
        pw.first().copied().unwrap_or(f32::NAN),
        percentile(&pw, 10.0),
        percentile(&pw, 25.0),
        percentile(&pw, 50.0),
        percentile(&pw, 75.0),
        percentile(&pw, 90.0),
        pw.last().copied().unwrap_or(f32::NAN),
    );
    print_cosine_histogram(&pw);
    println!(
        "  unsure-band [0.45,0.70) share: {:.1}%  (heavy => 0.70 cuts through ambiguous pairs)",
        100.0 * unsure_band_fraction(&pw)
    );

    // ---- Threshold sweep: cluster count vs cutoff ----
    // `online` = production greedy (SpeakerEngine). `agglo` = order-independent
    // centroid-merge reference = what an end-of-turn merge pass would yield.
    println!("\n  -- threshold sweep --");
    println!(
        "  {:>6}  {:>8}  {:>8}  {:>10}  {:>10}{}",
        "thresh",
        "online",
        "agglo",
        "largest%",
        "singletons",
        truth
            .map(|_| "  |online-truth| / |agglo-truth|")
            .unwrap_or("")
    );
    let mut best_online: Option<(f32, usize)> = None; // (thresh, |online-truth|)
    let mut best_agglo: Option<(f32, usize)> = None;
    for &t in SWEEP {
        let (clusters, _labels) = cluster(&embeddings, t);
        let agglo = agglomerative_count(&embeddings, t);
        let total: u32 = clusters.iter().map(|c| c.count).sum();
        let largest = clusters.iter().map(|c| c.count).max().unwrap_or(0);
        let singletons = clusters.iter().filter(|c| c.count == 1).count();
        let largest_pct = 100.0 * largest as f32 / total.max(1) as f32;
        let star = if (t - gates::MIN_ACOUSTIC_COSINE_FOR_MATCH).abs() < 1e-6 {
            " *shipped"
        } else {
            ""
        };
        let truth_col = if let Some(tr) = truth {
            let do_ = clusters.len().abs_diff(tr);
            let da = agglo.abs_diff(tr);
            if best_online.is_none_or(|(_, b)| do_ < b) {
                best_online = Some((t, do_));
            }
            if best_agglo.is_none_or(|(_, b)| da < b) {
                best_agglo = Some((t, da));
            }
            format!("      {do_} / {da}")
        } else {
            String::new()
        };
        println!(
            "  {:>6.2}  {:>8}  {:>8}  {:>9.1}%  {:>10}{}{}",
            t,
            clusters.len(),
            agglo,
            largest_pct,
            singletons,
            truth_col,
            star
        );
    }
    if let (Some(t), Some((bo, _)), Some((ba, _))) = (truth, best_online, best_agglo) {
        println!(
            "  => closest-to-{t}: online greedy @thresh {:.2}, agglomerative(merge-pass) @thresh {:.2}",
            bo, ba
        );
    }

    // ---- Assign + authority-gated merge-pass grid (the proposed algorithm) ----
    // Rows = t_assign (grow), cols = t_merge (fuse established voices).
    let t_assigns = [0.45f32, 0.50, 0.55];
    let t_merges = [0.55f32, 0.60, 0.65, 0.70, 0.75];
    let min_obs = env_usize("LUMEN_EVAL_MERGE_MINOBS", 2) as u32;
    println!(
        "\n  -- assign+merge grid (min_obs={min_obs}): clusters @ (t_assign row × t_merge col) --"
    );
    print!("  {:>8}", "assign\\merge");
    for tm in t_merges {
        print!("  {:>5.2}", tm);
    }
    println!();
    let mut best_cell: Option<(f32, f32, usize)> = None; // (t_assign,t_merge,|diff|)
    for ta in t_assigns {
        print!("  {:>8.2}", ta);
        for tm in t_merges {
            if tm < ta {
                print!("  {:>5}", "-");
                continue;
            }
            let (n, _m) = cluster_assign_then_merge(&embeddings, ta, tm, min_obs);
            if let Some(tr) = truth {
                let d = n.abs_diff(tr);
                if best_cell.is_none_or(|(_, _, b)| d < b) {
                    best_cell = Some((ta, tm, d));
                }
                print!("  {:>2}({}) ", n, d);
            } else {
                print!("  {:>5}", n);
            }
        }
        println!();
    }
    if let (Some(tr), Some((ba, bm, d))) = (truth, best_cell) {
        println!(
            "  => closest-to-{tr}: assign {:.2} + merge {:.2} → off by {d}",
            ba, bm
        );
    }

    // ---- AS-Norm sweep (leverage #1): does a normalized cutoff generalize? ----
    if !cohort.is_empty() {
        let topn = env_usize("LUMEN_EVAL_ASNORM_TOPN", 100);
        println!(
            "\n  -- AS-Norm sweep (cohort={} embeddings, top-{}) --",
            cohort.len(),
            topn
        );
        println!(
            "  {:>7}  {:>8}{}",
            "z-thresh",
            "clusters",
            truth.map(|_| "   |clusters-truth|").unwrap_or("")
        );
        let mut best: Option<(f32, usize)> = None;
        for &t in ASNORM_SWEEP {
            let n = cluster_asnorm(&embeddings, cohort, t, topn);
            let truth_col = if let Some(tr) = truth {
                let d = n.abs_diff(tr);
                if best.is_none_or(|(_, b)| d < b) {
                    best = Some((t, d));
                }
                format!("        {d}")
            } else {
                String::new()
            };
            println!("  {:>7.2}  {:>8}{}", t, n, truth_col);
        }
        if let (Some(tr), Some((bt, _))) = (truth, best) {
            println!("  => closest-to-{tr}: AS-Norm @z-thresh {:.2}", bt);
        }
    }

    // ---- Detail at the shipped 0.70, with parity check vs the real engine ----
    let shipped = gates::MIN_ACOUSTIC_COSINE_FOR_MATCH;
    let (clusters70, labels70) = cluster(&embeddings, shipped);

    // Parity: drive the ACTUAL production engine over the same embeddings in
    // the same order and assert it yields the same cluster count. This proves
    // the parameterized sweep above faithfully reproduces production at 0.70.
    let engine = SpeakerEngine::new(format!(
        "eval-{}",
        path.file_stem().and_then(|s| s.to_str()).unwrap_or("x")
    ));
    let mut engine_ids = std::collections::BTreeSet::new();
    for emb in &embeddings {
        if let Some(id) = engine.assign_turn_acoustically(emb) {
            engine_ids.insert(id);
        }
    }
    println!("\n  -- detail @ 0.70 (shipped) --");
    println!(
        "  clusters: sweep-copy={}  production-engine={}  (parity {})",
        clusters70.len(),
        engine_ids.len(),
        if clusters70.len() == engine_ids.len() {
            "OK"
        } else {
            "MISMATCH!"
        }
    );
    assert_eq!(
        clusters70.len(),
        engine_ids.len(),
        "sweep reimplementation diverged from production assign_turn_acoustically at 0.70"
    );

    // Consolidated (shippable) speaker count. The greedy `engine_ids` count above is
    // the online per-turn assignment ONLY — it over-counts by the short-turn singleton
    // tail. The LIVE worker runs a per-fold consolidation pass (LUM-0070) that merges
    // those singletons back into their speaker, so what the app actually surfaces is the
    // POST-consolidation count. Mirror that here: `consolidate()` uses the same shipped
    // match threshold the engine was built with, and each MergeEffect removes exactly
    // one cluster, so consolidated = distinct greedy clusters − merges. This is a
    // read-only measurement — it does not change any shipped diarization behaviour, it
    // just reports the number the benchmark should be read against.
    let merge_effects = engine.consolidate();
    let consolidated = engine_ids.len().saturating_sub(merge_effects.len());
    println!(
        "  clusters: consolidated(LUM-0070)={}  (greedy {} → {} after {} merge(s))",
        consolidated,
        engine_ids.len(),
        consolidated,
        merge_effects.len()
    );

    // Within-cluster cohesion (mean cosine of each window to its final centroid)
    // and worst between-centroid cosine (closest two clusters — merge pressure).
    let mut cohesion_sum = 0.0f32;
    let mut cohesion_n = 0usize;
    for (emb, &lab) in embeddings.iter().zip(labels70.iter()) {
        if lab == usize::MAX {
            continue;
        }
        cohesion_sum += gates::cosine_similarity(emb, &clusters70[lab].centroid);
        cohesion_n += 1;
    }
    let mut worst_between = -1.0f32;
    for i in 0..clusters70.len() {
        for j in (i + 1)..clusters70.len() {
            let c = gates::cosine_similarity(&clusters70[i].centroid, &clusters70[j].centroid);
            if c > worst_between {
                worst_between = c;
            }
        }
    }
    println!(
        "  within-cluster cohesion (mean cos to centroid): {:.3}",
        if cohesion_n > 0 {
            cohesion_sum / cohesion_n as f32
        } else {
            f32::NAN
        }
    );
    println!(
        "  closest two centroids (cos): {:.3}  {}",
        worst_between,
        if worst_between >= shipped {
            "<- >=0.70: two clusters this close would have merged; borderline split"
        } else if worst_between >= gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT {
            "<- in unsure band [0.45,0.70)"
        } else {
            "<- confidently distinct (<0.45)"
        }
    );
    println!("  cluster sizes: {:?}", {
        let mut sizes: Vec<u32> = clusters70.iter().map(|c| c.count).collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        sizes
    });
    println!(
        "  READ-ME: compare 'clusters @0.70' above to the TRUE number of people in this meeting.\n\
         \x20          more clusters than people => 0.70 OVER-SPLITS (lower it toward the sweep value\n\
         \x20          that matches). one cluster for many people => 0.70 OVER-MERGES (raise it)."
    );
}

// ---------------------------------------------------------------------------
// DER / purity vs a pyannote reference (leverage: the metric count can't give).
// Uses pyannote's diarization as ground-truth SEGMENTS + LABELS: embed those
// exact segments with a chosen model, cluster, and score agreement with the
// reference labels. Isolates embedder quality with segmentation held fixed.
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
struct RefSeg {
    start: f64,
    end: f64,
    speaker: String,
}

/// Zero-collar, overlap-aware diarization error components. Durations are
/// speaker-seconds, so simultaneous reference speakers contribute separately
/// to the denominator and missed-speech term.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TimeWeightedDer {
    der: f64,
    reference_speaker_seconds: f64,
    missed_speech_seconds: f64,
    false_alarm_seconds: f64,
    confusion_seconds: f64,
}

/// Optimal one-to-one row→column assignment for a non-negative overlap matrix.
/// This is the square-padded Hungarian algorithm; rows/columns that exist only
/// for padding are discarded from the returned mapping.
fn max_weight_assignment(weights: &[Vec<f64>], column_count: usize) -> Vec<Option<usize>> {
    let row_count = weights.len();
    let n = row_count.max(column_count);
    if n == 0 {
        return Vec::new();
    }
    let max_weight = weights
        .iter()
        .flat_map(|row| row.iter())
        .copied()
        .fold(0.0_f64, f64::max);
    let cost = |row: usize, col: usize| -> f64 {
        max_weight
            - weights
                .get(row)
                .and_then(|values| values.get(col))
                .copied()
                .unwrap_or(0.0)
    };

    // 1-indexed implementation of the shortest augmenting-path form.
    let mut u = vec![0.0_f64; n + 1];
    let mut v = vec![0.0_f64; n + 1];
    let mut p = vec![0_usize; n + 1];
    let mut way = vec![0_usize; n + 1];
    for row in 1..=n {
        p[0] = row;
        let mut column = 0_usize;
        let mut minv = vec![f64::INFINITY; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[column] = true;
            let current_row = p[column];
            let mut delta = f64::INFINITY;
            let mut next_column = 0_usize;
            for candidate in 1..=n {
                if used[candidate] {
                    continue;
                }
                let reduced = cost(current_row - 1, candidate - 1) - u[current_row] - v[candidate];
                if reduced < minv[candidate] {
                    minv[candidate] = reduced;
                    way[candidate] = column;
                }
                if minv[candidate] < delta {
                    delta = minv[candidate];
                    next_column = candidate;
                }
            }
            for candidate in 0..=n {
                if used[candidate] {
                    u[p[candidate]] += delta;
                    v[candidate] -= delta;
                } else {
                    minv[candidate] -= delta;
                }
            }
            column = next_column;
            if p[column] == 0 {
                break;
            }
        }
        loop {
            let previous = way[column];
            p[column] = p[previous];
            column = previous;
            if column == 0 {
                break;
            }
        }
    }

    let mut assignment = vec![None; row_count];
    for (column, &row) in p.iter().enumerate().take(n + 1).skip(1) {
        if row > 0 && row <= row_count && column <= column_count {
            assignment[row - 1] = Some(column - 1);
        }
    }
    assignment
}

/// Standard time-weighted DER:
///
/// `(missed speaker time + false-alarm speaker time + confusion) /
///  reference speaker time`.
///
/// It scores every reference/hypothesis boundary, includes overlap, applies no
/// collar, and chooses the global one-to-one speaker mapping that maximizes
/// co-active duration. Unlike the historical B-cubed turn score below, a
/// reference speaker omitted by segmentation remains in the denominator.
fn time_weighted_der(reference: &[RefSeg], hypothesis: &[RefSeg]) -> TimeWeightedDer {
    use std::collections::{BTreeMap, BTreeSet};

    let valid = |seg: &&RefSeg| {
        seg.start.is_finite()
            && seg.end.is_finite()
            && seg.end > seg.start
            && !seg.speaker.is_empty()
    };
    let reference: Vec<&RefSeg> = reference.iter().filter(valid).collect();
    let hypothesis: Vec<&RefSeg> = hypothesis.iter().filter(valid).collect();
    let reference_speakers: Vec<&str> = reference
        .iter()
        .map(|seg| seg.speaker.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let hypothesis_speakers: Vec<&str> = hypothesis
        .iter()
        .map(|seg| seg.speaker.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let reference_ids: BTreeMap<&str, usize> = reference_speakers
        .iter()
        .enumerate()
        .map(|(index, speaker)| (*speaker, index))
        .collect();
    let hypothesis_ids: BTreeMap<&str, usize> = hypothesis_speakers
        .iter()
        .enumerate()
        .map(|(index, speaker)| (*speaker, index))
        .collect();

    let mut boundaries: Vec<f64> = reference
        .iter()
        .chain(hypothesis.iter())
        .flat_map(|seg| [seg.start, seg.end])
        .collect();
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup();

    let active_ids = |segments: &[&RefSeg], time: f64, ids: &BTreeMap<&str, usize>| {
        segments
            .iter()
            .filter(|seg| time >= seg.start && time < seg.end)
            .filter_map(|seg| ids.get(seg.speaker.as_str()).copied())
            .collect::<BTreeSet<_>>()
    };

    let mut overlap = vec![vec![0.0_f64; hypothesis_speakers.len()]; reference_speakers.len()];
    for window in boundaries.windows(2) {
        let start = window[0];
        let end = window[1];
        let duration = end - start;
        if duration <= 0.0 {
            continue;
        }
        let midpoint = start + duration / 2.0;
        let active_ref = active_ids(&reference, midpoint, &reference_ids);
        let active_hyp = active_ids(&hypothesis, midpoint, &hypothesis_ids);
        for &reference_id in &active_ref {
            for &hypothesis_id in &active_hyp {
                overlap[reference_id][hypothesis_id] += duration;
            }
        }
    }
    let mapping = max_weight_assignment(&overlap, hypothesis_speakers.len());

    let (mut reference_time, mut missed, mut false_alarm, mut confusion) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for window in boundaries.windows(2) {
        let start = window[0];
        let end = window[1];
        let duration = end - start;
        if duration <= 0.0 {
            continue;
        }
        let midpoint = start + duration / 2.0;
        let active_ref = active_ids(&reference, midpoint, &reference_ids);
        let active_hyp = active_ids(&hypothesis, midpoint, &hypothesis_ids);
        let reference_count = active_ref.len();
        let hypothesis_count = active_hyp.len();
        let correct = active_ref
            .iter()
            .filter(|&&reference_id| {
                mapping[reference_id]
                    .is_some_and(|hypothesis_id| active_hyp.contains(&hypothesis_id))
            })
            .count();
        reference_time += reference_count as f64 * duration;
        missed += reference_count.saturating_sub(hypothesis_count) as f64 * duration;
        false_alarm += hypothesis_count.saturating_sub(reference_count) as f64 * duration;
        confusion += reference_count
            .min(hypothesis_count)
            .saturating_sub(correct) as f64
            * duration;
    }

    let errors = missed + false_alarm + confusion;
    let der = if reference_time > 0.0 {
        errors / reference_time
    } else if errors == 0.0 {
        0.0
    } else {
        f64::INFINITY
    };
    TimeWeightedDer {
        der,
        reference_speaker_seconds: reference_time,
        missed_speech_seconds: missed,
        false_alarm_seconds: false_alarm,
        confusion_seconds: confusion,
    }
}

/// B-cubed precision/recall/F1 between our cluster ids `ours` and reference
/// labels `refs` (same length, element-aligned). The standard diarization-
/// friendly clustering metric: F1 near 1 = same-speaker segments share a
/// cluster AND clusters don't mix speakers.
/// Duration-weighted BCubed: identical to [`bcubed`] except each item counts
/// for how long it lasted rather than counting once.
///
/// This makes the score **boundary-invariant**. Splitting one turn into two
/// halves of the same speaker leaves it unchanged, because the two halves'
/// weights sum to the original's — whereas plain `bcubed` moves, since it
/// counts turns. That difference is not cosmetic: unweighted B3 conflates "did
/// we name the right person" with "how did we cut the turns", so it falls when
/// a change makes turns longer even if every word stays on the right speaker,
/// and it rises when a change merely shortens rows without re-attributing
/// anything (the row-shortening trick that has faked progress on LUM-0223).
fn bcubed_weighted(ours: &[usize], refs: &[usize], w: &[f64]) -> (f32, f32, f32) {
    let n = ours.len();
    if n == 0 || w.len() != n {
        return (0.0, 0.0, 0.0);
    }
    let total: f64 = w.iter().sum();
    if total <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let mut prec = 0.0f64;
    let mut rec = 0.0f64;
    for i in 0..n {
        let (mut same_c, mut same_r, mut both) = (0.0f64, 0.0f64, 0.0f64);
        for j in 0..n {
            let c = ours[i] == ours[j];
            let r = refs[i] == refs[j];
            if c {
                same_c += w[j];
            }
            if r {
                same_r += w[j];
            }
            if c && r {
                both += w[j];
            }
        }
        if same_c > 0.0 {
            prec += w[i] * both / same_c;
        }
        if same_r > 0.0 {
            rec += w[i] * both / same_r;
        }
    }
    prec /= total;
    rec /= total;
    let f1 = if prec + rec > 0.0 {
        2.0 * prec * rec / (prec + rec)
    } else {
        0.0
    };
    (prec as f32, rec as f32, f1 as f32)
}

fn bcubed(ours: &[usize], refs: &[usize]) -> (f32, f32, f32) {
    let n = ours.len();
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let mut prec = 0.0f64;
    let mut rec = 0.0f64;
    for i in 0..n {
        let (mut same_c, mut same_r, mut both) = (0usize, 0usize, 0usize);
        for j in 0..n {
            let c = ours[i] == ours[j];
            let r = refs[i] == refs[j];
            if c {
                same_c += 1;
            }
            if r {
                same_r += 1;
            }
            if c && r {
                both += 1;
            }
        }
        prec += both as f64 / same_c as f64;
        rec += both as f64 / same_r as f64;
    }
    prec /= n as f64;
    rec /= n as f64;
    let f1 = if prec + rec > 0.0 {
        2.0 * prec * rec / (prec + rec)
    } else {
        0.0
    };
    (prec as f32, rec as f32, f1 as f32)
}

/// Cluster purity: weighted fraction of each of our clusters that is its
/// majority reference speaker (are our clusters clean?).
fn purity(ours: &[usize], refs: &[usize]) -> f32 {
    use std::collections::HashMap;
    let mut by_cluster: HashMap<usize, HashMap<usize, usize>> = HashMap::new();
    for (&o, &r) in ours.iter().zip(refs.iter()) {
        *by_cluster.entry(o).or_default().entry(r).or_insert(0) += 1;
    }
    let n = ours.len().max(1);
    let correct: usize = by_cluster
        .values()
        .map(|m| m.values().copied().max().unwrap_or(0))
        .sum();
    correct as f32 / n as f32
}

/// B-cubed F1 + cluster purity of one hypothesis label vector vs the reference.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GateScores {
    b3_f1: f32,
    purity: f32,
}

fn score_against_ref(hyp: &[usize], refs: &[usize]) -> GateScores {
    let (_p, _r, f1) = bcubed(hyp, refs);
    GateScores {
        b3_f1: f1,
        purity: purity(hyp, refs),
    }
}

/// LUM-0074 regression-gate outcome. Before the managed default flips
/// `vendor`→`local` (LUM-0075), local-first attribution must be **at least as
/// accurate** as the vendor-label baseline on a labeled fixture — otherwise the
/// flip could silently degrade who-spoke on untested meetings/languages.
///
/// `passes` is the headline diarization metric (B-cubed F1): local ≥ vendor
/// within a small tolerance for metric noise. `purity_regressed` is advisory —
/// it surfaces a cluster-cleanliness drop for the audit doc without failing the
/// gate on its own (a local run may trade a sliver of purity for a real F1 win).
#[derive(Debug, Clone, Copy)]
struct GateOutcome {
    local: GateScores,
    vendor: GateScores,
    passes: bool,
    purity_regressed: bool,
}

/// Tolerance so bit-for-bit-equal hypotheses (and float noise) never fail.
const GATE_TOLERANCE: f32 = 1e-4;

/// Compare local-first vs vendor-label attribution against the same reference.
/// Pure — both inputs are per-segment cluster-id vectors aligned to `refs`, so
/// the gate is unit-testable offline and shared by the `--ignored` real-recording
/// harness (which supplies real label vectors) and CI (synthetic fixtures).
fn local_first_gate(local: &[usize], vendor: &[usize], refs: &[usize]) -> GateOutcome {
    let local_s = score_against_ref(local, refs);
    let vendor_s = score_against_ref(vendor, refs);
    GateOutcome {
        passes: local_s.b3_f1 + GATE_TOLERANCE >= vendor_s.b3_f1,
        purity_regressed: local_s.purity + GATE_TOLERANCE < vendor_s.purity,
        local: local_s,
        vendor: vendor_s,
    }
}

/// Reference speaker label active at absolute time `t_sec` (first covering
/// segment). None if `t` falls in a reference gap.
fn ref_label_at(segs: &[RefSeg], t_sec: f64) -> Option<&str> {
    segs.iter()
        .find(|s| t_sec >= s.start && t_sec < s.end)
        .map(|s| s.speaker.as_str())
}

fn ref_label_by_overlap(segs: &[RefSeg], start_sec: f64, end_sec: f64) -> Option<&str> {
    if end_sec <= start_sec {
        return None;
    }
    let mut best: Option<(f64, &str)> = None;
    for seg in segs {
        let overlap = end_sec.min(seg.end) - start_sec.max(seg.start);
        if overlap > 0.0 && best.is_none_or(|(b, _)| overlap > b) {
            best = Some((overlap, seg.speaker.as_str()));
        }
    }
    best.map(|(_, speaker)| speaker)
}

fn ref_overlap_breakdown(segs: &[RefSeg], start_sec: f64, end_sec: f64) -> Vec<(&str, f64)> {
    let mut by_speaker: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for seg in segs {
        let overlap = end_sec.min(seg.end) - start_sec.max(seg.start);
        if overlap > 0.0 {
            *by_speaker.entry(seg.speaker.as_str()).or_insert(0.0) += overlap;
        }
    }
    let mut out: Vec<_> = by_speaker.into_iter().collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    out
}

/// Label each turn by the speaker whose segment covers the turn MIDPOINT (None
/// in a gap or for an empty turn). Pure — the shared way the DER gate builds
/// aligned reference AND vendor label vectors over the same turn set, so a real
/// recording can be scored local-vs-vendor without the two drifting out of
/// alignment. `sample_rate` converts the sample-index turn bounds to seconds.
fn label_turns_by_segments(
    turns: &[(usize, usize)],
    sample_rate: u32,
    segs: &[RefSeg],
) -> Vec<Option<String>> {
    let sr = sample_rate.max(1) as f64;
    turns
        .iter()
        .map(|&(a, b)| {
            if b <= a {
                return None;
            }
            let mid = (a + b) as f64 / 2.0 / sr;
            ref_label_at(segs, mid).map(str::to_string)
        })
        .collect()
}

/// FULL-PIPELINE DER: OUR pyannote-seg turns → embed → cluster, each turn
/// labelled by the reference speaker at its midpoint, then B3 + purity. Unlike
/// `evaluate_rttm` (which uses the reference's own segments), this scores the
/// segmentation we would actually ship.
fn evaluate_pipeline_der(
    label: &str,
    segmenter: &PyannoteSegmenter,
    embed: &dyn Fn(&[f32]) -> Option<Vec<f32>>,
    pcm: &[f32],
    ref_segs: &[RefSeg],
) -> Option<PipelineSweepBest> {
    let turns = match segmenter.speaker_turn_spans(pcm) {
        Ok(t) => t,
        Err(e) => {
            println!("  [{label}] SKIP — segmentation failed: {e}");
            return None;
        }
    };
    evaluate_pipeline_der_with_spans(label, turns, embed, pcm, ref_segs)
}

fn evaluate_pipeline_der_with_turns(
    label: &str,
    turns: Vec<(usize, usize)>,
    embed: &dyn Fn(&[f32]) -> Option<Vec<f32>>,
    pcm: &[f32],
    ref_segs: &[RefSeg],
) -> Option<PipelineSweepBest> {
    let spans = turns
        .into_iter()
        .map(|(start, end)| segmentation::SpeakerTurn {
            start,
            end,
            embed_start: start,
            embed_end: end,
            embed_crossed_speaker: false,
        })
        .collect();
    evaluate_pipeline_der_with_spans(label, spans, embed, pcm, ref_segs)
}

/// Score what the product **attributes**, embed what the product **embeds**.
///
/// These are not the same range once a short turn is recovered: the embedder
/// gets a window padded up to its floor, but only `start..end` is written to the
/// local speaker timeline. Scoring the padded window would credit this pipeline
/// for time it never claims, and would label a padded interjection by whichever
/// neighbour dominates its window — marking as correct exactly the turns that
/// are wrong on screen.
fn evaluate_pipeline_der_with_spans(
    label: &str,
    turns: Vec<segmentation::SpeakerTurn>,
    embed: &dyn Fn(&[f32]) -> Option<Vec<f32>>,
    pcm: &[f32],
    ref_segs: &[RefSeg],
) -> Option<PipelineSweepBest> {
    use std::collections::{BTreeSet, HashMap};
    let ref_speakers: BTreeSet<&str> = ref_segs.iter().map(|seg| seg.speaker.as_str()).collect();
    let ref_ids: HashMap<&str, usize> = ref_speakers
        .iter()
        .enumerate()
        .map(|(index, speaker)| (*speaker, index))
        .collect();
    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    let mut embedded_turns: Vec<(f64, f64)> = Vec::new();
    let mut embedded_refs: Vec<Option<usize>> = Vec::new();
    let mut unlabelled = 0usize;
    let trace_turns = std::env::var("LUMEN_EVAL_TRACE_TURNS").is_ok();
    for turn in &turns {
        let (a, b) = (turn.start, turn.end.min(pcm.len()));
        let embed_end = turn.embed_end.min(pcm.len());
        if b <= a || embed_end <= turn.embed_start {
            continue;
        }
        let start_sec = a as f64 / 16_000.0;
        let end_sec = b as f64 / 16_000.0;
        let mid = (start_sec + end_sec) / 2.0;
        let ref_label = ref_label_by_overlap(ref_segs, start_sec, end_sec);
        if trace_turns {
            let breakdown = ref_overlap_breakdown(ref_segs, start_sec, end_sec);
            let detail = breakdown
                .iter()
                .take(3)
                .map(|(speaker, overlap)| format!("{speaker}:{overlap:.2}s"))
                .collect::<Vec<_>>()
                .join(",");
            println!(
                "    turn {:>7.3}..{:>7.3}s mid {:>7.3}s ref={} overlaps=[{}]",
                start_sec,
                end_sec,
                mid,
                ref_label.unwrap_or("<gap>"),
                detail
            );
        }
        if ref_label.is_none() {
            unlabelled += 1;
        }
        if let Some(e) = embed(&pcm[turn.embed_start..embed_end]) {
            embeddings.push(e);
            embedded_turns.push((start_sec, end_sec));
            embedded_refs.push(ref_label.and_then(|speaker| ref_ids.get(speaker).copied()));
        }
    }
    println!(
        "\n  [{label}] full pipeline: {} turns → {} embedded, {} ref speakers ({} turns in ref gaps)",
        turns.len(),
        embeddings.len(),
        ref_speakers.len(),
        unlabelled
    );
    if embeddings.len() < 2 {
        println!("  too few — skip");
        return None;
    }
    println!(
        "  {:>6}  {:>8}  {:>6}  {:>7}  {:>7}  {:>7}  {:>7}  {:>7}",
        "thresh", "clusters", "B3-F1", "purity", "DER%", "miss%", "FA%", "conf%"
    );
    let mut shipped_wf1: Option<f32> = None;
    let mut best: Option<(f32, f32)> = None;
    let mut best_wf1: Option<f32> = None;
    let mut best_der: Option<(f64, f32)> = None;
    let mut shipped: Option<(f64, f32)> = None;
    let mut shipped_clusters: Option<usize> = None;
    let mut shipped_clusters_as_shipped: Option<usize> = None;
    for &t in SWEEP {
        let (_c, labels) = cluster(&embeddings, t);
        let (paired_hyp, paired_ref): (Vec<usize>, Vec<usize>) = labels
            .iter()
            .copied()
            .zip(embedded_refs.iter().copied())
            .filter_map(|(hypothesis, reference)| {
                reference.map(|reference| (hypothesis, reference))
            })
            .unzip();
        // Same pairing, plus each turn's duration, for the boundary-invariant
        // score reported beside the turn-counted one.
        let paired_w: Vec<f64> = labels
            .iter()
            .zip(embedded_refs.iter())
            .zip(embedded_turns.iter())
            .filter_map(|((_, reference), &(start, end))| {
                reference.map(|_| (end - start).max(0.0) as f64)
            })
            .collect();
        let (_p, _r, f1) = bcubed(&paired_hyp, &paired_ref);
        let (_wp, _wr, wf1) = bcubed_weighted(&paired_hyp, &paired_ref, &paired_w);
        let pur = purity(&paired_hyp, &paired_ref);
        let hypothesis: Vec<RefSeg> = embedded_turns
            .iter()
            .zip(labels.iter())
            .map(|(&(start, end), cluster)| RefSeg {
                start,
                end,
                speaker: format!("cluster-{cluster}"),
            })
            .collect();
        let der = time_weighted_der(ref_segs, &hypothesis);
        let denominator = der.reference_speaker_seconds.max(f64::EPSILON);
        let ncl = labels
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        if best.is_none_or(|(b, _)| f1 > b) {
            best = Some((f1, t));
        }
        if best_wf1.is_none_or(|b| wf1 > b) {
            best_wf1 = Some(wf1);
        }
        if best_der.is_none_or(|(value, _)| der.der < value) {
            best_der = Some((der.der, t));
        }
        // The one row in this table that is a claim about the product.
        if (t - SHIPPED_THRESHOLD).abs() < f32::EPSILON {
            shipped = Some((der.der, f1));
            shipped_clusters = Some(ncl);
            shipped_wf1 = Some(wf1);
            // The same turns through production's origination rule rather than
            // the plain greedy assigner. `cluster` is what this sweep has
            // always counted, and it has not matched the product since
            // LUM-0244 put a distinctness-and-corroboration gate in front of
            // originating a cluster. See `cluster_as_shipped`.
            shipped_clusters_as_shipped = Some(
                cluster_as_shipped(&embeddings, t)
                    .into_iter()
                    .filter(|label| *label != usize::MAX)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
            );
        }
        println!(
            "  {:>6.2}  {:>8}  {:>6.3}  {:>7.3}  {:>7.2}  {:>7.2}  {:>7.2}  {:>7.2}",
            t,
            ncl,
            f1,
            pur,
            der.der * 100.0,
            der.missed_speech_seconds / denominator * 100.0,
            der.false_alarm_seconds / denominator * 100.0,
            der.confusion_seconds / denominator * 100.0
        );
    }
    // Print the winning threshold beside each sweep-best, so a silent move away
    // from the shipped one is visible in the log rather than inferable from it.
    if let Some((f1, t)) = best {
        println!(
            "  => best pipeline B3-F1 {:.3} @ thresh {:.2}{}",
            f1,
            t,
            threshold_note(t)
        );
    }
    if let Some((der, t)) = best_der {
        println!(
            "  => best zero-collar overlap-aware DER {:.2}% @ thresh {:.2}{}",
            der * 100.0,
            t,
            threshold_note(t)
        );
    }
    match shipped {
        Some((der, b3_f1)) => {
            println!(
                "  => SHIPPED thresh {:.2}: DER {:.2}% <- gated, B3-F1 count-weighted {:.3} \
                 (watched only, not gated), time-weighted {:.3} <- gated",
                SHIPPED_THRESHOLD,
                der * 100.0,
                b3_f1,
                shipped_wf1.unwrap_or(0.0)
            );
            let clusters_at_shipped = shipped_clusters.unwrap_or(0);
            let truth_speakers = ref_speakers.len();
            // Watched on every run, asserted only where the roster is known to
            // be complete (see `oversplit_gate_verdict`). A change that starts
            // reporting a person who is not in the room moves this line, so the
            // cost shows up in the log instead of in a per-turn trace nobody
            // reads.
            println!(
                "  => OVER-SPLIT WATCH: clusters {} vs truth roster {} => spurious {}{}",
                clusters_at_shipped,
                truth_speakers,
                clusters_at_shipped.saturating_sub(truth_speakers),
                if clusters_at_shipped > truth_speakers {
                    "  <- MORE speakers reported than the fixture contains"
                } else {
                    ""
                }
            );
            // The number above is the sweep's own greedy clusterer. The number
            // below is what the product would report on the same turns. When
            // they disagree, the watch above is measuring a clusterer nothing
            // ships rather than a defect anybody can see.
            if let Some(as_shipped) = shipped_clusters_as_shipped {
                println!(
                    "  => OVER-SPLIT AS SHIPPED: clusters {} vs truth roster {} => spurious {}{}",
                    as_shipped,
                    truth_speakers,
                    as_shipped.saturating_sub(truth_speakers),
                    if as_shipped == clusters_at_shipped {
                        "  (greedy sweep agrees)"
                    } else {
                        "  <- the origination gate is the difference"
                    }
                );
            }
            Some(PipelineSweepBest {
                der,
                b3_f1,
                b3_f1_weighted: shipped_wf1.unwrap_or(0.0),
                best_der: best_der.map(|(value, _)| value),
                best_b3_f1: best.map(|(value, _)| value),
                best_b3_f1_weighted: best_wf1,
                clusters_at_shipped,
                clusters_at_shipped_as_shipped: shipped_clusters_as_shipped
                    .unwrap_or(clusters_at_shipped),
                truth_speakers,
            })
        }
        // SWEEP not containing the shipped threshold is a harness bug, not an
        // exploratory choice: it would leave the gate with nothing to assert
        // about the product. Say so instead of quietly falling back to best.
        None => {
            println!(
                "  => SHIPPED thresh {:.2} is not in SWEEP — nothing to assert about the product",
                SHIPPED_THRESHOLD
            );
            None
        }
    }
}

/// The clustering threshold a build actually runs, and the only one a release
/// gate may assert.
///
/// The gate used to assert the sweep-*best* DER and B-cubed F1, which can come
/// from two different thresholds and neither of them this one. That is a claim
/// about a configuration nobody ships. Worse, it was already hiding a floor
/// violation: on the AMI slice the sweep-best came from 0.40 while the product
/// ran 0.45, and the scores at the two are not close.
///
/// Note this is the *compiled* default. A plan can override it at runtime —
/// `packages/billing-core/src/catalog.ts` ships `acousticMatchThreshold: 0.55`,
/// which wins via `audio/mod.rs` — so a plan-shaped leg is a third number
/// again. Recorded in LUM-0209; asserting the compiled default is the floor,
/// not the whole story.
const SHIPPED_THRESHOLD: f32 = super::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH;

fn threshold_note(t: f32) -> &'static str {
    if (t - SHIPPED_THRESHOLD).abs() < f32::EPSILON {
        " (the shipped threshold)"
    } else {
        " (NOT the shipped threshold — diagnostics only)"
    }
}

/// Pipeline scores at the shipped threshold, used by the LUM-0119 machine
/// regression gate, with the sweep-best carried alongside as diagnostics.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PipelineSweepBest {
    /// Zero-collar overlap-aware DER at [`SHIPPED_THRESHOLD`].
    der: f64,
    /// Count-weighted (per-turn) B-cubed F1 at [`SHIPPED_THRESHOLD`]. Watched
    /// and printed on every run, but **not gated**: its elements are the
    /// pipeline's own hypothesis turns, so it is not comparable across
    /// segmentation changes — merging correct turns lowers it with zero
    /// attribution change, splitting them raises it (LUM-0192 gate-metric
    /// audit, `findings/b3-scorer-audit.md`). [`Self::b3_f1_weighted`] is the
    /// floor [`der_gate_verdict`] asserts.
    b3_f1: f32,
    /// Duration-weighted (time-weighted) B-cubed F1 at [`SHIPPED_THRESHOLD`]
    /// — boundary-invariant under re-splitting or merging same-speaker turns,
    /// so unlike [`Self::b3_f1`] it is comparable across segmentation
    /// changes. This is the value [`der_gate_verdict`] asserts.
    b3_f1_weighted: f32,
    /// Best DER anywhere in the sweep. Reported, never asserted.
    best_der: Option<f64>,
    /// Best count-weighted B-cubed F1 anywhere in the sweep. Reported, never
    /// asserted.
    best_b3_f1: Option<f32>,
    /// Best time-weighted B-cubed F1 anywhere in the sweep. Reported, never
    /// asserted.
    best_b3_f1_weighted: Option<f32>,
    /// Distinct clusters the pipeline reported at [`SHIPPED_THRESHOLD`] — i.e.
    /// how many people the sweep's own greedy assigner would show. Watched,
    /// printed, and NOT gated — see the field below.
    clusters_at_shipped: usize,
    /// Distinct clusters the PRODUCT would report on the same turns, which is
    /// what [`oversplit_gate_verdict`] asserts. See [`cluster_as_shipped`]:
    /// [`Self::clusters_at_shipped`] counts a greedy assigner, and that has not
    /// been how a cluster gets originated since LUM-0244 put a distinctness-
    /// and-corroboration bar in front of it. Both numbers print on every run;
    /// only this one is a claim about the app.
    clusters_at_shipped_as_shipped: usize,
    /// Distinct speakers the reference says are in this audio.
    truth_speakers: usize,
}

/// LUM-0192 over-split gate: the pipeline must never report MORE speakers than
/// the fixture contains, at the shipped clustering threshold.
///
/// **Why this exists.** A phantom extra participant is a user-visible defect in
/// its own right — a fifth name in a four-person call — and until now nothing
/// in this repository measured it. The change-point splitter rejected on
/// 2026-08-13 cost exactly that, and the cost had to be found by reading a
/// per-turn trace by hand; DER moved by two tenths of a point and B-cubed F1 by
/// 0.022, which no bound was watching. Splitting is cheap to add and its damage
/// is quiet, so it needs its own assertion rather than a hope that an aggregate
/// score notices.
///
/// **Why it is opt-in.** The assertion is only honest where the reference
/// roster is the whole roster: the two synthetic benchmark fixtures build every
/// second of their audio from a known set of readers. A windowed slice of a
/// natural meeting has no such guarantee — a voice can be present in the audio
/// and absent from the window's truth — so callers with a partial roster leave
/// this off and keep the watched number as a report. The count is printed
/// either way.
///
/// Under-merging is deliberately not covered here: fewer clusters than people
/// is the opposite failure, it is what DER's confusion term already punishes,
/// and it is what the rest of this ticket is about.
fn oversplit_gate_verdict(best: Option<PipelineSweepBest>, enabled: bool) -> Result<(), String> {
    if !enabled {
        return Ok(());
    }
    let Some(best) = best else {
        return Err(
            "over-split gate: the pipeline sweep produced no scores (segmentation or embedding \
             failed) but LUMEN_EVAL_ASSERT_NO_OVERSPLIT was requested"
                .to_string(),
        );
    };
    // Asserted on the count the PRODUCT would report, not on the sweep's greedy
    // assigner. Those two diverge, and on AMI they diverged by the whole
    // finding: six clusters greedily, four as shipped, against a roster of
    // four. Gating the greedy number would fail a build over a clusterer
    // nothing runs, and send the next reader to fix a defect that is not there.
    if best.clusters_at_shipped_as_shipped > best.truth_speakers {
        return Err(format!(
            "OVER-SPLIT GATE FAILED: the pipeline reported {} speakers at the shipped threshold \
             {:.2} but the fixture contains {} — {} spurious participant(s). One person's speech \
             was cut into pieces that did not rejoin their own voice.",
            best.clusters_at_shipped_as_shipped,
            SHIPPED_THRESHOLD,
            best.truth_speakers,
            best.clusters_at_shipped_as_shipped - best.truth_speakers
        ));
    }
    Ok(())
}

/// LUM-0119: the machine-asserted regression gate. Bounds come from the
/// harness (recorded baseline + tolerance), not hand-recorded ledger rows.
/// `None` bounds are not asserted, so exploratory sweeps keep working.
///
/// The B3-F1 floor asserts [`PipelineSweepBest::b3_f1_weighted`] (time-
/// weighted), not [`PipelineSweepBest::b3_f1`] (count-weighted): the LUM-0192
/// gate-metric audit (`findings/b3-scorer-audit.md`) found the count-weighted
/// score is computed over the pipeline's own hypothesis turns, so it is not
/// comparable across segmentation changes — it rewards chopping turns finer
/// and punishes legitimate merges. The count-weighted value stays on
/// [`PipelineSweepBest`] and is still printed every run; this gate watches it
/// without asserting it.
fn der_gate_verdict(
    best: Option<PipelineSweepBest>,
    max_der: Option<f64>,
    min_b3_f1_tw: Option<f32>,
) -> Result<(), String> {
    if max_der.is_none() && min_b3_f1_tw.is_none() {
        return Ok(());
    }
    let Some(best) = best else {
        return Err(
            "DER gate: the pipeline sweep produced no scores (segmentation or embedding failed) \
             but LUMEN_EVAL_ASSERT_* bounds were requested"
                .to_string(),
        );
    };
    if let Some(max_der) = max_der {
        if best.der > max_der {
            return Err(format!(
                "DER gate REGRESSION: zero-collar DER {:.2}% at the shipped threshold {:.2} \
                 exceeds the bound {:.2}%{}",
                best.der * 100.0,
                SHIPPED_THRESHOLD,
                max_der * 100.0,
                best.best_der
                    .map(|value| format!(
                        " (the sweep reaches {:.2}% somewhere else, which is not what ships)",
                        value * 100.0
                    ))
                    .unwrap_or_default()
            ));
        }
    }
    if let Some(min_f1_tw) = min_b3_f1_tw {
        if best.b3_f1_weighted < min_f1_tw {
            return Err(format!(
                "DER gate REGRESSION: time-weighted B3-F1 {:.3} at the shipped threshold {:.2} is \
                 below the bound {:.3}{} (count-weighted B3-F1 {:.3}, watched only, not gated)",
                best.b3_f1_weighted,
                SHIPPED_THRESHOLD,
                min_f1_tw,
                best.best_b3_f1_weighted
                    .map(|value| format!(
                        " (the sweep reaches {value:.3} somewhere else, which is not what ships)"
                    ))
                    .unwrap_or_default(),
                best.b3_f1,
            ));
        }
    }
    Ok(())
}

/// LUM-0074 live-path gate: score the shippable LOCAL pipeline (pyannote-seg →
/// embed → cluster at the production threshold) against the VENDOR labels, both
/// over the same turns and against the ground-truth reference, then assert local
/// ≥ vendor via the (unit-tested) [`local_first_gate`]. This is the assertion
/// LUM-0075 waits on before flipping `speaker_identity_source` vendor→local.
/// `#[ignore]`d path (needs the ONNX models + a recording + a vendor-diarization
/// RTTM), but the decision + turn-labeling it calls are unit-tested offline.
fn evaluate_local_vs_vendor_gate(
    label: &str,
    segmenter: &PyannoteSegmenter,
    embed: &dyn Fn(&[f32]) -> Option<Vec<f32>>,
    pcm: &[f32],
    ref_segs: &[RefSeg],
    vendor_segs: &[RefSeg],
    cluster_threshold: f32,
) {
    use std::collections::HashMap;
    let turns = match segmenter.speaker_turns(pcm) {
        Ok(t) => t,
        Err(e) => {
            println!("  [{label}] SKIP gate — segmentation failed: {e}");
            return;
        }
    };
    // Reference + vendor labels for every turn (pure); keep only turns that have
    // BOTH plus a successful embedding, so local/vendor/ref vectors stay aligned.
    let ref_labels = label_turns_by_segments(&turns, 16_000, ref_segs);
    let vendor_labels = label_turns_by_segments(&turns, 16_000, vendor_segs);
    let mut ref_ids: HashMap<String, usize> = HashMap::new();
    let mut vendor_ids: HashMap<String, usize> = HashMap::new();
    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    let mut refs: Vec<usize> = Vec::new();
    let mut vendors: Vec<usize> = Vec::new();
    for (i, &(a, b)) in turns.iter().enumerate() {
        let b = b.min(pcm.len());
        if b <= a {
            continue;
        }
        let (Some(rl), Some(vl)) = (&ref_labels[i], &vendor_labels[i]) else {
            continue;
        };
        if let Some(e) = embed(&pcm[a..b]) {
            let rn = ref_ids.len();
            refs.push(*ref_ids.entry(rl.clone()).or_insert(rn));
            let vn = vendor_ids.len();
            vendors.push(*vendor_ids.entry(vl.clone()).or_insert(vn));
            embeddings.push(e);
        }
    }
    if embeddings.len() < 2 {
        println!(
            "  [{label}] too few aligned turns ({}) — skip gate",
            embeddings.len()
        );
        return;
    }
    let (_c, local) = cluster(&embeddings, cluster_threshold);
    let outcome = local_first_gate(&local, &vendors, &refs);
    println!(
        "\n  [{label}] LUM-0074 LOCAL vs VENDOR gate — {} aligned turns @ cluster thresh {:.2}",
        embeddings.len(),
        cluster_threshold
    );
    println!(
        "    local  : B3-F1 {:.3}  purity {:.3}",
        outcome.local.b3_f1, outcome.local.purity
    );
    println!(
        "    vendor : B3-F1 {:.3}  purity {:.3}",
        outcome.vendor.b3_f1, outcome.vendor.purity
    );
    println!(
        "    => {}{}",
        if outcome.passes {
            "PASS (local ≥ vendor)"
        } else {
            "FAIL (local < vendor)"
        },
        if outcome.purity_regressed {
            "  [purity regressed — advisory]"
        } else {
            ""
        }
    );
    assert!(
        outcome.passes,
        "LUM-0074 gate FAILED: local B3-F1 {:.3} < vendor {:.3} — do NOT flip speaker_identity_source vendor→local (LUM-0075)",
        outcome.local.b3_f1, outcome.vendor.b3_f1
    );
}

/// Score one embedder against a pyannote reference: sweep the assign threshold,
/// report B3-F1 + purity + our cluster count vs the reference speaker count.
fn evaluate_rttm(
    label: &str,
    embed: &dyn Fn(&[f32]) -> Option<Vec<f32>>,
    pcm: &[f32],
    segs: &[RefSeg],
) {
    // Map reference speaker strings → ids; embed each reference segment.
    use std::collections::HashMap;
    let mut ref_ids: HashMap<String, usize> = HashMap::new();
    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    let mut refs: Vec<usize> = Vec::new();
    for s in segs {
        let a = (s.start * 16_000.0) as usize;
        let b = ((s.end * 16_000.0) as usize).min(pcm.len());
        if b <= a {
            continue;
        }
        if let Some(e) = embed(&pcm[a..b]) {
            let next = ref_ids.len();
            let id = *ref_ids.entry(s.speaker.clone()).or_insert(next);
            embeddings.push(e);
            refs.push(id);
        }
    }
    let ref_spk = ref_ids.len();
    println!(
        "\n  [{label}] {} ref segments embedded, {} reference speakers",
        embeddings.len(),
        ref_spk
    );
    if embeddings.len() < 2 {
        println!("  too few — skip");
        return;
    }
    println!(
        "  {:>6}  {:>8}  {:>6}  {:>6}  {:>6}  {:>7}",
        "thresh", "clusters", "B3-P", "B3-R", "B3-F1", "purity"
    );
    let mut best: Option<(f32, f32)> = None; // (f1, thresh)
    for &t in SWEEP {
        let (_c, labels) = cluster(&embeddings, t);
        // filter usize::MAX (empty guard) — none here since embed returns valid.
        let (p, r, f1) = bcubed(&labels, &refs);
        let pur = purity(&labels, &refs);
        let ncl = labels
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        if best.is_none_or(|(b, _)| f1 > b) {
            best = Some((f1, t));
        }
        println!(
            "  {:>6.2}  {:>8}  {:>6.3}  {:>6.3}  {:>6.3}  {:>7.3}",
            t, ncl, p, r, f1, pur
        );
    }
    if let Some((f1, t)) = best {
        println!(
            "  => best B3-F1 {:.3} @ thresh {:.2}  (ref speakers={ref_spk})",
            f1, t
        );
    }
}

// ---------------------------------------------------------------------------
// Discovery + entrypoint
// ---------------------------------------------------------------------------

/// Collect `<dir>/*/<name>.wav` and `.wav.enc` recording files, newest-mtime
/// first, capped at `max`.
fn discover_recordings(dir: &Path, max: usize) -> Vec<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    for e in entries.flatten() {
        let sub = e.path();
        if !sub.is_dir() {
            continue;
        }
        let Ok(inner) = std::fs::read_dir(&sub) else {
            continue;
        };
        for f in inner.flatten() {
            let p = f.path();
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name.ends_with(".wav") || name.ends_with(".wav.enc") {
                let mtime = f.metadata().and_then(|m| m.modified()).ok();
                if let Some(mt) = mtime {
                    found.push((mt, p));
                }
            }
        }
    }
    found.sort_by_key(|item| std::cmp::Reverse(item.0));
    found.into_iter().take(max).map(|(_, p)| p).collect()
}

/// Real-audio cross-session speaker-identity invariant (LUM-0089, no-compromise).
///
/// The engine's identity gates have historically been unit-tested with ORTHOGONAL
/// synthetic vectors (cosine 0.99 / 0.0), which never exercise the real
/// same-voice regime (~0.45-0.65 for ResNet34-LM) — the exact blind spot that hid
/// the LUM-0071 calibration bug (a 0.70 floor gated the whole acoustic layer off).
/// This drives the REAL embedder + REAL engine gates on REAL audio and asserts the
/// core cross-vendor guarantee: **the same voice re-matches itself across two
/// independent "sessions", and a different voice does not** — the engine-level
/// heart of "one named speaker is recognised under every vendor".
///
/// Uses committed fixtures (no dev.key / recordings needed), so with the ONNX
/// model present it runs headlessly:
///   cargo test -p lumen --bin lumen speaker_engine::der_eval::real_audio_cross_session_identity -- --ignored --nocapture
#[test]
#[ignore = "real-audio eval — needs the on-disk ONNX embedding model; run with --ignored"]
fn real_audio_cross_session_identity() {
    // `LUMEN_EVAL_EMBED_MODEL` above swaps the embedder for the DIAGNOSTIC
    // sections only; the gated pipeline leg below runs the production
    // `SpeakerEmbedder`, so a candidate model could never be scored on the
    // number that actually gates. `LUMEN_EVAL_EMBEDDER` swaps that one too, so
    // a model swap can be judged on DER and B3-F1 and not only on the
    // pairwise diagnostics. Same variable the identification gate uses.
    let model = match std::env::var("LUMEN_EVAL_EMBEDDER") {
        Ok(path) if !path.trim().is_empty() => {
            println!("### PIPELINE embedder overridden: {path} ###");
            PathBuf::from(path)
        }
        _ => embedder::embedding_model_path().expect("no home dir for model path"),
    };
    assert!(
        model.is_file(),
        "embedding model missing at {} — run the desktop app once so it downloads, then retry",
        model.display()
    );
    let embedder = SpeakerEmbedder::load(&model).expect("load embedding model");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let jfk = load_16k(&root.join("spikes/whisper_rs_metal/jfk.wav")).expect("load jfk.wav");
    let other =
        load_16k(&root.join(".qa-fixtures/audio/1781120571.clip.wav")).expect("load qa clip");

    // Embed a [start_s, end_s] window with the production embedder.
    let embed = |pcm: &[f32], start_s: f32, end_s: f32| -> Vec<f32> {
        let a = (start_s * 16_000.0) as usize;
        let b = ((end_s * 16_000.0) as usize).min(pcm.len());
        embedder
            .embed_turn_16k(&pcm[a..b])
            .expect("embed")
            .expect("window long/loud enough to embed")
    };

    // JFK is a single speaker (11 s). Two disjoint windows = same voice, two
    // "sessions". The qa clip is a different recording = a different voice.
    let jfk_a = embed(&jfk, 0.5, 5.0); // "enrolled under vendor A"
    let jfk_b1 = embed(&jfk, 5.5, 8.0); // "heard again under vendor B"
    let jfk_b2 = embed(&jfk, 8.0, 10.5);
    let other_v = embed(&other, 20.0, 25.0);

    let same = gates::cosine_similarity(&jfk_a, &jfk_b1);
    let diff = gates::cosine_similarity(&jfk_a, &other_v);
    println!("\n### real-audio identity ###");
    println!(
        "same-voice  cosine (jfk A vs jfk B) = {same:.3}  (floor {:.2})",
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
    );
    println!(
        "diff-voice  cosine (jfk A vs other) = {diff:.3}  (distinct <{:.2})",
        gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
    );

    // Core invariant: a voice re-matches itself above the match floor, and a
    // different voice sits below it with real separation.
    assert!(
        same >= gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        "same-voice cosine {same:.3} fell below the {:.2} match floor — the identity \
         layer cannot re-recognise a voice (LUM-0071-class calibration regression)",
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
    );
    assert!(
        diff < same,
        "different voice ({diff:.3}) is not separated from the same voice ({same:.3})"
    );

    // Full engine path: enrol jfk_a as a library profile, build a recognition
    // cluster from the OTHER two jfk windows (2 obs → authority, 0.45 floor), and
    // assert acoustic_library_match names it — the enrol→recognise round-trip that
    // must work identically regardless of which vendor produced the cluster.
    let engine =
        super::SpeakerEngine::with_threshold("eval".into(), gates::MIN_ACOUSTIC_COSINE_FOR_MATCH);
    engine.load_profile_embeddings(vec![("jfk-enrolled".to_string(), jfk_a.clone())]);
    let cid = engine
        .assign_turn_acoustically(&jfk_b1)
        .expect("first turn creates a cluster");
    engine.observe_turn_embedding(&cid, &jfk_b2);
    match engine.acoustic_library_match(&cid, &[("jfk-enrolled".to_string(), jfk_a.clone())]) {
        super::LibraryMatchVerdict::Match {
            profile_id, cosine, ..
        } => {
            println!("engine recognised cluster {cid} as '{profile_id}' (cos {cosine:.3})");
            assert_eq!(profile_id, "jfk-enrolled");
        }
        other => panic!(
            "engine FAILED to re-recognise the enrolled voice across sessions: {other:?} \
             (same-voice cosine was {same:.3}) — this is the LUM-0089 cross-vendor identity defect \
             at the engine level"
        ),
    }

    // Negative: a different voice must NOT match the enrolled profile.
    let other_cid = engine
        .assign_turn_acoustically(&other_v)
        .expect("cluster for the other voice");
    let verdict = engine.acoustic_library_match(&other_cid, &[("jfk-enrolled".to_string(), jfk_a)]);
    assert!(
        !matches!(verdict, super::LibraryMatchVerdict::Match { .. }),
        "a DIFFERENT voice was mis-recognised as the enrolled profile: {verdict:?}"
    );
    println!("PASS: same voice re-recognised across sessions; different voice rejected.\n");
}

/// LUM-0089 slice A — proves the **offline re-embed** path (rebuild a speaker's
/// voiceprint from a past session's persisted WAV) produces a voiceprint the real
/// engine recognises, exactly like a live enrollment would. This is the safe
/// enabler for the fix: past-session naming today never stamps
/// `voice_profile.acoustic_embedding` (only the live path does), so a
/// Speechmatics-named speaker is invisible to Soniox. Here we drive the NEW
/// production building blocks — `wav_slice::read_wav_pcm16` +
/// `offline_enroll::embed_speaker_from_ranges` — over real audio and assert the
/// enrol(offline)→recognise round-trip through the real gates.
///   cargo test -p lumen --bin lumen speaker_engine::der_eval::offline_reembed_voiceprint_is_library_matchable -- --ignored --nocapture
#[test]
#[ignore = "real-audio eval — needs the on-disk ONNX embedding model; run with --ignored"]
fn offline_reembed_voiceprint_is_library_matchable() {
    use crate::audio::wav_slice;
    use crate::speaker_engine::offline_enroll::embed_speaker_from_ranges;

    let model = embedder::embedding_model_path().expect("no home dir for model path");
    assert!(
        model.is_file(),
        "embedding model missing at {} — run the desktop app once so it downloads, then retry",
        model.display()
    );
    let embedder = SpeakerEmbedder::load(&model).expect("load embedding model");

    // Decode jfk.wav with the PRODUCTION reader (not the test-only tolerant one),
    // mirroring what the past-session path will do after decrypting the recording.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let bytes = std::fs::read(root.join("spikes/whisper_rs_metal/jfk.wav")).expect("read jfk.wav");
    let (samples, rate, channels) = wav_slice::read_wav_pcm16(&bytes).expect("decode jfk.wav");
    let pcm = wav_slice::downmix_to_mono(&samples, channels);
    println!("\n### LUM-0089 offline re-embed ###");
    println!(
        "decoded jfk.wav: {} samples @ {rate} Hz, {channels} ch",
        pcm.len()
    );

    // "Enrolled offline from a past Speechmatics session" — one voiceprint built
    // from the speaker's turn range [0.5s, 5.0s], as transcript_segment would give.
    let (enrolled, ecount) = embed_speaker_from_ranges(&embedder, &pcm, rate, &[(500, 5000)])
        .expect("embed enrolled")
        .expect("enrolled window long/loud enough");
    assert!(ecount >= 1);

    // "Heard again under Soniox" — a recognition cluster from two LATER windows of
    // the SAME voice (2 obs → authority, 0.45 floor).
    let (b1, _) = embed_speaker_from_ranges(&embedder, &pcm, rate, &[(5500, 8000)])
        .expect("embed b1")
        .expect("b1 embeddable");
    let (b2, _) = embed_speaker_from_ranges(&embedder, &pcm, rate, &[(8000, 10500)])
        .expect("embed b2")
        .expect("b2 embeddable");

    let same = gates::cosine_similarity(&enrolled, &b1);
    println!(
        "offline enrolled vs later same-voice window cosine = {same:.3} (floor {:.2})",
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
    );
    assert!(
        same >= gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        "offline-rebuilt voiceprint {same:.3} fell below the {:.2} match floor — the past-session \
         re-embed does not yield a matchable voiceprint",
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
    );

    // Full engine round-trip: seed the OFFLINE voiceprint as the library, build a
    // recognition cluster from the later windows, and assert the engine names it —
    // regardless of which (vendor,label) produced the cluster (acceptance #3).
    let engine =
        super::SpeakerEngine::with_threshold("eval".into(), gates::MIN_ACOUSTIC_COSINE_FOR_MATCH);
    engine.load_profile_embeddings(vec![("jfk-offline".to_string(), enrolled.clone())]);
    let cid = engine
        .assign_turn_acoustically(&b1)
        .expect("first turn creates a cluster");
    engine.observe_turn_embedding(&cid, &b2);
    match engine.acoustic_library_match(&cid, &[("jfk-offline".to_string(), enrolled.clone())]) {
        super::LibraryMatchVerdict::Match {
            profile_id, cosine, ..
        } => {
            println!("engine recognised cluster {cid} as '{profile_id}' (cos {cosine:.3})");
            assert_eq!(profile_id, "jfk-offline");
        }
        other => panic!(
            "engine FAILED to recognise the OFFLINE-rebuilt voiceprint: {other:?} — the \
             past-session re-embed path would not fix LUM-0089"
        ),
    }
    println!("PASS: offline re-embed yields a vendor-neutral, library-matchable voiceprint.");
}

/// Headless full-pipeline session harness (LUM-0094) — drives the REAL live
/// speaker path (`LiveTranscriptBuffer` + `TurnAudioTap` + the embedding worker
/// thread + `SpeakerEngine`) with a synthetic vendor over labelled audio, so a
/// `cargo test` run exercises live speaker behavior WITHOUT the native Record
/// button, a vendor connection, or billing — the enabler for autonomous
/// speaker-lane testing. Asserts LUM-0055's core guarantee end-to-end: two
/// distinct physical voices stay two identities; one voice stays one.
///   cargo test -p lumen --bin lumen speaker_engine::der_eval::headless_session_speaker_correctness -- --ignored --nocapture
#[test]
#[ignore = "headless full-pipeline harness — needs the on-disk ONNX models; run with --ignored"]
fn headless_session_speaker_correctness() {
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use crate::speaker_engine::embedding_worker::spawn_embedding_worker;
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let emb_model = embedder::embedding_model_path().expect("model path");
    if !emb_model.is_file() {
        eprintln!("skip: embedding model not present");
        return;
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let a = load_16k(&root.join("spikes/whisper_rs_metal/jfk.wav")).expect("jfk = speaker A");
    let other =
        load_16k(&root.join(".qa-fixtures/audio/1781120571.clip.wav")).expect("qa = speaker B src");

    // 2-speaker signal: A (0..8s) then a distinct voice B (8..14s).
    let a_len = (8.0 * 16_000.0) as usize;
    let a_len = a_len.min(a.len());
    let b_beg = (20.0 * 16_000.0) as usize;
    let b_end = ((26.0 * 16_000.0) as usize).min(other.len());
    let to_i16 = |s: f32| (s.clamp(-1.0, 1.0) * 32_767.0) as i16;
    let mut pcm16: Vec<i16> = a[..a_len].iter().copied().map(to_i16).collect();
    pcm16.extend(other[b_beg..b_end].iter().copied().map(to_i16));

    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "harness".into(),
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    let tap = Arc::new(TurnAudioTap::new(16_000, 120));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender);

    // The mixer/drain would feed the tap; here we push the whole signal at once.
    tap.push(&pcm16);

    // Synthetic vendor: A speaks twice under label S1, B once under S2. Finals are
    // PACED (not pushed at once) so each turn is embedded — a real session emits
    // finals seconds apart, and the embedding skip-to-live (LUM-0090) deliberately
    // drops stale turns when many are queued at once (verified: an instant push of
    // all three embeds only the newest).
    let a_end = (a_len as i64) * 1000 / 16_000;
    let total = (pcm16.len() as i64) * 1000 / 16_000;
    let feed = |s: i64, e: i64, txt: &str, lbl: &str| {
        buffer.push_final_segment(s, e, txt.into(), Some("en".into()), None, Some(lbl));
        // Wait for the worker to drain this turn before enqueuing the next.
        let n = buffer.acoustic_diagnostics().turns_embedded;
        let start = Instant::now();
        while buffer.acoustic_diagnostics().turns_embedded <= n
            && start.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    feed(0, a_end / 2, "a first", "S1");
    feed(a_end / 2, a_end, "a second", "S1");
    feed(a_end, total, "b speaks", "S2");
    // Let consolidation/attribution settle.
    std::thread::sleep(Duration::from_millis(300));

    let diag = buffer.acoustic_diagnostics();
    let segs = buffer.snapshot_segments();
    let speakers = buffer.snapshot_speakers();
    println!("\n### headless session ###");
    println!(
        "turns embedded: {} · extract misses: {}",
        diag.turns_embedded, diag.extract_misses
    );
    for s in &segs {
        println!("  seg '{}' → speaker {:?}", s.text, s.speaker_id);
    }
    println!("distinct speakers: {}", speakers.len());

    assert!(
        diag.turns_embedded >= 3,
        "worker embedded {} of 3 turns",
        diag.turns_embedded
    );
    let sp = |t: &str| -> Option<String> {
        segs.iter()
            .find(|s| s.text == t)
            .and_then(|s| s.speaker_id.clone())
    };
    let (a1, a2, b) = (sp("a first"), sp("a second"), sp("b speaks"));
    assert_eq!(
        a1, a2,
        "the same voice (A) must stay ONE identity across turns"
    );
    assert!(
        a1.is_some() && b.is_some() && a1 != b,
        "two distinct voices (A vs B) must not collapse into one speaker (A={a1:?}, B={b:?})"
    );
    println!("PASS: A stays one identity across turns; B is a distinct speaker.\n");
}

/// Shared audio layout for the LUM-0192-class short-turn scenario below: a
/// long turn (A), a brief sub-1.2s interjection by a THIRD voice (C — the case
/// the padded-turn fix targets), then a second long turn (B). Three DIFFERENT
/// LibriSpeech `test-clean` readers, chosen so distinctness needs no acoustic
/// assertion of its own (they are independently labelled by the corpus,
/// unlike jfk.wav vs a `.qa-fixtures` clip). Committed under
/// `fixtures/audio/librispeech/` — the same 20-reader set
/// `scripts/speaker-harness.sh nspk` already drives — so this needs no vendor
/// key, no network, and no `.qa-fixtures` decrypt.
struct ShortTurnScenario {
    pcm16: Vec<i16>,
    a_end_ms: i64,
    c_end_ms: i64,
    b_end_ms: i64,
}

fn build_short_turn_scenario() -> ShortTurnScenario {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let a = load_16k(&root.join("fixtures/audio/librispeech/121.wav")).expect("reader 121 = A");
    let c = load_16k(&root.join("fixtures/audio/librispeech/237.wav"))
        .expect("reader 237 = C (the brief interjection)");
    let b = load_16k(&root.join("fixtures/audio/librispeech/260.wav")).expect("reader 260 = B");
    let to_i16 = |s: f32| (s.clamp(-1.0, 1.0) * 32_767.0) as i16;

    const A_SECS: f32 = 4.0;
    // Below segmentation.rs's private MIN_TURN_SAMPLES (1.2 s @ 16 kHz) — the
    // segmenter must pad this run to embed it at all, which is the exact arm
    // the free DER benchmarks never reach (checkpoint 2026-08-12 06:00 "THE
    // FINDING THAT MATTERS MORE THAN THE UNIT"). Also above MIN_TURN_SAMPLES/3
    // (0.4 s), below which `push_turn` drops a run outright instead of padding
    // it.
    const C_SECS: f32 = 0.8;
    const B_SECS: f32 = 4.0;

    let a_len = ((A_SECS * 16_000.0) as usize).min(a.len());
    let c_len = ((C_SECS * 16_000.0) as usize).min(c.len());
    let b_len = ((B_SECS * 16_000.0) as usize).min(b.len());

    let mut pcm16: Vec<i16> = a[..a_len].iter().copied().map(to_i16).collect();
    pcm16.extend(c[..c_len].iter().copied().map(to_i16));
    pcm16.extend(b[..b_len].iter().copied().map(to_i16));

    let ms = |samples: usize| (samples as i64) * 1000 / 16_000;
    let a_end_ms = ms(a_len);
    let c_end_ms = a_end_ms + ms(c_len);
    let b_end_ms = c_end_ms + ms(b_len);
    ShortTurnScenario {
        pcm16,
        a_end_ms,
        c_end_ms,
        b_end_ms,
    }
}

/// Capability guard for `headless_short_turn_speaker_gets_own_identity` below.
/// It has to be its own test, not a check embedded in that one: a scenario
/// whose audio never reaches the padded arm and a scenario where the defect is
/// actually fixed both make the assertion below read the same from outside —
/// green either way, for opposite reasons. This repository has already
/// reasoned about exactly that distinction and gotten it wrong once — see
/// `apps/desktop/src/lib/meetingCaptionQuality.test.ts`'s history with
/// `it.fails` and its own "has a capture that can express an unpromoted
/// speaker" guard — before landing on: a plain assertion for the behaviour,
/// plus an independent, separately-failing proof that the scenario can even
/// show it.
///
/// Proves reach directly at the segmentation layer: builds the EXACT acoustic
/// window the local-first worker would carve out for the context ending at
/// C's final (mirrors `embedding_worker::local_context_start_ms`), runs the
/// real production segmenter over it, and asserts it actually finds a padded
/// sub-turn. `turn.is_padded() == true` is precisely the condition the worker
/// branches on to call `attribute_turn_to_known_voice` instead of
/// `assign_turn_acoustically` (`embedding_worker.rs`, the `if
/// turn.is_padded()` arm) — so this is proof the scenario reaches that arm,
/// not an inference about it.
///   cargo test -p lumen --bin lumen speaker_engine::der_eval::headless_short_turn_scenario_reaches_the_padded_arm -- --ignored --nocapture
#[test]
#[ignore = "headless short-turn scenario — needs the on-disk ONNX segmentation model; run with --ignored"]
fn headless_short_turn_scenario_reaches_the_padded_arm() {
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::collections::HashSet;

    let seg_model = segmentation::segmentation_model_path().expect("no home dir for model path");
    assert!(
        seg_model.is_file(),
        "segmentation model missing at {} — run the desktop app once so it downloads, then retry",
        seg_model.display()
    );
    let segmenter = PyannoteSegmenter::load(&seg_model).expect("load segmentation model");

    let scenario = build_short_turn_scenario();
    let tap = TurnAudioTap::new(16_000, 120);
    tap.push(&scenario.pcm16);

    // Mirror `embedding_worker::local_context_start_ms`: the local-first
    // worker's context for a final ending at `end_ms` spans back
    // `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS` from it.
    let cadence_ms = crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS;
    let ctx_end_ms = scenario.c_end_ms;
    let ctx_start_ms = (ctx_end_ms - cadence_ms).max(0);
    let window_pcm = tap
        .extract_range_ms(ctx_start_ms, ctx_end_ms)
        .expect("tap holds the local-context window");
    let window_16k = resample_to_16k(&window_pcm, tap.sample_rate());

    let turns = segmenter
        .speaker_turn_spans_with_origin(&window_16k)
        .expect("segmentation inference");
    println!("\n### does the short-turn scenario reach the padded arm? ###");
    println!(
        "worker context window {ctx_start_ms}..{ctx_end_ms}ms ({} samples) → {} sub-turn(s)",
        window_16k.len(),
        turns.len()
    );
    for segmented in &turns {
        println!(
            "  local_speaker={:03b} start={}ms end={}ms padded={} (embed {}ms..{}ms)",
            segmented.origin.local_speaker,
            (segmented.turn.start as i64) * 1000 / 16_000,
            (segmented.turn.end as i64) * 1000 / 16_000,
            segmented.turn.is_padded(),
            (segmented.turn.embed_start as i64) * 1000 / 16_000,
            (segmented.turn.embed_end as i64) * 1000 / 16_000,
        );
    }

    let distinct_local_speakers: HashSet<u8> = turns
        .iter()
        .map(|segmented| segmented.origin.local_speaker)
        .collect();
    assert!(
        distinct_local_speakers.len() >= 2,
        "capability guard FAILED: the segmenter found only {} local speaker(s) in this window — \
         it never separated the brief interjection from its neighbour, so this scenario cannot \
         express the defect and `headless_short_turn_speaker_gets_own_identity` would be \
         measuring nothing",
        distinct_local_speakers.len()
    );
    let padded_count = turns
        .iter()
        .filter(|segmented| segmented.turn.is_padded())
        .count();
    assert!(
        padded_count >= 1,
        "capability guard FAILED: no sub-turn in this window needed padding — the interjection \
         was either dropped outright or long enough to embed unpadded, so this scenario never \
         reaches `attribute_turn_to_known_voice` and cannot express the defect"
    );
    println!(
        "PASS (capability guard): {} local speaker(s), {} padded sub-turn(s) — this scenario \
         reaches the worker's padded arm, which none of the four free DER benchmarks do.\n",
        distinct_local_speakers.len(),
        padded_count
    );
}

/// LUM-0192-class short-turn scenario, sibling to `headless_session_speaker_
/// correctness` above: a brief (sub-1.2 s) interjection by a THIRD voice
/// between two longer turns by other speakers, driven through the REAL
/// local-first buffer + embedding worker — not `threshold_eval`'s direct
/// `assign_turn_acoustically` sweep, which is the non-padded arm every free
/// DER benchmark (`der-shortturn-benchmark.sh`, `der-real-benchmark.sh`,
/// `der-meeting-turn-benchmark.sh`, `speaker-harness.sh`) actually runs and so
/// cannot see this defect (2026-08-12 06:00 checkpoint finding "THE FINDING
/// THAT MATTERS MORE THAN THE UNIT").
///
/// `headless_short_turn_scenario_reaches_the_padded_arm` (above) proves this
/// scenario's audio genuinely produces a padded sub-floor turn in the exact
/// window the worker processes; this test reports what production THEN does
/// with it.
///
/// THIS IS THE BEFORE-NUMBER FOR THE U1 → U2 → U3 FIX CHAIN, NOT A PASSING
/// CHECK: a padded turn may recognise an EXISTING voice
/// (`attribute_turn_to_known_voice`) but can never originate a new one
/// (`assign_turn_acoustically` only runs for an UNPADDED turn) — so under
/// today's code a speaker whose only turn is brief can never be named. The
/// closing assertion states the REQUIRED end state and is expected to fail red
/// until U2 half 2 / U3 land. That is deliberate: do not edit the assertion,
/// the fixture, or this scenario to make it pass — fix the pipeline instead.
///   cargo test -p lumen --bin lumen speaker_engine::der_eval::headless_short_turn_speaker_gets_own_identity -- --ignored --nocapture
#[test]
#[ignore = "headless short-turn scenario — needs the on-disk ONNX models; run with --ignored"]
fn headless_short_turn_speaker_gets_own_identity() {
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use crate::speaker_engine::embedding_worker::spawn_embedding_worker;
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let seg_model = segmentation::segmentation_model_path().expect("no home dir for model path");
    assert!(
        seg_model.is_file(),
        "segmentation model missing at {} — run the desktop app once so it downloads, then retry",
        seg_model.display()
    );
    let emb_model = embedder::embedding_model_path().expect("no home dir for model path");
    assert!(
        emb_model.is_file(),
        "embedding model missing at {} — run the desktop app once so it downloads, then retry",
        emb_model.display()
    );

    let scenario = build_short_turn_scenario();

    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "harness".into(),
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    // Local-first (LUM-0073a2) is what reaches the padded arm at all: in
    // vendor-authority mode a sub-1.2s final never even gets a job
    // (`final_acoustic_wakeup` gates on `MIN_EMBED_TURN_MS`), and every job
    // that DOES run there carries the vendor's own label, which skips the
    // padding branch entirely (`if job.label.is_empty()`). This is production
    // local speaker id's own mode, not a mode picked to make the test reach
    // further than the app does.
    buffer.set_local_first(true);
    let tap = Arc::new(TurnAudioTap::new(16_000, 120));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender);
    tap.push(&scenario.pcm16);

    // Finals are PACED (each drained before the next), matching `headless_
    // session_speaker_correctness`: a real session's finals arrive seconds
    // apart, and the embedding skip-to-live (LUM-0090) drops stale turns when
    // several are queued at once.
    let feed = |s: i64, e: i64, txt: &str, lbl: &str| {
        buffer.push_final_segment(s, e, txt.into(), Some("en".into()), None, Some(lbl));
        let n = buffer.acoustic_diagnostics().turns_embedded;
        let start = Instant::now();
        while buffer.acoustic_diagnostics().turns_embedded <= n
            && start.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    // ONE final for A-then-C, not two. `LiveTranscriptBuffer::claim_local_
    // context_end` throttles local-first contexts to at least
    // `local_context_advance_ms` apart (measured live), so a SEPARATE final
    // ending at `c_end_ms` only ~0.8s after `a_end_ms` would never be admitted
    // at all — its context would silently never run, which is a different,
    // uninteresting failure (no context ever inspects C's audio) rather than
    // the one this scenario exists to show (a context inspects it, pads it,
    // and still cannot name it). A vendor final legitimately CAN span several
    // seconds including a brief interjection before it commits — that is
    // exactly this final. Its own end (`c_end_ms`) is the FIRST context claim
    // this session makes, so it always succeeds, with a window reaching back
    // `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS` — precisely the window
    // `headless_short_turn_scenario_reaches_the_padded_arm` already proved
    // contains A's tail (unpadded) and C (padded).
    feed(
        0,
        scenario.c_end_ms,
        "a speaks then c interjects briefly",
        "S1",
    );
    // `segmenter_loaded` is set on the worker thread during its one-time model
    // load, before it processes any job — checked here (after the first job
    // has already landed, not right after spawning) so this cannot race the
    // worker's startup. A segmenter that failed to load falls back to
    // whole-turn embedding, which would still increment `turns_embedded`
    // while silently skipping the split/pad logic this scenario exercises.
    assert!(
        buffer.acoustic_diagnostics().segmenter_loaded,
        "pyannote segmentation model failed to load — production falls back to whole-turn \
         embedding, so this scenario cannot separate the interjection from its neighbour and \
         would silently measure nothing"
    );
    // B's final ends exactly `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS` after the
    // first claim, so its own context (a clean, single-speaker window) is
    // admitted too.
    feed(
        scenario.c_end_ms,
        scenario.b_end_ms,
        "b speaks at length",
        "S2",
    );
    std::thread::sleep(Duration::from_millis(300));

    let diag = buffer.acoustic_diagnostics();
    let segs = buffer.snapshot_segments();
    let speakers = buffer.snapshot_speakers();
    println!("\n### short-turn session (LUM-0192-class) ###");
    println!(
        "turns embedded: {} · extract misses: {}",
        diag.turns_embedded, diag.extract_misses
    );
    for s in &segs {
        println!("  seg '{}' → speaker {:?}", s.text, s.speaker_id);
    }
    println!("distinct speakers (engine-wide): {}", speakers.len());

    // The two pushed rows each straddle a speaker change, so their OWN
    // `speaker_id` (majority/newest-overlap owner of the whole row) cannot
    // answer "what happened to C specifically". `local_speaker_at` is the
    // lower-level query `push_final_segment` itself uses for row attribution
    // — the local speaker timeline's own answer for an exact span — so it can
    // be asked about C's narrow slice on its own. Recorded spans carry only a
    // turn's OWNED interval (never the padded embedding window, LUM-0192), so
    // a hit here means a real decision was recorded for that speaker, not an
    // artifact of A's or B's neighbouring span reaching in.
    let a_id = buffer.local_speaker_at(0, scenario.a_end_ms);
    let c_id = buffer.local_speaker_at(scenario.a_end_ms, scenario.c_end_ms);
    let b_id = buffer.local_speaker_at(scenario.c_end_ms, scenario.b_end_ms);
    println!(
        "BEFORE-FIX number for the U1→U2→U3 chain: A={a_id:?}  C(brief)={c_id:?}  B={b_id:?} \
         (C=None means never named; C==A or C==B means misattributed to a neighbour)"
    );

    assert!(a_id.is_some(), "the long-turn speaker A must be attributed");
    assert!(b_id.is_some(), "the long-turn speaker B must be attributed");
    assert_ne!(
        a_id, b_id,
        "A and B are different voices and must not collapse into one"
    );

    assert!(
        c_id.is_some() && c_id != a_id && c_id != b_id,
        "a speaker whose only turn is a brief (sub-1.2s) interjection must still receive their \
         OWN identity, distinct from both neighbours — got {c_id:?} (A={a_id:?}, B={b_id:?}). \
         This is the RED-BEFORE for the U1 (segmenter cannot-link) → U2 (worker wiring) → U3 \
         (buffer forwarding + unresolved span) fix chain; it is expected to fail until that \
         chain lands. Do not edit this assertion or the fixture to make it pass."
    );
    println!(
        "PASS: the brief interjection received its own identity, distinct from both neighbours.\n"
    );
}

/// Drive the real live pipeline headlessly: push `pcm16` into a `TurnAudioTap`,
/// spawn the real embedding worker, and feed `finals` (start_ms, end_ms, text,
/// vendor_label) PACED (each turn drained before the next, so the skip-to-live
/// doesn't drop them). Returns the resulting transcript segments. Shared by the
/// LUM-0094 scenario harnesses.
#[cfg(test)]
fn run_headless_session(
    pcm16: &[i16],
    finals: &[(i64, i64, &str, &str)],
) -> Vec<crate::db::TranscriptSegmentRow> {
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use crate::speaker_engine::embedding_worker::spawn_embedding_worker;
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "harness".into(),
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    let tap = Arc::new(TurnAudioTap::new(16_000, 120));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender);
    tap.push(pcm16);
    for &(s, e, txt, lbl) in finals {
        buffer.push_final_segment(s, e, txt.into(), Some("en".into()), None, Some(lbl));
        let n = buffer.acoustic_diagnostics().turns_embedded;
        let start = Instant::now();
        while buffer.acoustic_diagnostics().turns_embedded <= n
            && start.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    buffer.snapshot_segments()
}

#[derive(serde::Deserialize)]
struct LiveReplayFinal {
    start_ms: i64,
    end_ms: i64,
    text: String,
    #[serde(default = "default_replay_language")]
    language: String,
    #[serde(default)]
    speaker_label: Option<String>,
    /// The capture's own immutable turn membership, when the source is a
    /// persisted database rather than a captured finals file. See
    /// [`ReplayTurnTokens`] for why it is read and what it is not.
    #[serde(default)]
    turn_key: Option<String>,
}

fn default_replay_language() -> String {
    "en".to_string()
}

/// Where a replay's per-final turn token came from, in the order the harness
/// prefers them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReplayTurnSource {
    /// The capture carried the provider's own diarization label per final.
    /// Only a captured finals file can supply this.
    ProviderLabel,
    /// No provider label survives on disk, so the capture's own immutable turn
    /// membership stands in for it.
    CaptureTurnKey,
    /// Neither exists. Every final gets one constant label.
    None,
}

impl ReplayTurnSource {
    fn describe(self) -> &'static str {
        match self {
            Self::ProviderLabel => "provider diarization label from the capture",
            Self::CaptureTurnKey => "capture turn membership (no provider label on disk)",
            Self::None => "none — one constant label for the whole session",
        }
    }
}

/// Turns each captured final into the provider label the live buffer would
/// have seen, and into the label-free change positions a vendor socket would
/// have reported.
///
/// **Why this exists.** The replay used to mint a unique synthetic label per
/// final (`provider-0`, `provider-1`, …). That is not a cheap approximation of
/// a vendor's behaviour, it is the opposite of one: the turn ledger never sees
/// the same token twice, so every final opens its own turn and the merge arms
/// that production actually takes are never entered. A vendor repeats its
/// label for as long as one person holds the floor; that repetition is the
/// signal, and inventing a fresh token destroys it.
///
/// **What is on disk, honestly.** Nothing in the persisted schema stores the
/// vendor's raw diarization label — not `transcript_segment`, not the
/// transcript document blob. A capture replayed from the database therefore
/// genuinely has no provider label to reuse. What it does have is `turn_key`:
/// the immutable turn membership the *capturing* run's own ledger allocated,
/// which by construction is constant across consecutive finals of one turn and
/// changes when that run saw the turn change. Substituting it keeps the one
/// property the ledger reads — repetition within a turn — instead of
/// destroying it.
///
/// Two limits are worth stating plainly rather than burying. First, `turn_key`
/// is the capturing run's output, so a turn *it* got wrong is replayed as
/// though the vendor had said so; this reproduces turn shape, not ground
/// truth. Second, attribution is never fed back: `speaker_id` and every other
/// decided-owner field on the capture is deliberately not read here, so the
/// engine under replay still re-decides who spoke from audio alone.
///
/// **Label form.** Tokens are mapped to their first-appearance index rendered
/// as a decimal string, because a Soniox-scoped epoch accepts numeric labels of
/// at most three digits and nothing else. This also means no captured
/// identifier is carried into the buffer or into any printed line.
struct ReplayTurnTokens {
    /// Per-final label, positionally aligned with the finals list.
    labels: Vec<String>,
    /// `(final index, cut_ms)` for every final that opens a different turn
    /// from its predecessor — the change positions a vendor socket reports.
    changes: Vec<(usize, i64)>,
    source: ReplayTurnSource,
    distinct: usize,
}

impl ReplayTurnTokens {
    /// Soniox-style labels are numeric and at most three digits, so a capture
    /// with more than a thousand turns wraps. Wrapping repeats a label that a
    /// far earlier turn used, which is exactly what a vendor recycling its
    /// small label space does, and the ledger is epoch-scoped against it.
    const LABEL_SPACE: usize = 1_000;

    fn resolve(finals: &[LiveReplayFinal]) -> Self {
        use std::collections::HashMap;

        let source = if finals.iter().any(|f| f.speaker_label.is_some()) {
            ReplayTurnSource::ProviderLabel
        } else if finals.iter().any(|f| f.turn_key.is_some()) {
            ReplayTurnSource::CaptureTurnKey
        } else {
            ReplayTurnSource::None
        };
        let mut assigned: HashMap<String, usize> = HashMap::new();
        let mut labels = Vec::with_capacity(finals.len());
        let mut changes = Vec::new();
        let mut previous: Option<String> = None;
        for (index, final_row) in finals.iter().enumerate() {
            let token = match source {
                ReplayTurnSource::ProviderLabel => final_row.speaker_label.clone(),
                ReplayTurnSource::CaptureTurnKey => final_row.turn_key.clone(),
                ReplayTurnSource::None => None,
            };
            // A final with no token of its own continues whatever turn is open,
            // which is the stable reading: an absent label is not evidence that
            // the floor changed hands.
            let token = token.or_else(|| previous.clone()).unwrap_or_default();
            let next_index = assigned.len();
            let slot = *assigned
                .entry(token.clone())
                .or_insert(next_index % Self::LABEL_SPACE);
            labels.push(slot.to_string());
            if previous.as_deref().is_some_and(|last| last != token) {
                changes.push((index, final_row.start_ms));
            }
            previous = Some(token);
        }
        let distinct = assigned.len();
        Self {
            labels,
            changes,
            source,
            distinct,
        }
    }

    fn is_change_at(&self, index: usize) -> bool {
        self.changes
            .binary_search_by_key(&index, |(at, _)| *at)
            .is_ok()
    }
}

/// Running state of the replay's stand-in vendor socket: the monotonic
/// observation sequence a real adapter carries, and what the admission gate
/// did with each offered change position.
#[derive(Default)]
struct ReplayVendorLane {
    observation_sequence: u64,
    offered: u64,
    admitted: u64,
}

/// Push one captured final the way the live path does.
///
/// With the vendor lane on, the final is pushed under the same epoch that owns
/// the boundary lane and carries a `TurnEvidence` — the shape
/// `transcription/soniox.rs` uses — so the turn ledger scopes the provider
/// token to that epoch instead of falling back to the legacy one-session
/// scope. With the lane off, nothing about the old path changes, including its
/// unique-per-final synthetic label.
fn push_replay_final(
    buffer: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    final_row: &LiveReplayFinal,
    index: usize,
    tokens: Option<&ReplayTurnTokens>,
    epoch: Option<&crate::live_transcript_buffer::VendorEpoch>,
) {
    let label = match tokens {
        Some(tokens) => tokens.labels[index].clone(),
        None => final_row
            .speaker_label
            .clone()
            .unwrap_or_else(|| format!("provider-{index}")),
    };
    let Some(epoch) = epoch else {
        buffer.push_final_segment(
            final_row.start_ms,
            final_row.end_ms,
            final_row.text.clone(),
            Some(final_row.language.clone()),
            None,
            Some(&label),
        );
        return;
    };
    let turn_evidence = crate::live_transcript_buffer::TurnEvidence {
        epoch: epoch.clone(),
        provider_token: Some(label.clone()),
        local_evidence: buffer.local_range_evidence(final_row.start_ms, final_row.end_ms),
        continues_previous_word: false,
    };
    buffer.push_final_segment_with_turn_evidence(
        final_row.start_ms,
        final_row.end_ms,
        final_row.text.clone(),
        Some(final_row.language.clone()),
        None,
        Some(&label),
        Vec::new(),
        Some(&turn_evidence),
    );
}

/// Offer one label-free change position to the boundary admission gate, the
/// way `soniox.rs::submit_boundary_observations` does: monotonic observation
/// sequence, provider clock normalised onto the meeting clock, `Final`
/// stability (the adapter's own direct final-label-change path). The gate's
/// own rate, monotonicity and time-to-live rules stay in force, so a rejection
/// here is production behaviour rather than a harness bug.
fn submit_replay_boundary(
    buffer: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    lane: &mut ReplayVendorLane,
    tokens: Option<&ReplayTurnTokens>,
    epoch: Option<&crate::live_transcript_buffer::VendorEpoch>,
    index: usize,
    cut_ms: i64,
) {
    use crate::live_transcript_buffer::BoundaryStability;

    let (Some(tokens), Some(epoch)) = (tokens, epoch) else {
        return;
    };
    if !tokens.is_change_at(index) {
        return;
    }
    lane.observation_sequence = lane.observation_sequence.saturating_add(1);
    lane.offered = lane.offered.saturating_add(1);
    let normalized_cut_ms = buffer.normalize_provider_ms(epoch, cut_ms);
    if buffer.observe_soniox_boundary(
        epoch,
        lane.observation_sequence,
        normalized_cut_ms,
        BoundaryStability::Final,
    ) {
        lane.admitted = lane.admitted.saturating_add(1);
    }
}

/// Replays a captured live session through the production local-first worker.
/// Unlike the offline DER harness, this preserves the provider's actual final
/// fragmentation and wake-up cadence, which is where runaway speaker creation
/// has occurred. The encrypted recording remains outside the repository.
///
/// LUMEN_LIVE_REPLAY_WAV=/path/to/recording.wav.enc \
/// LUMEN_LIVE_REPLAY_FINALS=/tmp/finals.json LUMEN_LIVE_REPLAY_TRUTH=3 \
///   cargo test -p lumen --bin lumen \
///   speaker_engine::der_eval::captured_live_local_first_replay \
///   -- --ignored --nocapture
///
/// For a native file-as-mic replay, `LUMEN_LIVE_REPLAY_DB` may replace
/// `LUMEN_LIVE_REPLAY_FINALS`; the harness reads the persisted final rows in
/// timestamp order. When the database contains more than one meeting,
/// `LUMEN_LIVE_REPLAY_MEETING_ID` is required so unrelated finals cannot
/// silently contaminate the result. `LUMEN_LIVE_REPLAY_CADENCE_MS` and
/// `LUMEN_LIVE_REPLAY_MATCH_THRESHOLD` make a single candidate tunable without
/// changing the shipping defaults. This gives the live speaker fix a bounded,
/// no-vendor-cost replay loop after one instrumented desktop run.
///
/// # Reaching the second relabel writer
///
/// By default this replay drives one of the two writers that can replace a
/// visible speaker name. `LUMEN_LIVE_REPLAY_VENDOR_BOUNDARIES=1` adds the
/// other: it opens a vendor epoch, activates the boundary lane and submits one
/// label-free change position per observed turn change, the way
/// `transcription/soniox.rs` does on a live socket, so the bounded boundary
/// planner plans and commits during the replay. See [`ReplayTurnTokens`] for
/// where the change positions come from and what that substitution costs.
///
/// **Pair it with `LUMEN_LIVE_REPLAY_REALTIME=1`.** The default fast mode
/// drains every acoustic context back to back, so the buffer is mutating
/// continuously and each plan is stale by the time it returns from the planner
/// thread — measured on a 192 s capture as 17 commit attempts, 15 stale
/// retries and zero commits. Under real-time pacing the same capture committed
/// all 24. Fast mode is not wrong, it simply cannot hold a plan's snapshot
/// still long enough to commit one, which is a property of the harness rather
/// than of the writer.
///
/// `LUMEN_LIVE_REPLAY_ASSERT_SECOND_WRITER=1` turns that coverage into a gate:
/// the run fails unless at least one boundary plan actually committed.
///
/// LUMEN_LIVE_REPLAY_VENDOR_BOUNDARIES=1 LUMEN_LIVE_REPLAY_REALTIME=1 \
/// LUMEN_LIVE_REPLAY_ASSERT_SECOND_WRITER=1 \
/// LUMEN_LIVE_REPLAY_WAV=... LUMEN_LIVE_REPLAY_DB=... \
/// LUMEN_LIVE_REPLAY_MEETING_ID=... LUMEN_LIVE_REPLAY_TRUTH=5 \
///   cargo test -p lumen --bin lumen \
///   speaker_engine::der_eval::captured_live_local_first_replay \
///   -- --ignored --nocapture --exact
#[test]
#[ignore = "captured live replay — needs external audio/finals and on-disk ONNX models"]
fn captured_live_local_first_replay() {
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use crate::speaker_engine::embedding_worker::{spawn_embedding_worker, LocalContextClock};
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let wav = PathBuf::from(
        std::env::var("LUMEN_LIVE_REPLAY_WAV").expect("LUMEN_LIVE_REPLAY_WAV is required"),
    );
    let truth: usize = std::env::var("LUMEN_LIVE_REPLAY_TRUTH")
        .expect("LUMEN_LIVE_REPLAY_TRUTH is required")
        .parse()
        .expect("LUMEN_LIVE_REPLAY_TRUTH must be an integer");
    let finals: Vec<LiveReplayFinal> = match std::env::var("LUMEN_LIVE_REPLAY_FINALS") {
        Ok(finals_path) => {
            serde_json::from_slice(&std::fs::read(&finals_path).expect("read captured finals JSON"))
                .expect("parse captured finals JSON")
        }
        Err(_) => {
            let db_path = std::env::var("LUMEN_LIVE_REPLAY_DB")
                .expect("LUMEN_LIVE_REPLAY_FINALS or LUMEN_LIVE_REPLAY_DB is required");
            let db = rusqlite::Connection::open(&db_path).expect("open captured replay DB");
            let meeting_id = std::env::var("LUMEN_LIVE_REPLAY_MEETING_ID").ok();
            let meeting_count: i64 = db
                .query_row(
                    "SELECT COUNT(DISTINCT meeting_id) FROM transcript_segment \
                     WHERE deleted_at IS NULL",
                    [],
                    |row| row.get(0),
                )
                .expect("count captured replay meetings");
            assert!(
                meeting_count <= 1 || meeting_id.is_some(),
                "captured replay DB contains {meeting_count} meetings; set \
                 LUMEN_LIVE_REPLAY_MEETING_ID to select one"
            );
            let mut statement = db
                .prepare(
                    "SELECT start_ms, end_ms, text, COALESCE(language, 'en'), turn_key \
                     FROM transcript_segment \
                     WHERE deleted_at IS NULL AND (?1 IS NULL OR meeting_id = ?1) \
                     ORDER BY start_ms, end_ms, id",
                )
                .expect("query captured transcript finals");
            statement
                .query_map([meeting_id.as_deref()], |row| {
                    Ok(LiveReplayFinal {
                        start_ms: row.get(0)?,
                        end_ms: row.get(1)?,
                        text: row.get(2)?,
                        language: row.get(3)?,
                        // No persisted column anywhere holds the vendor's raw
                        // diarization label; `turn_key` is the substitute and
                        // [`ReplayTurnTokens`] documents what that costs.
                        speaker_label: None,
                        turn_key: row.get(4)?,
                    })
                })
                .expect("iterate captured transcript finals")
                .collect::<Result<Vec<_>, _>>()
                .expect("read captured transcript finals")
        }
    };
    let pcm = load_16k(&wav).expect("decrypt/decode captured recording");
    let pcm16: Vec<i16> = pcm
        .iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16)
        .collect();

    let cadence_ms = std::env::var("LUMEN_LIVE_REPLAY_CADENCE_MS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS)
        .clamp(
            crate::live_transcript_buffer::MIN_LOCAL_CONTEXT_ADVANCE_MS,
            crate::live_transcript_buffer::MAX_LOCAL_CONTEXT_ADVANCE_MS,
        );
    let match_threshold = std::env::var("LUMEN_LIVE_REPLAY_MATCH_THRESHOLD")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(gates::MIN_ACOUSTIC_COSINE_FOR_MATCH);
    let realtime_paced = matches!(
        std::env::var("LUMEN_LIVE_REPLAY_REALTIME").ok().as_deref(),
        Some("1" | "true" | "TRUE")
    );
    // The regular replay feeds the captured 16 kHz stream straight into the
    // tap, one local-context cadence at a time. That is intentionally fast,
    // but it skips two real desktop seams: file-as-mic's 10 ms callbacks and
    // the 16 kHz → mixed-rate conversion before the tap sees the stream. The
    // native frame mode is an unattended, vendor-free repro for those seams.
    // It is opt-in because real-time pacing takes the duration of the clip.
    let native_frame_paced = matches!(
        std::env::var("LUMEN_LIVE_REPLAY_NATIVE_FRAME_PACING")
            .ok()
            .as_deref(),
        Some("1" | "true" | "TRUE")
    );
    let (tap_rate, mut tap_pcm) = if native_frame_paced {
        use crate::audio::mixer::{StreamResampler, MIXED_RATE};

        let mut resampler = StreamResampler::new(16_000);
        let mut mixed_rate_pcm = Vec::with_capacity(pcm16.len() * 3 + MIXED_RATE as usize / 10);
        // Mirrors `mic::start_file_stream`: a 16 kHz fixture arrives as 10 ms
        // chunks, then the input-side streaming resampler produces the 48 kHz
        // samples that are later mirrored into the acoustic tap.
        for chunk in pcm16.chunks(160) {
            let input: Vec<f32> = chunk
                .iter()
                .map(|&sample| sample as f32 / 32_768.0)
                .collect();
            mixed_rate_pcm.extend(
                resampler
                    .push_and_resample(&input)
                    .into_iter()
                    .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16),
            );
        }
        mixed_rate_pcm.extend(
            resampler
                .flush()
                .into_iter()
                .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16),
        );
        (MIXED_RATE, mixed_rate_pcm)
    } else {
        (16_000, pcm16.clone())
    };
    // A manually stopped native replay can append silence after the fixture
    // has exhausted (the file-as-mic thread parks, while the mixer preserves
    // wall-clock duration). Limit the acoustic replay to the labelled source
    // duration when supplied, so a silent post-clip tail cannot turn a
    // correctness assertion into a "no voice embedded" timeout.
    if let Some(max_audio_ms) = std::env::var("LUMEN_LIVE_REPLAY_MAX_AUDIO_MS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    {
        let max_samples = max_audio_ms.saturating_mul(tap_rate as usize) / 1000;
        tap_pcm.truncate(max_samples.min(tap_pcm.len()));
    }
    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "captured-live-replay".into(),
        match_threshold,
        cadence_ms,
    ));
    let mut enrolled_library: Vec<(String, Vec<f32>)> = Vec::new();
    buffer.set_local_first(true);
    // LUM-0277: give the replay the channel-provenance track a real recording
    // gets from the mixer. `LUMEN_LIVE_REPLAY_PROVENANCE` is a JSON array of
    // `[mic_rms, sys_rms]`, one entry per 20 ms tick, generated by the harness
    // from the conference fixture's own separate channels — so this is the
    // real signal measured off the real audio, not a synthetic stand-in.
    //
    // Absent for every other leg, which is correct: a fixture stitched from one
    // channel has no provenance to give, and the engine must behave there
    // exactly as it did before this existed.
    if let Ok(provenance_path) = std::env::var("LUMEN_LIVE_REPLAY_PROVENANCE") {
        let raw = std::fs::read_to_string(&provenance_path).expect("read provenance track");
        let ticks: Vec<(f32, f32)> =
            serde_json::from_str(&raw).expect("provenance track is [[mic_rms, sys_rms], ...]");
        // The replay's clock is the tap's, at `tap_rate`; the track is built at
        // the same 20 ms cadence the mixer uses, so one tick is that many
        // samples of it. Building it at the replay's own rate keeps the
        // millisecond arithmetic inside `ChannelProvenance` honest.
        let tick_samples = (tap_rate as usize) / 50;
        let provenance = Arc::new(crate::audio::ChannelProvenance::new(
            tap_rate,
            600,
            tick_samples,
        ));
        for (mic_rms, sys_rms) in &ticks {
            provenance.push_tick(tick_samples, *mic_rms, *sys_rms);
        }
        println!("provenance track: {} tick(s) at 20ms", ticks.len());
        buffer.set_channel_provenance(provenance);
    }
    // LUM-0267: enrol a voice library before the session, the way a real one
    // starts with the owner's saved voices loaded.
    //
    // Without this the replay measures clustering — "are these turns the same
    // person" — and the reported symptom is about NAMING: a voice already in
    // the library coming back as somebody else, or as "Speaker 1". Those are
    // different questions and the first was the only one this harness could
    // ask. `LUMEN_LIVE_REPLAY_PROFILES` is a JSON map of profile id to a wav
    // whose first half is enrolled, matching how `library_recognition` builds
    // its library, so the held-out half is what the session actually hears.
    if let Ok(profiles_path) = std::env::var("LUMEN_LIVE_REPLAY_PROFILES") {
        let map: std::collections::BTreeMap<String, String> = serde_json::from_slice(
            &std::fs::read(&profiles_path).expect("read replay profile map"),
        )
        .expect("parse replay profile map");
        let model = embedder::ensure_embedding_model_available().expect("embedding model");
        let enroller = embedder::SpeakerEmbedder::load(&model).expect("load embedder");
        let mut library = Vec::new();
        let mut names = Vec::new();
        for (profile_id, wav_path) in &map {
            let pcm = load_16k(std::path::Path::new(wav_path)).expect("read enrolment wav");
            // First half enrols, so the session hears audio the library has
            // never seen — otherwise this measures memorisation.
            let half = &pcm[..pcm.len() / 2];
            let mut centroid: Vec<f32> = Vec::new();
            let mut folded = 0f32;
            for chunk in half.chunks(embedder::MAX_EMBED_SAMPLES) {
                if chunk.len() < embedder::MIN_EMBED_SAMPLES {
                    continue;
                }
                let Ok(Some(mut e)) = enroller.embed_turn_16k(chunk) else {
                    continue;
                };
                let norm = e.iter().map(|x| x * x).sum::<f32>().sqrt();
                if norm > 0.0 {
                    for x in e.iter_mut() {
                        *x /= norm;
                    }
                }
                if centroid.is_empty() {
                    centroid = e;
                } else {
                    for (acc, x) in centroid.iter_mut().zip(e.iter()) {
                        *acc = (*acc * folded + *x) / (folded + 1.0);
                    }
                }
                folded += 1.0;
            }
            assert!(
                !centroid.is_empty(),
                "profile {profile_id} produced no enrolment embedding from {wav_path}"
            );
            let norm = centroid.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                for x in centroid.iter_mut() {
                    *x /= norm;
                }
            }
            library.push((profile_id.clone(), centroid));
            names.push((profile_id.clone(), profile_id.clone()));
        }
        println!(
            "enrolled {} voice profiles before the session",
            library.len()
        );
        enrolled_library = library.clone();
        buffer.load_profile_embeddings(library);
        buffer.load_profile_names(names);
    }
    buffer.activate_audio_clock_contexts();
    let tap = Arc::new(TurnAudioTap::new(tap_rate, 180));
    buffer.attach_turn_tap(Arc::clone(&tap));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender.clone());

    // ---- vendor-socket lane (opt-in) -------------------------------------
    //
    // Without this the replay never opens a vendor epoch, so `boundary_rx`
    // stays empty for the whole session and the bounded boundary planner —
    // the second of the two writers that can replace a visible speaker name —
    // is never entered. Every replay before this flag existed was measuring
    // one writer twice.
    //
    // What follows is the shape `transcription/soniox.rs` uses on a live
    // socket, with nothing invented: open an epoch on the same drain-fed audio
    // clock, activate the boundary lane for it, submit one label-free change
    // position per observed turn change, and let the same worker consume, plan
    // and commit. Default off, so a run recorded before this flag existed
    // replays exactly as it did.
    let vendor_boundaries = matches!(
        std::env::var("LUMEN_LIVE_REPLAY_VENDOR_BOUNDARIES")
            .ok()
            .as_deref(),
        Some("1" | "true" | "TRUE")
    );
    let turn_tokens = vendor_boundaries.then(|| ReplayTurnTokens::resolve(&finals));
    // `begin_vendor_epoch` anchors the epoch to the tap's stream clock, so it
    // must be opened after the tap is attached and before any audio is pushed
    // — exactly where the socket adapter opens it.
    let vendor_epoch = vendor_boundaries.then(|| {
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(
            buffer.activate_soniox_boundary_epoch(&epoch),
            "vendor boundary lane must activate for the replay epoch"
        );
        epoch
    });
    if let Some(tokens) = turn_tokens.as_ref() {
        println!(
            "vendor boundary lane: on — turn source: {} ({} distinct turns, {} change positions)",
            tokens.source.describe(),
            tokens.distinct,
            tokens.changes.len(),
        );
        if tokens.source == ReplayTurnSource::None {
            println!(
                "  no turn signal survives on this capture, so no change position can be \
                 derived; the substitute label is constant rather than unique per final"
            );
        }
    }
    let mut vendor_lane = ReplayVendorLane::default();

    // Drive the same audio-clock contexts that the native file-as-mic path
    // schedules, one cadence at a time. Pushing the entire WAV and waiting per
    // vendor final is not equivalent: it either fills the bounded worker queue
    // or waits fifteen seconds for finals after the context scheduler is done.
    // The default fast mode waits for each context to land. Set
    // `LUMEN_LIVE_REPLAY_REALTIME=1` to instead advance the audio clock at its
    // real cadence while the worker runs concurrently. That slower, vendor-free
    // mode catches timing-sensitive cluster merges seen only in the desktop
    // app's file-as-mic replay.
    let samples_per_context = (cadence_ms as usize) * (tap_rate as usize) / 1000;
    let samples_per_push = if native_frame_paced {
        (tap_rate as usize / 100).max(1)
    } else {
        samples_per_context
    };
    // Review finding A-1 (LUM-0192 cause 3): this used to seed
    // `next_context_end_ms = cadence_ms` and hand-roll its own loop below,
    // independently of the production scheduler it is supposed to mirror --
    // so this harness kept measuring the 4 s grid used before commit 563cfc5d even after a
    // live recording's first context moved to 2 s. Sharing `LocalContextClock`
    // closes that gap; this replay is `#[ignore]`d and needs private data, so
    // it is not part of `scripts/speaker-harness.sh` and this does not touch
    // any recorded harness number.
    let mut clock = LocalContextClock::new(cadence_ms);
    let mut audio_cursor = 0usize;
    let mut final_cursor = 0usize;
    while audio_cursor < tap_pcm.len() {
        let next_cursor = (audio_cursor + samples_per_push).min(tap_pcm.len());
        tap.push(&tap_pcm[audio_cursor..next_cursor]);
        let context_end_ms = (next_cursor as i64) * 1000 / tap_rate as i64;
        while finals
            .get(final_cursor)
            .is_some_and(|final_row| final_row.end_ms <= context_end_ms)
        {
            let final_row = &finals[final_cursor];
            push_replay_final(
                &buffer,
                final_row,
                final_cursor,
                turn_tokens.as_ref(),
                vendor_epoch.as_ref(),
            );
            // A vendor reports the change at the moment it commits the final
            // that opens the new turn, so the offer goes in here — with the
            // audio clock standing exactly where the socket would have left
            // it, which is what the admission gate's lead and time-to-live
            // checks are measured against.
            submit_replay_boundary(
                &buffer,
                &mut vendor_lane,
                turn_tokens.as_ref(),
                vendor_epoch.as_ref(),
                final_cursor,
                final_row.start_ms,
            );
            final_cursor += 1;
        }
        for due_end_ms in clock.due_through(context_end_ms) {
            let queued = buffer.enqueue_local_context_at(due_end_ms);
            assert!(
                queued,
                "audio-clock context {due_end_ms}ms must enter the worker \
                 (local_first={} cadence={}ms)",
                buffer.local_first(),
                buffer.local_context_advance_ms(),
            );
            if !realtime_paced {
                assert!(
                    sender.drain(Duration::from_secs(5)),
                    "audio-clock context {due_end_ms}ms did not finish within the bounded replay window"
                );
            }
        }
        // The cadence endpoints themselves now come from the same
        // `LocalContextClock` `spawn_local_context_scheduler` drives, so this
        // replay and a live recording schedule the same contexts. What is
        // still hand-arranged here, matching
        // `embedding_worker::pump_local_context_clock_once`: every due cadence
        // endpoint is offered first, then the same clock tick wakes the
        // lower-priority boundary lane so a job whose right edge was still in
        // the future when it was admitted is dispatched once the audio reaches
        // it. Without this, every deferred boundary job expires unheard.
        if vendor_boundaries {
            let _ = buffer.pump_ready_soniox_boundaries(tap.stream_end_ms());
        }
        if realtime_paced {
            let delay_ms = if native_frame_paced {
                10
            } else {
                cadence_ms as u64
            };
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
        audio_cursor = next_cursor;
    }
    while let Some(final_row) = finals.get(final_cursor) {
        push_replay_final(
            &buffer,
            final_row,
            final_cursor,
            turn_tokens.as_ref(),
            vendor_epoch.as_ref(),
        );
        submit_replay_boundary(
            &buffer,
            &mut vendor_lane,
            turn_tokens.as_ref(),
            vendor_epoch.as_ref(),
            final_cursor,
            final_row.start_ms,
        );
        final_cursor += 1;
    }
    assert!(
        buffer.drain_embedding_pipeline(Duration::from_secs(20)),
        "captured audio-clock replay must drain every accepted context"
    );
    std::thread::sleep(Duration::from_millis(300));
    // The boundary lane is asynchronous end to end — admit, dispatch, infer,
    // plan on a second thread, commit back on the worker — and none of it is
    // covered by the embedding drain, which only waits on the normal queue.
    // Wait for the commit counter to go quiet before reading any of the
    // numbers below, otherwise a run can under-report its own work.
    if vendor_boundaries {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut last_attempts = u64::MAX;
        while Instant::now() < deadline {
            let _ = buffer.pump_ready_soniox_boundaries(tap.stream_end_ms());
            let attempts = buffer.soniox_boundary_pipeline_snapshot().commits_attempted;
            if attempts == last_attempts {
                break;
            }
            last_attempts = attempts;
            std::thread::sleep(Duration::from_millis(400));
        }
    }
    // Retire the socket epoch the way a terminal stop does, and only after the
    // lane is quiet: retirement bumps the generation, which makes any plan
    // still in flight stale on arrival.
    if let Some(epoch) = vendor_epoch.as_ref() {
        buffer.retire_soniox_boundary_epoch(epoch);
    }
    // The stop-time sequence production runs, in its order
    // (`db/mod.rs::flush_live_transcript_buffer`). Re-clustering leads: every
    // repair below it reads the acoustic timeline, so the timeline gets its own
    // last look first.
    let recluster = buffer.reconcile_local_timeline_against_final_centroids();
    if let Some((start_ms, end_ms)) = recluster.changed_extent {
        let _ = buffer.attribute_segments_to_local_speakers_in_range(start_ms, end_ms);
    }
    println!(
        "recluster: {} span(s) changed, {} row(s) lost a name that lost its evidence",
        recluster.spans_changed, recluster.rows_cleared
    );
    // LUM-0276: every cluster that owns a row gets one last chance at a name.
    // Recognition is otherwise only offered to clusters the sweep hands back.
    let late_named = buffer.recognise_unnamed_row_owners();
    if late_named > 0 {
        println!("late recognition: {late_named} cluster(s) named at stop time");
    }
    let provider_correlated = buffer.finalize_provider_correlated_fragments();
    let _ = buffer.finalize_adjacent_unattributed_fragments();
    // LUM-0285: a name the local timeline does not support at all is worse than
    // no name, because a reader cannot tell it from one that is earned.
    let withdrawn = buffer.withdraw_unsupported_names();
    if withdrawn > 0 {
        println!("withdrew {withdrawn} unsupported name(s)");
    }

    let segments = buffer.snapshot_segments();
    let distinct: HashSet<_> = segments
        .iter()
        .filter_map(|segment| segment.speaker_id.as_deref())
        .collect();
    let ui_speakers = buffer.snapshot_speakers_for_ui();
    let durable_speakers: Vec<_> = ui_speakers
        .iter()
        .filter(|speaker| speaker.match_source != "provisional")
        .collect();
    let durable_ids: HashSet<_> = durable_speakers
        .iter()
        .map(|speaker| speaker.id.as_str())
        .collect();
    let visible_unidentified = segments
        .iter()
        .filter(|segment| {
            segment
                .speaker_id
                .as_deref()
                .is_none_or(|speaker_id| !durable_ids.contains(speaker_id))
        })
        .count();
    let visible_unidentified_rate = if segments.is_empty() {
        0.0
    } else {
        visible_unidentified as f64 / segments.len() as f64
    };
    // LUM-0276: "unidentified" is two different failures wearing one number,
    // and they have opposite fixes. A row with NO owner is an attribution
    // problem — the acoustic timeline said nothing about it. A row whose owner
    // exists but is still provisional is a *naming* problem: the engine knows
    // perfectly well that these rows are one person, and cannot put a name to
    // them. Reporting the sum sent one attempt at this ticket chasing the wrong
    // half (promoting refused spans placed 9 of 9 and moved nothing, because
    // those rows already had owners).
    let unowned_rows = segments
        .iter()
        .filter(|segment| segment.speaker_id.is_none())
        .count();
    // LUM-0276 diagnostic: an unowned row is either a row the acoustic timeline
    // never covered, or one it covered and the bars refused. Those have
    // completely different fixes and the count alone cannot tell them apart.
    {
        let timeline = buffer.local_timeline_snapshot_for_test();
        let (mut uncovered, mut covered_but_refused) = (0usize, 0usize);
        for segment in segments.iter().filter(|s| s.speaker_id.is_none()) {
            let overlap: i64 = timeline
                .iter()
                .map(|(start, end, _)| {
                    (segment.end_ms.min(*end) - segment.start_ms.max(*start)).max(0)
                })
                .sum();
            if overlap == 0 {
                uncovered += 1;
            } else {
                covered_but_refused += 1;
            }
        }
        println!(
            "unowned split: {uncovered} row(s) the timeline never covered, \
             {covered_but_refused} covered but refused by the bars"
        );
        // Which bar refused them. Ambiguity and thin coverage are different
        // failures with different fixes, and the count of "refused" cannot
        // distinguish them.
        let (mut ambiguous, mut thin, mut swept, mut other) = (0, 0, 0, 0);
        for segment in segments.iter().filter(|s| s.speaker_id.is_none()) {
            match buffer.local_range_evidence_for_test(segment.start_ms, segment.end_ms) {
                crate::live_transcript_buffer::LocalRangeEvidenceKind::Ambiguous => ambiguous += 1,
                crate::live_transcript_buffer::LocalRangeEvidenceKind::None => thin += 1,
                crate::live_transcript_buffer::LocalRangeEvidenceKind::SweepContradiction => {
                    swept += 1
                }
                crate::live_transcript_buffer::LocalRangeEvidenceKind::Unique => other += 1,
            }
        }
        println!(
            "refusal reason: {ambiguous} ambiguous (two clusters), {thin} thin/absent coverage, \
             {swept} swept-across, {other} the range rule alone calls unique"
        );
        // LUM-0276: that last bucket used to read "had a unique owner the
        // writer still did not use", which claimed more than it knew. It is
        // `local_range_evidence`'s verdict, and that is NOT the rule any writer
        // applies — measured, the sweep reaches, evaluates and assigns rows
        // under exactly these conditions, so a row in this bucket is not
        // evidence of a recoverable row. Three passes were built on the older
        // wording before that was established, and every one of them was
        // redundant with `finalize_adjacent_unattributed_fragments`.
        //
        // Kept as a watched diagnostic under an honest name rather than
        // deleted: the range rule and the writers disagreeing on the same
        // timeline is a real thing to know about, it is just not a count of
        // rows anyone can go and claim.
    }
    let owned_but_unnamed_rows = visible_unidentified.saturating_sub(unowned_rows);
    let durable_document = crate::db::transcript_document::transcript_json_from_live_buffer(
        &buffer,
        "captured_live_replay",
    )
    .expect("project captured replay into durable transcript")
    .expect("captured replay transcript document");
    let diagnostics = buffer.acoustic_diagnostics();
    println!("\n### captured live local-first replay ###");
    println!(
        "unidentified split: {unowned_rows} row(s) with no owner at all, \
         {owned_but_unnamed_rows} owned by a cluster that has no name"
    );
    println!(
        "audio={:.3}s finals={} embedded={} extract_misses={} cadence={}ms threshold={match_threshold:.2} paced={realtime_paced} native_frames={native_frame_paced}",
        tap_pcm.len() as f64 / tap_rate as f64,
        finals.len(),
        diagnostics.turns_embedded,
        diagnostics.extract_misses,
        cadence_ms,
    );
    // The counters this replay exists to produce. A run reporting zero plans
    // committed has not exercised the second relabel writer, whatever else it
    // asserts — say so in the output rather than letting a green test imply
    // coverage it does not have.
    let (window_writer_relabels, boundary_writer_relabels) =
        buffer.relabel_writer_counts_for_test();
    if vendor_boundaries {
        let pipeline = buffer.soniox_boundary_pipeline_snapshot();
        println!(
            "boundary lane: offered={} admitted={} jobs_queued={} jobs_consumed={} \
             plans_completed={} commits_attempted={} plans_committed={} rows_swapped={}",
            vendor_lane.offered,
            vendor_lane.admitted,
            pipeline.queue_accepted,
            pipeline.jobs_consumed_current + pipeline.jobs_consumed_stale,
            pipeline.plans_completed,
            pipeline.commits_attempted,
            pipeline.commits_succeeded,
            pipeline.committed_row_swaps,
        );
        println!(
            "  lane detail: jobs_stale={} plans_rejected={} plans_failed={} \
             inference_empty={} inference_error={} commit_stale_retries={} commits_rejected={}",
            pipeline.jobs_consumed_stale,
            pipeline.plans_rejected,
            pipeline.plans_failed,
            pipeline.inference_empty,
            pipeline.inference_error,
            pipeline.commit_stale_retries,
            pipeline.commits_rejected,
        );
    }
    println!(
        "relabel writers: rolling local window={window_writer_relabels} \
         bounded boundary planner={boundary_writer_relabels} \
         (both stamp {}, so only these counters can tell them apart)",
        crate::live_transcript_buffer::LOCAL_FIRST_RELABEL,
    );
    // Coverage is a claim, so make it fail like one. A replay that commits no
    // plan has not entered the second writer, and every assertion below it is
    // then about the first writer alone — which is exactly the blind spot this
    // lane was added to close.
    if matches!(
        std::env::var("LUMEN_LIVE_REPLAY_ASSERT_SECOND_WRITER")
            .ok()
            .as_deref(),
        Some("1" | "true" | "TRUE")
    ) {
        assert!(
            vendor_boundaries,
            "LUMEN_LIVE_REPLAY_ASSERT_SECOND_WRITER needs \
             LUMEN_LIVE_REPLAY_VENDOR_BOUNDARIES=1"
        );
        let pipeline = buffer.soniox_boundary_pipeline_snapshot();
        assert!(
            pipeline.commits_succeeded > 0,
            "the bounded boundary planner never committed a plan, so this replay did not \
             reach the second relabel writer (offered={} admitted={} jobs={} plans={} \
             attempts={} stale_retries={} rejected={})",
            vendor_lane.offered,
            vendor_lane.admitted,
            pipeline.queue_accepted,
            pipeline.plans_completed,
            pipeline.commits_attempted,
            pipeline.commit_stale_retries,
            pipeline.commits_rejected,
        );
    }
    // LUM-0193: the number the whole argument turns on — how close each turn was
    // to the centroid that claimed it. A live path that finds fewer speakers than
    // the offline pipeline is either merging things it should not (matches barely
    // over the line) or seeing genuinely inseparable embeddings (matches well
    // over it), and only this distinguishes them.
    let trace = super::take_assignment_trace();
    if !trace.is_empty() {
        let matched: Vec<f32> = trace
            .iter()
            .filter(|t| t.matched)
            .map(|t| t.best_cosine)
            .collect();
        let created: Vec<f32> = trace
            .iter()
            .filter(|t| !t.matched && !t.refused)
            .map(|t| t.best_cosine)
            .collect();
        let refused = trace.iter().filter(|t| t.refused).count();
        let mut sorted = matched.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        println!(
            "assignment trace: {} turns — {} matched, {} originated, {} refused (padded, no match)",
            trace.len(),
            matched.len(),
            created.len(),
            refused,
        );
        if !sorted.is_empty() {
            let barely = sorted
                .iter()
                .filter(|c| **c < gates::MIN_ACOUSTIC_COSINE_FOR_MATCH + 0.10)
                .count();
            println!(
                "  matched cosines: min {:.3} p25 {:.3} median {:.3} max {:.3} — {barely} within 0.10 of the threshold",
                sorted[0],
                sorted[sorted.len() / 4],
                sorted[sorted.len() / 2],
                sorted[sorted.len() - 1],
            );
        }
        let refused_cos: Vec<f32> = trace
            .iter()
            .filter(|t| t.refused)
            .map(|t| t.best_cosine)
            .collect();
        if !refused_cos.is_empty() {
            println!(
                "  refused with best-cosine: {}  (distinct bar {:.2})",
                refused_cos
                    .iter()
                    .map(|c| format!("{c:.3}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
            );
        }
        if !created.is_empty() {
            println!(
                "  originated with best-cosine: {}",
                created
                    .iter()
                    .map(|c| format!("{c:.3}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    println!(
        "distinct transcript owners={} local hypotheses={} durable speakers={} truth={truth} provider-correlated={} visible-unidentified={}/{} ({:.1}%)",
        distinct.len(),
        ui_speakers.len(),
        durable_speakers.len(),
        provider_correlated,
        visible_unidentified,
        segments.len(),
        visible_unidentified_rate * 100.0,
    );
    // LUM-0267: score every row against the fixture's own reference, not just
    // count speakers.
    //
    // The count alone is not trustworthy, and this replay proved it: a run that
    // merged two real readers together AND minted two fragments reported the
    // right number of speakers, because the errors cancelled. miss% and conf%
    // are the numbers the offline meeting benchmark already reports and the two
    // the owner's symptoms map onto — a row with no name, and a row with
    // somebody else's name.
    //
    // Optional: without `LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS` nothing here runs, so
    // every existing caller of this replay is unchanged.
    // Carried out of the truth-scored block below so the coverage gate can
    // assert on it (LUM-0279). `None` when no truth file was supplied, which is
    // when there is nothing to score against.
    let mut covered_readers: Option<usize> = None;
    if let Ok(truth_path) = std::env::var("LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS") {
        #[derive(serde::Deserialize)]
        struct TruthSpan {
            start: f64,
            end: f64,
            speaker: String,
        }
        let spans: Vec<TruthSpan> = serde_json::from_slice(
            &std::fs::read(&truth_path).expect("read replay truth segments"),
        )
        .expect("parse replay truth segments");
        // Whose speech does this row mostly cover?
        let truth_for = |start_ms: i64, end_ms: i64| -> Option<&str> {
            let mut best: Option<(i64, &str)> = None;
            for span in &spans {
                let s = (span.start * 1000.0) as i64;
                let e = (span.end * 1000.0) as i64;
                let overlap = end_ms.min(e).saturating_sub(start_ms.max(s));
                if overlap > 0 && best.is_none_or(|(b, _)| overlap > b) {
                    best = Some((overlap, span.speaker.as_str()));
                }
            }
            best.map(|(_, speaker)| speaker)
        };
        // How many milliseconds of `[start_ms, end_ms)` one truth speaker owns.
        let truth_coverage_ms = |start_ms: i64, end_ms: i64, speaker: &str| -> i64 {
            spans
                .iter()
                .filter(|span| span.speaker == speaker)
                .map(|span| {
                    let s = (span.start * 1000.0) as i64;
                    let e = (span.end * 1000.0) as i64;
                    end_ms.min(e).saturating_sub(start_ms.max(s)).max(0)
                })
                .sum()
        };
        // A cluster stands for whichever real person it covers most. Scoring a
        // cluster id against a reader name directly would just measure that the
        // two naming schemes differ.
        let mut cluster_truth_ms: HashMap<(&str, &str), i64> = HashMap::new();
        for segment in &segments {
            let (Some(cluster), Some(truth_speaker)) = (
                segment.speaker_id.as_deref(),
                truth_for(segment.start_ms, segment.end_ms),
            ) else {
                continue;
            };
            *cluster_truth_ms
                .entry((cluster, truth_speaker))
                .or_default() += segment.end_ms.saturating_sub(segment.start_ms);
        }
        let mut dominant: HashMap<&str, &str> = HashMap::new();
        for ((cluster, truth_speaker), ms) in &cluster_truth_ms {
            let better = dominant
                .get(cluster)
                .and_then(|current| cluster_truth_ms.get(&(*cluster, *current)))
                .is_none_or(|best| ms > best);
            if better {
                dominant.insert(cluster, truth_speaker);
            }
        }
        let (mut correct, mut wrong, mut unnamed, mut unscorable) = (0usize, 0, 0, 0);
        // Row length next to the verdict, because "which rows" is the question
        // that decides where to look next. A wrong row that is two seconds long
        // is a different defect from a wrong row that is six hundred
        // milliseconds.
        let mut wrong_ms: Vec<i64> = Vec::new();
        let mut correct_ms: Vec<i64> = Vec::new();
        let mut unnamed_ms: Vec<i64> = Vec::new();
        for segment in &segments {
            let len = segment.end_ms.saturating_sub(segment.start_ms);
            let Some(truth_speaker) = truth_for(segment.start_ms, segment.end_ms) else {
                unscorable += 1;
                continue;
            };
            match segment.speaker_id.as_deref() {
                None => {
                    unnamed += 1;
                    unnamed_ms.push(len);
                }
                Some(cluster) => {
                    if dominant.get(cluster) == Some(&truth_speaker) {
                        correct += 1;
                        correct_ms.push(len);
                    } else {
                        wrong += 1;
                        wrong_ms.push(len);
                    }
                }
            }
        }
        let median = |v: &mut Vec<i64>| -> i64 {
            if v.is_empty() {
                return 0;
            }
            v.sort_unstable();
            v[v.len() / 2]
        };
        let scored = correct + wrong + unnamed;
        let pct = |n: usize| {
            if scored == 0 {
                0.0
            } else {
                n as f64 * 100.0 / scored as f64
            }
        };
        // Distinct readers actually covered, which is the count a merge cannot
        // hide: two readers folded into one cluster show up here as one.
        let covered: HashSet<&str> = dominant.values().copied().collect();
        covered_readers = Some(covered.len());
        println!(
            "live row truth: rows={scored} correct={correct} ({:.1}%) wrong={wrong} ({:.1}%) \
             unnamed={unnamed} ({:.1}%) unscorable={unscorable} distinct-readers-covered={}/{truth}",
            pct(correct),
            pct(wrong),
            pct(unnamed),
            covered.len(),
        );
        // LUM-0279. Measured beside the export fold that defines it, so this
        // number cannot drift from the line rule it explains: each mid-sentence
        // owner change forces exactly one break in the readable projection.
        println!(
            "  mid-sentence owner changes: {}",
            crate::export::mid_sentence_owner_changes(&segments)
        );
        println!(
            "  median row length: correct={}ms wrong={}ms unnamed={}ms",
            median(&mut correct_ms),
            median(&mut wrong_ms),
            median(&mut unnamed_ms),
        );
        // Which writer put the wrong name there. Every row carries the reason
        // it was last stamped with, and that names the code path to look at
        // instead of guessing between the three that can write one.
        let mut wrong_reasons: std::collections::BTreeMap<&str, usize> =
            std::collections::BTreeMap::new();
        let mut correct_reasons: std::collections::BTreeMap<&str, usize> =
            std::collections::BTreeMap::new();
        for segment in &segments {
            let Some(truth_speaker) = truth_for(segment.start_ms, segment.end_ms) else {
                continue;
            };
            let Some(cluster) = segment.speaker_id.as_deref() else {
                continue;
            };
            let reason = segment.speaker_update_reason.as_deref().unwrap_or("(none)");
            if dominant.get(cluster) == Some(&truth_speaker) {
                *correct_reasons.entry(reason).or_default() += 1;
            } else {
                *wrong_reasons.entry(reason).or_default() += 1;
            }
        }
        // Is a wrong row taking the PREVIOUS speaker's name, the NEXT one's, or
        // somebody who is not adjacent at all? Attribution lag, a boundary
        // overshoot and a plain mismatch look identical in a total and need
        // different fixes.
        let mut took_previous = 0usize;
        let mut took_next = 0usize;
        let mut took_unrelated = 0usize;
        let ordered: Vec<_> = segments.iter().collect();
        for (index, segment) in ordered.iter().enumerate() {
            let (Some(truth_speaker), Some(cluster)) = (
                truth_for(segment.start_ms, segment.end_ms),
                segment.speaker_id.as_deref(),
            ) else {
                continue;
            };
            let Some(assigned) = dominant.get(cluster) else {
                continue;
            };
            if *assigned == truth_speaker {
                continue;
            }
            let neighbour_truth = |offset: isize| -> Option<&str> {
                let position = index as isize + offset;
                let row = ordered.get(usize::try_from(position).ok()?)?;
                truth_for(row.start_ms, row.end_ms)
            };
            if neighbour_truth(-1) == Some(*assigned) {
                took_previous += 1;
            } else if neighbour_truth(1) == Some(*assigned) {
                took_next += 1;
            } else {
                took_unrelated += 1;
            }
        }
        println!(
            "  wrong rows took: previous speaker={took_previous} next={took_next} \
             unrelated={took_unrelated}"
        );
        // How much of each wrong row is actually its own truth speaker's.
        //
        // A row is scored against ONE dominant truth speaker, which is only
        // fair when the row is mostly one person. A vendor final that spans a
        // turn boundary carries two people's words in one row, and no
        // attribution can be right about it: naming either speaker is half
        // wrong, and the defect is that the row exists at all. Those need
        // splitting the row, not choosing better — a different fix in a
        // different place — so the split is reported rather than left inside a
        // single "wrong" total where it looks like more of the same.
        let mut mixed_truth_rows = 0usize;
        let mut single_truth_rows = 0usize;
        for segment in &segments {
            let (Some(cluster), Some(truth_speaker)) = (
                segment.speaker_id.as_deref(),
                truth_for(segment.start_ms, segment.end_ms),
            ) else {
                continue;
            };
            if dominant.get(cluster) == Some(&truth_speaker) {
                continue;
            }
            let row_ms = segment.end_ms.saturating_sub(segment.start_ms);
            let own_ms = truth_coverage_ms(segment.start_ms, segment.end_ms, truth_speaker);
            // The same bar the attribution path applies to itself: at or above
            // half the row is one person's row, below it is a shared one.
            if row_ms > 0 && own_ms.saturating_mul(2) < row_ms {
                mixed_truth_rows += 1;
            } else {
                single_truth_rows += 1;
            }
        }
        println!(
            "  wrong rows that are one person's: {single_truth_rows}  \
             rows shared by two speakers (unattributable as one row): {mixed_truth_rows}"
        );
        // `LUMEN_LIVE_REPLAY_TRACE_WRONG=1` prints each wrong row beside the
        // acoustic spans underneath it. A percentage says how much is wrong;
        // this says what is wrong, which is the difference between guessing at
        // a fix and choosing one. Off by default — it is per-row output on a
        // gate that otherwise prints six lines.
        if std::env::var("LUMEN_LIVE_REPLAY_TRACE_WRONG").is_ok() {
            let timeline = buffer.local_timeline_snapshot_for_test();
            println!("  --- wrong rows in detail ---");
            for segment in &segments {
                let (Some(truth_speaker), Some(cluster)) = (
                    truth_for(segment.start_ms, segment.end_ms),
                    segment.speaker_id.as_deref(),
                ) else {
                    continue;
                };
                let Some(assigned) = dominant.get(cluster) else {
                    continue;
                };
                if *assigned == truth_speaker {
                    continue;
                }
                let spans: Vec<String> = timeline
                    .iter()
                    .filter(|(start, end, _)| *start < segment.end_ms && *end > segment.start_ms)
                    .map(|(start, end, id)| {
                        let overlap = segment.end_ms.min(*end) - segment.start_ms.max(*start);
                        let reader = dominant.get(id.as_str()).copied().unwrap_or("?");
                        format!("{start}..{end} {id}({reader}) +{overlap}ms")
                    })
                    .collect();
                println!(
                    "  row {}..{} ({}ms) truth={truth_speaker} got={cluster}({assigned}) \
                     reason={} spans=[{}]",
                    segment.start_ms,
                    segment.end_ms,
                    segment.end_ms - segment.start_ms,
                    segment.speaker_update_reason.as_deref().unwrap_or("(none)"),
                    spans.join(", ")
                );
            }
        }
        println!("  wrong rows by writer:   {wrong_reasons:?}");
        println!("  correct rows by writer: {correct_reasons:?}");
        if let Ok(max_wrong) = std::env::var("LUMEN_LIVE_REPLAY_MAX_WRONG_PCT") {
            let bar: f64 = max_wrong
                .trim()
                .parse()
                .expect("MAX_WRONG_PCT must be a number");
            assert!(
                pct(wrong) <= bar,
                "live rows carrying somebody else's name: {:.1}% (ceiling {bar:.1}%)",
                pct(wrong)
            );
        }
        if let Ok(max_unnamed) = std::env::var("LUMEN_LIVE_REPLAY_MAX_UNNAMED_PCT") {
            let bar: f64 = max_unnamed
                .trim()
                .parse()
                .expect("MAX_UNNAMED_PCT must be a number");
            assert!(
                pct(unnamed) <= bar,
                "live rows left without a name: {:.1}% (ceiling {bar:.1}%)",
                pct(unnamed)
            );
        }
    }
    if !enrolled_library.is_empty() {
        // Names are the reported symptom, so when the library is loaded, say
        // for every cluster how close it came and to whom. A run where nothing
        // is named and nothing is close is a different problem from one where
        // everything is close and the gate refused.
        println!("library recognition, per cluster:");
        for speaker in &ui_speakers {
            let Some((centroid, observations)) = buffer.embedding_for_speaker(&speaker.id) else {
                println!("  {:?}: no centroid", speaker.label);
                continue;
            };
            let mut scored: Vec<(f32, &str)> = enrolled_library
                .iter()
                .map(|(id, profile)| (gates::cosine_similarity(&centroid, profile), id.as_str()))
                .collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            let (best, best_id) = scored[0];
            let runner_up = scored.get(1).map(|(c, _)| *c).unwrap_or(f32::NAN);
            println!(
                "  {:?}: obs={observations} best={best_id} cos={best:.3} runner_up={runner_up:.3} \
                 named={:?} match_source={} (match floor {:.2}, single-obs floor {:.2})",
                speaker.label,
                speaker.name,
                speaker.match_source,
                gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
                gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH,
            );
        }
    }
    for speaker in &ui_speakers {
        let owned: Vec<_> = segments
            .iter()
            .filter(|segment| segment.speaker_id.as_deref() == Some(speaker.id.as_str()))
            .collect();
        let duration_ms: i64 = owned
            .iter()
            .map(|segment| segment.end_ms.saturating_sub(segment.start_ms))
            .sum();
        let first_ms = owned.iter().map(|segment| segment.start_ms).min();
        let last_ms = owned.iter().map(|segment| segment.end_ms).max();
        let reasons: HashSet<_> = owned
            .iter()
            .filter_map(|segment| segment.speaker_update_reason.as_deref())
            .collect();
        let observations = buffer
            .embedding_for_speaker(&speaker.id)
            .map(|(_, count)| count)
            .unwrap_or(0);
        println!(
            "  {} {:?}: rows={} duration={:.2}s range={first_ms:?}..{last_ms:?} observations={observations} reasons={reasons:?}",
            speaker.id,
            speaker.label,
            owned.len(),
            duration_ms as f64 / 1000.0,
        );
    }
    let embeddings: HashMap<_, _> = ui_speakers
        .iter()
        .filter_map(|speaker| {
            buffer
                .embedding_for_speaker(&speaker.id)
                .map(|(embedding, count)| (speaker.label.clone(), (embedding, count)))
        })
        .collect();
    let labels: Vec<_> = embeddings.keys().collect();
    for (i, left) in labels.iter().enumerate() {
        for right in labels.iter().skip(i + 1) {
            let cosine = gates::cosine_similarity(&embeddings[*left].0, &embeddings[*right].0);
            println!("  cosine({left},{right})={cosine:.3}");
        }
    }
    // `LUMEN_LIVE_REPLAY_MAX_SPURIOUS` relaxes the exact-count assertion into a
    // ceiling (LUM-0267). Default 0, so every existing caller keeps the strict
    // behaviour and nothing silently loosens.
    //
    // It exists because this replay became runnable on a synthetic fixture, and
    // the first thing it measured is a real gap: the meeting-shaped fixture
    // scores exactly 4 clusters through the OFFLINE pipeline and 5 through the
    // LIVE one. Gating that leg at the ideal would make the harness permanently
    // red and tell nobody anything new; gating it at the measured baseline
    // stops the number getting worse while the gap is worked. The baseline is
    // recorded on the leg that sets this, not here.
    let max_spurious: usize = std::env::var("LUMEN_LIVE_REPLAY_MAX_SPURIOUS")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0);
    // LUM-0279 criterion 3. `durable_speakers` is a CLUSTER count: it stays at
    // four when two readers fold into one cluster and something else splits, so
    // it cannot see a participant being eroded. `covered` is the count a merge
    // cannot hide, and until now it was printed and never asserted. Env-gated
    // so a leg opts in only where its baseline is recorded.
    if let Some(min_covered) = std::env::var("LUMEN_LIVE_REPLAY_MIN_COVERED")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
    {
        let covered = covered_readers.expect(
            "LUMEN_LIVE_REPLAY_MIN_COVERED needs LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS: \
             without truth there is nothing to count coverage against",
        );
        assert!(
            covered >= min_covered,
            "distinct readers covered {covered} < required {min_covered}: a participant \
             was dissolved into somebody else. The cluster count alone cannot see this \
             — it stays at truth when two readers fold together and something else \
             splits — which is why it is asserted separately."
        );
    }
    let spurious = durable_speakers.len().saturating_sub(truth);
    assert!(
        durable_speakers.len() >= truth,
        "captured {truth}-speaker session UNDER-detected: transcript owners={} local \
         hypotheses={} durable speakers={} — a missing person is never tolerated, \
         whatever LUMEN_LIVE_REPLAY_MAX_SPURIOUS allows above",
        distinct.len(),
        ui_speakers.len(),
        durable_speakers.len(),
    );
    assert!(
        spurious <= max_spurious,
        "captured {truth}-speaker session over-detected by {spurious} (ceiling \
         {max_spurious}): transcript owners={} local hypotheses={} durable speakers={}",
        distinct.len(),
        ui_speakers.len(),
        durable_speakers.len(),
    );
    let durable_projected = durable_document
        .speakers
        .iter()
        .filter(|speaker| speaker.match_source != "provisional")
        .count();
    assert_eq!(
        durable_projected,
        durable_speakers.len(),
        "the durable transcript projection must expose exactly the speakers the \
         live buffer holds — a projection that drops or invents one is a bug in \
         the projection, independent of how many the session detected"
    );
    assert!(
        durable_document.segments.iter().all(|segment| {
            segment.speaker_id.as_ref().is_none_or(|speaker_id| {
                durable_document
                    .speakers
                    .iter()
                    .any(|speaker| &speaker.id == speaker_id)
            })
        }),
        "every durable speaker reference must retain its speaker projection"
    );
    if let Some(max_rate) = std::env::var("LUMEN_LIVE_REPLAY_MAX_VISIBLE_UNKNOWN_RATE")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
    {
        assert!(
            visible_unidentified_rate <= max_rate,
            "visible-unidentified rate {:.1}% exceeds the {:.1}% gate ({visible_unidentified}/{})",
            visible_unidentified_rate * 100.0,
            max_rate * 100.0,
            segments.len(),
        );
    }
}

/// One row from an already-captured vendor session's row-snapshot family —
/// the same file the desktop TypeScript scorers read
/// (`.qa-fixtures/live-sequence/<vendor>-meeting-rows.json`). Only the fields
/// the U0 replay design (checkpoint 2026-08-12) carries through unchanged are
/// parsed here; `speaker_id` and every other attribution field on the source
/// capture is read by nothing below, because production's OWN engine
/// re-decides attribution during the replay rather than inheriting the
/// capture's.
#[derive(serde::Deserialize, Clone)]
struct SourceCaptureRow {
    id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    confidence: Option<f64>,
}

/// A vendor final recovered from an already-captured session by diffing
/// consecutive row-snapshot frames: the frame a row's `id` first appears in
/// is the moment the vendor committed it. Verified against the committed
/// captures before this replay was built: across 264 rows / 501 frames /
/// 65 412 sightings on the speechmatics capture, `text`, `start_ms`,
/// `end_ms`, `language`, `confidence` and `created_at` never change after a
/// row's first sighting, and no row ever leaves the frame set once it has
/// entered it — so "first frame a row is seen in" is a lossless recovery of
/// the vendor's own commit order, not an approximation of it.
struct RecoveredFinal {
    arrival_frame: usize,
    row: SourceCaptureRow,
}

/// Recover each row's arrival order from a captured `<vendor>-meeting-
/// rows.json`'s frame-by-frame snapshots. See [`RecoveredFinal`] for why this
/// is lossless rather than an approximation.
fn recover_finals_by_arrival(frames: &[Vec<SourceCaptureRow>]) -> Vec<RecoveredFinal> {
    let mut first_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut finals = Vec::new();
    for (frame_index, frame) in frames.iter().enumerate() {
        for row in frame {
            if !first_seen.insert(row.id.clone()) {
                continue;
            }
            finals.push(RecoveredFinal {
                arrival_frame: frame_index,
                row: row.clone(),
            });
        }
    }
    finals.sort_by_key(|recovered| (recovered.arrival_frame, recovered.row.start_ms));
    finals
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn write_capture_json<T: serde::Serialize>(path: &Path, value: &T) {
    let bytes = serde_json::to_vec(value).expect("serialize capture artifact");
    std::fs::write(path, &bytes).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

/// Feed one recovered final into the buffer with **no** vendor label.
///
/// The source capture never persisted the vendor's own diarization tag (only
/// Lumen's post-hoc resolved `speaker_id`, which this replay deliberately never
/// reads — see [`SourceCaptureRow`]), so the engine must be given no
/// vendor-correlation crutch.
///
/// This passed a session-unique `provider-{cursor}` label until 2026-08-19, on
/// the reasoning that a distinct label per final hands the engine nothing. It
/// does the opposite. A label that *changes at every final* is the strongest
/// available assertion that the floor changed hands every time, so the turn
/// ledger refused to continue a turn at every boundary and every final became
/// its own row: 264 segments across 264 turn_keys on speechmatics, a
/// 17.7-second continuous turn rendered as 48 rows of a word or two.
///
/// `None` is the neutral input the old comment was reaching for, and it is what
/// `captured_live_local_first_replay` above already does. With it the same
/// captures replay as 44 / 21 / 28 rows across the three vendors — 9 to 18
/// words each, which is what a transcript looks like.
///
/// This does **not** move the row-truth scorers: they count speaker headers,
/// which depend on attribution rather than membership. It matters because any
/// test that does read membership was, until now, reading a structure this
/// function invented.
/// Frames between mid-session repair passes in the replay, matching the
/// recording heartbeat's 10 s branch at the capture's 240 ms frame cadence.
const HEARTBEAT_REPAIR_FRAMES: usize = 42;

fn push_recovered_final(
    buffer: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    cursor: usize,
    recovered: &RecoveredFinal,
) {
    let _ = cursor;
    buffer.push_final_segment(
        recovered.row.start_ms,
        recovered.row.end_ms,
        recovered.row.text.clone(),
        recovered.row.language.clone(),
        recovered.row.confidence,
        None,
    );
}

/// U0 (checkpoint 2026-08-12): replay a vendor session ALREADY PAID FOR
/// against TODAY's production `LiveTranscriptBuffer` + `SpeakerEngine`, and
/// re-emit the row / speaker-frame / speaker-roster family the desktop
/// TypeScript scorers read (`captionRowStability.test.ts`,
/// `meetingRowTruth.test.ts`, `meetingCaptionQuality.test.ts`).
///
/// ## Why replay, not resynthesize
///
/// The AMI corpus carries ground-truth "who spoke when" (RTTM). Synthesising
/// finals from it was considered and rejected (explorer finding §4, this
/// run): a final built on a truth boundary arrives on a boundary the engine
/// did not have to infer, which is the exact thing under test — clustering
/// scores 1.000 given ideal segments and 0.769 given real ones in this run's
/// own measurements. A fixture built that way could go green with no product
/// improvement, and it would stop being a per-vendor test. So the vendor's
/// OWN commit cadence — its real fragmentation, its real timing, its real
/// per-vendor batching — has to survive into the replay unchanged, and only
/// the identity decision may move.
///
/// ## What is carried through unchanged, and what is re-decided
///
/// From the source capture: `start_ms`, `end_ms`, `text`, `language`,
/// `confidence`, and the frame-by-frame arrival order (see
/// [`recover_finals_by_arrival`]). Discarded on purpose: every attribution
/// field the source capture carries (`speaker_id`, `speaker_updated_at`,
/// `speaker_update_reason`) and the roster it shipped with — those are
/// exactly what this replay asks TODAY's engine to decide again, through the
/// same `push_final_segment` → local-first acoustic pipeline the real app
/// uses (see [`push_recovered_final`]).
///
/// ## Cadence
///
/// Snapshots are taken on a fixed 240 ms grid (`CAPTURE_FRAME_MS`, cited in
/// `meetingCaptionQuality.test.ts` as the real writer's constant —
/// `live_vendor_session.rs`'s `RATE/50` tick times every 12th chunk) over the
/// registered 120 000 ms AMI slice, for the same 501-frame shape every
/// committed capture has. The acoustic engine itself still only advances on
/// its OWN cadence (`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`, 4 s) — the 240 ms grid
/// only decides when a snapshot is taken, exactly as production separates
/// "how often the row list is captured" from "how often the acoustic engine
/// reconsiders it". The final frame additionally runs the same finalize-on-
/// stop sequence `captured_live_local_first_replay` above uses (full drain,
/// provider-correlated + adjacent-unattributed finalization), matching the
/// "meeting has ended" state the last frame of every committed capture
/// already represents.
///
/// ## What this does not do
///
/// It does not score anything — no DER, no word-truth recall; that is the
/// TypeScript scorers' job on whatever this writes. It writes nothing under
/// `.qa-fixtures/` by default — the caller names
/// `LUMEN_MEETING_CAPTURE_OUT_DIR` — so it cannot silently clobber a paid
/// capture another suite still depends on.
///
/// ```text
/// LUMEN_MEETING_CAPTURE_VENDOR=speechmatics \
/// LUMEN_MEETING_CAPTURE_SOURCE_ROWS=/path/to/speechmatics-meeting-rows.json \
/// LUMEN_MEETING_CAPTURE_OUT_DIR=/tmp/regenerated \
///   cargo test -p lumen --bin lumen \
///   speaker_engine::der_eval::meeting_evidence_capture_replay \
///   -- --ignored --nocapture
/// ```
#[test]
#[ignore = "meeting evidence capture replay — needs an already-captured vendor rows file, the \
            registered AMI slice, and on-disk ONNX models; run with --ignored"]
fn meeting_evidence_capture_replay() {
    use crate::live_transcript_buffer::{LiveTranscriptBuffer, DEFAULT_LOCAL_CONTEXT_ADVANCE_MS};
    use crate::speaker_engine::embedding_worker::spawn_embedding_worker;
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::sync::Arc;
    use std::time::Duration;

    let vendor = std::env::var("LUMEN_MEETING_CAPTURE_VENDOR")
        .expect("LUMEN_MEETING_CAPTURE_VENDOR is required (speechmatics|soniox|elevenlabs)");
    let source_path = PathBuf::from(std::env::var("LUMEN_MEETING_CAPTURE_SOURCE_ROWS").expect(
        "LUMEN_MEETING_CAPTURE_SOURCE_ROWS is required: path to an already-captured \
         <vendor>-meeting-rows.json to replay",
    ));
    let out_dir = PathBuf::from(
        std::env::var("LUMEN_MEETING_CAPTURE_OUT_DIR")
            .expect("LUMEN_MEETING_CAPTURE_OUT_DIR is required"),
    );
    std::fs::create_dir_all(&out_dir)
        .unwrap_or_else(|e| panic!("create {}: {e}", out_dir.display()));

    // Fail loudly rather than silently degrade: without these, the worker
    // falls back to whole-turn embedding and this replay would measure a
    // different, weaker pipeline than production ships.
    let seg_model = segmentation::segmentation_model_path().expect("no home dir for model path");
    assert!(
        seg_model.is_file(),
        "segmentation model missing at {} — run the desktop app once so it downloads, then retry",
        seg_model.display()
    );
    let emb_model = embedder::embedding_model_path().expect("no home dir for model path");
    assert!(
        emb_model.is_file(),
        "embedding model missing at {} — run the desktop app once so it downloads, then retry",
        emb_model.display()
    );

    // --- Acoustic side: the same registered public 120 s AMI slice every
    // paid vendor capture in this repository was scored against. ---
    let wav_path = std::env::temp_dir()
        .join("lumen-speaker-harness")
        .join("ami-es2004a-720-840.wav");
    assert!(
        wav_path.is_file(),
        "the registered AMI meeting slice is missing at {} — run `bash scripts/speaker-harness.sh \
         ami` once to build it. This replay deliberately refuses to substitute a different \
         recording.",
        wav_path.display()
    );
    let (pcm16, native_rate, channels) =
        read_wav_pcm16_tolerant(&wav_path).expect("read AMI fixture PCM");
    assert_eq!(
        native_rate, 16_000,
        "registered AMI fixture sample rate changed"
    );
    assert_eq!(channels, 1, "registered AMI fixture channel count changed");
    assert_eq!(
        pcm16.len(),
        1_920_000,
        "registered AMI fixture sample count changed"
    );
    let mut pcm_bytes = Vec::with_capacity(pcm16.len() * 2);
    for sample in &pcm16 {
        pcm_bytes.extend_from_slice(&sample.to_le_bytes());
    }
    assert_eq!(
        sha256_hex(&pcm_bytes),
        "e7bdcba69cb93fda0af8cbe38bdcb5738472efc3dd244837b5cf5e9affd881a3",
        "registered AMI fixture content changed; refusing to score against an unattested recording"
    );

    // --- Vendor side: the finals already paid for. ---
    let source_bytes = std::fs::read(&source_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", source_path.display()));
    let source_frames: Vec<Vec<SourceCaptureRow>> = serde_json::from_slice(&source_bytes)
        .unwrap_or_else(|e| {
            panic!(
                "parse {} as an array of row-snapshot frames: {e}",
                source_path.display()
            )
        });
    assert!(
        !source_frames.is_empty(),
        "{} holds no frames to replay",
        source_path.display()
    );
    let finals = recover_finals_by_arrival(&source_frames);
    assert!(
        !finals.is_empty(),
        "{} holds frames but no row ever appears in them",
        source_path.display()
    );
    const TOTAL_AUDIO_MS: i64 = 120_000;
    assert!(
        finals
            .iter()
            .all(|recovered| recovered.row.end_ms <= TOTAL_AUDIO_MS),
        "a recovered final ends past the registered {TOTAL_AUDIO_MS}ms AMI slice — {} is not a \
         capture of the registered fixture",
        source_path.display()
    );
    println!(
        "[{vendor}] recovered {} already-captured finals from {} frames of {}",
        finals.len(),
        source_frames.len(),
        source_path.display()
    );

    // --- Replay through TODAY's production pipeline. ---
    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        format!("{vendor}-meeting-replay"),
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    buffer.set_local_first(true);
    buffer.activate_audio_clock_contexts();
    let tap = Arc::new(TurnAudioTap::new(16_000, 180));
    buffer.attach_turn_tap(Arc::clone(&tap));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender.clone());

    const CAPTURE_FRAME_MS: i64 = 240; // meetingCaptionQuality.test.ts's cited writer cadence
    let frame_count = (TOTAL_AUDIO_MS / CAPTURE_FRAME_MS) as usize + 1; // 501, matching every committed capture

    let mut rows_out: Vec<Vec<crate::db::TranscriptSegmentRow>> = Vec::with_capacity(frame_count);
    let mut speaker_frames_out: Vec<Vec<crate::db::SpeakerRow>> = Vec::with_capacity(frame_count);
    let mut audio_cursor = 0usize;
    let mut final_cursor = 0usize;
    let mut next_context_end_ms = DEFAULT_LOCAL_CONTEXT_ADVANCE_MS;

    for frame_index in 0..frame_count {
        let target_ms = (frame_index as i64) * CAPTURE_FRAME_MS;
        let last_frame = frame_index + 1 == frame_count;
        let target_samples = if last_frame {
            pcm16.len()
        } else {
            ((target_ms as usize) * 16_000 / 1000).min(pcm16.len())
        };
        if target_samples > audio_cursor {
            tap.push(&pcm16[audio_cursor..target_samples]);
            audio_cursor = target_samples;
        }
        while final_cursor < finals.len() && finals[final_cursor].arrival_frame <= frame_index {
            push_recovered_final(&buffer, final_cursor, &finals[final_cursor]);
            final_cursor += 1;
        }
        while next_context_end_ms <= target_ms {
            if buffer.enqueue_local_context_at(next_context_end_ms) {
                assert!(
                    sender.drain(Duration::from_secs(5)),
                    "audio-clock context {next_context_end_ms}ms did not finish within the \
                     bounded replay window"
                );
            }
            next_context_end_ms =
                next_context_end_ms.saturating_add(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
        }

        if last_frame {
            // Same "meeting stop" sequence `captured_live_local_first_replay`
            // runs above: whatever the arrival diff placed past this point
            // (should be nothing, per the assertion above, but not assumed)
            // is still pushed rather than silently dropped, then the
            // pipeline is fully settled before the closing snapshot —
            // matching what the last frame of every committed capture
            // already represents.
            while final_cursor < finals.len() {
                push_recovered_final(&buffer, final_cursor, &finals[final_cursor]);
                final_cursor += 1;
            }
            assert!(
                buffer.drain_embedding_pipeline(Duration::from_secs(20)),
                "closing drain must finish before the meeting-stop snapshot"
            );
            std::thread::sleep(Duration::from_millis(300));
            let _ = buffer.finalize_provider_correlated_fragments();
            let _ = buffer.finalize_adjacent_unattributed_fragments();
        } else if frame_index % HEARTBEAT_REPAIR_FRAMES == HEARTBEAT_REPAIR_FRAMES - 1 {
            // Production runs this repair on the recording heartbeat's 10 s
            // branch (`ipc/recording.rs`), not only at stop. A replay that
            // only ran it at stop stopped modelling the app the moment that
            // landed, and it is the frame-by-frame snapshots — not the closing
            // one — that the dwell scorers read. Without this, every row the
            // repair can name reads `Unknown speaker` for the whole replay and
            // resolves in the final frame, which is the defect the heartbeat
            // change exists to remove.
            let _ = buffer.finalize_adjacent_unattributed_fragments();
        }

        rows_out.push(buffer.snapshot_segments());
        speaker_frames_out.push(buffer.snapshot_speakers_for_ui());
    }

    assert_eq!(
        rows_out.len(),
        frame_count,
        "row frame count must match the AMI-slice grid"
    );
    assert_eq!(
        speaker_frames_out.len(),
        frame_count,
        "speaker-frame count must match the AMI-slice grid"
    );
    let speakers_out = speaker_frames_out.last().cloned().unwrap_or_default();

    let rows_path = out_dir.join(format!("{vendor}-meeting-rows.json"));
    let speaker_frames_path = out_dir.join(format!("{vendor}-meeting-speaker-frames.json"));
    let speakers_path = out_dir.join(format!("{vendor}-meeting-speakers.json"));
    write_capture_json(&rows_path, &rows_out);
    write_capture_json(&speaker_frames_path, &speaker_frames_out);
    write_capture_json(&speakers_path, &speakers_out);

    println!(
        "[{vendor}] wrote {} row frames, {} speaker-roster frames, {} final speaker(s) to {}",
        rows_out.len(),
        speaker_frames_out.len(),
        speakers_out.len(),
        out_dir.display()
    );
    for speaker in &speakers_out {
        println!(
            "  {} label={:?} match_source={}",
            speaker.id, speaker.label, speaker.match_source
        );
    }
}

/// Cross-vendor identity heal (LUM-0089, the owner's #1 bug) on the headless
/// harness: the SAME voice (jfk) speaks three turns, but the "vendor" labels the
/// third turn DIFFERENTLY (S1, S1, then X9) — exactly what a second vendor, or a
/// vendor relabel mid-session, produces. The acoustic engine MUST heal them to
/// ONE identity (LUM-0070 consolidation) regardless of the label churn. If this
/// passes, cross-vendor identity is correct at the engine level and LUM-0089 is
/// confirmed transport-only (relay clock desync starving the engine); if it
/// fails, it is a real engine defect.
#[test]
#[ignore = "headless cross-vendor identity scenario — needs the ONNX models; run with --ignored"]
fn headless_cross_vendor_relabel_heals() {
    let emb_model = embedder::embedding_model_path().expect("model path");
    if !emb_model.is_file() {
        eprintln!("skip: embedding model not present");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let a = load_16k(&root.join("spikes/whisper_rs_metal/jfk.wav")).expect("jfk");
    let to_i16 = |s: f32| (s.clamp(-1.0, 1.0) * 32_767.0) as i16;
    let n = (10.5 * 16_000.0) as usize;
    let n = n.min(a.len());
    let pcm16: Vec<i16> = a[..n].iter().copied().map(to_i16).collect();

    // Three turns of the SAME voice: two under S1 (→ authority), then ONE under
    // X9. With the confident single-observation heal (LUM-0089/0091) the X9 turn
    // must fold into the existing identity on its FIRST turn — no ~1-turn
    // "briefly a separate speaker" lag. (Before that fix, X9 at 1 obs stayed a
    // separate identity here.)
    let segs = run_headless_session(
        &pcm16,
        &[
            (0, 3_500, "t1", "S1"),
            (3_500, 7_000, "t2", "S1"),
            (7_000, 10_500, "t3", "X9"),
        ],
    );
    let sp = |t: &str| {
        segs.iter()
            .find(|s| s.text == t)
            .and_then(|s| s.speaker_id.clone())
    };
    let (s1, s2, s3) = (sp("t1"), sp("t2"), sp("t3"));
    println!("\n### cross-vendor relabel ###");
    println!("t1(S1)={s1:?}\nt2(S1)={s2:?}\nt3(X9, same voice, 1 obs)={s3:?}");
    assert_eq!(s1, s2, "same label + same voice → one identity");
    assert!(s1.is_some(), "the voice must be attributed");
    assert_eq!(
        s1, s3,
        "a DIFFERENT vendor label for the SAME voice must heal to ONE identity on the FIRST \
         turn (LUM-0089/0091 confident single-obs heal); got S1-cluster={s1:?} vs X9-cluster={s3:?}"
    );
    println!("PASS: one voice under two vendor labels heals to a single identity (first turn).\n");
}

/// Turn-boundary mislabel fork (LUM-0091, owner report #3) on the headless harness:
/// a NEW speaker (B) starts talking but the vendor mislabels B's turns as the
/// PREVIOUS speaker's label (S1) at the boundary. The acoustic engine must fork B
/// out of S1 into its own identity despite the shared label — otherwise B's words
/// stay attributed to A ("speaker 2 named under speaker 1"). Reports how many of
/// B's turns it took to fork (the mislabel window), and asserts B ends distinct.
#[test]
#[ignore = "headless turn-boundary scenario — needs the ONNX models; run with --ignored"]
fn headless_turn_boundary_mislabel_forks() {
    let emb_model = embedder::embedding_model_path().expect("model path");
    if !emb_model.is_file() {
        eprintln!("skip: embedding model not present");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let a = load_16k(&root.join("spikes/whisper_rs_metal/jfk.wav")).expect("jfk = speaker A");
    let other =
        load_16k(&root.join(".qa-fixtures/audio/1781120571.clip.wav")).expect("qa = speaker B src");
    let to_i16 = |s: f32| (s.clamp(-1.0, 1.0) * 32_767.0) as i16;
    // A: 0..6s (jfk). B: a distinct voice, 6..12s.
    let a_len = (6.0 * 16_000.0) as usize;
    let a_len = a_len.min(a.len());
    let b_beg = (20.0 * 16_000.0) as usize;
    let b_end = ((26.0 * 16_000.0) as usize).min(other.len());
    let mut pcm16: Vec<i16> = a[..a_len].iter().copied().map(to_i16).collect();
    pcm16.extend(other[b_beg..b_end].iter().copied().map(to_i16));

    let a_ms = (a_len as i64) * 1000 / 16_000;
    let total = (pcm16.len() as i64) * 1000 / 16_000;
    let b_ms = total - a_ms;
    // A speaks twice (→ authority under S1); then B speaks THREE turns but the
    // vendor keeps labelling them S1 (the mislabel).
    let segs = run_headless_session(
        &pcm16,
        &[
            (0, a_ms / 2, "a1", "S1"),
            (a_ms / 2, a_ms, "a2", "S1"),
            (a_ms, a_ms + b_ms / 3, "b1", "S1"),
            (a_ms + b_ms / 3, a_ms + 2 * b_ms / 3, "b2", "S1"),
            (a_ms + 2 * b_ms / 3, total, "b3", "S1"),
        ],
    );
    let sp = |t: &str| {
        segs.iter()
            .find(|s| s.text == t)
            .and_then(|s| s.speaker_id.clone())
    };
    let a_id = sp("a1");
    println!("\n### turn-boundary mislabel (vendor keeps labelling B as S1) ###");
    for t in ["a1", "a2", "b1", "b2", "b3"] {
        println!("  {t} → {:?}", sp(t));
    }
    // How many of B's turns rode A before the engine forked B out.
    let b_ids = ["b1", "b2", "b3"].map(sp);
    let forked_at = b_ids.iter().position(|id| id.is_some() && *id != a_id);
    match forked_at {
        Some(n) => println!("B forked from A on B-turn #{}", n + 1),
        None => println!("B NEVER forked from A (stayed mislabelled)"),
    }
    assert!(a_id.is_some(), "A must be attributed");
    assert!(
        sp("b3").is_some() && sp("b3") != a_id,
        "a mislabelled new speaker (B under S1) must fork into its own identity (LUM-0091); \
         A={a_id:?} vs B-final={:?}",
        sp("b3")
    );
    // A's own turns stay one identity (the fork didn't disturb A).
    assert_eq!(
        sp("a1"),
        sp("a2"),
        "A stays one identity through B's mislabel"
    );
    println!("PASS: the mislabelled new speaker forks into its own identity.\n");
}

/// On-device inference throughput / real-time factor (LUM-0090 / LUM-0093).
///
/// Quantifies the actual bottleneck behind the live speaker-ID lag: the
/// per-turn cost of the embedding worker's ONNX work (pyannote segmentation +
/// ResNet34 embedding). Real-time factor (RTF) = inference wall time ÷ audio
/// duration; **RTF > 1.0 means the worker cannot keep real time**, so its queue
/// backs up and identity drifts behind live (exactly what the owner saw). Run it
/// under both execution providers to prove whether CoreML is a real win:
///   cargo test -p lumen --bin lumen speaker_engine::der_eval::real_audio_inference_throughput -- --ignored --nocapture
///   LUMEN_ONNX_EP=coreml cargo test -p lumen --bin lumen speaker_engine::der_eval::real_audio_inference_throughput -- --ignored --nocapture
#[test]
#[ignore = "real-audio perf benchmark — needs the on-disk ONNX models; run with --ignored"]
fn real_audio_inference_throughput() {
    use std::time::Instant;

    let emb_model = embedder::embedding_model_path().expect("no home dir for model path");
    assert!(
        emb_model.is_file(),
        "embedding model missing at {}",
        emb_model.display()
    );
    let embedder = SpeakerEmbedder::load(&emb_model).expect("load embedding model");
    let seg_model =
        super::segmentation::ensure_segmentation_model_available().expect("segmentation model");
    let segmenter =
        super::segmentation::PyannoteSegmenter::load(&seg_model).expect("load segmentation model");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let pcm = load_16k(&root.join("spikes/whisper_rs_metal/jfk.wav")).expect("load jfk.wav");
    let audio_secs = pcm.len() as f64 / 16_000.0;
    let ep = std::env::var("LUMEN_ONNX_EP").unwrap_or_else(|_| "cpu (default)".into());

    // Warm up once (first inference pays graph-init / EP compile cost).
    let _ = segmenter.speaker_turns(&pcm[..pcm.len().min(160_000)]);

    // Mirror the embedding worker: slice the clip into ~3 s vendor-turn-sized
    // chunks, segment each into single-speaker sub-turns, embed each sub-turn.
    let turn = 16_000 * 3;
    let (mut seg_ms, mut emb_ms, mut n_turns, mut n_embeds) = (0f64, 0f64, 0u32, 0u32);
    let mut a = 0usize;
    while a < pcm.len() {
        let b = (a + turn).min(pcm.len());
        let chunk = &pcm[a..b];
        let t0 = Instant::now();
        let subs = segmenter.speaker_turns(chunk).unwrap_or_default();
        seg_ms += t0.elapsed().as_secs_f64() * 1000.0;
        let ranges = if subs.is_empty() {
            vec![(0, chunk.len())]
        } else {
            subs
        };
        for (s, e) in ranges {
            let e = e.min(chunk.len());
            if e <= s {
                continue;
            }
            let t1 = Instant::now();
            let _ = embedder.embed_turn_16k(&chunk[s..e]);
            emb_ms += t1.elapsed().as_secs_f64() * 1000.0;
            n_embeds += 1;
        }
        n_turns += 1;
        a = b;
    }

    let total_ms = seg_ms + emb_ms;
    let rtf = (total_ms / 1000.0) / audio_secs;
    println!("\n### inference throughput — EP: {ep} ###");
    println!("audio {audio_secs:.1}s · {n_turns} turns · {n_embeds} embeds");
    println!("segmentation {seg_ms:.0}ms · embedding {emb_ms:.0}ms · total {total_ms:.0}ms");
    println!(
        "REAL-TIME FACTOR = {rtf:.2}x — {}",
        if rtf > 1.0 {
            "SLOWER than real time ⇒ worker backs up, speaker-ID drifts behind live (LUM-0090)"
        } else {
            "faster than real time ⇒ worker keeps up"
        }
    );
}

#[test]
#[ignore = "offline eval harness — needs on-disk ONNX model, dev.key, and real recordings; run with --ignored"]
fn threshold_eval() {
    let win = env_f32("LUMEN_EVAL_WINDOW_SECS", 3.0);
    let hop = env_f32("LUMEN_EVAL_HOP_SECS", win); // non-overlapping by default
    let seg_mode = std::env::var("LUMEN_EVAL_SEG").unwrap_or_else(|_| "vad".into());
    let truth = std::env::var("LUMEN_EVAL_TRUTH")
        .ok()
        .and_then(|v| v.parse::<usize>().ok());

    // `LUMEN_EVAL_EMBED_MODEL` above swaps the embedder for the DIAGNOSTIC
    // sections only; the gated pipeline leg below runs whatever this loads, so
    // without an override here a candidate model could never be scored on the
    // numbers that actually gate. Same variable the identification gate uses.
    let model = match std::env::var("LUMEN_EVAL_EMBEDDER") {
        Ok(path) if !path.trim().is_empty() => {
            println!("### PIPELINE embedder overridden: {path} ###");
            PathBuf::from(path)
        }
        _ => embedder::embedding_model_path().expect("no home dir for model path"),
    };
    assert!(
        model.is_file(),
        "embedding model missing at {} — run the desktop app once so it downloads, then retry",
        model.display()
    );
    let embedder = SpeakerEmbedder::load(&model).expect("load embedding model");

    // Optional alternative embedder (leverage #2 model swap). Same 80-mel
    // front-end, any output dim. When set, replaces CAM++ for this run.
    let alt = if let Ok(p) = std::env::var("LUMEN_EVAL_EMBED_MODEL") {
        let a = AltEmbedder::load(Path::new(&p)).expect("load alt embed model");
        println!("### ALT embedder: {p} ###");
        Some(a)
    } else {
        None
    };

    // DER/purity mode: score embedders against a pyannote reference segments
    // JSON. LUMEN_EVAL_WAV = audio, LUMEN_EVAL_RTTM = pyannote segments.json.
    if let Ok(rttm) = std::env::var("LUMEN_EVAL_RTTM") {
        let wav = std::env::var("LUMEN_EVAL_WAV").expect("LUMEN_EVAL_WAV required with RTTM");
        let pcm = load_16k(Path::new(&wav)).expect("load audio");
        let raw = std::fs::read_to_string(&rttm).expect("read rttm json");
        let segs: Vec<RefSeg> = serde_json::from_str(&raw).expect("parse rttm json");
        println!(
            "\n### DER/purity vs pyannote reference: {wav} ({} ref segments) ###",
            segs.len()
        );
        evaluate_rttm(
            &format!("PRODUCTION ({})", embedder::EMBEDDING_MODEL_TAG),
            &|s| embedder.embed_turn_16k(s).ok().flatten(),
            &pcm,
            &segs,
        );
        if let Some(a) = &alt {
            evaluate_rttm("ALT", &|s| a.embed(s).ok().flatten(), &pcm, &segs);
        }
        // Full-pipeline DER: score the selected local segmentation (not the
        // reference's segments) for modes that represent a candidate local
        // evidence source.
        let mut pipeline_best: Option<PipelineSweepBest> = None;
        if seg_mode == "pyannote"
            || seg_mode == "pyannote-padded"
            || seg_mode == "pyannote-padded-dense"
        {
            let mp = segmentation::ensure_segmentation_model_available().expect("ensure seg model");
            let sg = PyannoteSegmenter::load(&mp).expect("load pyannote segmentation");
            if seg_mode == "pyannote-padded" || seg_mode == "pyannote-padded-dense" {
                pipeline_best = evaluate_pipeline_der_with_turns(
                    &format!(
                        "PIPELINE seg={} emb={}",
                        seg_mode,
                        embedder::EMBEDDING_MODEL_TAG,
                    ),
                    if seg_mode == "pyannote-padded-dense" {
                        sg.speaker_turn_candidates_padded_dense(&pcm)
                            .unwrap_or_default()
                    } else {
                        sg.speaker_turn_candidates_padded(&pcm).unwrap_or_default()
                    },
                    &|s| embedder.embed_turn_16k(s).ok().flatten(),
                    &pcm,
                    &segs,
                );
            } else {
                pipeline_best = evaluate_pipeline_der(
                    &format!(
                        "PIPELINE seg=pyannote emb={}",
                        embedder::EMBEDDING_MODEL_TAG
                    ),
                    &sg,
                    &|s| embedder.embed_turn_16k(s).ok().flatten(),
                    &pcm,
                    &segs,
                );
            }
            // LUM-0074 gate: with a vendor-diarization RTTM, assert the shippable
            // local pipeline scores ≥ the vendor labels before LUM-0075's flip.
            if let Ok(vendor_rttm) = std::env::var("LUMEN_EVAL_VENDOR_RTTM") {
                let raw = std::fs::read_to_string(&vendor_rttm).expect("read vendor rttm json");
                let vendor_segs: Vec<RefSeg> =
                    serde_json::from_str(&raw).expect("parse vendor rttm json");
                let thresh = env_f32(
                    "LUMEN_EVAL_GATE_THRESH",
                    gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
                );
                evaluate_local_vs_vendor_gate(
                    "GATE seg=pyannote",
                    &sg,
                    &|s| embedder.embed_turn_16k(s).ok().flatten(),
                    &pcm,
                    &segs,
                    &vendor_segs,
                    thresh,
                );
            }
        } else if seg_mode == "change-candidates" {
            pipeline_best = evaluate_pipeline_der_with_turns(
                &format!(
                    "PIPELINE seg=change-candidates emb={}",
                    embedder::EMBEDDING_MODEL_TAG
                ),
                segments_change_candidates(&pcm),
                &|s| embedder.embed_turn_16k(s).ok().flatten(),
                &pcm,
                &segs,
            );
        }
        // LUM-0119 machine gate: the harness records a baseline and sets these
        // bounds; a regression fails the test instead of a hand-read ledger.
        // LUM-0192 gate-metric audit: the B3-F1 floor is asserted on the
        // time-weighted score (LUMEN_EVAL_ASSERT_MIN_B3F1_TW), not the
        // count-weighted one — see `der_gate_verdict`.
        let max_der = std::env::var("LUMEN_EVAL_ASSERT_DER_MAX")
            .ok()
            .and_then(|value| value.parse::<f64>().ok());
        let min_b3_f1_tw = std::env::var("LUMEN_EVAL_ASSERT_MIN_B3F1_TW")
            .ok()
            .and_then(|value| value.parse::<f32>().ok());
        if let Err(message) = der_gate_verdict(pipeline_best, max_der, min_b3_f1_tw) {
            panic!("{message}");
        }
        if max_der.is_some() || min_b3_f1_tw.is_some() {
            println!("  DER gate PASS (bounds: max_der={max_der:?} min_b3_f1_tw={min_b3_f1_tw:?})");
        }
        // LUM-0192 over-split gate. Only fixtures whose reference lists every
        // speaker in the audio may switch this on.
        let assert_no_oversplit = std::env::var("LUMEN_EVAL_ASSERT_NO_OVERSPLIT")
            .map(|value| value != "0" && !value.is_empty())
            .unwrap_or(false);
        match oversplit_gate_verdict(pipeline_best, assert_no_oversplit) {
            // Printed to stdout as well as panicked: the benchmark scripts pipe
            // stdout through grep and discard stderr, so a bare panic would fail
            // the run with no reason on screen.
            Err(message) => {
                println!("  {message}");
                panic!("{message}");
            }
            Ok(()) => {
                if assert_no_oversplit {
                    // The asserted count, not the greedy watch beside it —
                    // printing "6 clusters <= 4 truth speakers" on a passing
                    // gate reads as a broken comparison and invites somebody to
                    // "fix" the gate.
                    println!(
                        "  over-split gate PASS ({} clusters as shipped <= {} truth speakers)",
                        pipeline_best
                            .map(|b| b.clusters_at_shipped_as_shipped)
                            .unwrap_or(0),
                        pipeline_best.map(|b| b.truth_speakers).unwrap_or(0)
                    );
                }
            }
        }
        println!("\n### done — DER/purity ###");
        return;
    }

    let files: Vec<PathBuf> = if let Ok(one) = std::env::var("LUMEN_EVAL_WAV") {
        vec![PathBuf::from(one)]
    } else if let Ok(dir) = std::env::var("LUMEN_EVAL_DIR") {
        let max = env_usize("LUMEN_EVAL_MAX_FILES", 4);
        let list = discover_recordings(Path::new(&dir), max);
        assert!(!list.is_empty(), "no .wav/.wav.enc recordings under {dir}");
        list
    } else {
        // Opt-in eval: this harness scores a caller-provided corpus, so it has
        // nothing to run against by default. Skip (like the model-absent guards in
        // the sibling harness tests) instead of panicking, so a blanket
        // `cargo test speaker_engine::der_eval:: -- --ignored` run stays green
        // rather than failing on this one config-required eval.
        eprintln!(
            "skip threshold_eval: set LUMEN_EVAL_WAV=<file.wav|.wav.enc> or \
             LUMEN_EVAL_DIR=<recordings dir> to run the offline DER/threshold eval"
        );
        return;
    };

    println!(
        "\n### LUM-0056 offline threshold eval — model={} | shipped MATCH={:.2} DISTINCT={:.2} ###",
        embedder::EMBEDDING_MODEL_TAG,
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
    );
    // Optional AS-Norm imposter cohort (leverage #1): sampled from a recordings
    // dir distinct from the file(s) under test. Absent → AS-Norm sweep skipped.
    let cohort = if alt.is_none() && std::env::var("LUMEN_EVAL_COHORT_DIR").is_ok() {
        let cdir = std::env::var("LUMEN_EVAL_COHORT_DIR").unwrap();
        let n = env_usize("LUMEN_EVAL_COHORT_N", 6);
        let cap = env_usize("LUMEN_EVAL_COHORT_CAP", 40);
        let c = build_cohort(&embedder, Path::new(&cdir), n, cap);
        println!(
            "### AS-Norm cohort: {} embeddings from up to {} files in {cdir} ###",
            c.len(),
            n
        );
        c
    } else {
        Vec::new()
    };

    // Load Silero VAD only when that segmentation mode is requested.
    let silero = if seg_mode == "silero" {
        let mp = vad::ensure_vad_model_available().expect("ensure silero vad model");
        let v = SileroVad::load(&mp).expect("load silero vad");
        println!("### Silero VAD loaded ({}) ###", mp.display());
        Some(v)
    } else {
        None
    };

    // Load pyannote segmenter only when that segmentation mode is requested.
    let segmenter = if seg_mode == "pyannote"
        || seg_mode == "pyannote-padded"
        || seg_mode == "pyannote-padded-dense"
    {
        let mp = segmentation::ensure_segmentation_model_available().expect("ensure seg model");
        let s = PyannoteSegmenter::load(&mp).expect("load pyannote segmentation");
        println!(
            "### pyannote-segmentation-3.0 loaded ({}) ###",
            mp.display()
        );
        Some(s)
    } else {
        None
    };

    println!("### segmentation={seg_mode}  truth={truth:?} ###");
    for f in &files {
        evaluate_file(
            &embedder,
            f,
            &seg_mode,
            win,
            hop,
            truth,
            &cohort,
            silero.as_ref(),
            alt.as_ref(),
            segmenter.as_ref(),
        );
    }
    println!("\n### done — {} file(s) ###", files.len());
}

/// Speak `text` in `voice` and write 16 kHz mono PCM16 WAV to `out` via macOS
/// `say`. LUM-0231-proof-only: see [`enrolled_library_short_first_utterance_gate`]
/// for why this harness synthesizes fully-synthetic audio rather than using a
/// licensed corpus.
fn lum0231_synthesize_say_wav(voice: &str, text: &str, out: &Path) {
    let status = std::process::Command::new("say")
        .arg("-v")
        .arg(voice)
        .arg("-o")
        .arg(out)
        .arg("--data-format=LEI16@16000")
        .arg("--channels=1")
        .arg("--file-format=WAVE")
        .arg(text)
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "spawn `say` for the LUM-0231 synthetic-voice harness: {e} — this proof is \
                 macOS-only (needs the system Speech Synthesis Manager), consistent with every \
                 other locally-run fixture in this file needing on-disk models"
            )
        });
    assert!(
        status.success(),
        "`say -v {voice} -o {}` exited with {status}",
        out.display()
    );
}

/// Read a `say`-synthesized WAV as 16 kHz mono i16 PCM, asserting the format
/// `say --data-format=LEI16@16000 --channels=1` promised.
fn lum0231_read_say_pcm16(path: &Path) -> Vec<i16> {
    let (pcm, rate, channels) =
        read_wav_pcm16_tolerant(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert_eq!(
        rate,
        16_000,
        "say wav sample rate changed at {}",
        path.display()
    );
    assert_eq!(
        channels,
        1,
        "say wav channel count changed at {}",
        path.display()
    );
    pcm
}

/// One placed turn in the synthetic meeting timeline: where its audio sits in
/// the concatenated meeting PCM, and the ground truth this harness itself
/// constructed (so correctness against truth is exact, not inferred).
struct Lum0231PlacedTurn {
    start_ms: i64,
    end_ms: i64,
    text: &'static str,
    label: &'static str,
    /// The enrolled display name this turn's audio truly belongs to.
    truth_name: &'static str,
}

/// Synthesizes `script` (in order) with small silence gaps between turns,
/// concatenating into one meeting PCM buffer and recording each turn's exact
/// placement — the same "one continuous recording, precise turn timing"
/// shape [`meeting_evidence_capture_replay`] replays, built here from
/// synthetic audio instead of a paid vendor capture.
fn lum0231_build_meeting_pcm(
    scratch: &Path,
    script: &[(&'static str, &'static str, &'static str, &'static str)], // (say_voice, text, label, truth_name)
) -> (Vec<i16>, Vec<Lum0231PlacedTurn>) {
    const GAP_MS: i64 = 300;
    let mut meeting_pcm: Vec<i16> = Vec::new();
    let mut placed = Vec::with_capacity(script.len());
    let mut cursor_ms: i64 = 0;
    for (index, &(say_voice, text, label, truth_name)) in script.iter().enumerate() {
        if index > 0 {
            meeting_pcm.extend(std::iter::repeat_n(0i16, (GAP_MS as usize) * 16));
            cursor_ms += GAP_MS;
        }
        let clip_path = scratch.join(format!("turn_{index}.wav"));
        lum0231_synthesize_say_wav(say_voice, text, &clip_path);
        let pcm = lum0231_read_say_pcm16(&clip_path);
        let dur_ms = (pcm.len() as i64 * 1000) / 16_000;
        assert!(
            dur_ms >= 1_200,
            "turn {index} ({text:?}, {say_voice}) synthesized to {dur_ms}ms, below the \
             embedder's 1.2s minimum (MIN_EMBED_SAMPLES) — pick longer text"
        );
        let start_ms = cursor_ms;
        meeting_pcm.extend_from_slice(&pcm);
        cursor_ms += dur_ms;
        let end_ms = cursor_ms;
        placed.push(Lum0231PlacedTurn {
            start_ms,
            end_ms,
            text,
            label,
            truth_name,
        });
    }
    (meeting_pcm, placed)
}

/// LUM-0231 — the missing end-to-end proof that a below-authority library
/// match is withheld from the UI until it earns a confirming second
/// observation (acoustic authority), driven through TODAY's real production
/// pipeline: the real [`SpeakerEmbedder`] (ONNX inference, not a hand-built
/// cosine vector), the real [`crate::live_transcript_buffer::LiveTranscriptBuffer`],
/// the real embedding worker, and the real `snapshot_speakers_for_ui` gate —
/// exactly the gap `verification-state.md` (2026-08-19 run) flagged: every
/// existing LUM-0231 test exercises `SpeakerEngine`/`LiveTranscriptBuffer`
/// directly with synthetic 4-d vectors, never through the real embedder or
/// worker.
///
/// ## Why this uses synthesized `say` voices instead of the AMI corpus
///
/// The brief for this proof asked for exactly what
/// [`meeting_evidence_capture_replay`] already does — the registered AMI
/// ES2004a 720–840s slice, enrolling a library voiceprint from a disjoint
/// portion of each AMI speaker's own truth ranges. That is not what this
/// harness does, and the reason is a hard constraint this repository already
/// states and already honours elsewhere:
///
/// - `docs/project/testing/labelled-audio-fixture-registry.md` says, for
///   every real-human-voice corpus registered in this repo: LibriSpeech-20
///   "Do not use for: identity enrollment, voice-library matching, ...";
///   the three-alternating-readers LibriSpeech fixture "Public corpus voices
///   are not consent for enrollment or cross-session matching"; FLEURS
///   "Corpus metadata and voices are not identity-evaluation consent"; and,
///   for the AMI Meeting Corpus specifically, "Treat named roles in the
///   licensed annotations as corpus labels, not voice enrollment
///   permission."
/// - `scripts/transcription-qa/build-ami-speaker-truth.mjs`, which builds
///   the exact truth file this proof's brief named
///   (`ami-es2004a.turn-truth.json`), states it sharper still: "AMI
///   participants consented to corpus release for research. That is NOT
///   consent for voiceprint enrollment or biometric matching. Offline timing
///   truth only — same boundary as LibriSpeech and FLEURS."
/// - This is not a forgotten doc line: every existing library-enrollment test
///   already in this exact file
///   ([`real_audio_cross_session_identity`],
///   [`offline_reembed_voiceprint_is_library_matchable`]) enrolls from
///   `spikes/whisper_rs_metal/jfk.wav` — a public-domain historical
///   recording — never from the AMI or LibriSpeech fixtures this same file
///   also drives for clustering/DER work. The boundary is already load-
///   bearing practice here, not a theoretical one.
///
/// `embed_speaker_from_ranges` (voiceprint enrollment) run over AMI speaker
/// audio, feeding `load_profile_embeddings`/`acoustic_library_match_iter`
/// (persistent, cross-session identity matching), is precisely the
/// "identity enrollment" / "voice-library matching" use every one of those
/// lines rules out for that corpus. Building it as briefed would cross a
/// boundary this codebase treats as real. So this harness substitutes fully
/// synthetic macOS `say` voices for the AMI speakers — the registry's first
/// line permits exactly that ("Only public, licensed corpora or fully
/// synthetic fixtures belong here") — keeping every other property of the
/// brief intact: real embedder, real buffer, real worker, disjoint
/// enrollment vs. replay audio, ground truth known exactly because this
/// harness constructed it.
///
/// ## What this substitution costs — reported plainly, not softened
///
/// It costs the one thing AMI's natural, same-room, overlapping speech
/// supplies and clean synthesized speech does not: acoustically confusable
/// voices. A pre-flight measurement (kept out of the delivered harness,
/// numbers recorded here) embedded 9 macOS system voices
/// (Samantha/Kathy/Karen/Moira/Tessa/Fred/Ralph/Albert/Daniel) with the real
/// production embedder: same-voice short-utterance-vs-own-enrollment cosine
/// ranged 0.621–0.758 (comfortably above the 0.60 single-observation match
/// floor, so a correct match names reliably); the HIGHEST cross-voice cosine
/// across all 72 off-diagonal pairs was 0.499 — below the 0.60 floor in
/// every single pair. So this fixture cannot, and does not attempt to,
/// reproduce the owner's specific "wrong enrolled name" failure mode — see
/// the "What this proves, and what it does not" section below.
///
/// ## Scenario
///
/// Two enrolled library profiles, each built from a disjoint enrollment
/// recording (a different `say` invocation with different text — not a
/// slice of the same recording, so overlap with the replay audio is not
/// merely avoided by timing, it is structurally impossible):
///
/// - `vp-priya` / "Priya Shah" — voice `Samantha`, enrolled from one ~9s
///   recording never fed to the meeting replay below.
/// - `vp-marcus` / "Marcus Webb" — voice `Fred`, enrolled from its own
///   separate ~7s recording, likewise never replayed.
///
/// The "meeting" replay is a THIRD, separate set of recordings — new text,
/// concatenated into one PCM timeline with 300ms silence gaps between turns
/// — Priya speaks first (4 short turns under label `S1`, first turn ~1.5s:
/// the owner's "small transcription" scenario), then Marcus (3 short turns
/// under label `S2`). Replayed through the real
/// [`crate::speaker_engine::embedding_worker`] and
/// [`crate::live_transcript_buffer::LiveTranscriptBuffer`], with the library
/// seeded via the exact same `load_profile_embeddings`/`load_profile_names`
/// calls `ipc/transcription.rs` makes at session start.
///
/// ## Before/after, without touching product code
///
/// The brief asks this harness to demonstrate the LUM-0231 gate does
/// something, comparing gated vs. bypassed behaviour. Adding a bypass flag
/// to `live_transcript_buffer.rs` would touch the file this proof is
/// forbidden from touching, so instead: after every turn, this harness reads
/// BOTH views the production code already exposes, with no product change —
/// - "before" (raw, ungated): [`crate::live_transcript_buffer::LiveTranscriptBuffer::try_acoustic_recognition_for_label`],
///   which returns exactly what `apply_acoustic_recognition` (Part A)
///   decided — the same call the embedding worker itself makes, with no
///   knowledge of Part B's UI evidence-budget gate. This is what a pre-fix
///   caller printed directly.
/// - "after" (gated): `snapshot_speakers_for_ui()`'s `match_source` on the
///   row for that cluster — Part B's evidence-budget gate applied.
///
/// A "before" hit with an "after" of `"provisional"` is a premature reveal
/// Part B suppressed; that is the measured, reported difference.
///
/// ## What this proves, and what it does not
///
/// Proves, end to end, through the real pipeline: a below-authority library
/// match (1 observation, ~1.5s) is named at the engine layer immediately
/// (LUM-0073, unchanged) but withheld from the UI (`match_source ==
/// "provisional"`) until a confirming second observation lands
/// (`embedding_count >= MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`, i.e.
/// `acoustic_match_is_below_authority` turns false) — measured here, not the
/// unattributed-cluster duration budget (`MIN_CONFIRMED_LOCAL_SPEECH_MS`/
/// `_FINALS`), which is a different arm of the same gate for a different
/// case. Once that second observation lands, it prints and stays regardless
/// of total duration — the actual, narrower shape of "the same confirmation
/// budget a placeholder must earn" that Part B implements for a library
/// match specifically. That is LUM-0231's acceptance criterion #1, driven by
/// real ONNX inference rather than a hand-built vector.
///
/// Does NOT prove acceptance criterion #2 (a thin match later corrected by
/// contradicting audio) — this fixture has no confusable voice pair to
/// misattribute in the first place (see above), so there is no wrong name to
/// correct. That is reported as a real, useful result per the brief's own
/// instruction, not manufactured into one.
///
/// ```text
/// cargo test -p lumen --bin lumen \
///   speaker_engine::der_eval::enrolled_library_short_first_utterance_gate \
///   -- --ignored --nocapture
/// ```
#[test]
#[ignore = "LUM-0231 enrolled-library proof — needs on-disk ONNX models and macOS `say`; \
            run with --ignored"]
fn enrolled_library_short_first_utterance_gate() {
    use crate::live_transcript_buffer::{LiveTranscriptBuffer, DEFAULT_LOCAL_CONTEXT_ADVANCE_MS};
    use crate::speaker_engine::embedding_worker::spawn_embedding_worker;
    use crate::speaker_engine::offline_enroll::embed_speaker_from_ranges;
    use crate::speaker_engine::turn_audio::TurnAudioTap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    if std::process::Command::new("say")
        .arg("-v")
        .arg("?")
        .output()
        .is_err()
    {
        panic!(
            "macOS `say` is required to synthesize this harness's fully-synthetic voices — this \
             proof is macOS-only, run it on a Mac"
        );
    }

    let model = embedder::embedding_model_path().expect("no home dir for model path");
    assert!(
        model.is_file(),
        "embedding model missing at {} — run the desktop app once so it downloads, then retry",
        model.display()
    );
    let embedder = SpeakerEmbedder::load(&model).expect("load embedding model");

    struct ScratchDirGuard(PathBuf);
    impl Drop for ScratchDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let scratch =
        std::env::temp_dir().join(format!("lumen-lum0231-say-proof-{}", std::process::id()));
    std::fs::create_dir_all(&scratch)
        .unwrap_or_else(|e| panic!("create {}: {e}", scratch.display()));
    let _scratch_guard = ScratchDirGuard(scratch.clone());

    // --- Enrollment: one disjoint recording per voice, never fed to the
    // meeting replay below (see doc comment: a different `say` invocation
    // with different text, not a slice of the same recording). ---
    let priya_enroll_wav = scratch.join("priya_enroll.wav");
    lum0231_synthesize_say_wav(
        "Samantha",
        "Let's get started with today's agenda, first the budget review and then the roadmap \
         discussion for next quarter.",
        &priya_enroll_wav,
    );
    let priya_enroll_pcm = lum0231_read_say_pcm16(&priya_enroll_wav);
    let priya_enroll_ms = (priya_enroll_pcm.len() as i64 * 1000) / 16_000;
    let (priya_vec, priya_obs) = embed_speaker_from_ranges(
        &embedder,
        &priya_enroll_pcm,
        16_000,
        &[(0, priya_enroll_ms)],
    )
    .expect("embed priya enrollment")
    .expect("priya enrollment window embeddable");
    assert!(priya_obs >= 1);

    let marcus_enroll_wav = scratch.join("marcus_enroll.wav");
    lum0231_synthesize_say_wav(
        "Fred",
        "Before we wrap up, let's confirm the deployment window and who owns the rollback plan.",
        &marcus_enroll_wav,
    );
    let marcus_enroll_pcm = lum0231_read_say_pcm16(&marcus_enroll_wav);
    let marcus_enroll_ms = (marcus_enroll_pcm.len() as i64 * 1000) / 16_000;
    let (marcus_vec, marcus_obs) = embed_speaker_from_ranges(
        &embedder,
        &marcus_enroll_pcm,
        16_000,
        &[(0, marcus_enroll_ms)],
    )
    .expect("embed marcus enrollment")
    .expect("marcus enrollment window embeddable");
    assert!(marcus_obs >= 1);

    println!(
        "[lum0231] enrolled 'Priya Shah' from a {priya_enroll_ms}ms disjoint recording, \
         'Marcus Webb' from a {marcus_enroll_ms}ms disjoint recording — neither is fed to the \
         meeting replay below"
    );

    // --- Meeting replay: a third, separate set of recordings (new text) —
    // Priya's short first turn is the owner's "small transcription" scenario. ---
    let script: Vec<(&'static str, &'static str, &'static str, &'static str)> = vec![
        ("Samantha", "Yeah, I think so.", "S1", "Priya Shah"),
        ("Samantha", "That sounds right to me.", "S1", "Priya Shah"),
        (
            "Samantha",
            "Okay, I can take that item.",
            "S1",
            "Priya Shah",
        ),
        (
            "Samantha",
            "Let's move to the next point then.",
            "S1",
            "Priya Shah",
        ),
        ("Fred", "Sure, sounds good to me.", "S2", "Marcus Webb"),
        (
            "Fred",
            "I'll send the notes after this.",
            "S2",
            "Marcus Webb",
        ),
        (
            "Fred",
            "Great, thanks everyone for joining.",
            "S2",
            "Marcus Webb",
        ),
    ];
    let (meeting_pcm, placed) = lum0231_build_meeting_pcm(&scratch, &script);
    println!(
        "[lum0231] meeting replay: {} turns, {}ms total, first turn (Priya) is {}ms",
        placed.len(),
        meeting_pcm.len() * 1000 / 16_000,
        placed[0].end_ms - placed[0].start_ms
    );

    // --- Replay through TODAY's production pipeline. ---
    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "lum0231-say-proof".to_string(),
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    let tap = Arc::new(TurnAudioTap::new(16_000, 60));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender);

    // Seed the library exactly as `ipc/transcription.rs` does at session start.
    buffer.load_profile_embeddings(vec![
        ("vp-priya".to_string(), priya_vec),
        ("vp-marcus".to_string(), marcus_vec),
    ]);
    buffer.load_profile_names(vec![
        ("vp-priya".to_string(), "Priya Shah".to_string()),
        ("vp-marcus".to_string(), "Marcus Webb".to_string()),
    ]);

    tap.push(&meeting_pcm);

    struct Checkpoint {
        turn_index: usize,
        label: &'static str,
        turn_ms: i64,
        raw_name: Option<String>,
        ui_match_source: Option<String>,
        ui_name: Option<String>,
        below_authority: bool,
    }
    let mut checkpoints: Vec<Checkpoint> = Vec::new();

    for (turn_index, pt) in placed.iter().enumerate() {
        let (segment, _) = buffer.push_final_segment(
            pt.start_ms,
            pt.end_ms,
            pt.text.to_string(),
            Some("en".to_string()),
            None,
            Some(pt.label),
        );
        let n = buffer.acoustic_diagnostics().turns_embedded;
        let wait_start = Instant::now();
        while buffer.acoustic_diagnostics().turns_embedded <= n
            && wait_start.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(25));
        }
        std::thread::sleep(Duration::from_millis(75));

        // "before": the raw, ungated engine decision — exactly what a
        // pre-Part-B caller would have shown immediately.
        let raw_name = buffer
            .try_acoustic_recognition_for_label(pt.label)
            .map(|rec| rec.name);

        // "after": Part B's gated UI view for this segment's cluster.
        let cluster_id = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == segment.id)
            .and_then(|row| row.speaker_id);
        let ui_row = cluster_id.as_deref().and_then(|cid| {
            buffer
                .snapshot_speakers_for_ui()
                .into_iter()
                .find(|row| row.id == cid)
        });

        // How many of this label's turns (== embedding observations, one per
        // final that clears the 1.2s embedder floor here) have landed so far.
        // `acoustic_match_is_below_authority` — the actual production signal
        // Part B's `thin_library_match` reads — is true precisely while a
        // cluster's `embedding_count < MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`
        // (2). That is NOT the unattributed-cluster duration/final-count
        // budget (`MIN_CONFIRMED_LOCAL_SPEECH_MS`/`_FINALS`) — a library
        // match's own bar is "reach a confirming 2nd observation", which the
        // measured run below (turn 0 provisional at 1 observation, turn 1
        // voice_library at 2, regardless of total duration) confirms
        // empirically. Mirrored here only to annotate/assert against the
        // buffer's own gated output, never to compute it independently.
        let turns_so_far = placed[..=turn_index]
            .iter()
            .filter(|p| p.label == pt.label)
            .count();
        let ms_so_far: i64 = placed[..=turn_index]
            .iter()
            .filter(|p| p.label == pt.label)
            .map(|p| p.end_ms - p.start_ms)
            .sum();
        let below_authority =
            turns_so_far < gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY as usize;

        println!(
            "  turn {turn_index} [{}] {:?} ({}ms) — raw={:?} ui_match_source={:?} ui_name={:?} \
             (label evidence so far: {turns_so_far} turn(s), {ms_so_far}ms)",
            pt.label,
            pt.text,
            pt.end_ms - pt.start_ms,
            raw_name,
            ui_row.as_ref().map(|r| r.match_source.clone()),
            ui_row.as_ref().and_then(|r| r.name.clone()),
        );

        checkpoints.push(Checkpoint {
            turn_index,
            label: pt.label,
            turn_ms: pt.end_ms - pt.start_ms,
            raw_name,
            ui_match_source: ui_row.as_ref().map(|r| r.match_source.clone()),
            ui_name: ui_row.as_ref().and_then(|r| r.name.clone()),
            below_authority,
        });
    }

    assert!(
        buffer.drain_embedding_pipeline(Duration::from_secs(20)),
        "closing drain must finish before the final snapshot"
    );
    std::thread::sleep(Duration::from_millis(200));

    // ---------------------------------------------------------------------
    // Measurement: premature reveals the gate prevented ("before" vs "after").
    // ---------------------------------------------------------------------
    let premature_reveals_prevented: Vec<&Checkpoint> = checkpoints
        .iter()
        .filter(|c| c.raw_name.is_some() && c.ui_match_source.as_deref() != Some("voice_library"))
        .collect();
    println!(
        "\n[lum0231] BEFORE (raw, ungated engine decision) vs AFTER (Part B gated UI): \
         {} of {} checkpoints show a name the raw engine attached that the UI did NOT yet \
         print as voice_library",
        premature_reveals_prevented.len(),
        checkpoints.len()
    );
    for c in &premature_reveals_prevented {
        println!(
            "  turn {} [{}] {}ms — before: {:?} / after: {:?}",
            c.turn_index, c.label, c.turn_ms, c.raw_name, c.ui_match_source
        );
    }

    // ---------------------------------------------------------------------
    // Measurement: final roster — voice_library / provisional / correctness.
    // ---------------------------------------------------------------------
    let final_rows = buffer.snapshot_speakers_for_ui();
    let final_segments = buffer.snapshot_segments();

    // Ground truth per cluster: which enrolled name dominates the segments
    // this cluster ended up owning (by total spoken duration).
    let mut truth_ms_by_cluster: std::collections::HashMap<
        String,
        std::collections::HashMap<&str, i64>,
    > = std::collections::HashMap::new();
    for seg in &final_segments {
        let Some(cid) = &seg.speaker_id else { continue };
        let Some(pt) = placed
            .iter()
            .find(|p| p.start_ms == seg.start_ms && p.end_ms == seg.end_ms)
        else {
            continue;
        };
        *truth_ms_by_cluster
            .entry(cid.clone())
            .or_default()
            .entry(pt.truth_name)
            .or_insert(0) += seg.end_ms - seg.start_ms;
    }
    let dominant_truth = |cluster_id: &str| -> Option<&'static str> {
        truth_ms_by_cluster.get(cluster_id).and_then(|by_name| {
            by_name
                .iter()
                .max_by_key(|(_, ms)| **ms)
                .map(|(name, _)| match *name {
                    "Priya Shah" => "Priya Shah",
                    "Marcus Webb" => "Marcus Webb",
                    _ => unreachable!("only two truth names are constructed in this harness"),
                })
        })
    };

    let mut named_voice_library = 0usize;
    let mut correct = 0usize;
    let mut wrong: Vec<(String, i64)> = Vec::new();
    let mut held_provisional = 0usize;

    println!("\n[lum0231] final roster ({} row(s)):", final_rows.len());
    for row in &final_rows {
        let truth = dominant_truth(&row.id);
        let row_duration_ms: i64 = truth_ms_by_cluster
            .get(&row.id)
            .map(|by_name| by_name.values().sum())
            .unwrap_or(0);
        println!(
            "  cluster={} match_source={} name={:?} voice_profile_id={:?} truth={:?} \
             duration={row_duration_ms}ms",
            row.id, row.match_source, row.name, row.voice_profile_id, truth
        );
        if row.match_source == "voice_library" {
            named_voice_library += 1;
            if row.name.as_deref() == truth {
                correct += 1;
            } else {
                wrong.push((
                    format!("cluster={} shown={:?} truth={:?}", row.id, row.name, truth),
                    row_duration_ms,
                ));
            }
        } else if row.match_source == "provisional" {
            held_provisional += 1;
        }
    }
    println!(
        "\n[lum0231] SUMMARY: voice_library={named_voice_library} correct={correct} \
         wrong={} provisional={held_provisional}",
        wrong.len()
    );
    if !wrong.is_empty() {
        println!("[lum0231] WRONG rows (name shown, does not match constructed truth):");
        for (desc, duration_ms) in &wrong {
            println!("  {desc} duration={duration_ms}ms");
        }
    }

    // ---------------------------------------------------------------------
    // The assertion that matters (LUM-0231 acceptance criterion #1): no
    // checkpoint ever shows a library name in the UI while that cluster is
    // still below acoustic authority (< 2 confirming observations).
    // ---------------------------------------------------------------------
    let premature_prints: Vec<&Checkpoint> = checkpoints
        .iter()
        .filter(|c| c.below_authority && c.ui_match_source.as_deref() == Some("voice_library"))
        .collect();
    assert!(
        premature_prints.is_empty(),
        "a library name printed in the UI while its cluster was still below acoustic authority \
         (< {} observations): {:?}",
        gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY,
        premature_prints
            .iter()
            .map(|c| (c.turn_index, c.label, c.turn_ms, &c.ui_name))
            .collect::<Vec<_>>()
    );

    // Priya's very first turn (1 observation, ~1.5s) is the owner's exact
    // scenario: the raw engine names her immediately, but the UI must not.
    let first_priya = checkpoints
        .iter()
        .find(|c| c.label == "S1")
        .expect("Priya's first turn checkpoint");
    assert_eq!(
        first_priya.raw_name.as_deref(),
        Some("Priya Shah"),
        "sanity: same-voice single-observation match should name immediately at the engine layer \
         (LUM-0073, unchanged) — got {:?}",
        first_priya.raw_name
    );
    assert_eq!(
        first_priya.ui_match_source.as_deref(),
        Some("provisional"),
        "LUM-0231: a below-authority library name must render as provisional on the owner's \
         exact scenario (1 observation, {}ms first utterance) — got {:?}",
        first_priya.turn_ms,
        first_priya.ui_match_source
    );

    // Every row that DOES carry a library name must match this harness's own
    // constructed truth — do not soften this into a ratio.
    assert!(
        wrong.is_empty(),
        "{} row(s) carry a library name that does not match truth: {:?}",
        wrong.len(),
        wrong
    );

    // Confirmed matches still print immediately once the budget is met — no
    // lag regression.
    assert!(
        named_voice_library >= 1,
        "expected at least one confirmed voice_library row by the end of the meeting"
    );

    println!(
        "\nPASS: {} premature reveal(s) the raw engine would have shown were withheld by the \
         Part B gate; {named_voice_library} confirmed library name(s) printed, all {correct} \
         correct against this harness's constructed truth, {} wrong, {held_provisional} held \
         provisional at some point. This fixture does NOT reproduce a genuinely WRONG library \
         name (see doc comment: no confusable voice pair was found among synthesized `say` \
         voices) — acceptance criterion #2 (thin-match correction) is unproven here.\n",
        premature_reveals_prevented.len(),
        wrong.len()
    );
}

/// CI-checkable core of the LUM-0074 DER gate: the metrics and the local-vs-vendor
/// decision, exercised on synthetic label vectors so they run in the normal test
/// suite (no ONNX model, no recording). The full pipeline over a real meeting
/// stays `--ignored` (owner-run) but calls this same `local_first_gate`, so the
/// gate's arithmetic is regression-guarded even before a fixture exists.
#[cfg(test)]
mod gate_tests {
    use super::{
        bcubed, bcubed_weighted, cluster, cluster_as_shipped, der_gate_verdict,
        label_turns_by_segments, local_first_gate, oversplit_gate_verdict, purity,
        time_weighted_der, PipelineSweepBest, RefSeg, SHIPPED_THRESHOLD,
    };

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "expected {b}, got {a}");
    }

    #[test]
    fn label_turns_by_segments_uses_the_midpoint_and_marks_gaps() {
        // Two ref segments with a gap between 2.0s and 3.0s. 16 kHz sample bounds.
        let segs = vec![
            RefSeg {
                start: 0.0,
                end: 2.0,
                speaker: "A".into(),
            },
            RefSeg {
                start: 3.0,
                end: 5.0,
                speaker: "B".into(),
            },
        ];
        let turns = vec![
            (0, 16_000),      // mid 0.5s → A
            (16_000, 48_000), // mid 2.0s → gap (2.0 not < 2.0, not >= 3.0) → None
            (48_000, 80_000), // mid 4.0s → B
            (80_000, 80_000), // empty → None
        ];
        assert_eq!(
            label_turns_by_segments(&turns, 16_000, &segs),
            vec![Some("A".to_string()), None, Some("B".to_string()), None]
        );
    }

    /// The property the whole metric exists for: cutting the same speech into
    /// more turns must not change the score. Plain `bcubed` counts turns, so it
    /// moves; the weighted one counts time, so it does not.
    ///
    /// This is what makes it safe as a purity signal here. A change that merely
    /// re-cuts rows — the row-shortening trick that has faked progress on
    /// LUM-0223 — cannot buy a better number, and a change that makes turns
    /// longer while keeping every word on the right speaker cannot be punished
    /// for it.
    #[test]
    fn time_weighted_bcubed_does_not_move_when_turns_are_merely_resplit() {
        // Two speakers, two turns each, 4 s apiece.
        let hyp = [0usize, 0, 1, 1];
        let refs = [0usize, 0, 1, 1];
        let w = [4.0f64, 4.0, 4.0, 4.0];
        let (_, _, whole) = bcubed_weighted(&hyp, &refs, &w);

        // Same audio, same attribution, every turn split in half.
        let hyp_split = [0usize, 0, 0, 0, 1, 1, 1, 1];
        let refs_split = [0usize, 0, 0, 0, 1, 1, 1, 1];
        let w_split = [2.0f64; 8];
        let (_, _, split) = bcubed_weighted(&hyp_split, &refs_split, &w_split);
        approx(split, whole);

        // And an UNEVEN resplit, which is what a real boundary change looks
        // like: one 8 s turn against 1 s + 7 s.
        let (_, _, uneven) = bcubed_weighted(&[0, 0, 1, 1], &[0, 0, 1, 1], &[1.0, 7.0, 4.0, 4.0]);
        approx(uneven, whole);
    }

    /// Weighting by duration must not blind the metric to real errors: one
    /// speaker's long turn credited to another has to score worse.
    #[test]
    fn time_weighted_bcubed_still_punishes_a_genuinely_wrong_merge() {
        let (_, _, clean) = bcubed_weighted(&[0, 0, 1, 1], &[0, 0, 1, 1], &[4.0, 4.0, 4.0, 4.0]);
        // Same reference, but our clustering folds one of B's turns into A.
        let (_, _, merged) = bcubed_weighted(&[0, 0, 0, 1], &[0, 0, 1, 1], &[4.0, 4.0, 4.0, 4.0]);
        assert!(
            merged < clean,
            "a wrong merge must lower the score: {merged} vs {clean}"
        );
    }

    #[test]
    fn bcubed_perfect_match_is_one() {
        // Two clean clusters that exactly match the reference.
        let (p, r, f1) = bcubed(&[0, 0, 1, 1], &[0, 0, 1, 1]);
        approx(p, 1.0);
        approx(r, 1.0);
        approx(f1, 1.0);
        // Cluster-id relabeling must not matter (partition equivalence).
        let (_, _, f1b) = bcubed(&[9, 9, 4, 4], &[0, 0, 1, 1]);
        approx(f1b, 1.0);
    }

    #[test]
    fn bcubed_penalizes_over_split_and_under_merge() {
        // Over-split: every point its own cluster → precision 1, recall 0.5.
        let (p, r, _) = bcubed(&[0, 1, 2, 3], &[0, 0, 1, 1]);
        approx(p, 1.0);
        approx(r, 0.5);
        // Under-merge: everyone in one cluster → precision 0.5, recall 1.
        let (p2, r2, _) = bcubed(&[0, 0, 0, 0], &[0, 0, 1, 1]);
        approx(p2, 0.5);
        approx(r2, 1.0);
    }

    #[test]
    fn purity_is_one_when_clusters_are_clean_and_half_when_fully_mixed() {
        approx(purity(&[0, 0, 1, 1], &[0, 0, 1, 1]), 1.0);
        // One cluster split 50/50 across two reference speakers.
        approx(purity(&[0, 0, 0, 0], &[0, 0, 1, 1]), 0.5);
    }

    #[test]
    fn gate_passes_when_local_matches_ref_and_vendor_over_splits() {
        let refs = [0, 0, 1, 1];
        let local = [0, 0, 1, 1]; // perfect
        let vendor = [0, 1, 2, 3]; // vendor labels fragmented this voice
        let out = local_first_gate(&local, &vendor, &refs);
        assert!(
            out.passes,
            "local (F1 {}) ≥ vendor (F1 {})",
            out.local.b3_f1, out.vendor.b3_f1
        );
        assert!(out.local.b3_f1 > out.vendor.b3_f1);
        assert!(!out.purity_regressed);
    }

    #[test]
    fn gate_fails_when_local_is_worse_than_the_vendor_baseline() {
        let refs = [0, 0, 1, 1];
        let local = [0, 0, 0, 0]; // local merged two distinct speakers
        let vendor = [0, 0, 1, 1]; // vendor labels were perfect here
        let out = local_first_gate(&local, &vendor, &refs);
        assert!(
            !out.passes,
            "local F1 {} must not clear vendor F1 {}",
            out.local.b3_f1, out.vendor.b3_f1
        );
    }

    #[test]
    fn gate_passes_on_a_tie_and_flags_purity_regression() {
        let refs = [0, 0, 1, 1];
        // Identical F1 to vendor (tie → passes on tolerance), but local's single
        // merged cluster is less pure than vendor's clean split.
        let out = local_first_gate(&[0, 0, 1, 1], &[0, 0, 1, 1], &refs);
        assert!(out.passes);
        assert!(!out.purity_regressed);
        // Now a genuine purity regression at equal-or-better F1 is surfaced.
        let regressed = local_first_gate(&[0, 0, 0, 1], &[0, 0, 1, 1], &refs);
        assert!(regressed.purity_regressed);
    }

    /// Scores at the shipped threshold, with a sweep that did better elsewhere.
    fn shipped(der: f64, b3_f1: f32) -> Option<PipelineSweepBest> {
        Some(PipelineSweepBest {
            der,
            b3_f1,
            b3_f1_weighted: b3_f1,
            best_der: Some(der - 0.05),
            best_b3_f1: Some(b3_f1 + 0.05),
            best_b3_f1_weighted: Some(b3_f1 + 0.05),
            clusters_at_shipped: 2,
            clusters_at_shipped_as_shipped: 2,
            truth_speakers: 2,
        })
    }

    #[test]
    fn der_gate_passes_within_bounds_and_without_bounds() {
        let best = shipped(0.12, 0.91);
        assert!(der_gate_verdict(best, Some(0.16), Some(0.85)).is_ok());
        assert!(der_gate_verdict(best, None, None).is_ok());
        assert!(der_gate_verdict(None, None, None).is_ok());
    }

    #[test]
    fn der_gate_fails_on_der_regression() {
        let best = shipped(0.19, 0.95);
        let err = der_gate_verdict(best, Some(0.16), None).unwrap_err();
        assert!(err.contains("19.00%"), "actual DER in message: {err}");
        assert!(err.contains("16.00%"), "bound in message: {err}");
    }

    #[test]
    fn der_gate_fails_on_b3_f1_regression_and_on_missing_scores() {
        let best = shipped(0.10, 0.70);
        assert!(der_gate_verdict(best, None, Some(0.85)).is_err());
        // Bounds requested but the sweep produced nothing → loud failure, not
        // a silent pass.
        assert!(der_gate_verdict(None, Some(0.16), None).is_err());
    }

    /// The defect this gate had: it asserted the best score anywhere in the
    /// threshold sweep, so a build could be below the floor at the threshold it
    /// actually runs and the harness would still print PASS. Both bounds here
    /// are satisfied *somewhere* in the sweep and violated where it matters.
    #[test]
    fn der_gate_judges_the_shipped_threshold_not_the_sweeps_best_moment() {
        let best = Some(PipelineSweepBest {
            der: 0.28,
            b3_f1: 0.86,
            b3_f1_weighted: 0.86,
            best_der: Some(0.14),
            best_b3_f1: Some(0.94),
            best_b3_f1_weighted: Some(0.94),
            clusters_at_shipped: 2,
            clusters_at_shipped_as_shipped: 2,
            truth_speakers: 2,
        });

        let der_error = der_gate_verdict(best, Some(0.16), None).unwrap_err();
        assert!(der_error.contains("28.00%"), "shipped DER: {der_error}");
        assert!(
            der_error.contains("14.00%") && der_error.contains("not what ships"),
            "the better sweep score is named as a diagnostic, not a defence: {der_error}"
        );

        let f1_error = der_gate_verdict(best, None, Some(0.90)).unwrap_err();
        assert!(
            f1_error.contains("0.860"),
            "shipped time-weighted B3-F1: {f1_error}"
        );
        assert!(
            f1_error.contains("0.940") && f1_error.contains("not what ships"),
            "same for the F1 side: {f1_error}"
        );
    }

    /// LUM-0192 gate-metric audit (`findings/b3-scorer-audit.md`): the B3-F1
    /// floor must read [`PipelineSweepBest::b3_f1_weighted`] (time-weighted),
    /// never [`PipelineSweepBest::b3_f1`] (count-weighted) — the count-
    /// weighted score is computed over the pipeline's own hypothesis turns,
    /// so it rewards chopping turns finer and punishes legitimate merges.
    /// Proven by making the two metrics disagree in both directions.
    #[test]
    fn der_gate_asserts_the_time_weighted_b3_f1_not_the_count_weighted_one() {
        // Count-weighted would have FAILED the floor used here; time-weighted
        // clears it. If the gate still read count-weighted this would fail.
        let low_count_high_weighted = Some(PipelineSweepBest {
            der: 0.10,
            b3_f1: 0.70,
            b3_f1_weighted: 0.97,
            best_der: Some(0.10),
            best_b3_f1: Some(0.70),
            best_b3_f1_weighted: Some(0.97),
            clusters_at_shipped: 2,
            clusters_at_shipped_as_shipped: 2,
            truth_speakers: 2,
        });
        assert!(
            der_gate_verdict(low_count_high_weighted, None, Some(0.90)).is_ok(),
            "a low count-weighted score must not fail the gate when the time-weighted score \
             clears the floor"
        );

        // The reverse: count-weighted would have PASSED the old floor;
        // time-weighted fails it. The gate must fail, and its message must
        // name the time-weighted number while still watching (not asserting)
        // the count-weighted one, so it is never silently dropped.
        let high_count_low_weighted = Some(PipelineSweepBest {
            der: 0.10,
            b3_f1: 0.97,
            b3_f1_weighted: 0.70,
            best_der: Some(0.10),
            best_b3_f1: Some(0.97),
            best_b3_f1_weighted: Some(0.85),
            clusters_at_shipped: 2,
            clusters_at_shipped_as_shipped: 2,
            truth_speakers: 2,
        });
        let err = der_gate_verdict(high_count_low_weighted, None, Some(0.90)).unwrap_err();
        assert!(
            err.contains("time-weighted B3-F1 0.700"),
            "the failure names the asserted (time-weighted) number: {err}"
        );
        assert!(
            err.contains("below the bound 0.900"),
            "the failure names the floor: {err}"
        );
        assert!(
            err.contains("0.850") && err.contains("not what ships"),
            "the sweep-best time-weighted number is named as a diagnostic: {err}"
        );
        assert!(
            err.contains("count-weighted B3-F1 0.970") && err.contains("watched only, not gated"),
            "the watched count-weighted number is named, never silently dropped: {err}"
        );
        assert!(
            !err.contains("time-weighted B3-F1 0.970"),
            "must not have gated on the count-weighted value instead: {err}"
        );
    }

    // -----------------------------------------------------------------------
    // LUM-0192 over-split gate. The rejected 2026-08-13 change-point splitter
    // turned a four-person fixture into five reported speakers, and every
    // aggregate the harnesses assert stayed inside its bound; the cost was only
    // visible by hand-reading a per-turn trace. These tests pin the assertion
    // that would have failed it.
    // -----------------------------------------------------------------------

    /// A pipeline result carrying a chosen cluster count against a chosen
    /// roster, with the greedy and as-shipped counts agreeing — the ordinary
    /// case. `rosters_disagreeing` is for the case where they do not.
    fn roster(clusters_at_shipped: usize, truth_speakers: usize) -> Option<PipelineSweepBest> {
        rosters_disagreeing(clusters_at_shipped, clusters_at_shipped, truth_speakers)
    }

    fn rosters_disagreeing(
        clusters_at_shipped: usize,
        clusters_at_shipped_as_shipped: usize,
        truth_speakers: usize,
    ) -> Option<PipelineSweepBest> {
        Some(PipelineSweepBest {
            der: 0.15,
            b3_f1: 0.98,
            b3_f1_weighted: 0.98,
            best_der: Some(0.14),
            best_b3_f1: Some(0.99),
            best_b3_f1_weighted: Some(0.99),
            clusters_at_shipped,
            clusters_at_shipped_as_shipped,
            truth_speakers,
        })
    }

    /// The AMI shape, and the reason this gate reads the field it reads: the
    /// sweep's greedy assigner reports six people against a roster of four,
    /// and the product reports four. The gate is a claim about the product.
    #[test]
    fn oversplit_gate_reads_the_shipped_count_not_the_greedy_sweeps() {
        assert!(
            oversplit_gate_verdict(rosters_disagreeing(6, 4, 4), true).is_ok(),
            "a greedy clusterer nothing ships must not fail a build"
        );
        // And it does not become a rubber stamp: when the product itself
        // over-counts, the gate fails even where the greedy sweep agrees with
        // the roster.
        let error = oversplit_gate_verdict(rosters_disagreeing(4, 6, 4), true).unwrap_err();
        assert!(error.contains("reported 6 speakers"), "{error}");
    }

    #[test]
    fn oversplit_gate_passes_when_clusters_match_or_undercount_the_roster() {
        // Exactly right.
        assert!(oversplit_gate_verdict(roster(4, 4), true).is_ok());
        // Fewer clusters than people is the OPPOSITE failure — two voices merged
        // into one. DER's confusion term already punishes it and the rest of
        // LUM-0192 is about fixing it, so this gate must stay silent here rather
        // than pressure a future change toward splitting.
        assert!(oversplit_gate_verdict(roster(1, 4), true).is_ok());
    }

    #[test]
    fn oversplit_gate_fails_with_both_counts_when_a_phantom_participant_appears() {
        // The measured shape of the rejected splitter: five reported speakers in
        // a four-person call.
        let error = oversplit_gate_verdict(roster(5, 4), true).unwrap_err();
        assert!(
            error.contains("reported 5 speakers"),
            "the reported count is in the message: {error}"
        );
        assert!(
            error.contains("contains 4"),
            "the truth roster is in the message: {error}"
        );
        assert!(
            error.contains("1 spurious"),
            "the difference is stated, not left to the reader: {error}"
        );
    }

    /// One voice, established the way production establishes one: two
    /// sightings that resemble each other without being the same vector.
    ///
    /// `MAX_ACOUSTIC_COSINE_FOR_CORROBORATION` is why the second part matters
    /// — a sighting that matches a previous one *too* well is a constant
    /// signal, not a person saying two different things, and room tone is
    /// exactly what would otherwise mint a participant out of a quiet stretch.
    fn one_voice() -> Vec<Vec<f32>> {
        vec![
            vec![1.0, 0.0, 0.0, 0.0],
            // cosine 0.8 against the first: alike, not identical.
            vec![0.8, 0.6, 0.0, 0.0],
            vec![1.0, 0.0, 0.0, 0.0],
        ]
    }

    /// The gray band, and the whole of the AMI finding in one fixture.
    ///
    /// A window arrives before anyone is established, so it resembles nobody —
    /// there is nobody to resemble. The greedy assigner takes that at face
    /// value and founds a cluster, which is the sixth participant in a
    /// four-person meeting. The shipped rule only remembers it, and judges it
    /// at the end against the roster the meeting actually produced, where it
    /// sits 0.39 from a real voice: too far to fold into them (the
    /// single-observation identity bar is 0.60), too close to be somebody else
    /// (the distinctness bar is 0.30). It stays unattributed, which is the
    /// honest answer, and the greedy count is two people in a one-person room.
    ///
    /// The vector is chosen so it resembles neither sighting of the voice
    /// closely enough to corroborate either (0.38 and 0.36, both under the 0.40
    /// corroboration floor) — otherwise it founds a cluster *with* them and the
    /// fixture would be testing nothing.
    #[test]
    fn the_shipped_rule_judges_an_early_window_against_the_roster_the_run_ended_with() {
        let mut turns = vec![vec![0.38, 0.10, 0.9196, 0.0]];
        turns.extend(one_voice());

        let (_clusters, greedy) = cluster(&turns, SHIPPED_THRESHOLD);
        assert_eq!(
            greedy
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            2,
            "greedy: the early window is a second person. labels: {greedy:?}"
        );

        let shipped = cluster_as_shipped(&turns, SHIPPED_THRESHOLD);
        assert_eq!(
            shipped
                .iter()
                .filter(|label| **label != usize::MAX)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            1,
            "as shipped: one person was in the room. labels: {shipped:?}"
        );
        assert_eq!(
            shipped[0],
            usize::MAX,
            "and the window is left unattributed rather than handed to them"
        );
    }

    /// The bound on the rule, so nobody reads it as "a voice heard once is
    /// discarded". A sighting that is still clearly distinct from everyone at
    /// the end — not in the gray band, genuinely nobody's — becomes a cluster
    /// in the stop-time drain. Somebody who says one thing in a meeting is
    /// still somebody. The rule defers the decision; it does not refuse it.
    #[test]
    fn the_shipped_rule_defers_a_lone_distinct_window_rather_than_discarding_it() {
        let mut turns = one_voice();
        turns.push(vec![0.0, 0.0, 0.0, 1.0]);

        let shipped = cluster_as_shipped(&turns, SHIPPED_THRESHOLD);
        assert_eq!(
            shipped
                .iter()
                .filter(|label| **label != usize::MAX)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            2,
            "labels: {shipped:?}"
        );
        assert_ne!(shipped[3], shipped[0], "and they are not the first voice");
    }

    /// Corroboration is not a tax on the first sighting: the window that
    /// waited is folded into the cluster its corroborator founds, so both turns
    /// carry the name rather than only the second one.
    #[test]
    fn the_shipped_rule_keeps_the_sighting_that_waited() {
        let turns = one_voice();
        let shipped = cluster_as_shipped(&turns, SHIPPED_THRESHOLD);
        assert!(
            shipped.iter().all(|label| *label == shipped[0]),
            "one voice, one cluster, every turn on it: {shipped:?}"
        );
        assert_ne!(shipped[0], usize::MAX);
    }

    #[test]
    fn oversplit_gate_is_silent_when_not_requested_and_loud_when_it_has_nothing_to_judge() {
        // Off by default. The release gate (scripts/speaker-harness.sh) scores a
        // windowed slice of a natural meeting, whose reference roster is not
        // guaranteed to list everyone audible, so it must not inherit this
        // assertion by accident.
        assert!(oversplit_gate_verdict(roster(5, 4), false).is_ok());
        assert!(oversplit_gate_verdict(None, false).is_ok());
        // Requested but unscoreable is a failure, not a quiet pass — the same
        // rule the DER gate follows.
        assert!(oversplit_gate_verdict(None, true).is_err());
    }

    /// End-to-end through the real clustering, at the real shipped threshold.
    ///
    /// This is the red proof the rejected splitter itself can no longer give:
    /// its code is gone, so instead the embeddings are shaped the way its
    /// per-turn trace described. Speaker A speaks twice, speaker B speaks twice,
    /// and one further piece is carved out of A's own continuous speech but does
    /// not resemble A closely enough to rejoin them. Two people are in the room;
    /// the pipeline reports three.
    #[test]
    fn oversplit_gate_fires_on_a_fragment_that_originates_a_cluster_instead_of_joining_one() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0];
        // cos(fragment, A) = 0.30 — under the shipped 0.40 match bar, so this
        // piece of A's speech starts a cluster of its own.
        let stray_fragment = vec![0.30, 0.0, 0.954];
        let (_clusters, labels) = cluster(
            &[
                a.clone(),
                a.clone(),
                b.clone(),
                b.clone(),
                stray_fragment.clone(),
            ],
            SHIPPED_THRESHOLD,
        );
        let distinct = labels
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(distinct, 3, "labels: {labels:?}");

        let over_split = Some(PipelineSweepBest {
            der: 0.15,
            b3_f1: 0.98,
            b3_f1_weighted: 0.98,
            best_der: None,
            best_b3_f1: None,
            best_b3_f1_weighted: None,
            clusters_at_shipped: distinct,
            clusters_at_shipped_as_shipped: distinct,
            truth_speakers: 2,
        });
        let error = oversplit_gate_verdict(over_split, true).unwrap_err();
        assert!(error.contains("reported 3 speakers"), "{error}");
        assert!(error.contains("contains 2"), "{error}");

        // Same fixture, same gate: when the carved-out piece resembles A enough
        // to rejoin them (cos 0.80), two people produce two clusters and the
        // gate passes. The gate reacts to the extra identity, not to the cut.
        let rejoining_fragment = vec![0.80, 0.0, 0.60];
        let (_c2, labels2) = cluster(
            &[a.clone(), a, b.clone(), b, rejoining_fragment],
            SHIPPED_THRESHOLD,
        );
        let distinct2 = labels2
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(distinct2, 2, "labels: {labels2:?}");
        assert!(oversplit_gate_verdict(roster(distinct2, 2), true).is_ok());
    }

    #[test]
    fn time_weighted_der_is_label_permutation_invariant() {
        let reference = vec![
            RefSeg {
                start: 0.0,
                end: 1.0,
                speaker: "A".into(),
            },
            RefSeg {
                start: 1.0,
                end: 2.0,
                speaker: "B".into(),
            },
        ];
        let hypothesis = vec![
            RefSeg {
                start: 0.0,
                end: 1.0,
                speaker: "cluster-9".into(),
            },
            RefSeg {
                start: 1.0,
                end: 2.0,
                speaker: "cluster-4".into(),
            },
        ];
        let score = time_weighted_der(&reference, &hypothesis);
        approx(score.der as f32, 0.0);
        approx(score.missed_speech_seconds as f32, 0.0);
        approx(score.false_alarm_seconds as f32, 0.0);
        approx(score.confusion_seconds as f32, 0.0);
    }

    #[test]
    fn time_weighted_der_counts_a_missed_brief_overlapping_speaker() {
        let reference = vec![
            RefSeg {
                start: 0.0,
                end: 2.0,
                speaker: "A".into(),
            },
            RefSeg {
                start: 0.5,
                end: 0.75,
                speaker: "brief-B".into(),
            },
        ];
        let hypothesis = vec![RefSeg {
            start: 0.0,
            end: 2.0,
            speaker: "only-A".into(),
        }];
        let score = time_weighted_der(&reference, &hypothesis);
        approx(score.reference_speaker_seconds as f32, 2.25);
        approx(score.missed_speech_seconds as f32, 0.25);
        approx(score.der as f32, 0.25 / 2.25);
    }

    #[test]
    fn time_weighted_der_separates_false_alarm_and_confusion() {
        let reference = vec![
            RefSeg {
                start: 0.0,
                end: 1.0,
                speaker: "A".into(),
            },
            RefSeg {
                start: 1.0,
                end: 2.0,
                speaker: "B".into(),
            },
        ];
        let hypothesis = vec![
            RefSeg {
                start: 0.0,
                end: 2.0,
                speaker: "merged".into(),
            },
            RefSeg {
                start: 2.0,
                end: 3.0,
                speaker: "noise".into(),
            },
        ];
        let score = time_weighted_der(&reference, &hypothesis);
        approx(score.confusion_seconds as f32, 1.0);
        approx(score.false_alarm_seconds as f32, 1.0);
        approx(score.missed_speech_seconds as f32, 0.0);
        approx(score.der as f32, 1.0);
    }
}
