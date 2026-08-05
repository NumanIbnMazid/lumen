//! What speaker identity does when the audio, or the vector derived from it,
//! is not what the models were trained on.
//!
//! Two layers are probed, because they fail differently:
//!
//! * **Vector layer** (fast, no models). A turn embedding that is not a finite
//!   unit-length vector is the dangerous case: the clustering state is
//!   long-lived, so one bad vector folded into a centroid does not spoil one
//!   row, it spoils that voice for the rest of the meeting.
//! * **Audio layer** (`--ignored`, needs the on-disk ONNX models). Silence,
//!   noise, tones and clipping must not manufacture participants. "A good
//!   number of unknown speakers" is the symptom users actually report, and a
//!   phantom cluster is how it starts.

use super::embedder::{self, SpeakerEmbedder};
use super::segmentation::{self, PyannoteSegmenter};
use super::SpeakerEngine;

const EMBED_DIM: usize = 256;

fn engine() -> SpeakerEngine {
    SpeakerEngine::new("m-degenerate".to_string())
}

/// A well-formed vector, distinct per `seed`, that clustering should accept.
fn healthy_embedding(seed: usize) -> Vec<f32> {
    (0..EMBED_DIM)
        .map(|i| {
            let phase = (i as f32) * 0.05 + (seed as f32) * 1.7;
            phase.sin()
        })
        .collect()
}

#[test]
fn a_non_finite_embedding_is_refused_rather_than_clustered() {
    for (name, embedding) in [
        ("all NaN", vec![f32::NAN; EMBED_DIM]),
        ("one NaN", {
            let mut v = healthy_embedding(1);
            v[7] = f32::NAN;
            v
        }),
        ("positive infinity", vec![f32::INFINITY; EMBED_DIM]),
        ("mixed infinity", {
            let mut v = healthy_embedding(2);
            v[0] = f32::INFINITY;
            v[1] = f32::NEG_INFINITY;
            v
        }),
    ] {
        let engine = engine();
        assert_eq!(
            engine.assign_turn_acoustically(&embedding),
            None,
            "{name} originated a voice"
        );
    }
}

/// The failure this guards against is not one mislabelled row.
///
/// A NaN centroid compares NaN against everything, and every `>` against NaN is
/// false — so the cluster stops matching its own speaker without ever being
/// removed. That person's next turn finds no match, originates another cluster,
/// and the meeting fills with one-row strangers. The test asserts the recovery
/// path directly: after garbage, the same voice must still land where it did
/// before.
#[test]
fn garbage_cannot_poison_a_voice_that_was_already_established() {
    let engine = engine();
    let voice = healthy_embedding(3);

    let first = engine
        .assign_turn_acoustically(&voice)
        .expect("a healthy embedding must establish a voice");

    for garbage in [
        vec![f32::NAN; EMBED_DIM],
        vec![f32::INFINITY; EMBED_DIM],
        vec![f32::NEG_INFINITY; EMBED_DIM],
    ] {
        let _ = engine.assign_turn_acoustically(&garbage);
    }

    let again = engine
        .assign_turn_acoustically(&voice)
        .expect("the established voice stopped matching itself after garbage arrived");
    assert_eq!(
        again, first,
        "the same voice was split into a second cluster"
    );
}

/// A vector too small or too large to normalise must not become a centroid.
///
/// The original version of this test used `[1e-30; 256]` and claimed to exercise
/// a denormal norm. It did not: `1e-30` squared is exactly `0.0` in f32, so the
/// sum underflows and the pre-existing `norm > 0.0` guard already caught it —
/// the test passed before the fix it was written for. An independent review
/// found that, and measured the real bound: the smallest nonzero norm any f32
/// vector can produce is 3.74e-23, so a denormal norm is unreachable.
///
/// The reachable case is the opposite one, and it is now covered: components
/// large enough that the sum of squares overflows give an infinite norm.
#[test]
fn an_embedding_that_cannot_be_normalized_does_not_become_a_centroid() {
    let engine = engine();
    for (name, embedding) in [
        ("underflowing", vec![1e-30_f32; EMBED_DIM]),
        ("overflowing", vec![1e30_f32; EMBED_DIM]),
    ] {
        assert_eq!(
            engine.assign_turn_acoustically(&embedding),
            None,
            "{name} norm produced a voice"
        );
    }

    let tiny: Vec<f32> = vec![1e-30_f32; EMBED_DIM];

    // Either outcome is defensible — refuse it, or normalize it to something
    // finite. Producing a non-finite centroid is not.
    let assigned = engine.assign_turn_acoustically(&tiny);
    if let Some(cluster_id) = assigned {
        let (centroid, _) = engine
            .embedding_for_cluster(&cluster_id)
            .expect("a cluster that exists must expose its centroid");
        assert!(
            centroid.iter().all(|value| value.is_finite()),
            "a denormal turn produced a non-finite centroid: {:?}",
            &centroid[..4]
        );
    }
}

#[test]
fn an_embedding_of_the_wrong_shape_cannot_join_a_voice() {
    let engine = engine();
    let established = engine
        .assign_turn_acoustically(&healthy_embedding(4))
        .expect("establish a voice");

    for length in [1_usize, 8, EMBED_DIM - 1, EMBED_DIM + 1, 4_096] {
        let wrong: Vec<f32> = (0..length).map(|i| (i as f32).cos()).collect();
        let assigned = engine.assign_turn_acoustically(&wrong);
        assert_ne!(
            assigned.as_deref(),
            Some(established.as_str()),
            "a {length}-dimension vector was folded into a {EMBED_DIM}-dimension voice"
        );
    }

    let (centroid, _) = engine
        .embedding_for_cluster(&established)
        .expect("centroid still present");
    assert_eq!(
        centroid.len(),
        EMBED_DIM,
        "the established centroid changed shape"
    );
    assert!(centroid.iter().all(|value| value.is_finite()));
}

#[test]
fn an_empty_or_zero_embedding_is_ignored_without_creating_a_voice() {
    let engine = engine();
    assert_eq!(engine.assign_turn_acoustically(&[]), None);
    assert_eq!(engine.assign_turn_acoustically(&vec![0.0; EMBED_DIM]), None);
    assert_eq!(engine.attribute_turn_to_known_voice(&[]), None);
    assert_eq!(
        engine.attribute_turn_to_known_voice(&vec![0.0; EMBED_DIM]),
        None
    );
}

// ---------------------------------------------------------------------------
// Audio layer. Needs the ONNX models on disk; run with `-- --ignored`.
// ---------------------------------------------------------------------------

fn sine_16k(seconds: f32, hz: f32, amplitude: f32) -> Vec<f32> {
    let n = (seconds * 16_000.0) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / 16_000.0;
            amplitude * (std::f32::consts::TAU * hz * t).sin()
        })
        .collect()
}

/// Deterministic pseudo-noise — a fixed LCG, so a failure reproduces exactly.
fn noise_16k(seconds: f32, amplitude: f32) -> Vec<f32> {
    let n = (seconds * 16_000.0) as usize;
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    (0..n)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let bits = (state >> 40) as f32 / 16_777_216.0; // [0,1)
            amplitude * (bits * 2.0 - 1.0)
        })
        .collect()
}

#[test]
#[ignore = "audio-layer probe — needs the on-disk ONNX segmentation model; run with --ignored"]
fn non_speech_audio_does_not_manufacture_speaker_turns() {
    let model = segmentation::segmentation_model_path().expect("no home dir for model path");
    assert!(
        model.is_file(),
        "segmentation model missing at {} — run the desktop app once so it downloads, then retry",
        model.display()
    );
    let segmenter = PyannoteSegmenter::load(&model).expect("load segmentation model");

    // Positive control. Without it, a segmenter that returned nothing for
    // everything — a mis-set input name, a model that failed to warm — would
    // make every case below pass while proving nothing.
    let speech = super::der_eval::load_16k(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../spikes/whisper_rs_metal/jfk.wav"),
    )
    .expect("load the speech control fixture");
    let control = segmenter
        .speaker_turn_spans(&speech)
        .expect("the control fixture must segment");
    assert!(
        !control.is_empty(),
        "the segmenter found no turns in real speech — every result below would be vacuous"
    );

    let cases: Vec<(&str, Vec<f32>)> = vec![
        ("digital silence", vec![0.0; 16_000 * 10]),
        ("DC offset at full scale", vec![1.0; 16_000 * 10]),
        ("440 Hz tone", sine_16k(10.0, 440.0, 0.6)),
        ("20 Hz rumble", sine_16k(10.0, 20.0, 0.9)),
        ("white noise", noise_16k(10.0, 0.3)),
        ("clipping noise", noise_16k(10.0, 4.0)),
        ("near-silent noise", noise_16k(10.0, 1e-6)),
    ];

    let mut manufactured = Vec::new();
    for (name, pcm) in cases {
        let turns = segmenter
            .speaker_turn_spans(&pcm)
            .unwrap_or_else(|e| panic!("{name} failed segmentation outright: {e}"));
        if !turns.is_empty() {
            manufactured.push(format!("{name}: {} turn(s)", turns.len()));
        }
    }

    assert!(
        manufactured.is_empty(),
        "non-speech audio produced speaker turns, which is how a meeting grows participants \
         nobody can name — {manufactured:?}"
    );
}

#[test]
#[ignore = "audio-layer probe — needs the on-disk ONNX models; run with --ignored"]
fn degenerate_buffers_do_not_take_the_pipeline_down() {
    let seg_model = segmentation::segmentation_model_path().expect("model path");
    let emb_model = embedder::embedding_model_path().expect("model path");
    assert!(
        seg_model.is_file() && emb_model.is_file(),
        "models missing — see sibling test"
    );
    let segmenter = PyannoteSegmenter::load(&seg_model).expect("load segmentation model");
    let embedder = SpeakerEmbedder::load(&emb_model).expect("load embedding model");

    let cases: Vec<(&str, Vec<f32>)> = vec![
        ("empty", Vec::new()),
        ("one sample", vec![0.5]),
        ("shorter than a model window", vec![0.1; 160]),
        ("NaN throughout", vec![f32::NAN; 16_000 * 2]),
        ("infinities throughout", vec![f32::INFINITY; 16_000 * 2]),
        ("one NaN in real audio", {
            let mut pcm = sine_16k(2.0, 220.0, 0.4);
            pcm[8_000] = f32::NAN;
            pcm
        }),
        ("far out of range", vec![1e9; 16_000 * 2]),
    ];

    for (name, pcm) in cases {
        // A `Result::Err` is a fine answer. A panic, or a non-finite embedding
        // handed onwards to clustering, is not.
        if let Ok(turns) = segmenter.speaker_turn_spans(&pcm) {
            for turn in &turns {
                assert!(
                    turn.end <= pcm.len(),
                    "{name}: turn {}..{} runs past the buffer",
                    turn.start,
                    turn.end
                );
                assert!(
                    turn.embed_end <= pcm.len(),
                    "{name}: embedding window runs past the buffer"
                );
            }
        }
        if let Ok(Some(embedding)) = embedder.embed_turn_16k(&pcm) {
            assert!(
                embedding.iter().all(|value| value.is_finite()),
                "{name}: produced a non-finite embedding, which poisons the centroid it joins"
            );
        }
    }
}

/// Measurement for LUM-0204, not a gate.
///
/// The corroboration rule accepts a second padded window as evidence of a real
/// person when it resembles the first at or above
/// `MIN_ACOUSTIC_COSINE_FOR_MATCH`. Stationary noise satisfies that trivially —
/// two windows of the same noise process are nearly the same vector — which is
/// how room tone mints a participant.
///
/// A ceiling on corroboration similarity would separate them only if real
/// speech actually sits below it. That is a measurement, and picking a number
/// without it is how six single-lever attempts on LUM-0193 failed. Prints both
/// distributions; asserts only that the models loaded.
#[test]
#[ignore = "measurement — needs the on-disk ONNX embedding model; run with --ignored"]
fn measure_corroboration_similarity_of_noise_against_real_speech() {
    let emb_model = embedder::embedding_model_path().expect("model path");
    assert!(emb_model.is_file(), "embedding model missing");
    let embedder = SpeakerEmbedder::load(&emb_model).expect("load embedding model");

    let embed = |pcm: &[f32]| -> Option<Vec<f32>> { embedder.embed_turn_16k(pcm).ok().flatten() };
    let cos = |a: &[f32], b: &[f32]| super::gates::cosine_similarity(a, b);

    // Stationary noise, two disjoint windows of the same process — exactly what
    // the live path hands the engine during a silent stretch of a meeting.
    println!("--- stationary noise, window N vs window N+1 ---");
    let noise = noise_16k(24.0, 0.006);
    let mut noise_pairs = Vec::new();
    for index in 0..5 {
        let a = &noise[index * 32_000..index * 32_000 + 32_000];
        let b = &noise[(index + 1) * 32_000..(index + 1) * 32_000 + 32_000];
        if let (Some(x), Some(y)) = (embed(a), embed(b)) {
            let c = cos(&x, &y);
            noise_pairs.push(c);
            println!("  pair {index}: {c:.3}");
        }
    }

    // The same human, two disjoint windows — different words, same voice. This
    // is what a ceiling must not reject.
    println!("--- same reader, window N vs window N+1 ---");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut speech_pairs = Vec::new();
    for reader in ["1089", "1188", "121", "1221", "1284"] {
        let path = root.join(format!("fixtures/audio/librispeech/{reader}.wav"));
        let Ok(pcm) = super::der_eval::load_16k(&path) else {
            continue;
        };
        if pcm.len() < 64_000 {
            continue;
        }
        let half = pcm.len() / 2;
        if let (Some(x), Some(y)) = (embed(&pcm[..half]), embed(&pcm[half..])) {
            let c = cos(&x, &y);
            speech_pairs.push(c);
            println!("  reader {reader}: {c:.3}");
        }
    }

    let summarise = |label: &str, values: &[f32]| {
        if values.is_empty() {
            println!("{label}: no samples");
            return;
        }
        let min = values.iter().cloned().fold(f32::INFINITY, f32::min);
        let max = values.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        println!(
            "{label}: n={} min={min:.3} mean={mean:.3} max={max:.3}",
            values.len()
        );
    };
    summarise("NOISE ", &noise_pairs);
    summarise("SPEECH", &speech_pairs);
    assert!(
        !noise_pairs.is_empty() || !speech_pairs.is_empty(),
        "nothing embedded"
    );
}

/// LUM-0204. Corroboration is what lets padded evidence assert a new person,
/// and stationary room tone was the one input that could fake it: two windows
/// of the same noise process are nearly the same vector, so noise corroborated
/// itself and minted a participant from a silent stretch of a meeting.
///
/// The numbers here are the measured ones, not invented: noise self-similarity
/// bottomed out at 0.968 and one reader against themselves topped out at 0.823.
#[test]
fn room_tone_cannot_corroborate_itself_into_a_participant() {
    // A stationary signal seen twice — nearly identical, as measured.
    let engine = engine();
    let tone = healthy_embedding(9);
    let barely_moved: Vec<f32> = tone
        .iter()
        .enumerate()
        .map(|(index, value)| value + if index % 32 == 0 { 0.004 } else { 0.0 })
        .collect();
    assert!(
        super::gates::cosine_similarity(&tone, &barely_moved)
            >= super::gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION,
        "fixture does not reproduce the self-similarity of stationary noise"
    );

    assert_eq!(
        engine.attribute_turn_to_known_voice(&tone),
        None,
        "the first sighting must never originate on its own"
    );
    assert_eq!(
        engine.attribute_turn_to_known_voice(&barely_moved),
        None,
        "a second sighting this alike is a constant signal, not a second person"
    );
}

/// The other half of the same rule, and the reason a ceiling rather than a ban:
/// a real person speaking twice must still be able to assert themselves. Two
/// windows of one reader measured 0.699..0.823 — comfortably inside the band.
#[test]
fn a_person_seen_twice_can_still_corroborate_themselves() {
    let engine = engine();
    let first = healthy_embedding(11);
    let other = healthy_embedding(12);

    // Derived rather than hand-tuned: blend towards a different voice until the
    // pair sits at ~0.78, the middle of where one reader measured against
    // themselves (0.699..0.823). A hand-written perturbation landed at 0.931 —
    // above the ceiling — which says more about how hard this is to eyeball
    // than about the rule.
    let blend = |weight: f32| -> Vec<f32> {
        first
            .iter()
            .zip(other.iter())
            .map(|(a, b)| a * (1.0 - weight) + b * weight)
            .collect()
    };
    let mut second = blend(0.0);
    for step in 0..=100 {
        let candidate = blend(step as f32 / 100.0);
        if super::gates::cosine_similarity(&first, &candidate) <= 0.78 {
            second = candidate;
            break;
        }
    }

    let cosine = super::gates::cosine_similarity(&first, &second);
    assert!(
        (super::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
            ..super::gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION)
            .contains(&cosine),
        "fixture sits outside the band real speech occupies: {cosine:.3}"
    );

    assert_eq!(engine.attribute_turn_to_known_voice(&first), None);
    assert!(
        engine.attribute_turn_to_known_voice(&second).is_some(),
        "a real second sighting was refused — the ceiling is too tight"
    );
}
