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

// ---------------------------------------------------------------------------
// LUM-0235 — the local acoustic path must not ORIGINATE a cluster from audio
// that never crosses a speech threshold. All three vendors' near-silence
// condition legs fed 30 s of dither at -49.4 dBFS — above the embedder's
// -54.9 dBFS RMS floor, so `embed_turn_16k` produced an embedding, and the
// acoustic-first path (`SpeakerEngine::assign_turn_acoustically`) originated
// a cluster from it on the first turn (`engine_speakers=1` on audio nobody
// spoke). pyannote's own segmenter is not the false positive — see
// `near_silence_dither_finds_no_speech_in_the_segmenter_either` below — so
// the fix is the second half of "is anyone speaking here" in the embedder
// itself: `has_speech_envelope`, gated in `embed_turn_16k` right after the
// existing RMS floor.
// ---------------------------------------------------------------------------

/// Byte-for-byte the same generator as
/// `transcription::live_vendor_conditions::near_silence`, converted to the
/// embedder's `[-1, 1]` scale the way `audio::resample_to_16k` does
/// (`i16 as f32 / 32_768.0`). Duplicated rather than imported across the
/// `transcription` / `speaker_engine` boundary;
/// `near_silence_dither_matches_the_published_condition_leg_level` pins this
/// copy's output to the numbers the ticket measured, so a drift between the
/// two generators fails loudly here rather than silently testing the wrong
/// signal.
fn near_silence_dither_16k(seconds: usize) -> Vec<f32> {
    const DITHER_PEAK: i32 = 192;
    let mut state: u32 = 0x1234_5678;
    (0..seconds * 16_000)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let span = 2 * DITHER_PEAK + 1;
            let sample_i16 = (((state >> 16) as i32 % span) - DITHER_PEAK) as i16;
            sample_i16 as f32 / 32_768.0
        })
        .collect()
}

fn rms_of(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

fn dbfs_of(rms: f32) -> f32 {
    20.0 * rms.log10()
}

/// All 20 registered LibriSpeech readers plus the JFK control fixture
/// (`docs/project/testing/labelled-audio-fixture-registry.md`), loaded at
/// 16 kHz. No ONNX model needed — only a WAV decode — so callers can use
/// this from a plain `#[test]`, not only from an `--ignored` one.
fn load_real_speech_sources() -> Vec<(String, Vec<f32>)> {
    let mut sources: Vec<(String, Vec<f32>)> = Vec::new();
    let jfk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../spikes/whisper_rs_metal/jfk.wav");
    if let Ok(pcm) = super::der_eval::load_16k(&jfk) {
        sources.push(("jfk".to_string(), pcm));
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for reader in [
        "1089", "1188", "121", "1221", "1284", "1320", "1580", "1995", "2094", "2300", "237",
        "260", "2830", "2961", "3570", "3575", "3729", "4077", "4446", "4507",
    ] {
        let path = root.join(format!("fixtures/audio/librispeech/{reader}.wav"));
        if let Ok(pcm) = super::der_eval::load_16k(&path) {
            sources.push((reader.to_string(), pcm));
        }
    }
    sources
}

/// Anchors the local dither generator to the numbers already published for
/// the condition leg (`LUM-0235-the-engine-mints-a-speaker-from-near-silence.md`:
/// `peak=192 rms_dbfs=-49.4`). If this ever drifts from
/// `transcription::live_vendor_conditions::near_silence`, this fails instead
/// of the tests below silently exercising a different signal.
#[test]
fn near_silence_dither_matches_the_published_condition_leg_level() {
    let dither = near_silence_dither_16k(30);
    let rms = rms_of(&dither);
    let dbfs = dbfs_of(rms);
    assert!(
        (dbfs - (-49.4)).abs() < 0.1,
        "dither level drifted from the published condition-leg measurement: {dbfs:.2} dBFS"
    );
    let peak = dither
        .iter()
        .map(|s| (s * 32_768.0).round().abs() as i32)
        .max()
        .unwrap_or(0);
    assert_eq!(
        peak, 192,
        "dither peak drifted from the published 192 i16 counts"
    );
}

/// The condition legs' own dither, at the level that already clears
/// [`embedder::EMBED_SILENCE_FLOOR_RMS`], must not clear the speech-shape
/// bar: checked on the exact 12 s tail `embed_turn_16k` truncates a 30 s
/// turn to, and on seven independent 1.2 s (the embedding floor) windows
/// spread across the full 30 s buffer, so this is not one lucky slice.
#[test]
fn near_silence_dither_never_clears_the_speech_envelope_bar() {
    let dither = near_silence_dither_16k(30);
    let tail_12s = &dither[dither.len() - 192_000..];
    assert!(
        rms_of(tail_12s) >= embedder::EMBED_SILENCE_FLOOR_RMS,
        "fixture no longer exercises the level floor — this test would pass vacuously"
    );
    assert!(
        !embedder::has_speech_envelope(tail_12s),
        "30 s of dither cleared the speech-envelope bar on its truncated 12 s window"
    );

    for start_s in [0usize, 3, 7, 12, 18, 24, 28] {
        let start = start_s * 16_000;
        let end = start + 19_200; // MIN_EMBED_SAMPLES
        let window = &dither[start..end];
        assert!(
            !embedder::has_speech_envelope(window),
            "a 1.2 s dither window at {start_s}s cleared the speech-envelope bar"
        );
    }
}

/// The other side of the same rule: every registered speech fixture, at both
/// the 1.2 s embedding floor and the longest slice available (up to the 12 s
/// ceiling), at gains from full volume down to 0.1x — so a quiet-but-real
/// voice is on the record, not only a loud one — must clear the bar the
/// dither above never does. Failing this means the gate would reject real
/// speech, not only noise.
#[test]
fn committed_speech_fixtures_always_clear_the_speech_envelope_bar() {
    let sources = load_real_speech_sources();
    assert!(
        sources.len() >= 18,
        "only {} real-speech sources loaded — the fixture set did not load, \
         so the assertions below would be checking almost nothing",
        sources.len()
    );

    let mut checked = 0usize;
    for (name, pcm) in &sources {
        if pcm.len() < 19_200 {
            continue;
        }
        let long_end = pcm.len().min(192_000);
        for (slice_name, slice) in [
            ("first-1.2s", &pcm[..19_200]),
            ("longest-available", &pcm[..long_end]),
        ] {
            for gain in [1.0_f32, 0.5, 0.25, 0.1] {
                let attenuated: Vec<f32> = slice.iter().map(|s| s * gain).collect();
                if rms_of(&attenuated) < embedder::EMBED_SILENCE_FLOOR_RMS {
                    continue; // already excluded upstream — not this gate's claim
                }
                checked += 1;
                assert!(
                    embedder::has_speech_envelope(&attenuated),
                    "{name} {slice_name} at gain {gain} failed the speech-envelope bar — \
                     real speech would stop originating a cluster"
                );
            }
        }
    }
    assert!(
        checked >= 100,
        "only {checked} combinations were actually checked"
    );
}

/// Investigate-first question the ticket asks directly: does pyannote's
/// segmenter itself mark the dither as speech? Verified no — this is why the
/// fix belongs in the embedder, the one place every acoustic path (however a
/// turn's span was decided) asks for an embedding before anything downstream
/// can cluster it.
#[test]
#[ignore = "audio-layer probe — needs the on-disk ONNX segmentation model; run with --ignored"]
fn near_silence_dither_finds_no_speech_in_the_segmenter_either() {
    let model = segmentation::segmentation_model_path().expect("no home dir for model path");
    assert!(
        model.is_file(),
        "segmentation model missing at {}",
        model.display()
    );
    let segmenter = PyannoteSegmenter::load(&model).expect("load segmentation model");

    let turns = segmenter
        .speaker_turn_spans(&near_silence_dither_16k(30))
        .expect("segmenter must not error on dither");
    assert!(
        turns.is_empty(),
        "the segmenter marked {} speech turn(s) in 30 s of condition-leg dither — the false \
         positive is upstream of the embedder after all: {turns:?}",
        turns.len()
    );
}

/// End-to-end proof that the dither which used to originate a cluster now
/// cannot: it still clears the level floor alone (documenting exactly what
/// regressed), but `embed_turn_16k` refuses it, so
/// `SpeakerEngine::assign_turn_acoustically` never even sees an embedding to
/// originate from.
#[test]
#[ignore = "audio-layer probe — needs the on-disk ONNX embedding model; run with --ignored"]
fn near_silence_dither_no_longer_originates_a_cluster() {
    let emb_model = embedder::embedding_model_path().expect("model path");
    assert!(emb_model.is_file(), "embedding model missing");
    let emb = SpeakerEmbedder::load(&emb_model).expect("load embedding model");

    let dither = near_silence_dither_16k(30);
    assert!(
        rms_of(&dither[dither.len() - 192_000..]) >= embedder::EMBED_SILENCE_FLOOR_RMS,
        "the level floor alone would have let this dither through, as measured live"
    );

    let embedding = emb
        .embed_turn_16k(&dither)
        .expect("embedding must not hard-error on dither");
    assert_eq!(
        embedding, None,
        "the speech-envelope gate let 30 s of dither through despite clearing the level floor"
    );
}

/// The acceptance criterion phrased the other way round: real speech, full
/// volume and at a quiet-but-real level near the level floor, must still
/// originate exactly as before. If this ever fails, the gate is too tight,
/// not the dither test too loose.
#[test]
#[ignore = "audio-layer probe — needs the on-disk ONNX embedding model; run with --ignored"]
fn real_speech_still_originates_a_cluster_full_volume_and_quiet() {
    let emb_model = embedder::embedding_model_path().expect("model path");
    assert!(emb_model.is_file(), "embedding model missing");
    let emb = SpeakerEmbedder::load(&emb_model).expect("load embedding model");

    let sources = load_real_speech_sources();
    assert!(!sources.is_empty(), "no real-speech fixtures loaded");
    let (name, pcm) = &sources[0];
    assert!(
        pcm.len() >= 19_200,
        "{name} shorter than the embedding floor"
    );

    // Full volume.
    let full = engine();
    let embedding = emb
        .embed_turn_16k(pcm)
        .expect("embed must not hard-error")
        .expect("real speech at full volume must still embed");
    assert!(
        full.assign_turn_acoustically(&embedding).is_some(),
        "{name} at full volume no longer originates a cluster"
    );

    // Quiet but real: scaled to sit just above the level floor, the hardest
    // case for a gate built on a scale-invariant feature to get wrong.
    let natural_rms = rms_of(pcm);
    let target_rms = embedder::EMBED_SILENCE_FLOOR_RMS * 1.1;
    let gain = target_rms / natural_rms;
    let quiet: Vec<f32> = pcm.iter().map(|s| s * gain).collect();
    assert!(
        rms_of(&quiet) >= embedder::EMBED_SILENCE_FLOOR_RMS,
        "quiet fixture landed below the level floor — adjust the target gain"
    );
    let quiet_engine = engine();
    let quiet_embedding = emb
        .embed_turn_16k(&quiet)
        .expect("embed must not hard-error")
        .expect("quiet-but-real speech just above the level floor must still embed");
    assert!(
        quiet_engine
            .assign_turn_acoustically(&quiet_embedding)
            .is_some(),
        "{name} attenuated to just above the level floor no longer originates a cluster"
    );
}
