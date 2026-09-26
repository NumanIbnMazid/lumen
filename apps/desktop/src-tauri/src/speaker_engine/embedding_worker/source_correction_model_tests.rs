//! Explicit opt-in: registered synthetic PCM and pinned native models only.
use super::*;
use crate::speaker_engine::embedder;
use sha2::{Digest, Sha256};
use std::path::Path;

fn clip(root: &Path, value: &serde_json::Value, expected: &str) -> Vec<i16> {
    assert_eq!(value["source"].as_str(), Some(expected));
    let path = root.join(expected).canonicalize().unwrap();
    assert!(path.starts_with(root.canonicalize().unwrap()));
    let mut reader = hound::WavReader::open(path).unwrap();
    assert_eq!(reader.spec().sample_rate, 16000);
    assert_eq!(reader.spec().channels, 1);
    assert_eq!(reader.spec().bits_per_sample, 16);
    let samples: Vec<_> = reader.samples::<i16>().map(Result::unwrap).collect();
    let start = value["sourceStart"].as_u64().unwrap() as usize;
    let end = value["sourceEnd"].as_u64().unwrap() as usize;
    let pcm = samples[start..end].to_vec();
    let bytes: Vec<_> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
    assert_eq!(
        format!("{:x}", Sha256::digest(bytes)),
        value["pcmSha256"].as_str().unwrap()
    );
    pcm
}

fn floats(pcm: &[i16]) -> Vec<f32> {
    pcm.iter().map(|sample| *sample as f32 / 32768.0).collect()
}

fn normalized(vector: &mut [f32]) {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    assert!(norm > 0.0 && norm.is_finite());
    for value in vector {
        *value /= norm;
    }
}

fn enrollment_profiles(
    root: &Path,
    manifest: &serde_json::Value,
    embedder: &SpeakerEmbedder,
) -> Vec<(String, Vec<f32>)> {
    let mut profiles = Vec::new();
    for (index, alias) in ["A", "B", "C", "D"].iter().enumerate() {
        let source = &manifest["enrollment"][index];
        assert_eq!(source["speaker"].as_str(), Some(*alias));
        let pcm = clip(root, source, &format!("enrollment-{alias}.wav"));
        let half = floats(&pcm[..pcm.len() / 2]);
        let mut sum = Vec::new();
        for chunk in half.chunks(embedder::MAX_EMBED_SAMPLES) {
            if chunk.len() < embedder::MIN_EMBED_SAMPLES {
                continue;
            }
            let mut embedding = embedder.embed_turn_16k(chunk).unwrap().unwrap();
            normalized(&mut embedding);
            if sum.is_empty() {
                sum = vec![0.0; embedding.len()];
            }
            for (total, value) in sum.iter_mut().zip(embedding) {
                *total += value;
            }
        }
        normalized(&mut sum);
        profiles.push((alias.to_string(), sum));
    }
    profiles
}

/// Accelerated native-core diagnostic: the actual buffer schedules the actual
/// worker from the production audio clock. Fixed-grid placeholder finals carry
/// no reference speaker labels or oracle boundary cuts.
#[test]
#[ignore = "registered synthetic full PCM and pinned production worker models"]
fn source_crop_actual_audio_queue_retains_correct_original_sources() {
    let fixture = std::env::var_os("LUMEN_RELIABILITY_FIXTURE_DIR").expect("explicit fixture");
    let root = Path::new(&fixture);
    let bytes = std::fs::read(root.join("manifest.json")).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "eb36d003d0427e27fd148938d25f073f5a0121c10d390b8f6d8d42bd93eaaa47"
    );
    let manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let source = serde_json::json!({"source":"clean.wav", "sourceStart":0,
        "sourceEnd":manifest["samples"], "pcmSha256":manifest["cleanPcmSha256"]});
    let pcm = clip(root, &source, "clean.wav");
    let models = attest_cached_public_boundary_models_for_test();
    let embedder = SpeakerEmbedder::load(&embedder::embedding_model_path().unwrap()).unwrap();
    let profiles = enrollment_profiles(root, &manifest, &embedder);

    drop(embedder);
    let buffer = Arc::new(LiveTranscriptBuffer::new("synthetic-source-queue".into()));
    buffer.set_local_first(true);
    buffer.load_profile_embeddings(profiles);
    buffer.load_profile_names(
        ["A", "B", "C", "D"]
            .into_iter()
            .map(|name| (name.to_string(), name.to_string()))
            .collect(),
    );
    let tap = Arc::new(TurnAudioTap::new(16000, 120));
    buffer.attach_turn_tap(tap.clone());
    buffer.activate_audio_clock_contexts();
    let worker =
        spawn_joinable_public_boundary_worker(Arc::downgrade(&buffer), tap.clone(), models);
    let mut session = PublicBoundaryProbeSession::new(buffer, worker);
    session.wait_for_startup().unwrap();
    let mut clock = LocalContextClock::new(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
    let mut previous_end = 0;
    let mut changed = std::collections::HashSet::new();
    let mut corrected = std::collections::HashSet::new();
    for (index, chunk) in pcm.chunks(3200).enumerate() {
        tap.push(chunk);
        let end = tap.stream_end_ms();
        session.buffer().push_final_segment(
            previous_end,
            end,
            format!("synthetic token {index}"),
            None,
            None,
            None,
        );
        previous_end = end;
        let due = clock.due_through(end);
        for context in &due {
            assert!(session.buffer().enqueue_local_context_at(*context));
        }
        if due.is_empty() {
            continue;
        }
        assert!(session.sender().drain(Duration::from_secs(90)));
        let rows = session.buffer().snapshot_segments();
        let roster = session.buffer().snapshot_speakers_for_ui();
        for row in rows {
            if matches!(
                row.speaker_update_reason.as_deref(),
                Some("acoustic_source_uncertain" | "acoustic_source_corrected")
            ) {
                let public_name = row
                    .speaker_id
                    .as_ref()
                    .and_then(|id| roster.iter().find(|speaker| &speaker.id == id))
                    .and_then(|speaker| speaker.name.as_deref());
                if changed.insert((row.start_ms, row.end_ms, row.speaker_update_reason.clone())) {
                    println!("actual_queue_source context={end} row={}..{} reason={:?} name={public_name:?}",
                        row.start_ms,row.end_ms,row.speaker_update_reason);
                }
                if row.speaker_update_reason.as_deref() == Some("acoustic_source_corrected") {
                    corrected.insert((row.start_ms, row.end_ms));
                }
            }
        }
    }
    assert!(session.sender().drain(Duration::from_secs(90)));
    let status = session.buffer().acoustic_status_arc();
    assert!(status.embedder_loaded.load(Ordering::Acquire));
    assert!(status.segmenter_loaded.load(Ordering::Acquire));
    println!(
        "actual_queue_summary source_changes={} corrected={} embedded_contexts={}",
        changed.len(),
        corrected.len(),
        status.turns_embedded.load(Ordering::Relaxed)
    );
    // These source intervals were observed in the stage trace to reach the
    // real crop/Retain policy. Reference labels only verify output here; they
    // never choose job boundaries or assign a session identity.
    let rows = session.buffer().snapshot_segments();
    let roster = session.buffer().snapshot_speakers_for_ui();
    for start in [
        4000, 4200, 4400, 4600, 11000, 11200, 11400, 11600, 32000, 32400, 32600, 32800, 41000,
        41200, 41400, 41600,
    ] {
        let row = rows.iter().find(|row| row.start_ms == start).unwrap();
        let truth = manifest["turns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|turn| {
                turn["startSample"].as_i64().unwrap() <= row.start_ms * 16
                    && turn["endSample"].as_i64().unwrap() >= row.end_ms * 16
            })
            .unwrap();
        let name = row
            .speaker_id
            .as_ref()
            .and_then(|id| roster.iter().find(|speaker| &speaker.id == id))
            .and_then(|speaker| speaker.name.as_deref());
        assert_eq!(name, truth["speaker"].as_str());
    }
    assert_eq!(session.shutdown(), (true, true));
    assert!(
        changed.is_empty(),
        "correctly attributed original sources must be retained"
    );
}

#[test]
#[ignore = "registered synthetic actual labelled-final enqueue and pinned models"]
fn source_conflict_actual_final_queue_withdraws_only_current_b() {
    let fixture = std::env::var_os("LUMEN_RELIABILITY_FIXTURE_DIR").expect("explicit fixture");
    let root = Path::new(&fixture);
    let bytes = std::fs::read(root.join("manifest.json")).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "eb36d003d0427e27fd148938d25f073f5a0121c10d390b8f6d8d42bd93eaaa47"
    );
    let manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let embedder = SpeakerEmbedder::load(&embedder::embedding_model_path().unwrap()).unwrap();
    let profiles = enrollment_profiles(root, &manifest, &embedder);
    drop(embedder);
    let a = clip(root, &manifest["turns"][0], "evaluation-0.wav");
    let b = clip(root, &manifest["turns"][1], "evaluation-1.wav");
    let returning_a = clip(root, &manifest["turns"][2], "evaluation-2.wav");
    for (current_pcm, different) in [(&b, true), (&returning_a, false)] {
        let models = attest_cached_public_boundary_models_for_test();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "synthetic-source-final-queue".into(),
        ));
        buffer.set_local_first(false);
        buffer.load_profile_embeddings(profiles.clone());
        buffer.load_profile_names(
            ["A", "B", "C", "D"]
                .into_iter()
                .map(|name| (name.to_string(), name.to_string()))
                .collect(),
        );
        let tap = Arc::new(TurnAudioTap::new(16000, 120));
        buffer.attach_turn_tap(tap.clone());
        let worker =
            spawn_joinable_public_boundary_worker(Arc::downgrade(&buffer), tap.clone(), models);
        let mut session = PublicBoundaryProbeSession::new(buffer, worker);
        session.wait_for_startup().unwrap();
        tap.push(&a);
        let a_end = tap.stream_end_ms();
        session.buffer().push_final_segment(
            0,
            a_end,
            "synthetic original A".into(),
            None,
            None,
            Some("S1"),
        );
        assert!(session.sender().drain(Duration::from_secs(90)));
        let first = session.buffer().snapshot_segments()[0].clone();
        let a_id = first.speaker_id.clone().unwrap();
        assert_eq!(
            session
                .buffer()
                .snapshot_speakers_for_ui()
                .iter()
                .find(|speaker| speaker.id == a_id)
                .unwrap()
                .name
                .as_deref(),
            Some("A")
        );
        let a_count = session.buffer().embedding_for_speaker(&a_id).unwrap().1;
        tap.push(current_pcm);
        let b_end = tap.stream_end_ms();
        session.buffer().push_final_segment(
            a_end,
            b_end,
            "synthetic current source".into(),
            None,
            None,
            Some("S1"),
        );
        assert!(session.sender().drain(Duration::from_secs(90)));
        let rows = session.buffer().snapshot_segments();
        let unchanged = rows[0].speaker_id.as_ref() == Some(&a_id);
        let current_unknown = rows[1].speaker_id.is_none();
        let reason = rows[1].speaker_update_reason.clone();
        let count_unchanged = session.buffer().embedding_for_speaker(&a_id).unwrap().1 == a_count;
        println!("actual_final_queue previous_unchanged={unchanged} current_unknown={current_unknown} reason={reason:?} counts_unchanged={count_unchanged}");
        assert_eq!(session.shutdown(), (true, true));
        assert!(unchanged);
        assert_eq!(current_unknown, different);
        if different {
            assert!(count_unchanged);
            assert_eq!(reason.as_deref(), Some("acoustic_source_uncertain"));
        } else {
            assert_eq!(rows[1].speaker_id.as_deref(), Some(a_id.as_str()));
            assert_ne!(reason.as_deref(), Some("acoustic_source_uncertain"));
        }
    }
}
