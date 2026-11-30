//! LUM-0286 — score [`super::row_attribution`] against labelled fixtures.
//!
//! Deliberately the *same inputs* the live-replay gate takes
//! (`LUMEN_LIVE_REPLAY_*`), so the two arms can be run on one fixture and
//! compared without anything being re-derived differently between them. The
//! grid arm is `der_eval::captured_live_local_first_replay`; this is the row
//! arm.
//!
//! Scored the way the owner experiences it, not the way a diarization paper
//! does: per transcript row, is the name right, wrong, or absent. DER and
//! B3-F1 answer a different question and are already gated elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::embedder;
use super::row_attribution::{attribute_rows, AttributionRow, Opts};

#[derive(serde::Deserialize)]
struct EvalFinal {
    start_ms: i64,
    end_ms: i64,
    #[serde(default)]
    #[allow(dead_code)]
    text: String,
}

#[derive(serde::Deserialize)]
struct TruthSegment {
    start: f64,
    end: f64,
    speaker: String,
}

fn env_path(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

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

/// Cosine of two vectors, normalising both; for the printed diagnostics only.
fn unit_cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

/// Compare saved attribution paths on registered natural conversation without
/// enrolling any public speaker. Row cuts come from a separately frozen vendor
/// capture; their hash is retained so this is not confused with oracle cuts.
#[test]
#[ignore = "pinned AMI audio, installed models and frozen scalar row cuts required"]
fn natural_saved_attribution_comparison() {
    use sha2::{Digest, Sha256};
    use std::io::Write;

    #[derive(serde::Deserialize, PartialEq, Debug)]
    #[serde(deny_unknown_fields)]
    struct ScalarCut {
        start_ms: i64,
        end_ms: i64,
    }

    let fixture = std::env::temp_dir().join("lumen-speaker-harness");
    let wav_path = fixture.join("ami-es2004a-720-840.wav");
    let truth_bytes = std::fs::read(fixture.join("ami-es2004a-720-840.segments.json"))
        .expect("registered AMI truth");
    let truth_hash = format!("{:x}", Sha256::digest(&truth_bytes));
    assert_eq!(
        truth_hash,
        "40a63a9cb1a9736f5027577d71753b52d5ac005994af2a431cfae7161b014d9a"
    );
    let mut wav = hound::WavReader::open(wav_path).expect("registered AMI audio");
    assert_eq!(
        (
            wav.spec().sample_rate,
            wav.spec().channels,
            wav.spec().bits_per_sample
        ),
        (16_000, 1, 16)
    );
    assert_eq!(wav.duration(), 1_920_000);
    let pcm16 = wav
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .expect("AMI PCM16");
    let pcm_hash = format!(
        "{:x}",
        Sha256::digest(
            pcm16
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(
        pcm_hash,
        "e7bdcba69cb93fda0af8cbe38bdcb5738472efc3dd244837b5cf5e9affd881a3"
    );
    let pcm: Vec<_> = pcm16.iter().map(|s| *s as f32 / 32_768.0).collect();

    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().expect("home").join(".cache"))
        .join("lumen/eval")
        .canonicalize()
        .expect("evaluation cache");
    let directory = std::path::PathBuf::from(
        env_path("LUMEN_AMI_ROW_COMPARISON_DIR").expect("comparison directory"),
    )
    .canonicalize()
    .expect("comparison directory exists");
    assert!(
        directory.starts_with(&cache),
        "comparison must use evaluation cache"
    );
    let cuts_path = directory
        .join("rows.json")
        .canonicalize()
        .expect("frozen row cuts");
    assert_eq!(cuts_path.parent(), Some(directory.as_path()));
    assert!(std::fs::metadata(&cuts_path).expect("cuts metadata").len() <= 1_048_576);
    let cuts = std::fs::read(cuts_path).expect("row cuts");
    let finals: Vec<ScalarCut> = serde_json::from_slice(&cuts).expect("scalar row cuts");
    assert!(!finals.is_empty() && finals.len() <= 1_000);
    let confined_read = |name: &str, limit| {
        let path = directory
            .join(name)
            .canonicalize()
            .expect("frozen capture source");
        assert_eq!(path.parent(), Some(directory.as_path()));
        assert!(std::fs::metadata(&path).expect("source metadata").len() <= limit);
        std::fs::read(path).expect("capture source bytes")
    };
    let manifest_bytes = confined_read("capture-manifest.json", 32 * 1_048_576);
    let capture_bytes = confined_read("captured-rows.json", 32 * 1_048_576);
    let manifest: serde_json::Value =
        serde_json::from_slice(&manifest_bytes).expect("capture manifest");
    assert_eq!(manifest["fixture"]["id"], "ami-es2004a-720-840");
    assert_eq!(manifest["fixture"]["pcm_sha256"], pcm_hash);
    assert!(matches!(
        manifest["vendor"].as_str(),
        Some("soniox" | "speechmatics" | "elevenlabs")
    ));
    assert_eq!(manifest["event_delivery_barrier"]["stream_joined"], true);
    assert_eq!(
        manifest["event_delivery_barrier"]["observed_after_join"],
        true
    );
    let capture_hash = format!("{:x}", Sha256::digest(&capture_bytes));
    assert_eq!(manifest["artifacts"]["rows"]["sha256"], capture_hash);
    assert_eq!(
        manifest["artifacts"]["rows"]["bytes"].as_u64(),
        Some(capture_bytes.len() as u64)
    );
    let frames: Vec<Vec<serde_json::Value>> =
        serde_json::from_slice(&capture_bytes).expect("captured frames");
    assert_eq!(
        manifest["artifacts"]["rows"]["frame_count"].as_u64(),
        Some(frames.len() as u64)
    );
    let source_cuts: Vec<_> = frames
        .last()
        .expect("terminal frame")
        .iter()
        .map(|row| ScalarCut {
            start_ms: row["start_ms"].as_i64().expect("source start"),
            end_ms: row["end_ms"].as_i64().expect("source end"),
        })
        .collect();
    assert_eq!(
        finals, source_cuts,
        "cuts must match the frozen final captured frame"
    );
    let rows: Vec<_> = finals
        .iter()
        .enumerate()
        .map(|(i, row)| {
            // Preserve captured end overshoot; production clips audio reads to PCM.
            assert!(row.start_ms >= 0 && row.start_ms < row.end_ms && row.start_ms < 120_000);
            AttributionRow {
                id: format!("r{i}"),
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                locked_speaker: None,
            }
        })
        .collect();
    // Reserve before inference; repeated comparisons must use a new directory.
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("comparison.json"))
        .expect("fresh comparison output");
    let embedding_path = embedder::embedding_model_path().expect("embedding model path");
    let segmentation_path =
        super::segmentation::segmentation_model_path().expect("turn model path");
    let embedding_hash = format!(
        "{:x}",
        Sha256::digest(std::fs::read(&embedding_path).expect("installed embedding model"))
    );
    let segmentation_hash = format!(
        "{:x}",
        Sha256::digest(std::fs::read(&segmentation_path).expect("installed turn model"))
    );
    assert_eq!(embedding_hash, embedder::EMBEDDING_MODEL_SHA256);
    assert_eq!(segmentation_hash, super::segmentation::SEG_MODEL_SHA256);
    let emb = embedder::SpeakerEmbedder::load(&embedding_path).expect("load embedder");
    let segmenter =
        super::segmentation::PyannoteSegmenter::load(&segmentation_path).expect("load segmenter");
    let legacy = attribute_rows(&pcm, &rows, &[], &emb, Opts::default());
    let current = super::row_attribution::attribute_rows_with_local_turns(
        &pcm,
        &rows,
        &[],
        &emb,
        &segmenter,
        Opts::default(),
        &|| false,
    )
    .expect("production saved attribution");
    let projection = |verdicts: &[super::row_attribution::RowVerdict]| {
        assert_eq!(verdicts.len(), rows.len());
        rows.iter()
            .zip(verdicts)
            .map(|(row, verdict)| {
                assert_eq!(verdict.id, row.id, "verdict belongs to this source row");
                assert!(
                    verdict.speaker.is_none(),
                    "empty library cannot name a speaker"
                );
                serde_json::json!({"start_ms": row.start_ms, "end_ms": row.end_ms,
                "cluster": verdict.cluster, "reason": verdict.reason.as_str()})
            })
            .collect::<Vec<_>>()
    };
    let result = serde_json::json!({
        "lane": "offline_model_comparison", "fixture_id": "ami-es2004a-720-840", "library_mode": "none",
        "pcm_sha256": pcm_hash, "truth_sha256": truth_hash, "row_cuts_sha256": format!("{:x}", Sha256::digest(&cuts)),
        "source_capture_sha256": capture_hash, "source_manifest_sha256": format!("{:x}", Sha256::digest(&manifest_bytes)),
        "source_vendor": manifest["vendor"], "source_phase": "terminal_captured_frame",
        "embedding_model_sha256": embedding_hash, "segmentation_model_sha256": segmentation_hash,
        "legacy": projection(&legacy), "current": projection(&current),
        "limitations": ["Scalar captured rows, not word DER or live latency", "No native UI or managed routing", "Quality is scored separately; inference success is not accuracy acceptance"]
    });
    serde_json::to_writer(&mut output, &result).expect("write comparison");
    output.write_all(b"\n").expect("finish comparison");
    output.sync_all().expect("persist comparison");
    println!(
        "natural saved attribution comparison captured {} rows",
        rows.len()
    );
}

/// Truth speaker for a row: the reference segment sharing the most time with
/// it. Overlap-weighted rather than midpoint-sampled, because on a natural
/// meeting a row can straddle a hand-off and the midpoint then picks a winner
/// by accident.
fn truth_for(segments: &[TruthSegment], start_ms: i64, end_ms: i64) -> Option<String> {
    let mut best: Option<(f64, &str)> = None;
    for seg in segments {
        let a = (seg.start * 1000.0).max(start_ms as f64);
        let b = (seg.end * 1000.0).min(end_ms as f64);
        let overlap = b - a;
        if overlap <= 0.0 {
            continue;
        }
        if best.is_none_or(|(o, _)| overlap > o) {
            best = Some((overlap, seg.speaker.as_str()));
        }
    }
    best.map(|(_, s)| s.to_string())
}

/// Enrol a voice library exactly the way `der_eval`'s replay does — first half
/// of each wav, chunked, running-mean centroid — so the two arms are given
/// identical libraries and any difference between them is the attribution path.
fn enrol(
    map: &BTreeMap<String, String>,
    embedder: &embedder::SpeakerEmbedder,
) -> Vec<(String, Vec<f32>)> {
    let mut library = Vec::new();
    for (profile_id, wav_path) in map {
        let Ok(pcm) = super::der_eval::load_16k(Path::new(wav_path)) else {
            panic!("read enrolment wav {wav_path}");
        };
        let half = &pcm[..pcm.len() / 2];
        let mut centroid: Vec<f32> = Vec::new();
        let mut folded = 0f32;
        for chunk in half.chunks(embedder::MAX_EMBED_SAMPLES) {
            if chunk.len() < embedder::MIN_EMBED_SAMPLES {
                continue;
            }
            let Ok(Some(mut e)) = embedder.embed_turn_16k(chunk) else {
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
    }
    library
}

/// The row-anchored arm of the speaker gate.
///
/// ```text
/// LUMEN_LIVE_REPLAY_WAV=…            the meeting audio
/// LUMEN_LIVE_REPLAY_FINALS=…         the transcript rows (start_ms/end_ms)
/// LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS=… the reference speaker segments
/// LUMEN_LIVE_REPLAY_PROFILES=…       optional enrolled voices
/// LUMEN_ROW_MAX_WRONG_PCT / _MAX_UNNAMED_PCT / _MIN_COVERED   the gate
/// ```
#[test]
#[ignore = "needs models and a generated fixture; driven by scripts/speaker-harness.sh"]
fn row_anchored_attribution_replay() {
    let wav = env_path("LUMEN_LIVE_REPLAY_WAV").expect("LUMEN_LIVE_REPLAY_WAV");
    let finals_path = env_path("LUMEN_LIVE_REPLAY_FINALS").expect("LUMEN_LIVE_REPLAY_FINALS");
    let truth_path =
        env_path("LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS").expect("LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS");

    let pcm = super::der_eval::load_16k(Path::new(&wav)).expect("read replay wav");
    let finals: Vec<EvalFinal> =
        serde_json::from_slice(&std::fs::read(&finals_path).expect("read finals")).expect("finals");
    let truth: Vec<TruthSegment> =
        serde_json::from_slice(&std::fs::read(&truth_path).expect("read truth")).expect("truth");

    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let emb = embedder::SpeakerEmbedder::load(&model).expect("load embedder");

    let library = match env_path("LUMEN_LIVE_REPLAY_PROFILES") {
        Some(path) => {
            let map: BTreeMap<String, String> =
                serde_json::from_slice(&std::fs::read(&path).expect("read profile map"))
                    .expect("parse profile map");
            let lib = enrol(&map, &emb);
            println!("enrolled {} voice profiles", lib.len());
            lib
        }
        None => {
            println!("no voice library — clusters will be unnamed, which is the no-enrolment case");
            Vec::new()
        }
    };

    let rows: Vec<AttributionRow> = finals
        .iter()
        .enumerate()
        .map(|(i, f)| AttributionRow {
            id: format!("r{i}"),
            start_ms: f.start_ms,
            end_ms: f.end_ms,
            locked_speaker: None,
        })
        .collect();

    // Sweep knobs live here, not in the module: production reads no environment
    // to decide who spoke, and a tuning hook in the shipped path is a hook
    // somebody eventually tunes in the field.
    let d = Opts::default();
    let opts = Opts {
        expected_speaker_count: None,
        found_z: env_f32("LUMEN_ROW_FOUND_Z", d.found_z),
        found_raw_floor: env_f32("LUMEN_ROW_FOUND_RAW", d.found_raw_floor),
        found_group_raw_floor: match std::env::var("LUMEN_ROW_FOUND_GROUP_RAW").as_deref() {
            Ok("off") => None,
            Ok(v) => Some(v.parse().expect("LUMEN_ROW_FOUND_GROUP_RAW")),
            Err(_) => d.found_group_raw_floor,
        },
        assign_z: env_f32("LUMEN_ROW_ASSIGN_Z", d.assign_z),
        assign_z_margin: env_f32("LUMEN_ROW_ASSIGN_Z_MARGIN", d.assign_z_margin),
        corroborate_z: env_f32("LUMEN_ROW_CORROBORATE_Z", d.corroborate_z),
        min_rows_to_corroborate: env_usize("LUMEN_ROW_CORROBORATE", d.min_rows_to_corroborate),
        min_voiced_samples: env_usize("LUMEN_ROW_MIN_VOICED", d.min_voiced_samples),
        min_voiced_to_found: env_usize("LUMEN_ROW_MIN_VOICED_FOUND", d.min_voiced_to_found),
        library_margin: env_f32("LUMEN_ROW_LIBRARY_MARGIN", d.library_margin),
        library_similarity: env_f32("LUMEN_ROW_LIBRARY_SIM", d.library_similarity),
        library_share_of_best: env_f32("LUMEN_ROW_LIBRARY_SHARE", d.library_share_of_best),
        library_share_of_best_brief: env_f32(
            "LUMEN_ROW_LIBRARY_SHARE_BRIEF",
            d.library_share_of_best_brief,
        ),
        library_cohort_z: env_f32("LUMEN_ROW_LIBRARY_Z", d.library_cohort_z),
        library_cohort_z_settled: env_f32(
            "LUMEN_ROW_LIBRARY_Z_SETTLED",
            d.library_cohort_z_settled,
        ),
        library_cohort_floor: env_f32("LUMEN_ROW_LIBRARY_Z_FLOOR", d.library_cohort_floor),
        neighbour_fill_gap_ms: std::env::var("LUMEN_ROW_FILL_GAP_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d.neighbour_fill_gap_ms),
        library_separates: std::env::var("LUMEN_ROW_LIBRARY_SEPARATES")
            .map_or(d.library_separates, |v| v == "1"),
        join_leftover_groups: std::env::var("LUMEN_ROW_JOIN_LEFTOVERS")
            .map_or(d.join_leftover_groups, |v| v == "1"),
        heard_fill: std::env::var("LUMEN_ROW_HEARD_FILL").map_or(d.heard_fill, |v| {
            match v.as_str() {
                "any" => super::row_attribution::HeardFill::Any,
                "margin" => super::row_attribution::HeardFill::MarginOnly,
                "never" => super::row_attribution::HeardFill::Never,
                other => panic!("LUMEN_ROW_HEARD_FILL: any, margin or never, not {other:?}"),
            }
        }),
        join_small_groups: d.join_small_groups,
        show_quiet_speakers: d.show_quiet_speakers,
        window_rows: d.window_rows,
        earlier_lines: d.earlier_lines,
        recent_units: d.recent_units,
        // This evaluator reads no segmentation, so these rules have nothing to judge.
        two_voice_bar: d.two_voice_bar,
        overlap_dominance: d.overlap_dominance,
        turn_agreements: d.turn_agreements,
        min_turn_agreements: d.min_turn_agreements,
        live_min_turn_agreements: d.live_min_turn_agreements,
    };
    let verdicts = attribute_rows(&pcm, &rows, &library, &emb, opts);
    assert_eq!(verdicts.len(), rows.len());

    // ---- score, per row, the way the reader sees it -----------------------
    let mut correct = 0usize;
    let mut wrong = 0usize;
    let mut unnamed = 0usize;
    let mut unscorable = 0usize;
    let mut covered: BTreeSet<String> = BTreeSet::new();
    let mut reasons: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut row_detail: Vec<String> = Vec::new();

    for (row, verdict) in rows.iter().zip(verdicts.iter()) {
        *reasons.entry(verdict.reason.as_str()).or_default() += 1;
        let Some(want) = truth_for(&truth, row.start_ms, row.end_ms) else {
            unscorable += 1;
            continue;
        };
        match verdict.speaker.as_deref() {
            None => {
                unnamed += 1;
                // An unnamed row that was heard sat between two people. Which two,
                // and how close, is what tells a real near-tie from audio that
                // differs between machines, so print it rather than needing a rerun.
                let voiced = super::row_attribution::row_samples(&pcm, row.start_ms, row.end_ms);
                let nearest = match emb.embed_samples_16k(voiced, 4_400) {
                    Ok(Some(v)) => {
                        let mut sims: Vec<(f32, &str)> = library
                            .iter()
                            .map(|(id, p)| (unit_cosine(&v, p), id.as_str()))
                            .collect();
                        sims.sort_by(|a, b| b.0.total_cmp(&a.0));
                        match sims.as_slice() {
                            [(s1, p1), (s2, p2), ..] => {
                                format!("nearest {p1} {s1:.3} / {p2} {s2:.3} (gap {:.3})", s1 - s2)
                            }
                            [(s1, p1)] => format!("nearest {p1} {s1:.3}"),
                            [] => "no library".to_string(),
                        }
                    }
                    _ => "no voice".to_string(),
                };
                row_detail.push(format!(
                    "  row {}..{} ({}ms) truth={want} unnamed voiced={}ms reason={} {nearest}",
                    row.start_ms,
                    row.end_ms,
                    row.end_ms - row.start_ms,
                    voiced.len() / 16,
                    verdict.reason.as_str()
                ));
            }
            Some(got) if got == want => {
                correct += 1;
                covered.insert(want);
            }
            Some(got) => {
                wrong += 1;
                row_detail.push(format!(
                    "  row {}..{} ({}ms) truth={want} got={got} score={:.3} reason={}",
                    row.start_ms,
                    row.end_ms,
                    row.end_ms - row.start_ms,
                    verdict.score,
                    verdict.reason.as_str()
                ));
            }
        }
    }

    if std::env::var("LUMEN_ROW_TRACE").as_deref() == Ok("1") {
        for (row, verdict) in rows.iter().zip(verdicts.iter()) {
            let voiced = super::row_attribution::row_samples(&pcm, row.start_ms, row.end_ms);
            println!(
                "  TRACE {}..{} ({}ms) voiced={}ms truth={:?} cluster={:?} got={:?} {}",
                row.start_ms,
                row.end_ms,
                row.end_ms - row.start_ms,
                voiced.len() / 16,
                truth_for(&truth, row.start_ms, row.end_ms),
                verdict.cluster,
                verdict.speaker,
                verdict.reason.as_str()
            );
        }
    }

    // ---- diarization score, for a meeting with no enrolled voices ---------
    //
    // Without a library there are no names to be right about, so the question
    // becomes the diarization one: does each cluster hold one person. Scored by
    // mapping every cluster to the truth speaker it holds the most *time* of,
    // then asking how much speech that mapping gets right. Time-weighted as
    // well as row-weighted, because a meeting of 36 turns where 21 are
    // sub-second backchannels is two different questions depending on which you
    // count, and reporting only the flattering one is how this repository has
    // been misled before.
    {
        let mut per_cluster: BTreeMap<usize, BTreeMap<String, f64>> = BTreeMap::new();
        for (row, verdict) in rows.iter().zip(verdicts.iter()) {
            let (Some(c), Some(want)) =
                (verdict.cluster, truth_for(&truth, row.start_ms, row.end_ms))
            else {
                continue;
            };
            *per_cluster.entry(c).or_default().entry(want).or_default() +=
                (row.end_ms - row.start_ms) as f64;
        }
        let mut mapped: BTreeMap<usize, String> = BTreeMap::new();
        for (c, tally) in &per_cluster {
            if let Some((who, _)) = tally.iter().max_by(|a, b| a.1.total_cmp(b.1)) {
                mapped.insert(*c, who.clone());
            }
        }
        let mut rows_ok = 0usize;
        let mut rows_seen = 0usize;
        let mut ms_ok = 0f64;
        let mut ms_seen = 0f64;
        let mut mapped_covered: BTreeSet<String> = BTreeSet::new();
        for (row, verdict) in rows.iter().zip(verdicts.iter()) {
            let Some(want) = truth_for(&truth, row.start_ms, row.end_ms) else {
                continue;
            };
            let ms = (row.end_ms - row.start_ms) as f64;
            rows_seen += 1;
            ms_seen += ms;
            if verdict.cluster.and_then(|c| mapped.get(&c)) == Some(&want) {
                rows_ok += 1;
                ms_ok += ms;
                mapped_covered.insert(want);
            }
        }
        println!(
            "cluster purity (majority-mapped, no names needed): rows={rows_ok}/{rows_seen}              ({:.1}%)  time={:.1}%  speakers-recovered={}/{}",
            if rows_seen == 0 { 0.0 } else { 100.0 * rows_ok as f64 / rows_seen as f64 },
            if ms_seen == 0.0 { 0.0 } else { 100.0 * ms_ok / ms_seen },
            mapped_covered.len(),
            truth.iter().map(|s| s.speaker.as_str()).collect::<BTreeSet<_>>().len(),
        );
        let min_time = env_f32("LUMEN_ROW_MIN_TIME_PCT", 0.0);
        let got_time = if ms_seen == 0.0 {
            0.0
        } else {
            100.0 * ms_ok / ms_seen
        };
        assert!(
            got_time >= min_time as f64,
            "time-weighted cluster purity {got_time:.1}% is under the {min_time:.1}% floor"
        );
        let min_recovered = env_usize("LUMEN_ROW_MIN_RECOVERED", 0);
        assert!(
            mapped_covered.len() >= min_recovered,
            "only {} of the meeting's speakers survive as their own cluster, {min_recovered} required",
            mapped_covered.len()
        );
    }

    let clusters: BTreeSet<usize> = verdicts.iter().filter_map(|v| v.cluster).collect();
    let truth_speakers: BTreeSet<&str> = truth.iter().map(|s| s.speaker.as_str()).collect();
    let scored = correct + wrong + unnamed;
    let pct = |n: usize| {
        if scored == 0 {
            0.0
        } else {
            100.0 * n as f64 / scored as f64
        }
    };

    println!(
        "row-anchored: rows={scored} correct={correct} ({:.1}%) wrong={wrong} ({:.1}%) \
         unnamed={unnamed} ({:.1}%) unscorable={unscorable}",
        pct(correct),
        pct(wrong),
        pct(unnamed)
    );
    println!(
        "clusters={} truth-speakers={} distinct-readers-covered={}/{}",
        clusters.len(),
        truth_speakers.len(),
        covered.len(),
        truth_speakers.len()
    );
    println!("reasons: {reasons:?}");
    for line in &row_detail {
        println!("{line}");
    }

    // ---- gate --------------------------------------------------------------
    let max_wrong = env_f32("LUMEN_ROW_MAX_WRONG_PCT", 100.0);
    let max_unnamed = env_f32("LUMEN_ROW_MAX_UNNAMED_PCT", 100.0);
    let min_covered = env_usize("LUMEN_ROW_MIN_COVERED", 0);
    let max_clusters = env_usize("LUMEN_ROW_MAX_CLUSTERS", usize::MAX);

    assert!(
        pct(wrong) <= max_wrong as f64,
        "wrong rows {:.1}% exceeds the {max_wrong:.1}% ceiling — a row carrying \
         somebody else's name is the first symptom the owner reported",
        pct(wrong)
    );
    assert!(
        pct(unnamed) <= max_unnamed as f64,
        "unnamed rows {:.1}% exceeds the {max_unnamed:.1}% ceiling — a row with no \
         name is the second symptom the owner reported",
        pct(unnamed)
    );
    assert!(
        covered.len() >= min_covered,
        "distinct readers covered {} < required {min_covered}: a participant was \
         dissolved into somebody else",
        covered.len()
    );
    assert!(
        clusters.len() <= max_clusters,
        "{} clusters exceeds the {max_clusters} ceiling — the pass invented \
         participants who were never in the room",
        clusters.len()
    );
}

/// Diagnostic: how far apart two rows of the SAME speaker look, as a function
/// of how much audio the shorter of them carries.
///
/// A single global similarity bar assumes that number is constant. It is not —
/// a 600 ms embedding of a voice is a far noisier estimate than a 6 s one, so
/// two short rows of one person can sit further apart than two long rows of two
/// different people. That is the mechanism behind over-splitting, and this
/// prints the curve the fix has to follow.
///
/// Reads the same inputs as the scoring leg.
#[test]
#[ignore = "diagnostic; needs a fixture and the model"]
fn same_speaker_similarity_decays_with_row_length() {
    let wav = env_path("LUMEN_LIVE_REPLAY_WAV").expect("LUMEN_LIVE_REPLAY_WAV");
    let truth_path =
        env_path("LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS").expect("LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS");
    let finals_path = env_path("LUMEN_LIVE_REPLAY_FINALS").expect("LUMEN_LIVE_REPLAY_FINALS");

    let pcm = super::der_eval::load_16k(std::path::Path::new(&wav)).expect("read wav");
    let truth: Vec<TruthSegment> =
        serde_json::from_slice(&std::fs::read(&truth_path).expect("truth")).expect("truth json");
    let finals: Vec<EvalFinal> =
        serde_json::from_slice(&std::fs::read(&finals_path).expect("finals")).expect("finals json");

    let model = embedder::ensure_embedding_model_available().expect("model");
    let emb = embedder::SpeakerEmbedder::load(&model).expect("embedder");

    struct Obs {
        who: String,
        ms: i64,
        v: Vec<f32>,
        stats: (f32, f32),
    }
    let cohort = super::reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG);
    let mut obs: Vec<Obs> = Vec::new();
    for f in &finals {
        let Some(who) = truth_for(&truth, f.start_ms, f.end_ms) else {
            continue;
        };
        let audio = super::row_attribution::row_samples(&pcm, f.start_ms, f.end_ms);
        if let Ok(Some(v)) = emb.embed_samples_16k(audio, 4_400) {
            let stats = super::row_attribution::cohort_stats(
                &v,
                cohort,
                super::row_attribution::COHORT_TOP_N,
            );
            obs.push(Obs {
                who,
                ms: f.end_ms - f.start_ms,
                v,
                stats,
            });
        }
    }
    println!("embedded {} rows", obs.len());

    // Buckets on the SHORTER row of each pair — the noisier estimate is the one
    // that bounds how close the pair can get.
    let edges = [0i64, 800, 1_200, 2_000, 4_000, i64::MAX];
    let names = ["<800ms", "0.8-1.2s", "1.2-2s", "2-4s", ">4s"];
    println!(
        "\n{:<10} {:>6} {:>8} {:>8} {:>8} | {:>6} {:>8} {:>8}",
        "shorter", "same", "p05", "median", "min", "diff", "p95", "max"
    );
    for b in 0..names.len() {
        let (lo, hi) = (edges[b], edges[b + 1]);
        let mut same: Vec<f32> = Vec::new();
        let mut diff: Vec<f32> = Vec::new();
        for i in 0..obs.len() {
            for j in (i + 1)..obs.len() {
                let shorter = obs[i].ms.min(obs[j].ms);
                if shorter < lo || shorter >= hi {
                    continue;
                }
                let raw: f32 = obs[i]
                    .v
                    .iter()
                    .zip(obs[j].v.iter())
                    .map(|(a, b)| a * b)
                    .sum();
                let c = if std::env::var("LUMEN_CURVE_ZNORM").as_deref() == Ok("1") {
                    super::row_attribution::asnorm(raw, obs[i].stats, obs[j].stats)
                } else {
                    raw
                };
                if obs[i].who == obs[j].who {
                    same.push(c)
                } else {
                    diff.push(c)
                }
            }
        }
        let pct = |v: &mut Vec<f32>, p: f32| {
            if v.is_empty() {
                return f32::NAN;
            }
            v.sort_by(|a, b| a.total_cmp(b));
            v[((v.len() - 1) as f32 * p) as usize]
        };
        let (n_s, n_d) = (same.len(), diff.len());
        let (p05, med, mn) = (
            pct(&mut same, 0.05),
            pct(&mut same, 0.50),
            same.first().copied().unwrap_or(f32::NAN),
        );
        let (p95, mx) = (
            pct(&mut diff, 0.95),
            diff.last().copied().unwrap_or(f32::NAN),
        );
        println!(
            "{:<10} {:>6} {:>8.3} {:>8.3} {:>8.3} | {:>6} {:>8.3} {:>8.3}",
            names[b], n_s, p05, med, mn, n_d, p95, mx
        );
    }
    println!(
        "\nRead it as: a bar above the same-speaker p05 in a bucket SPLITS that bucket's own \
         speaker; a bar below the different-speaker p95 MERGES two people there."
    );
}
