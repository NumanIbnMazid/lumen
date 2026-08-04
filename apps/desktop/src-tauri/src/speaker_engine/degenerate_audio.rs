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
