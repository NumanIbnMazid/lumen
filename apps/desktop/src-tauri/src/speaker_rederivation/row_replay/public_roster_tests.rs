#[test]
#[ignore = "requires installed local embedding and segmentation models"]
fn guided_saved_public_two_readers() {
    let dir = tempfile::tempdir().unwrap();
    let (wav, turns, readers) = two_speaker_meeting(dir.path());
    let mut rows = Vec::new();
    let mut truth = Vec::new();
    for (i, (turn, who)) in turns.iter().zip(readers).enumerate() {
        // Retain long anchor lines from both readers, fragment the others at
        // subsecond offsets, and include overlapping transcript boundaries.
        let split: &[(i64, i64)] = match i {
            0 | 1 => &[(0, 2000)],
            4 => &[(0, 1400), (1350, 2000)],
            _ => &[(0, 1200), (1200, 2000)],
        };
        for &(a, b) in split {
            let mut row = turn.clone();
            row.id = format!("saved-{}", rows.len());
            row.speaker_id = Some(format!("stale-{}", rows.len()));
            row.speaker_update_reason = Some("rederived_speaker_identification".into());
            row.start_ms = turn.start_ms + a;
            row.end_ms = turn.start_ms + b;
            rows.push(row);
            truth.push(if who == "A" { "p-a" } else { "p-b" });
        }
    }
    score_public_saved(wav, &rows, &truth, false);
}

#[test]
#[ignore = "multi-minute public saved-speaker evaluation with installed local models"]
fn stress_saved_public_two_readers() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut turns, _) = two_speaker_meeting(dir.path());
    let template = turns.remove(0);
    let wav = dir.path().join("public-fragments.wav");
    let voices = [fixture("1089.wav"), fixture("1188.wav")];
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&wav, spec).unwrap();
    let mut rows = Vec::new();
    let mut truth = Vec::new();
    let mut elapsed = 0;
    // Two 8 s public excerpts, reused at different offsets. The composition measures
    // short-row behavior and scaling, rather than additional independent speakers.
    for i in 0..163 {
        let who = (i / 3) % 2;
        let duration = [650usize, 1250, 1700, 2600, 1000, 1450, 3500][i % 7];
        let samples = duration * RATE / 1000;
        let voice = &voices[who];
        let from = (i * 7691) % (voice.len() - samples);
        for &sample in &voice[from..from + samples] {
            writer.write_sample(sample).unwrap();
        }
        let mut row = template.clone();
        row.id = format!("row-{i}");
        row.speaker_id = Some(match i % 27 {
            0 => "local-p-a".into(),
            1 => "local-p-b".into(),
            2 => "local-decoy".into(),
            stale => format!("stale-{stale}"),
        });
        row.speaker_update_reason = Some("rederived_speaker_identification".into());
        row.start_ms = if i % 11 == 5 { elapsed - 60 } else { elapsed };
        elapsed += duration as i64;
        row.end_ms = elapsed;
        truth.push(if who == 0 { "p-a" } else { "p-b" });
        rows.push(row);
    }
    writer.finalize().unwrap();
    score_public_saved(wav, &rows, &truth, true);
}

fn score_public_saved(
    wav: std::path::PathBuf,
    rows: &[TranscriptSegmentRow],
    truth: &[&str],
    stress: bool,
) {
    let model = embedder::embedding_model_path().expect("install the embedding model");
    let embedder = embedder::SpeakerEmbedder::load(&model).expect("load embedder");
    let profiles = [
        ("p-a", "1089.wav"),
        ("p-b", "1188.wav"),
        ("decoy", "3729.wav"),
    ];
    let request = ReplayRequest {
        meeting_id: "m",
        audio_path: wav,
        finals: &rows,
        profile_embeddings: profiles
            .iter()
            .map(|(id, file)| (id.to_string(), enrol(file, &embedder)))
            .collect(),
        profile_names: profiles
            .iter()
            .map(|(id, _)| (id.to_string(), id.to_string()))
            .collect(),
        profile_negatives: Vec::new(),
        reader_named_speakers: Vec::new(),
    };

    let speakers: Vec<_> = profiles
        .iter()
        .map(|(id, _)| crate::db::SpeakerRow {
            id: format!("local-{id}"),
            meeting_id: "m".into(),
            label: id.to_string(),
            name: Some(id.to_string()),
            voice_profile_id: Some(id.to_string()),
            match_source: "voice_library".into(),
            created_at: 0,
            updated_at: None,
        })
        .collect();
    let before: std::collections::BTreeSet<_> =
        rows.iter().filter_map(|r| r.speaker_id.as_ref()).collect();
    for count in [None, Some(2)] {
        let replayed = RowAnchoredReplay {
            expected_speaker_count: count,
        }
        .replay(&request, &|| false)
        .unwrap();
        let plan = super::super::plan_rederivation(rows, &replayed, &speakers);
        let mut by_owner = std::collections::BTreeMap::<String, [usize; 2]>::new();
        let mut correct_name = [0; 2];
        let mut wrong_name = [0; 2];
        let mut unknown = [0; 2];
        let mut unnamed = [0; 2];
        let mut rejected_name = [0; 2];
        for (i, (row, expected)) in rows.iter().zip(truth).enumerate() {
            let reader = usize::from(*expected == "p-b");
            let owner = plan
                .rewrites
                .iter()
                .find(|r| r.segment_id == row.id)
                .map(|r| r.speaker_id.as_deref())
                .unwrap_or(row.speaker_id.as_deref());
            if replayed[i]
                .rejected_profile_ids
                .iter()
                .any(|id| id == expected)
            {
                rejected_name[reader] += 1;
            }
            if let Some(id) = owner {
                by_owner.entry(id.to_owned()).or_default()[reader] += 1;
                if id == format!("local-{expected}") {
                    correct_name[reader] += 1;
                } else if speakers.iter().any(|s| s.id == id) {
                    wrong_name[reader] += 1;
                } else {
                    unnamed[reader] += 1;
                }
            } else {
                unknown[reader] += 1;
            }
        }
        // Exhaustive best one-to-one mapping for exactly two reference readers.
        let groups: Vec<_> = by_owner.values().collect();
        let mut grouped = 0;
        for (i, a) in groups.iter().enumerate() {
            grouped = grouped.max(a[0]).max(a[1]);
            for (j, b) in groups.iter().enumerate() {
                if i != j {
                    grouped = grouped.max(a[0] + b[1]);
                }
            }
        }
        println!("public saved replay {count:?}: {} rows, {} initial owners, {} owners, {grouped} correctly grouped, correct names {correct_name:?}, wrong names {wrong_name:?}, unnamed {unnamed:?}, unknown {unknown:?}, true profile rejected {rejected_name:?}, group by true reader {by_owner:?}", rows.len(),before.len(), by_owner.len());
        if count.is_some() {
            assert_eq!(by_owner.len(), 2);
            assert!(
                grouped * 3 >= rows.len() * 2,
                "at least two thirds of all rows correctly grouped"
            );
            assert_eq!(
                wrong_name,
                [0, 0],
                "no row assigned an incorrect enrolled identity"
            );
            if !stress {
                assert_eq!(unnamed, [0, 0]);
                assert_eq!(grouped, correct_name.iter().sum::<usize>());
            }
        }
    }
}
