//! LUM-0103 / session-5 W8 — sub-floor turn instrumentation.
//!
//! The handoff records that "sub-row acoustic decisions are not observable
//! offline" because nothing in the persisted schema sits below one
//! `speaker_id` per row, and no per-meeting embedding is ever written to disk.
//! Every conclusion about *why* a row is unattributed has therefore been an
//! inference from aggregate counts, and four such inferences have already been
//! retracted in this ticket.
//!
//! This harness makes the acoustic timeline observable. It replays a 16 kHz
//! mono WAV through the **exact production seam** —
//!
//! * the same non-overlapping local-context schedule the live path uses
//!   (`embedding_worker::local_context_start_ms`, i.e. `[k·cad, (k+1)·cad)`),
//! * the same [`PyannoteSegmenter::speaker_turns`] projection, and
//! * the same [`SpeakerEmbedder::embed_turn_16k`],
//!
//! — and dumps, per context, EVERY maximal single-local-speaker run pyannote
//! found, flagged `kept` (cleared `MIN_TURN_SAMPLES`, so it reaches the
//! embedder and the local speaker timeline) or discarded. For each discarded
//! run it additionally embeds a **padded** slice: the same run widened
//! symmetrically with real adjacent audio to the embedding floor. That is the
//! candidate fix, measured rather than assumed — a padded embedding that turns
//! out to be near-identical to its neighbour's is contamination, not evidence.
//!
//! Nothing here is compiled into product builds (`#![cfg(test)]`), and the test
//! is `#[ignore]`d: it needs the on-disk ONNX models and a real recording.
//!
//! ```text
//! LUMEN_W8_WAV=/path/to/meeting-16k.wav \
//! LUMEN_W8_OUT=/path/to/dump.json \
//!   cargo test -p lumen speaker_engine::subfloor_probe -- --ignored --nocapture
//! ```
#![cfg(test)]

use std::io::Write as _;
use std::path::Path;

use super::embedder::{self, SpeakerEmbedder, MIN_EMBED_SAMPLES};
use super::segmentation::{self, PyannoteSegmenter};

/// Mirrors the live default (`live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`).
const DEFAULT_CADENCE_MS: i64 = 4_000;

fn env_i64(key: &str, default: i64) -> i64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(default)
}

/// Spec-compliant 16 kHz mono PCM-16 reader (the harness input is produced by
/// `ffmpeg -ac 1 -ar 16000`, which back-patches its sizes correctly; the
/// tolerant reader in `der_eval` exists for Lumen's own streaming writer).
fn read_wav_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| format!("open wav: {e}"))?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate != 16_000 || spec.bits_per_sample != 16 {
        return Err(format!(
            "expected 16 kHz mono s16, got {} ch / {} Hz / {} bits",
            spec.channels, spec.sample_rate, spec.bits_per_sample
        ));
    }
    let samples: Result<Vec<i16>, _> = reader.samples::<i16>().collect();
    let samples = samples.map_err(|e| format!("read samples: {e}"))?;
    Ok(samples
        .into_iter()
        .map(|s| s as f32 / 32768.0)
        .collect::<Vec<f32>>())
}

fn json_embedding(v: &[f32]) -> String {
    let mut s = String::with_capacity(v.len() * 9);
    s.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{x:.6}"));
    }
    s.push(']');
    s
}

/// Widen `[a, b)` symmetrically with real adjacent audio until it reaches the
/// embedding floor, clamped to the file. Returns `None` when the file itself is
/// shorter than the floor. This is deliberately the same shape as the existing
/// `push_padded_candidate` spike, except the padding comes from the WHOLE
/// recording rather than the 4 s context, so the pad is never zeros.
fn pad_to_floor(a: usize, b: usize, total: usize) -> Option<(usize, usize)> {
    if total < MIN_EMBED_SAMPLES {
        return None;
    }
    if b - a >= MIN_EMBED_SAMPLES {
        return Some((a, b));
    }
    let missing = MIN_EMBED_SAMPLES - (b - a);
    let left = missing / 2;
    let start = a.saturating_sub(left);
    let end = (start + MIN_EMBED_SAMPLES).min(total);
    let start = end.saturating_sub(MIN_EMBED_SAMPLES);
    Some((start, end))
}

/// Context schedule to replay.
///
/// By default this is the *designed* cadence grid `[k·cad, (k+1)·cad)`, which is
/// what the live path produces once LUM-0163 is fixed. `LUMEN_W8_CONTEXTS` points
/// at a `start_ms,end_ms` per line file so the harness can instead replay the
/// schedule production *actually* ran — the grid plus one off-grid `[end−cad,
/// end]` context per vendor final ≥ `MIN_EMBED_TURN_MS`. Comparing the two is the
/// only way to price the LUM-0163 fix rather than assume it is free.
fn load_contexts(total: usize, cadence_ms: i64) -> Vec<(usize, usize)> {
    let ms_to_sample = |ms: i64| -> usize { ((ms.max(0) as usize) * 16_000) / 1000 };
    if let Ok(path) = std::env::var("LUMEN_W8_CONTEXTS") {
        let text = std::fs::read_to_string(&path).expect("read LUMEN_W8_CONTEXTS");
        let mut v = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (a, b) = line.split_once(',').expect("expected `start_ms,end_ms`");
            let cs = ms_to_sample(a.trim().parse::<i64>().expect("start_ms"));
            let ce = ms_to_sample(b.trim().parse::<i64>().expect("end_ms")).min(total);
            if ce > cs {
                v.push((cs, ce));
            }
        }
        eprintln!("[w8] replaying {} explicit contexts from {path}", v.len());
        return v;
    }
    let ctx_samples = ((cadence_ms as usize) * 16_000) / 1000;
    (0..total.div_ceil(ctx_samples))
        .map(|k| (k * ctx_samples, ((k + 1) * ctx_samples).min(total)))
        .collect()
}

#[test]
#[ignore = "W8 acoustic-timeline dump — needs the on-disk ONNX models and a real 16 kHz WAV; run with --ignored"]
fn dump_subfloor_turn_timeline() {
    let Ok(wav) = std::env::var("LUMEN_W8_WAV") else {
        eprintln!("[w8] set LUMEN_W8_WAV to a 16 kHz mono WAV");
        return;
    };
    let out = std::env::var("LUMEN_W8_OUT").unwrap_or_else(|_| "/tmp/lumen-w8-dump.json".into());
    let cadence_ms = env_i64("LUMEN_W8_CADENCE_MS", DEFAULT_CADENCE_MS).max(1);
    let max_secs = env_i64("LUMEN_W8_MAX_SECS", 0);

    let mut pcm = read_wav_16k_mono(Path::new(&wav)).expect("read 16k wav");
    if max_secs > 0 {
        pcm.truncate((max_secs as usize) * 16_000);
    }
    let total = pcm.len();
    eprintln!(
        "[w8] {} — {} samples ({:.2} s), cadence {} ms",
        wav,
        total,
        total as f64 / 16_000.0,
        cadence_ms
    );

    let seg_path = segmentation::segmentation_model_path().expect("seg model path");
    let emb_path = embedder::embedding_model_path().expect("embed model path");
    assert!(seg_path.is_file(), "missing {}", seg_path.display());
    assert!(emb_path.is_file(), "missing {}", emb_path.display());
    let segmenter = PyannoteSegmenter::load(&seg_path).expect("load segmenter");
    let embedder = SpeakerEmbedder::load(&emb_path).expect("load embedder");

    let contexts = load_contexts(total, cadence_ms);
    let n_contexts = contexts.len();

    let mut f = std::fs::File::create(&out).expect("create dump");
    writeln!(
        f,
        "{{\"wav\":{:?},\"total_samples\":{total},\"cadence_ms\":{cadence_ms},\
         \"min_turn_samples\":{MIN_EMBED_SAMPLES},\"runs\":[",
        wav
    )
    .unwrap();

    let (mut n_runs, mut n_kept, mut n_sub, mut n_pad_ok) = (0usize, 0usize, 0usize, 0usize);
    let (mut kept_samples, mut sub_samples) = (0usize, 0usize);
    let mut first = true;
    let t0 = std::time::Instant::now();

    for (k, &(cs, ce)) in contexts.iter().enumerate() {
        if ce <= cs {
            continue;
        }
        // The live worker hands the segmenter exactly this slice; run offsets
        // come back relative to it.
        let runs = match segmenter.mask_runs_unfiltered(&pcm[cs..ce]) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("[w8] ctx {k}: segmentation failed: {e}");
                continue;
            }
        };
        for (ra, rb, mask) in runs {
            let (a, b) = (cs + ra, cs + rb);
            let dur = b - a;
            // Silence (mask 0) and overlap (popcount >= 2) never become turns
            // at all; they are dumped as spans so an unattributed transcript row
            // can be assigned a CAUSE rather than a guess.
            if mask.count_ones() != 1 {
                if !first {
                    writeln!(f, ",").unwrap();
                }
                first = false;
                write!(
                    f,
                    "{{\"ctx\":{k},\"a\":{a},\"b\":{b},\"mask\":{mask},\"kept\":false,\"nonspeech\":true}}"
                )
                .unwrap();
                continue;
            }
            n_runs += 1;
            let kept = dur >= MIN_EMBED_SAMPLES;
            if kept {
                n_kept += 1;
                kept_samples += dur;
            } else {
                n_sub += 1;
                sub_samples += dur;
            }
            // Production embedding of the production range (kept runs only —
            // this is byte-identical to what the live worker embeds).
            let emb = if kept {
                embedder.embed_turn_16k(&pcm[a..b]).ok().flatten()
            } else {
                None
            };
            // Candidate-fix embedding: the same run padded with real adjacent
            // audio to the floor. Computed for sub-floor runs only.
            let (pad_range, pad_emb) = if kept {
                (None, None)
            } else {
                match pad_to_floor(a, b, total) {
                    Some((pa, pb)) => {
                        let e = embedder.embed_turn_16k(&pcm[pa..pb]).ok().flatten();
                        if e.is_some() {
                            n_pad_ok += 1;
                        }
                        (Some((pa, pb)), e)
                    }
                    None => (None, None),
                }
            };
            if !first {
                writeln!(f, ",").unwrap();
            }
            first = false;
            write!(
                f,
                "{{\"ctx\":{k},\"a\":{a},\"b\":{b},\"mask\":{mask},\"kept\":{kept}"
            )
            .unwrap();
            if let Some((pa, pb)) = pad_range {
                write!(f, ",\"pa\":{pa},\"pb\":{pb}").unwrap();
            }
            if let Some(e) = &emb {
                write!(f, ",\"emb\":{}", json_embedding(e)).unwrap();
            }
            if let Some(e) = &pad_emb {
                write!(f, ",\"pemb\":{}", json_embedding(e)).unwrap();
            }
            write!(f, "}}").unwrap();
        }
        if k % 50 == 0 {
            eprintln!(
                "[w8] ctx {k}/{n_contexts} runs={n_runs} kept={n_kept} sub={n_sub} \
                 ({:.1}s elapsed)",
                t0.elapsed().as_secs_f64()
            );
        }
    }
    writeln!(f, "\n]}}").unwrap();
    f.flush().unwrap();

    eprintln!(
        "[w8] DONE {out}: contexts={n_contexts} runs={n_runs} kept={n_kept} \
         sub_floor={n_sub} padded_embedded={n_pad_ok}"
    );
    eprintln!(
        "[w8] kept speech {:.2}s / sub-floor speech {:.2}s ({:.2}% of found speech discarded)",
        kept_samples as f64 / 16_000.0,
        sub_samples as f64 / 16_000.0,
        100.0 * sub_samples as f64 / (kept_samples + sub_samples).max(1) as f64
    );
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn pad_to_floor_widens_symmetrically_and_stays_in_file() {
        // A 0.5 s run in the middle of a long file widens to exactly the floor.
        let (a, b) = (100_000usize, 108_000usize);
        let (pa, pb) = pad_to_floor(a, b, 500_000).expect("padded");
        assert_eq!(pb - pa, MIN_EMBED_SAMPLES);
        assert!(pa <= a && pb >= b, "pad must contain the run");
        // A run at the very start cannot pad left; it must still reach the floor.
        let (pa, pb) = pad_to_floor(0, 4_000, 500_000).expect("padded at head");
        assert_eq!(pa, 0);
        assert_eq!(pb, MIN_EMBED_SAMPLES);
        // A run at the very end cannot pad right.
        let (pa, pb) = pad_to_floor(496_000, 500_000, 500_000).expect("padded at tail");
        assert_eq!(pb, 500_000);
        assert_eq!(pb - pa, MIN_EMBED_SAMPLES);
        // Already at/over the floor: unchanged.
        assert_eq!(
            pad_to_floor(0, MIN_EMBED_SAMPLES + 5, 500_000),
            Some((0, MIN_EMBED_SAMPLES + 5))
        );
        // Shorter than the floor overall: impossible.
        assert_eq!(pad_to_floor(0, 10, 1_000), None);
    }
}
