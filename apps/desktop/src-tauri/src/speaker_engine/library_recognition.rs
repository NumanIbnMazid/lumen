//! The gate that measures IDENTIFICATION, not clustering (LUM-0245).
//!
//! Every other acoustic gate in this repository asks whether the engine can
//! tell voices apart. `speaker-harness.sh` scores DER and B-cubed F1 over
//! LibriSpeech and AMI; `meetingCaptionQuality` and friends score captures; the
//! paid `live_vendor_session` legs drive real vendors. Not one of them loads an
//! enrolled voice library, so not one of them can observe the question the
//! product is actually asked: **is this the person whose name I already have?**
//!
//! That blind spot is why "a name is in the library and Lumen still prints
//! Speaker 2" survived so many rounds of work. It was never a hard bug. It was
//! an unmeasured one — the gates went green because they were scoring a
//! different question.
//!
//! This leg closes it, on committed public audio, with no vendor key, no
//! network and no private data:
//!
//! 1. Each LibriSpeech reader's own file is split in half. The FIRST half is
//!    enrolled into a synthetic library under that reader's id.
//! 2. The SECOND halves are held out, so no enrolled audio is ever also test
//!    audio and a match cannot be an artifact of scoring a voice against its
//!    own recording.
//! 3. Each held-out turn is driven through the production engine with the
//!    library loaded, and asked who it is.
//!
//! The reader id is the filename, so "named correctly" is exact rather than a
//! proxy.

use std::path::Path;

use super::der_eval::load_16k;
use super::embedder::{self, SpeakerEmbedder, MAX_EMBED_SAMPLES, MIN_EMBED_SAMPLES};
use super::SpeakerEngine;

const SR: usize = 16_000;

/// Every file in `fixtures/audio/librispeech/` is one reader whose id is its
/// filename, which is what makes truth exact here.
fn reader_files(root: &Path) -> Vec<(String, std::path::PathBuf)> {
    let dir = root.join("fixtures/audio/librispeech");
    let mut out: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
                .filter_map(|e| {
                    let path = e.path();
                    let id = path.file_stem()?.to_str()?.to_string();
                    Some((id, path))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn l2(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

/// Average a reader's enrollment half into one profile vector, the way the
/// product folds several turns into one voiceprint.
fn enroll(emb: &SpeakerEmbedder, pcm: &[f32]) -> Option<Vec<f32>> {
    let mut centroid: Vec<f32> = Vec::new();
    let mut count = 0f32;
    for chunk in pcm.chunks(MAX_EMBED_SAMPLES) {
        if chunk.len() < MIN_EMBED_SAMPLES {
            continue;
        }
        let Ok(Some(mut e)) = emb.embed_turn_16k(chunk) else {
            continue;
        };
        l2(&mut e);
        if centroid.is_empty() {
            centroid = e;
        } else {
            for (acc, x) in centroid.iter_mut().zip(e.iter()) {
                *acc = (*acc * count + *x) / (count + 1.0);
            }
            l2(&mut centroid);
        }
        count += 1.0;
    }
    (!centroid.is_empty()).then_some(centroid)
}

/// Turn lengths the leg scores separately, in milliseconds.
///
/// The reported symptom is that identification "happens more when the
/// transcription chunk is small", so chunk size is the axis this gate has to
/// vary rather than a constant it happens to pick. The shortest entry sits just
/// above the embedder's own 1.2 s floor, which is the smallest turn the product
/// will ever try to recognise at all.
const TURN_LENGTHS_MS: &[usize] = &[1_300, 2_000, 3_000, 5_000];

/// The share of held-out turns that must come back under the RIGHT name, at the
/// WORST chunk length.
///
/// Deliberately below 100%: a turn can be a breath or a second of unusually
/// atypical speech, and the product's answer there is "unknown", not a guess.
/// Refusing is correct, and a gate demanding perfection would be failed by the
/// very caution this engine is built around.
///
/// Calibrated between measured points rather than picked, and ratcheted once.
/// At the shortest chunk (1.3 s) this scores **96.7%** today; with
/// cohort-normalised matching disabled it scores **73.3%** — the defect this
/// leg exists to catch, where a known voice is refused because a fixed cosine
/// floor does not transfer between the enrollment condition and the room.
///
/// 0.90 sits clear of both: 6.7 points of headroom above today, and it fails
/// that regression by nearly 17. The measurement is deterministic — committed
/// audio, pinned model, fixed split — so the headroom is not absorbing noise,
/// and the floor is meant to move up with the number rather than stay where it
/// was first set.
const MIN_CORRECTLY_NAMED_SHARE: f64 = 0.90;

/// A wrong name is a different failure from a refusal, and far worse: it puts
/// words in somebody's mouth. Held separately and much tighter.
const MAX_WRONG_NAME_SHARE: f64 = 0.05;

#[test]
#[ignore = "needs the ONNX embedding model; driven by scripts/speaker-harness.sh"]
fn an_enrolled_voice_is_recognised_by_name_on_held_out_audio() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let readers = reader_files(&root);
    assert!(
        readers.len() >= 4,
        "need several readers for a name choice to mean anything; found {}",
        readers.len()
    );

    // A candidate embedder can be scored against the shipped one without
    // touching the product: same fixtures, same split, same assertions, so the
    // only thing that moved is the model. `LUMEN_EVAL_EMBEDDER` is a path to an
    // alternative ONNX export (the token-free sherpa-onnx speaker-recognition
    // release publishes several). Unset, this scores what ships.
    let model = match std::env::var("LUMEN_EVAL_EMBEDDER") {
        Ok(path) if !path.trim().is_empty() => {
            println!("scoring CANDIDATE embedder: {path}");
            std::path::PathBuf::from(path)
        }
        _ => embedder::ensure_embedding_model_available().expect("embedding model"),
    };
    let emb = SpeakerEmbedder::load(&model).expect("load embedder");

    let mut library: Vec<(String, Vec<f32>)> = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut held_out: Vec<(String, Vec<f32>)> = Vec::new();
    for (id, path) in &readers {
        let Ok(pcm) = load_16k(path) else { continue };
        if pcm.len() < 4 * MIN_EMBED_SAMPLES {
            continue;
        }
        let mid = pcm.len() / 2;
        let Some(profile) = enroll(&emb, &pcm[..mid]) else {
            continue;
        };
        library.push((id.clone(), profile));
        names.push((id.clone(), format!("Reader {id}")));
        held_out.push((id.clone(), pcm[mid..].to_vec()));
    }
    assert!(
        library.len() >= 4,
        "enrolled too few readers to test against: {}",
        library.len()
    );
    println!(
        "enrolled {} readers, held out the second half of each",
        library.len()
    );

    let mut worst: Option<(usize, f64, f64)> = None;
    let (mut correct, mut wrong, mut refused) = (0usize, 0usize, 0usize);

    for &turn_ms in TURN_LENGTHS_MS {
        let turn_samples = turn_ms * SR / 1000;
        // A fresh engine per length so one length's clusters cannot teach the
        // next; each measurement stands alone.
        let engine = SpeakerEngine::new(format!("library-recognition-{turn_ms}"));
        engine.load_profile_embeddings(library.clone());
        engine.load_profile_names(names.clone());

        let (mut c, mut w, mut r) = (0usize, 0usize, 0usize);
        for (index, (truth, pcm)) in held_out.iter().enumerate() {
            for (turn, chunk) in pcm.chunks(turn_samples).enumerate() {
                if chunk.len() < MIN_EMBED_SAMPLES {
                    continue;
                }
                let Ok(Some(mut e)) = emb.embed_turn_16k(chunk) else {
                    continue;
                };
                l2(&mut e);
                // A fresh cluster per turn: whether ONE turn of a known voice is
                // recognised is exactly what a meeting asks the first time
                // somebody speaks.
                let label = format!("R{index}-T{turn}");
                let Some(resolved) = engine.resolve_label(&label) else {
                    continue;
                };
                engine.attach_embedding_to_cluster(&resolved.cluster_id, &e, true);
                match engine.apply_acoustic_recognition(&resolved.cluster_id) {
                    Some(rec) if rec.profile_id == *truth => c += 1,
                    Some(_) => w += 1,
                    None => {
                        r += 1;
                        // Why was it refused? A refusal driven by a tight
                        // cohort is a different thing from a weak match, and
                        // only the second one is the engine being right.
                        let mut sims: Vec<f32> = library
                            .iter()
                            .map(|(_, v)| super::gates::cosine_similarity(&e, v))
                            .collect();
                        let truth_cos = library
                            .iter()
                            .find(|(id, _)| id == truth)
                            .map(|(_, v)| super::gates::cosine_similarity(&e, v))
                            .unwrap_or(0.0);
                        sims.sort_by(|a, b| b.partial_cmp(a).unwrap());
                        let best = sims[0];
                        let others: Vec<f32> = sims[1..].to_vec();
                        let z = super::gates::cohort_z_score(best, &others).unwrap_or(f32::NAN);
                        println!(
                            "      refused: truth {truth} turn {turn}  cos_to_truth {truth_cos:.3}  best {best:.3}  runner {:.3}  z {z:.2}",
                            sims.get(1).copied().unwrap_or(0.0)
                        );
                    }
                }
            }
        }
        let n = c + w + r;
        if n == 0 {
            println!("  {turn_ms:>5} ms turns: none long enough to test");
            continue;
        }
        let named = c as f64 / n as f64;
        let wrongly = w as f64 / n as f64;
        println!(
            "  {turn_ms:>5} ms turns: {n:>3} turns, correct {c} ({:.1}%), wrong {w} ({:.1}%), refused {r}",
            100.0 * named,
            100.0 * wrongly
        );
        if worst.is_none_or(|(_, worst_named, _)| named < worst_named) {
            worst = Some((turn_ms, named, wrongly));
        }
        correct += c;
        wrong += w;
        refused += r;
    }

    // Does recognition hold as the library GROWS? The whole case for
    // cohort-normalised matching is that it is scale-free — the old fixed
    // cosine floor was not, and "one threshold cannot encode expected roster
    // size" is on record as a reason it failed. A field library is already 32
    // voices and only ever grows, so this is the claim that has to hold.
    println!("\n=== recognition vs library size, at the shortest chunk ===");
    let short_samples = TURN_LENGTHS_MS[0] * SR / 1000;
    for roster in [4usize, 8, 12, 16, 20] {
        if roster > library.len() {
            continue;
        }
        let subset: Vec<(String, Vec<f32>)> = library[..roster].to_vec();
        let subset_names: Vec<(String, String)> = names[..roster].to_vec();
        let engine = SpeakerEngine::new(format!("roster-{roster}"));
        engine.load_profile_embeddings(subset.clone());
        engine.load_profile_names(subset_names);
        let (mut c, mut w, mut r) = (0usize, 0usize, 0usize);
        // Only readers actually IN this roster can be recognised; scoring the
        // others would measure "refuses a stranger", a different question.
        for (index, (truth, pcm)) in held_out.iter().enumerate().take(roster) {
            for (turn, chunk) in pcm.chunks(short_samples).enumerate() {
                if chunk.len() < MIN_EMBED_SAMPLES {
                    continue;
                }
                let Ok(Some(mut e)) = emb.embed_turn_16k(chunk) else {
                    continue;
                };
                l2(&mut e);
                let label = format!("RS{roster}-{index}-{turn}");
                let Some(resolved) = engine.resolve_label(&label) else {
                    continue;
                };
                engine.attach_embedding_to_cluster(&resolved.cluster_id, &e, true);
                match engine.apply_acoustic_recognition(&resolved.cluster_id) {
                    Some(rec) if rec.profile_id == *truth => c += 1,
                    Some(_) => w += 1,
                    None => r += 1,
                }
            }
        }
        let n = c + w + r;
        if n > 0 {
            println!(
                "  {roster:>2} enrolled voices: {n:>3} turns, correct {:.1}%, wrong {:.1}%",
                100.0 * c as f64 / n as f64,
                100.0 * w as f64 / n as f64
            );
        }
    }

    let total = correct + wrong + refused;
    assert!(total > 0, "no held-out turn was long enough to test");
    let named_share = correct as f64 / total as f64;
    let wrong_share = wrong as f64 / total as f64;

    println!("\nacross every turn length: {total} turns");
    println!("  named correctly {correct} ({:.1}%)", 100.0 * named_share);
    println!("  named WRONG     {wrong} ({:.1}%)", 100.0 * wrong_share);
    println!(
        "  refused         {refused} ({:.1}%)",
        100.0 * refused as f64 / total as f64
    );

    // The floors bind the WORST chunk length, not the average. Averaging would
    // let a comfortable 5 s result hide a broken 1.3 s one, which is precisely
    // the shape of the reported complaint.
    let (worst_ms, worst_named, worst_wrong) = worst.expect("at least one turn length scored");
    println!(
        "  worst length: {worst_ms} ms at {:.1}% correct",
        100.0 * worst_named
    );

    assert!(
        worst_wrong <= MAX_WRONG_NAME_SHARE,
        "a wrong name puts words in somebody's mouth: at {worst_ms} ms turns, {:.1}% came back as \
         the wrong reader (budget {:.1}%)",
        100.0 * worst_wrong,
        100.0 * MAX_WRONG_NAME_SHARE
    );
    assert!(
        worst_named >= MIN_CORRECTLY_NAMED_SHARE,
        "the enrolled library is not being used: only {:.1}% of held-out turns came back under \
         the right reader's name at {worst_ms} ms turns (floor {:.1}%). Every other acoustic gate \
         here scores clustering and stays green through exactly this failure.",
        100.0 * worst_named,
        100.0 * MIN_CORRECTLY_NAMED_SHARE
    );
}

/// Regenerates `reference_cohort.rs`'s vectors. Run this when — and only when —
/// the embedding model changes: those vectors live in one model's space and are
/// refused outright by `reference_cohort_for` if the tag no longer matches.
///
/// Prints `ROW <comma-separated f32>` per reference; paste them into the
/// `REFERENCE_COHORT` table. Deliberately reads only the FIRST half of each
/// excerpt, the same half the identification gate enrols from, so no reference
/// ever contains audio that gate holds out.
#[test]
#[ignore = "regenerates the bundled cohort; only needed on an embedder change"]
fn generate_reference_cohort() {
    use super::der_eval::load_16k;
    use super::embedder::{self, SpeakerEmbedder, MAX_EMBED_SAMPLES, MIN_EMBED_SAMPLES};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dir = root.join("fixtures/audio/librispeech");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "wav"))
        .collect();
    files.sort();
    let model = embedder::ensure_embedding_model_available().unwrap();
    let emb = SpeakerEmbedder::load(&model).unwrap();
    let mut out = Vec::new();
    for f in files.iter().take(16) {
        let pcm = load_16k(f).unwrap();
        // First half only — the same half the identification gate ENROLS from,
        // so the cohort never contains audio the gate holds out.
        let half = &pcm[..pcm.len() / 2];
        let take = half.len().min(MAX_EMBED_SAMPLES);
        if take < MIN_EMBED_SAMPLES {
            continue;
        }
        if let Ok(Some(mut v)) = emb.embed_turn_16k(&half[..take]) {
            let n: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            for x in v.iter_mut() {
                *x /= n;
            }
            out.push(v);
        }
    }
    println!("COHORT_COUNT {}", out.len());
    for v in &out {
        println!(
            "ROW {}",
            v.iter()
                .map(|x| format!("{x:.4}"))
                .collect::<Vec<_>>()
                .join(",")
        );
    }
}

/// True speech lengths for the sub-floor leg, in milliseconds.
///
/// All three are BELOW [`MIN_EMBED_SAMPLES`] (1.2 s). That is the point. The
/// leg above starts at 1.3 s because that was taken to be "the smallest turn
/// the product will ever try to recognise at all" — and in a clean corpus it
/// is. In a real meeting it is not: the AMI truth layer puts the **median turn
/// at 0.94 s**, so more than half of all real turns land here, and the product
/// does not refuse them. `segmentation.rs` pads them up to the floor, and its
/// own comment says the fallback "can hand the embedder audio that pyannote
/// itself marked as a DIFFERENT local speaker".
///
/// So the gate above is green partly because it never reaches the case that
/// fails. This one reaches it.
const SUB_FLOOR_TURN_MS: &[usize] = &[600, 900, 1_100];

/// Builds the contaminated window `embedding_window` produces when a run is
/// shorter than the floor and the only audio available to borrow belongs to
/// somebody else: the real speech, then a neighbour's voice appended until the
/// window reaches [`MIN_EMBED_SAMPLES`].
///
/// This is `embed_crossed_speaker == true` — the strong contamination LUM-0265
/// named, not the benign silence/same-speaker padding.
fn pad_across_speaker(speech: &[f32], neighbour: &[f32]) -> Option<Vec<f32>> {
    if speech.len() >= MIN_EMBED_SAMPLES {
        return None;
    }
    let needed = MIN_EMBED_SAMPLES - speech.len();
    if neighbour.len() < needed {
        return None;
    }
    let mut window = Vec::with_capacity(MIN_EMBED_SAMPLES);
    window.extend_from_slice(speech);
    window.extend_from_slice(&neighbour[..needed]);
    Some(window)
}

/// Why the fraction guard refuses instead of demanding a better score.
///
/// The obvious cheaper design is to keep deciding on a half-borrowed window but
/// require a stronger match — a higher cosine, or a higher cohort z-score. This
/// measures whether any such bar could exist, and it cannot:
///
/// ```text
/// 600 ms speech + 600 ms of a neighbour, nearest-library scoring:
///   top-1 is the true speaker : n=38 cos[med 0.496] z[min 2.29 med 4.05 max 6.10]
///   top-1 is somebody else    : n=42 cos[med 0.468] z[min 1.75 med 3.52 max 7.56]
/// ```
///
/// The distributions overlap almost entirely, and the *wrong* answers reach a
/// higher z than the best right one. That is not a calibration failure — when
/// half the window is somebody else's voice, the embedding genuinely resembles
/// that person, so a confident score for the wrong name is the correct output
/// of the scorer being asked the wrong question.
///
/// So there is no threshold to tune. The only sound response to a window that
/// is mostly not this speaker is to decline to use it for identity, which is
/// what `MAX_BORROWED_FRACTION_FOR_IDENTITY` does. Kept as a test so that if a
/// future embedder does separate them, this starts telling us.
#[test]
#[ignore = "needs the ONNX embedding model; driven by scripts/speaker-harness.sh"]
fn no_score_threshold_can_separate_a_half_borrowed_window() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let readers = reader_files(&root);
    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let emb = SpeakerEmbedder::load(&model).expect("load embedder");

    let mut library: Vec<(String, Vec<f32>)> = Vec::new();
    let mut held_out: Vec<(String, Vec<f32>)> = Vec::new();
    for (id, path) in &readers {
        let Ok(pcm) = load_16k(path) else { continue };
        if pcm.len() < 4 * MIN_EMBED_SAMPLES {
            continue;
        }
        let mid = pcm.len() / 2;
        let Some(profile) = enroll(&emb, &pcm[..mid]) else {
            continue;
        };
        library.push((id.clone(), profile));
        held_out.push((id.clone(), pcm[mid..].to_vec()));
    }

    let mut right: Vec<(f32, f32)> = Vec::new();
    let mut wrong: Vec<(f32, f32)> = Vec::new();
    let speech_samples = 600 * SR / 1000;
    for (index, (truth, pcm)) in held_out.iter().enumerate() {
        let (_, neighbour_pcm) = &held_out[(index + 1) % held_out.len()];
        for chunk in pcm.chunks(speech_samples).take(4) {
            if chunk.len() < speech_samples {
                continue;
            }
            let Some(window) = pad_across_speaker(chunk, neighbour_pcm) else {
                continue;
            };
            let Ok(Some(mut e)) = emb.embed_turn_16k(&window) else {
                continue;
            };
            l2(&mut e);
            let mut scored: Vec<(String, f32)> = library
                .iter()
                .map(|(id, v)| (id.clone(), super::gates::cosine_similarity(&e, v)))
                .collect();
            scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let best = scored[0].clone();
            let others: Vec<f32> = scored[1..].iter().map(|(_, c)| *c).collect();
            let z = super::gates::cohort_z_score(best.1, &others).unwrap_or(f32::NAN);
            if best.0 == *truth {
                right.push((best.1, z));
            } else {
                wrong.push((best.1, z));
            }
        }
    }
    let stat = |v: &[(f32, f32)], name: &str| {
        if v.is_empty() {
            println!("  {name}: none");
            return;
        }
        let mut cos: Vec<f32> = v.iter().map(|(c, _)| *c).collect();
        let mut zs: Vec<f32> = v.iter().map(|(_, z)| *z).collect();
        cos.sort_by(|a, b| a.partial_cmp(b).unwrap());
        zs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "  {name}: n={} cos[min {:.3} med {:.3} max {:.3}] z[min {:.2} med {:.2} max {:.2}]",
            v.len(),
            cos[0],
            cos[cos.len() / 2],
            cos[cos.len() - 1],
            zs[0],
            zs[zs.len() / 2],
            zs[zs.len() - 1],
        );
    };
    println!("600 ms speech + 600 ms of a neighbour, nearest-library scoring:");
    stat(&right, "top-1 is the true speaker  ");
    stat(&wrong, "top-1 is somebody else     ");

    let max_z = |v: &[(f32, f32)]| v.iter().map(|(_, z)| *z).fold(f32::MIN, f32::max);
    assert!(
        !right.is_empty() && !wrong.is_empty(),
        "both outcomes must occur for the comparison to mean anything"
    );
    assert!(
        max_z(&wrong) >= max_z(&right),
        "a wrong match still scores at least as confidently as the best right one \
         ({:.2} vs {:.2}); if this ever reverses, a score threshold becomes \
         possible and the blanket refusal in MAX_BORROWED_FRACTION_FOR_IDENTITY \
         should be revisited",
        max_z(&wrong),
        max_z(&right)
    );
}

/// The same contaminated windows, put through the path the product actually
/// takes: `embedding_worker::acoustic_candidate_for_turn` against a live
/// buffer's clusters, rather than the engine underneath it.
///
/// The leg below scores the engine and says so; it is deliberately not a
/// product claim. This one is. It builds the `SpeakerTurn` the segmenter would
/// have produced for a sub-floor run, with `embed_crossed_speaker` **false** —
/// the mask-approved case LUM-0265's guard does not cover — and asks what the
/// product decides, with and without LUM-0267's fraction guard, in one pass.
/// A threshold nobody can check is worth less than a comparison.
#[test]
#[ignore = "needs the ONNX embedding model; driven by scripts/speaker-harness.sh"]
fn the_fraction_guard_removes_wrong_names_from_the_product_path() {
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use crate::speaker_engine::embedding_worker::{
        acoustic_candidate_for_turn, borrowed_window_fraction, window_is_mostly_borrowed,
        MAX_BORROWED_FRACTION_FOR_IDENTITY,
    };
    use crate::speaker_engine::segmentation::SpeakerTurn;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let readers = reader_files(&root);
    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let emb = SpeakerEmbedder::load(&model).expect("load embedder");

    // One cluster per reader, seeded from that reader's enrollment half. In the
    // live buffer a cluster IS the identity, so "named as the wrong person"
    // means bound to a different reader's cluster.
    let buffer = LiveTranscriptBuffer::new("m-fraction-guard".into());
    let mut cluster_of: Vec<String> = Vec::new();
    let mut held_out: Vec<(String, Vec<f32>)> = Vec::new();
    for (id, path) in &readers {
        let Ok(pcm) = load_16k(path) else { continue };
        if pcm.len() < 4 * MIN_EMBED_SAMPLES {
            continue;
        }
        let mid = pcm.len() / 2;
        let Some(profile) = enroll(&emb, &pcm[..mid]) else {
            continue;
        };
        let Some(cluster) = buffer.assign_turn_acoustically(&profile) else {
            continue;
        };
        cluster_of.push(cluster);
        held_out.push((id.clone(), pcm[mid..].to_vec()));
    }
    assert!(
        cluster_of.len() >= 4,
        "need several distinct clusters for a wrong name to be possible; got {}",
        cluster_of.len()
    );
    println!("seeded {} clusters from enrollment audio", cluster_of.len());

    #[derive(Default)]
    struct Tally {
        correct: usize,
        wrong: usize,
        refused: usize,
    }

    let mut guarded = Tally::default();
    let mut unguarded = Tally::default();

    let mut guarded_lengths: Vec<usize> = Vec::new();
    let mut guarded_wrong_in_guarded_region = 0usize;
    let mut guarded_wrong_removed = 0usize;
    let mut borrowed_seen: Vec<String> = Vec::new();
    for &speech_ms in SUB_FLOOR_TURN_MS {
        let mut per_length = (Tally::default(), Tally::default());
        let speech_samples = speech_ms * SR / 1000;
        for (index, (_truth, pcm)) in held_out.iter().enumerate() {
            let (_, neighbour_pcm) = &held_out[(index + 1) % held_out.len()];
            let truth_cluster = &cluster_of[index];
            for chunk in pcm.chunks(speech_samples).take(4) {
                if chunk.len() < speech_samples {
                    continue;
                }
                let Some(window) = pad_across_speaker(chunk, neighbour_pcm) else {
                    continue;
                };
                let Ok(Some(mut e)) = emb.embed_turn_16k(&window) else {
                    continue;
                };
                l2(&mut e);

                // What the segmenter hands the worker for a sub-floor run: the
                // real speech, an embedding window padded out to the floor, and
                // every borrowed frame mask-approved.
                let turn = SpeakerTurn {
                    start: 0,
                    end: speech_samples,
                    embed_start: 0,
                    embed_end: MIN_EMBED_SAMPLES,
                    embed_crossed_speaker: false,
                };
                // Only the shortest bucket is past the threshold — 600 ms of
                // speech in a 1 200 ms window is half borrowed, while 900 ms is
                // a quarter and 1 100 ms is a twelfth. That is the point: the
                // guard is meant to be narrow, and this leg shows which lengths
                // it actually touches rather than assuming it touches all of
                // them.
                let borrowed = borrowed_window_fraction(&turn);
                let past_threshold = window_is_mostly_borrowed(&turn);
                if past_threshold && !guarded_lengths.contains(&speech_ms) {
                    guarded_lengths.push(speech_ms);
                }
                let share = format!("{borrowed:.2}");
                if !borrowed_seen.contains(&share) {
                    borrowed_seen.push(share);
                }
                match acoustic_candidate_for_turn(&buffer, &e, &turn) {
                    Some(c) if c == *truth_cluster => {
                        guarded.correct += 1;
                        per_length.1.correct += 1;
                    }
                    Some(_) => {
                        guarded.wrong += 1;
                        per_length.1.wrong += 1;
                        if past_threshold {
                            guarded_wrong_in_guarded_region += 1;
                        }
                    }
                    None => {
                        guarded.refused += 1;
                        per_length.1.refused += 1;
                    }
                }

                // The same audio and the same call with nothing borrowed, which
                // is what the guard used to see for every one of these turns.
                let unguarded_turn = SpeakerTurn {
                    end: MIN_EMBED_SAMPLES,
                    ..turn
                };
                assert_eq!(borrowed_window_fraction(&unguarded_turn), 0.0);
                match acoustic_candidate_for_turn(&buffer, &e, &unguarded_turn) {
                    Some(c) if c == *truth_cluster => {
                        unguarded.correct += 1;
                        per_length.0.correct += 1;
                    }
                    Some(_) => {
                        unguarded.wrong += 1;
                        per_length.0.wrong += 1;
                        if past_threshold {
                            guarded_wrong_removed += 1;
                        }
                    }
                    None => {
                        unguarded.refused += 1;
                        per_length.0.refused += 1;
                    }
                }
            }
        }
        println!(
            "  {speech_ms:>5} ms speech  off: correct {:>3} wrong {:>2} refused {:>3}   \
             on: correct {:>3} wrong {:>2} refused {:>3}",
            per_length.0.correct,
            per_length.0.wrong,
            per_length.0.refused,
            per_length.1.correct,
            per_length.1.wrong,
            per_length.1.refused,
        );
    }

    println!(
        "  guard off: correct {} wrong {} refused {}",
        unguarded.correct, unguarded.wrong, unguarded.refused
    );
    println!(
        "  guard on : correct {} wrong {} refused {}",
        guarded.correct, guarded.wrong, guarded.refused
    );
    println!(
        "  threshold: {MAX_BORROWED_FRACTION_FOR_IDENTITY:.3} of the window borrowed \
         (borrowed shares seen: {borrowed_seen:?}); lengths it refuses: {guarded_lengths:?} ms"
    );
    assert_eq!(
        guarded_lengths,
        vec![600],
        "the guard should touch only the half-borrowed bucket — if it starts \
         refusing 900 ms turns it has become the blunt trade LUM-0265 made"
    );

    assert!(
        unguarded.wrong > 0,
        "the unguarded path must still reproduce the wrong-name failure, or this \
         leg has stopped measuring the thing it exists for"
    );
    assert!(
        guarded.wrong < unguarded.wrong,
        "the guard must remove wrong names, got {} with it and {} without",
        guarded.wrong,
        unguarded.wrong
    );
    assert_eq!(
        guarded_wrong_in_guarded_region, 0,
        "no window past the threshold may name anybody — that is the whole guard"
    );
    // The residue is real and out of this guard's scope: 6 wrong names at 25%
    // and 8% borrowed, where the window is mostly the right speaker and the
    // engine simply mismatched. Widening the threshold to cover them would
    // refuse most sub-floor turns, which is the LUM-0265 trade. They belong to
    // the revision window and the over-split work, not here.
    assert_eq!(
        guarded.wrong,
        unguarded.wrong - guarded_wrong_removed,
        "accounting: every wrong name removed came from the guarded region"
    );
}

/// How much borrowed audio it takes to make the engine name the wrong person.
///
/// The owner reports two symptoms — "identifying one speaker as another wrong
/// speaker" and "saying just Speaker 1 instead of the name" — and neither
/// reproduces on the clean leg above, which scores 0.0% wrong at every length
/// it tests. This leg supplies the missing condition and finds the boundary.
///
/// **What this measures, precisely.** It calls the engine directly, so it sits
/// BENEATH `embedding_worker::acoustic_candidate_for_turn`, which already
/// refuses recognition when `SpeakerTurn::embed_crossed_speaker` is set
/// (LUM-0265). So a number here is not by itself a product defect: on the local
/// acoustic path that guard stands in front of it. What the number IS, is the
/// size of the thing that guard is holding back — and therefore how much rides
/// on the guard's premise being right.
///
/// **The premise, and why it is worth pinning.** That guard keys on a boolean:
/// did the window-growing walk have to include frames the mask never approved?
/// It does not key on *how much* was borrowed. This leg shows those are
/// different questions. At 25% borrowed the engine is still correct 77.5% of
/// the time and names the wrong person **zero** times; at 50% borrowed, correct
/// collapses to 31.2% and the *padding voice's own name* comes back on 26% of
/// turns. The cliff is between them.
///
/// That matters because a window can be heavily padded with mask-APPROVED
/// frames — pyannote saying "silence" or "same speaker" — and pyannote is
/// fallible in exactly the conditions meetings are made of. AMI carries ~19%
/// overlap, and a repository measurement found 92% of diarization error is
/// missed speech with 86% of that being overlap. Missed speech in the mask is
/// indistinguishable, here, from silence to borrow.
///
/// So the assertion is the safe-region one: below a third borrowed, no wrong
/// names. That is a real regression gate — it fails if the embedder, the
/// cohort normalisation, or the floor ever moves in a way that makes ordinary
/// padding unsafe — and it does not pretend to gate a path this leg cannot see.
/// The 50% row is recorded as evidence for the fraction-aware guard proposed in
/// LUM-0267, not asserted as a live defect.
#[test]
#[ignore = "needs the ONNX embedding model; driven by scripts/speaker-harness.sh"]
fn borrowed_audio_below_a_third_of_the_window_never_produces_a_wrong_name() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let readers = reader_files(&root);
    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let emb = SpeakerEmbedder::load(&model).expect("load embedder");

    let mut library: Vec<(String, Vec<f32>)> = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut held_out: Vec<(String, Vec<f32>)> = Vec::new();
    for (id, path) in &readers {
        let Ok(pcm) = load_16k(path) else { continue };
        if pcm.len() < 4 * MIN_EMBED_SAMPLES {
            continue;
        }
        let mid = pcm.len() / 2;
        let Some(profile) = enroll(&emb, &pcm[..mid]) else {
            continue;
        };
        library.push((id.clone(), profile));
        names.push((id.clone(), format!("Reader {id}")));
        held_out.push((id.clone(), pcm[mid..].to_vec()));
    }
    assert!(
        library.len() >= 4,
        "enrolled too few readers: {}",
        library.len()
    );
    println!(
        "enrolled {} readers; scoring turns BELOW the {} ms embedding floor",
        library.len(),
        MIN_EMBED_SAMPLES * 1000 / SR
    );

    let mut stole_the_neighbours_name = 0usize;
    /// Wrong names inside the region ordinary padding occupies. Anything at or
    /// under a third borrowed is a window the product routinely builds and does
    /// not specially distrust, so a wrong name here would be reachable in
    /// production rather than held back by the LUM-0265 guard.
    const SAFE_BORROW_FRACTION: f64 = 1.0 / 3.0;
    let mut stole_in_safe_region = 0usize;
    let mut worst_correct: Option<(usize, f64)> = None;

    for &turn_ms in SUB_FLOOR_TURN_MS {
        let speech_samples = turn_ms * SR / 1000;
        let engine = SpeakerEngine::new(format!("sub-floor-{turn_ms}"));
        engine.load_profile_embeddings(library.clone());
        engine.load_profile_names(names.clone());

        let (mut correct, mut neighbour, mut other_wrong, mut refused) = (0usize, 0, 0, 0);
        for (index, (truth, pcm)) in held_out.iter().enumerate() {
            // The neighbour is the next reader round the ring: a different,
            // ALSO ENROLLED voice, which is what makes a wrong name possible
            // rather than merely a miss.
            let (neighbour_id, neighbour_pcm) = &held_out[(index + 1) % held_out.len()];
            for (turn, chunk) in pcm.chunks(speech_samples).enumerate().take(4) {
                if chunk.len() < speech_samples {
                    continue;
                }
                let Some(window) = pad_across_speaker(chunk, neighbour_pcm) else {
                    continue;
                };
                let Ok(Some(mut e)) = emb.embed_turn_16k(&window) else {
                    continue;
                };
                l2(&mut e);
                let label = format!("SF{index}-T{turn}");
                let Some(resolved) = engine.resolve_label(&label) else {
                    continue;
                };
                engine.attach_embedding_to_cluster(&resolved.cluster_id, &e, true);
                match engine.apply_acoustic_recognition(&resolved.cluster_id) {
                    Some(rec) if rec.profile_id == *truth => correct += 1,
                    Some(rec) if rec.profile_id == *neighbour_id => {
                        neighbour += 1;
                        println!(
                            "      STOLE: {turn_ms} ms of {truth} padded with {neighbour_id} \
                             came back as {neighbour_id}"
                        );
                    }
                    Some(rec) => {
                        other_wrong += 1;
                        println!(
                            "      WRONG: {turn_ms} ms of {truth} came back as {}",
                            rec.profile_id
                        );
                    }
                    None => refused += 1,
                }
            }
        }
        let n = correct + neighbour + other_wrong + refused;
        if n == 0 {
            println!("  {turn_ms:>5} ms speech: nothing testable at this length");
            continue;
        }
        let share = correct as f64 / n as f64;
        println!(
            "  {turn_ms:>5} ms speech + {:>4} ms of a neighbour: {n:>3} turns, \
             correct {correct} ({:.1}%), neighbour's name {neighbour}, other wrong {other_wrong}, \
             unnamed {refused}",
            (MIN_EMBED_SAMPLES - speech_samples) * 1000 / SR,
            100.0 * share,
        );
        stole_the_neighbours_name += neighbour;
        let borrowed_fraction =
            (MIN_EMBED_SAMPLES - speech_samples) as f64 / MIN_EMBED_SAMPLES as f64;
        if borrowed_fraction <= SAFE_BORROW_FRACTION {
            stole_in_safe_region += neighbour;
        }
        if worst_correct.is_none_or(|(_, w)| share < w) {
            worst_correct = Some((turn_ms, share));
        }
    }

    if let Some((ms, share)) = worst_correct {
        println!(
            "  worst sub-floor length: {ms} ms at {:.1}% correct",
            100.0 * share
        );
    }
    println!(
        "  named as the padding voice, all lengths: {stole_the_neighbours_name} \
         (safe region asserted separately below)"
    );

    assert_eq!(
        stole_in_safe_region, 0,
        "a turn with less than a third of its embedding window borrowed came back \
         under the PADDING voice's name. That is the owner's 'speaker X identified \
         as speaker Y', and it happened inside the region ordinary padding lives \
         in — where `embed_crossed_speaker` is not necessarily set and nothing \
         downstream is holding it back. Being unsure is an acceptable answer here; \
         naming the wrong person is not."
    );
    assert!(
        stole_the_neighbours_name > 0,
        "no length produced a wrong name at all, so this leg is no longer reaching \
         the condition it exists to measure — check that the sub-floor lengths are \
         still below the {} ms embedding floor",
        MIN_EMBED_SAMPLES * 1000 / SR
    );
}
