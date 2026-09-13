//! LUM-0286 — score row-anchored attribution on **real vendor row boundaries**.
//!
//! # The gap this closes
//!
//! Every offline measurement of `row_attribution` so far has fed it the
//! fixture's own turns as row bounds. That is the fixture's ground truth
//! standing in for the vendor, and it is optimistic in a specific way: a real
//! vendor decides for itself where a transcript line starts and ends, and those
//! decisions do not have to align with who is speaking. A line that straddles a
//! hand-off gives the pass audio from two people and asks it for one answer.
//!
//! So this leg does the only thing that settles it. It streams a labelled
//! multi-speaker fixture to each real vendor over the real API, takes the rows
//! **the vendor actually emitted**, and runs the pass on those — scoring
//! against the fixture's truth.
//!
//! # What it costs and why it is `#[ignore]`d
//!
//! One paid session per vendor per run, on a two-minute fixture. Each leg is
//! opt-in and named so an operator can run one vendor at a time. Nothing here
//! runs in CI.
//!
//! ```bash
//! set -a && . ./.env && set +a
//! cargo test --bin lumen live_vendor_row_attribution -- --ignored --nocapture
//! ```
//!
//! # What a failure here means, and what it does not
//!
//! This is the **direct protocol probe** lane crossed with the headless core:
//! it proves that the pass survives a real vendor's row boundaries on this
//! fixture. It does not prove the desktop app, the mixer, macOS capture, or
//! persistence — see `.plumbline/project/60-surface-testing.md`. Do not report
//! a green run here as an end-to-end desktop result.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::live_vendor_session::RATE;
use crate::live_transcript_buffer::LiveTranscriptBuffer;
use crate::speaker_engine::embedder;
use crate::speaker_engine::row_attribution::{attribute_rows, AttributionRow, Opts};

/// The labelled fixture, its truth, and the enrolled library, all built the
/// same way `scripts/speaker-harness.sh rows` builds them.
struct LabelledMeeting {
    pcm: Vec<i16>,
    /// `(start_ms, end_ms, speaker)` — the fixture's own truth.
    truth: Vec<(i64, i64, String)>,
    library: Vec<(String, Vec<f32>)>,
}

fn fixture_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/audio/librispeech")
}

/// A host-led call: one reader holding most of the airtime against four brief
/// participants. Built in-process rather than shelling out to the generator, so
/// this leg runs from a clean clone with no ffmpeg.
///
/// Deliberately the shape the owner reported, not the balanced one: a balanced
/// fixture cannot express a centroid that has heard one voice for two minutes
/// and a rival for three seconds.
fn host_led_meeting() -> LabelledMeeting {
    let root = fixture_root();
    let readers = ["1089.wav", "1188.wav", "121.wav", "1221.wav", "1284.wav"];
    let names = ["A", "B", "C", "D", "E"];
    let mut sources: Vec<Vec<i16>> = Vec::new();
    for name in readers {
        let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
        assert_eq!(reader.spec().sample_rate, RATE, "fixture rate");
        sources.push(reader.samples::<i16>().map(|s| s.expect("pcm")).collect());
    }

    // (reader, seconds of speech, seconds of gap after). The dominant reader
    // holds long explanations; the rest interject briefly.
    let turns: &[(usize, f32, f32)] = &[
        (0, 7.0, 0.4),
        (0, 5.5, 0.4),
        (0, 6.0, 0.4),
        (0, 4.5, 0.5),
        (2, 1.0, 0.3),
        (0, 6.0, 0.4),
        (0, 5.5, 0.4),
        (2, 0.9, 0.3),
        (3, 1.6, 0.3),
        (1, 1.3, 0.3),
        (1, 1.2, 0.3),
        (1, 1.4, 0.3),
        (0, 3.0, 0.4),
        (1, 1.2, 0.3),
        (4, 0.7, 0.2),
        (4, 0.6, 0.2),
        (1, 1.3, 0.3),
        (2, 1.0, 0.3),
        (3, 1.6, 0.3),
        (0, 5.0, 0.4),
        (0, 4.5, 0.4),
        (2, 1.0, 0.3),
        (1, 1.1, 0.3),
        (0, 6.0, 0.4),
        (0, 5.5, 0.0),
    ];

    let mut pcm: Vec<i16> = Vec::new();
    let mut truth: Vec<(i64, i64, String)> = Vec::new();
    // Each reader's own read head, wrapped rather than reset, so two turns by
    // one reader are different words — a fixture that repeats the same audio
    // measures memorisation.
    let mut offsets = vec![0usize; readers.len()];
    for &(reader, seconds, gap) in turns {
        let want = (seconds * RATE as f32) as usize;
        let source = &sources[reader];
        if offsets[reader] + want > source.len() {
            offsets[reader] = 0;
        }
        let start_ms = (pcm.len() as i64) * 1000 / i64::from(RATE);
        pcm.extend_from_slice(&source[offsets[reader]..offsets[reader] + want]);
        offsets[reader] += want;
        let end_ms = (pcm.len() as i64) * 1000 / i64::from(RATE);
        truth.push((start_ms, end_ms, names[reader].to_string()));
        pcm.extend(std::iter::repeat_n(0i16, (gap * RATE as f32) as usize));
    }

    // The library, enrolled on the FIRST HALF of each reader's excerpt, exactly
    // as `der_eval`'s replay does. The meeting still hears some of that audio
    // because the turns wrap through an 8 s file — noted, and the same
    // limitation every leg in this repository has until a cross-session
    // enrolment fixture exists (LUM-0286 follow-up).
    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let enroller = embedder::SpeakerEmbedder::load(&model).expect("load embedder");
    let mut library = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let source = &sources[index];
        let half: Vec<f32> = source[..source.len() / 2]
            .iter()
            .map(|s| *s as f32 / 32_768.0)
            .collect();
        let mut centroid: Vec<f32> = Vec::new();
        let mut folded = 0f32;
        for chunk in half.chunks(embedder::MAX_EMBED_SAMPLES) {
            if chunk.len() < embedder::MIN_EMBED_SAMPLES {
                continue;
            }
            let Ok(Some(embedding)) = enroller.embed_turn_16k(chunk) else {
                continue;
            };
            if centroid.is_empty() {
                centroid = embedding;
            } else {
                for (acc, x) in centroid.iter_mut().zip(embedding.iter()) {
                    *acc = (*acc * folded + *x) / (folded + 1.0);
                }
            }
            folded += 1.0;
        }
        assert!(!centroid.is_empty(), "reader {name} produced no enrolment");
        let norm = centroid.iter().map(|x| x * x).sum::<f32>().sqrt();
        for x in centroid.iter_mut() {
            *x /= norm;
        }
        library.push(((*name).to_string(), centroid));
    }

    LabelledMeeting {
        pcm,
        truth,
        library,
    }
}

/// Write the fixture, its truth, and the profile map beside the captured vendor
/// rows, so the attribution side can be re-scored through
/// `speaker_engine::row_attribution_eval` without opening a vendor session.
///
/// Separated from the vendor legs and reachable on its own
/// (`dump_host_led_fixture`) because the whole point is to make iterating on
/// attribution free: needing a paid session to regenerate the inputs is what
/// makes a measurement get skipped.
fn write_fixture_for_offline_scoring(capture_dir: &std::path::Path, meeting: &LabelledMeeting) {
    let fixture_wav = capture_dir.join("fixture.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    if let Ok(mut writer) = hound::WavWriter::create(&fixture_wav, spec) {
        for sample in &meeting.pcm {
            let _ = writer.write_sample(*sample);
        }
        let _ = writer.finalize();
    }
    let truth_json: Vec<serde_json::Value> = meeting
        .truth
        .iter()
        .map(|(a, b, who)| {
            serde_json::json!({
                "start": *a as f64 / 1000.0,
                "end": *b as f64 / 1000.0,
                "speaker": who,
            })
        })
        .collect();
    if let Ok(bytes) = serde_json::to_vec_pretty(&truth_json) {
        let _ = std::fs::write(capture_dir.join("fixture-truth.json"), bytes);
    }
    let profiles = serde_json::json!({
        "A": fixture_root().join("1089.wav").to_string_lossy(),
        "B": fixture_root().join("1188.wav").to_string_lossy(),
        "C": fixture_root().join("121.wav").to_string_lossy(),
        "D": fixture_root().join("1221.wav").to_string_lossy(),
        "E": fixture_root().join("1284.wav").to_string_lossy(),
    });
    if let Ok(bytes) = serde_json::to_vec_pretty(&profiles) {
        let _ = std::fs::write(capture_dir.join("fixture-profiles.json"), bytes);
    }
    println!("   fixture written to {}", capture_dir.display());
}

/// Write the fixture with no vendor session at all. Free, and the entry point
/// for offline attribution work.
#[test]
#[ignore = "writes the offline-scoring fixture; no vendor call, no cost"]
fn dump_host_led_fixture() {
    let capture_dir = std::env::temp_dir().join("lumen-vendor-rows");
    std::fs::create_dir_all(&capture_dir).expect("create capture dir");
    let meeting = host_led_meeting();
    write_fixture_for_offline_scoring(&capture_dir, &meeting);
}

/// Truth speaker for a vendor row: the reference turn it shares the most time
/// with. Overlap-weighted rather than midpoint-sampled, because a vendor row
/// can straddle a hand-off and the midpoint then picks a winner by accident.
fn truth_for(truth: &[(i64, i64, String)], start_ms: i64, end_ms: i64) -> Option<&str> {
    truth
        .iter()
        .filter_map(|(a, b, who)| {
            let overlap = (*b).min(end_ms) - (*a).max(start_ms);
            (overlap > 0).then_some((overlap, who.as_str()))
        })
        .max_by_key(|(overlap, _)| *overlap)
        .map(|(_, who)| who)
}

/// How much of a vendor row is a single truth speaker. A row that straddles a
/// hand-off is not the pass's failure, and reporting it as one would hide the
/// vendor behaviour that actually caused it.
fn row_purity(truth: &[(i64, i64, String)], start_ms: i64, end_ms: i64) -> f64 {
    let mut per_speaker: BTreeMap<&str, i64> = BTreeMap::new();
    for (a, b, who) in truth {
        let overlap = (*b).min(end_ms) - (*a).max(start_ms);
        if overlap > 0 {
            *per_speaker.entry(who.as_str()).or_default() += overlap;
        }
    }
    let total: i64 = per_speaker.values().sum();
    let best = per_speaker.values().copied().max().unwrap_or(0);
    if total == 0 {
        0.0
    } else {
        best as f64 / total as f64
    }
}

/// Score the pass on whatever rows the vendor produced.
fn score_vendor_rows(vendor: &str, buffer: &Arc<LiveTranscriptBuffer>, meeting: &LabelledMeeting) {
    let segments = buffer.snapshot_segments();
    println!("\n── {vendor}: {} row(s) from the vendor", segments.len());
    assert!(
        !segments.is_empty(),
        "{vendor} produced no transcript rows, so nothing about attribution was measured — \
         this is a vendor or network failure, not a passing result"
    );

    // Save what the vendor said, so the attribution side can be re-scored and
    // iterated on WITHOUT paying for another session. A leg that can only be
    // re-run by spending money gets run less often than it should be, and this
    // is the file that breaks that trade.
    let capture_dir = std::env::temp_dir().join("lumen-vendor-rows");
    let _ = std::fs::create_dir_all(&capture_dir);
    let capture = capture_dir.join(format!("{vendor}.json"));
    let dumped: Vec<serde_json::Value> = segments
        .iter()
        .map(|row| {
            serde_json::json!({
                "start_ms": row.start_ms,
                "end_ms": row.end_ms,
                "text": row.text,
            })
        })
        .collect();
    if let Ok(bytes) = serde_json::to_vec_pretty(&dumped) {
        let _ = std::fs::write(&capture, bytes);
        println!("   vendor rows saved to {}", capture.display());
    }
    write_fixture_for_offline_scoring(&capture_dir, meeting);

    let pcm: Vec<f32> = meeting.pcm.iter().map(|s| *s as f32 / 32_768.0).collect();
    let rows: Vec<AttributionRow> = segments
        .iter()
        .map(|row| AttributionRow {
            id: row.id.clone(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            locked_speaker: None,
        })
        .collect();

    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let embedder = embedder::SpeakerEmbedder::load(&model).expect("load embedder");
    let verdicts = attribute_rows(&pcm, &rows, &meeting.library, &embedder, Opts::default());

    // How clean the vendor's boundaries were, reported before the score so a
    // poor result can be attributed to the right layer.
    let straddling = rows
        .iter()
        .filter(|r| row_purity(&meeting.truth, r.start_ms, r.end_ms) < 0.9)
        .count();
    println!(
        "   vendor row boundaries: {}/{} rows are ≥90% one speaker ({} straddle a hand-off)",
        rows.len() - straddling,
        rows.len(),
        straddling
    );

    let mut correct = 0usize;
    let mut wrong = 0usize;
    let mut unnamed = 0usize;
    let mut covered: BTreeSet<&str> = BTreeSet::new();
    let mut wrong_on_clean_rows = 0usize;
    for (row, verdict) in rows.iter().zip(verdicts.iter()) {
        let Some(want) = truth_for(&meeting.truth, row.start_ms, row.end_ms) else {
            continue;
        };
        let clean = row_purity(&meeting.truth, row.start_ms, row.end_ms) >= 0.9;
        match verdict.speaker.as_deref() {
            None => unnamed += 1,
            Some(got) if got == want => {
                correct += 1;
                covered.insert(want);
            }
            Some(got) => {
                wrong += 1;
                if clean {
                    wrong_on_clean_rows += 1;
                }
                println!(
                    "   WRONG {}..{} ({}ms) truth={want} got={got} row-purity={:.0}%",
                    row.start_ms,
                    row.end_ms,
                    row.end_ms - row.start_ms,
                    100.0 * row_purity(&meeting.truth, row.start_ms, row.end_ms)
                );
            }
        }
    }
    // What the unnamed rows have in common, because "43% unnamed" is a symptom
    // and the length distribution is the diagnosis.
    let unnamed_lengths: Vec<i64> = rows
        .iter()
        .zip(verdicts.iter())
        .filter(|(_, v)| v.speaker.is_none())
        .map(|(r, _)| r.end_ms - r.start_ms)
        .collect();
    if !unnamed_lengths.is_empty() {
        let mut sorted = unnamed_lengths.clone();
        sorted.sort_unstable();
        println!(
            "   unnamed row lengths: min={}ms median={}ms max={}ms  ({} under the 275ms model floor)",
            sorted[0],
            sorted[sorted.len() / 2],
            sorted[sorted.len() - 1],
            sorted.iter().filter(|ms| **ms < 275).count()
        );
    }

    let scored = correct + wrong + unnamed;
    let pct = |n: usize| 100.0 * n as f64 / scored.max(1) as f64;
    let truth_speakers: BTreeSet<&str> = meeting
        .truth
        .iter()
        .map(|(_, _, who)| who.as_str())
        .collect();
    println!(
        "   attribution: correct={correct} ({:.1}%) wrong={wrong} ({:.1}%) unnamed={unnamed} \
         ({:.1}%)  readers named {}/{}",
        pct(correct),
        pct(wrong),
        pct(unnamed),
        covered.len(),
        truth_speakers.len()
    );

    // The gate is on rows the vendor cut cleanly. A row genuinely containing two
    // people has no single right answer, and gating on it would make this leg
    // fail for a vendor's segmentation rather than for this pass — which is the
    // exact conflation LUM-0285 spent its length untangling.
    let clean_rows = rows.len() - straddling;
    let ceiling = std::env::var("LUMEN_ROW_VENDOR_MAX_WRONG_PCT")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(5.0);
    let wrong_pct = 100.0 * wrong_on_clean_rows as f64 / clean_rows.max(1) as f64;
    println!(
        "   gate: {wrong_on_clean_rows} wrong on {clean_rows} cleanly-cut row(s) = {wrong_pct:.1}% \
         (ceiling {ceiling:.1}%)"
    );
    assert!(
        wrong_pct <= ceiling,
        "{vendor}: {wrong_pct:.1}% of cleanly-cut rows carry the wrong speaker"
    );
}

// ---------------------------------------------------------------------------
// The legs. One paid session each.
// ---------------------------------------------------------------------------

macro_rules! vendor_leg {
    ($name:ident, $env:literal, $label:literal, $start:ident) => {
        #[test]
        #[ignore = "real vendor session — set the vendor key and run with --ignored"]
        fn $name() {
            let api_key = std::env::var($env)
                .ok()
                .filter(|k| !k.is_empty())
                .unwrap_or_else(|| panic!("{} is required for this leg", $env));
            let meeting = host_led_meeting();
            println!(
                "{}: {:.1}s host-led fixture, {} truth turns, {} enrolled voices",
                $label,
                meeting.pcm.len() as f64 / f64::from(RATE),
                meeting.truth.len(),
                meeting.library.len()
            );
            let buffer = super::live_vendor_session::run_vendor_for_row_attribution(
                $label,
                api_key,
                &meeting.pcm,
                super::live_vendor_session::VendorStart::$start,
            );
            score_vendor_rows($label, &buffer, &meeting);
        }
    };
}

vendor_leg!(
    soniox_row_attribution_on_real_rows,
    "LUMEN_SONIOX_API_KEY",
    "soniox",
    Soniox
);
vendor_leg!(
    speechmatics_row_attribution_on_real_rows,
    "LUMEN_SPEECHMATICS_API_KEY",
    "speechmatics",
    Speechmatics
);
vendor_leg!(
    elevenlabs_row_attribution_on_real_rows,
    "LUMEN_ELEVENLABS_API_KEY",
    "elevenlabs",
    ElevenLabs
);

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture is built here rather than by the shell generator, so its own
    /// shape is worth pinning: a host-led call is one where a single
    /// participant holds most of the airtime, and a fixture that drifted into
    /// balance would silently stop testing the reported condition.
    #[test]
    fn the_host_led_fixture_is_actually_host_led() {
        let root = fixture_root();
        if !root.join("1089.wav").exists() {
            return; // fixtures absent in this checkout
        }
        // Truth only — building the library needs the ONNX model, which this
        // assertion does not.
        let mut speech: BTreeMap<&str, i64> = BTreeMap::new();
        let meeting_truth = {
            let m = std::panic::catch_unwind(host_led_meeting);
            match m {
                Ok(meeting) => meeting.truth,
                Err(_) => return, // no model on this machine
            }
        };
        for (a, b, who) in &meeting_truth {
            *speech.entry(who.as_str()).or_default() += b - a;
        }
        let total: i64 = speech.values().sum();
        let top = speech.values().copied().max().unwrap_or(0);
        assert!(
            top as f64 / total as f64 > 0.7,
            "the dominant reader holds {:.0}% of the airtime; under 70% this stops being \
             the host-led shape the leg exists to test",
            100.0 * top as f64 / total as f64
        );
        assert_eq!(speech.len(), 5, "five participants");
    }

    #[test]
    fn a_row_straddling_a_handoff_is_reported_as_impure() {
        let truth = vec![(0, 1_000, "A".to_string()), (1_000, 2_000, "B".to_string())];
        assert_eq!(row_purity(&truth, 0, 1_000), 1.0);
        assert_eq!(row_purity(&truth, 500, 1_500), 0.5);
        assert_eq!(truth_for(&truth, 0, 900), Some("A"));
        assert_eq!(truth_for(&truth, 1_100, 1_900), Some("B"));
    }

    #[test]
    fn a_row_outside_every_truth_turn_has_no_truth() {
        let truth = vec![(0, 1_000, "A".to_string())];
        assert_eq!(truth_for(&truth, 5_000, 6_000), None);
        assert_eq!(row_purity(&truth, 5_000, 6_000), 0.0);
    }
}
