use super::*;
use std::cell::Cell;

fn voice(x: f32, y: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = x;
    v[1] = y;
    normalise(&mut v);
    v
}

fn row(index: usize) -> AttributionRow {
    AttributionRow {
        id: format!("row-{index}"),
        start_ms: index as i64 * 4_000,
        end_ms: index as i64 * 4_000 + 3_000,
        locked_speaker: None,
    }
}

fn decide(
    rows: &[AttributionRow],
    observed: &[Observed],
    positives: &[LibraryProfile],
    negatives: &[LibraryProfile],
) -> Vec<RowVerdict> {
    attribute_observed_rows_cancellable(
        rows,
        LibraryEvidence {
            profiles: positives,
            negatives,
        },
        Opts::default(),
        observed,
        &[],
        &[],
        &[],
        &|| false,
    )
    .unwrap()
}

#[test]
fn negative_examples_block_saved_names_without_changing_other_profiles_or_manual_rows() {
    let mut rows: Vec<_> = (0..3).map(row).collect();
    rows[1].locked_speaker = Some("profile-a".into());
    let observed: Vec<_> = [voice(1.0, 0.0), voice(1.0, 0.0), voice(0.0, 1.0)]
        .into_iter()
        .enumerate()
        .map(|(index, embedding)| Observed {
            index,
            embedding,
            voiced: 48_000,
        })
        .collect();
    let positives = vec![
        ("profile-a".into(), voice(1.0, 0.0)),
        ("profile-b".into(), voice(0.0, 1.0)),
    ];
    let control = decide(&rows, &observed, &positives, &[]);
    assert_eq!(control[0].speaker.as_deref(), Some("profile-a"));
    let result = decide(
        &rows,
        &observed,
        &positives,
        &[("profile-a".into(), voice(1.0, 0.0))],
    );
    assert_eq!(result[0].speaker, None);
    assert_eq!(result[1].speaker.as_deref(), Some("profile-a"));
    assert_eq!(result[1].reason, Reason::Locked);
    assert_eq!(result[2].speaker.as_deref(), Some("profile-b"));
}

#[test]
fn averaging_cannot_wash_away_a_rejected_source() {
    let rows: Vec<_> = (0..2).map(row).collect();
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(0.95, 0.31225),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(1.0, 0.0),
            voiced: 480_000,
        },
    ];
    let positive = vec![("profile-a".into(), voice(1.0, 0.0))];
    let negative = vec![("profile-a".into(), voice(0.0, 1.0))];
    let mut centroid: Vec<_> = observed[0]
        .embedding
        .iter()
        .zip(&observed[1].embedding)
        .map(|(a, b)| a + 10.0 * b)
        .collect();
    normalise(&mut centroid);
    assert!(cosine(&centroid, &negative[0].1) < Opts::default().library_similarity);
    assert!(cosine(&observed[0].embedding, &negative[0].1) > Opts::default().library_similarity);
    let control = decide(&rows, &observed, &positive, &[]);
    assert_eq!(control[0].cluster, control[1].cluster);
    assert!(control
        .iter()
        .all(|v| v.speaker.as_deref() == Some("profile-a")));
    let result = decide(&rows, &observed, &positive, &negative);
    assert!(result.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn negative_examples_block_short_row_library_rescue() {
    let rows: Vec<_> = (0..2).map(row).collect();
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0, 0.0),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(0.0, 1.0),
            voiced: 16_000,
        },
    ];
    let positive = vec![("profile-b".into(), voice(0.0, 1.0))];
    let control = decide(&rows, &observed, &positive, &[]);
    assert_eq!(control[1].reason, Reason::LibraryVouched);
    assert_eq!(control[1].speaker.as_deref(), Some("profile-b"));
    let result = decide(&rows, &observed, &positive, &positive);
    assert_eq!(result[1].cluster, None);
    assert_eq!(result[1].speaker, None);
    assert_eq!(result[1].reason, Reason::Ambiguous);
}

#[test]
fn cancellation_during_linkage_returns_no_partial_labels() {
    let sim = vec![vec![1.0; 4]; 4];
    let calls = Cell::new(0);
    let cancelled = || {
        calls.set(calls.get() + 1);
        calls.get() >= 7
    };
    let result = average_linkage_matrix_cancellable(
        &sim,
        0.5,
        |_, _| false,
        &mut AttributionWork::new(&cancelled),
    );
    assert_eq!(result.unwrap_err(), "cancelled");
    assert_eq!(
        calls.get(),
        7,
        "cancelled after the first merge, before the next merge scan"
    );
    assert_eq!(average_linkage_matrix(&sim, 0.5, |_, _| false), vec![0; 4]);
}

#[test]
fn linkage_work_limit_returns_no_partial_labels() {
    let sim = vec![vec![1.0; 4]; 4];
    let mut work = AttributionWork {
        remaining: 29,
        cancelled: &|| false,
        until_poll: 256,
    };
    let result = average_linkage_matrix_cancellable(&sim, 0.5, |_, _| false, &mut work);
    assert_eq!(result.unwrap_err(), ATTRIBUTION_LIMIT);
}

#[test]
fn cancellation_during_pair_scoring_returns_no_verdicts() {
    let rows: Vec<_> = (0..2).map(row).collect();
    let observed: Vec<_> = (0..2)
        .map(|index| Observed {
            index,
            embedding: voice(1.0, 0.0),
            voiced: 48_000,
        })
        .collect();
    let calls = Cell::new(0);
    let result = attribute_observed_rows_cancellable(
        &rows,
        LibraryEvidence {
            profiles: &[],
            negatives: &[],
        },
        Opts::default(),
        &observed,
        &[],
        &[],
        &[],
        &|| {
            calls.set(calls.get() + 1);
            calls.get() >= 7
        },
    );
    assert_eq!(result.unwrap_err(), "cancelled");
    assert_eq!(calls.get(), 7);
}

#[test]
fn excessive_library_scoring_is_refused_before_allocating_pair_matrices() {
    let positives: Vec<_> = (0..2_000)
        .map(|i| (format!("profile-{i}"), voice(1.0, 0.0)))
        .collect();
    assert_eq!(
        admit_attribution(
            512,
            LibraryEvidence {
                profiles: &positives,
                negatives: &[]
            }
        )
        .unwrap_err(),
        ATTRIBUTION_LIMIT
    );
    assert!(admit_attribution(
        128,
        LibraryEvidence {
            profiles: &[],
            negatives: &[]
        }
    )
    .is_ok());
}
#[test]
fn saved_projection_and_planner_cannot_restore_a_rejected_profile() {
    use crate::db::{SpeakerRow, TranscriptSegmentRow};
    use crate::speaker_rederivation::{
        plan_rederivation, row_replay::project_verdicts, ReplayRequest,
    };
    let mut rows: Vec<_> = (0..4).map(row).collect();
    rows[1].locked_speaker = Some("speaker-a".into());
    let stored: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| TranscriptSegmentRow {
            id: row.id.clone(),
            meeting_id: "synthetic-planner".into(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            text: "line".into(),
            language: None,
            confidence: None,
            speaker_id: Some(if i == 2 { "speaker-b" } else { "speaker-a" }.into()),
            turn_key: Some(format!("turn-{:032x}", i + 1)),
            presentation: None,
            speaker_updated_at: None,
            speaker_update_reason: (i == 1).then(|| "manual_sentence_assign".into()),
            created_at: 0,
        })
        .collect();
    let speakers: Vec<_> = [("speaker-a", "profile-a"), ("speaker-b", "profile-b")]
        .into_iter()
        .enumerate()
        .map(|(i, (id, profile))| SpeakerRow {
            id: id.into(),
            meeting_id: "synthetic-planner".into(),
            label: format!("S{}", i + 1),
            name: Some(format!("Synthetic {}", i + 1)),
            voice_profile_id: Some(profile.into()),
            match_source: "acoustic".into(),
            created_at: 0,
            updated_at: None,
        })
        .collect();
    let observed: Vec<_> = [voice(1.0, 0.0), voice(1.0, 0.0), voice(0.0, 1.0)]
        .into_iter()
        .enumerate()
        .map(|(index, embedding)| Observed {
            index,
            embedding,
            voiced: 48_000,
        })
        .collect();
    let request = ReplayRequest {
        meeting_id: "synthetic-planner",
        audio_path: std::path::PathBuf::new(),
        finals: &stored,
        profile_embeddings: vec![
            ("profile-a".into(), voice(1.0, 0.0)),
            ("profile-b".into(), voice(0.0, 1.0)),
        ],
        profile_negatives: vec![("profile-a".into(), voice(1.0, 0.0))],
        profile_names: vec![
            ("profile-a".into(), "Synthetic 1".into()),
            ("profile-b".into(), "Synthetic 2".into()),
        ],
        reader_named_speakers: Vec::new(),
    };
    let control = decide(&rows, &observed, &request.profile_embeddings, &[]);
    let control_plan = plan_rederivation(
        &stored,
        &project_verdicts(&request, &rows, &control),
        &speakers,
    );
    assert!(control_plan
        .rewrites
        .iter()
        .filter(|r| r.segment_id == "row-0")
        .all(|r| r.speaker_id.as_deref() == Some("speaker-a")));
    let verdicts = decide(
        &rows,
        &observed,
        &request.profile_embeddings,
        &request.profile_negatives,
    );
    let replay = project_verdicts(&request, &rows, &verdicts);
    assert!(replay[0]
        .rejected_profile_ids
        .iter()
        .any(|p| p == "profile-a"));
    let plan = plan_rederivation(&stored, &replay, &speakers);
    let rewritten = plan
        .rewrites
        .iter()
        .find(|r| r.segment_id == "row-0")
        .expect("rejected stored owner must change");
    assert_ne!(rewritten.speaker_id.as_deref(), Some("speaker-a"));
    assert!(plan
        .new_speakers
        .iter()
        .any(|s| Some(&s.id) == rewritten.speaker_id.as_ref() && s.voice_profile_id.is_none()));
    assert!(
        !plan.rewrites.iter().any(|r| r.segment_id == "row-1"),
        "manual row stays untouched"
    );
    for (row, owner) in [("row-2", "speaker-b"), ("row-3", "speaker-a")] {
        assert!(
            plan.rewrites
                .iter()
                .filter(|r| r.segment_id == row)
                .all(|r| r.speaker_id.as_deref() == Some(owner)),
            "unaffected profile and ordinary no-evidence owner stay intact"
        );
    }
}

#[test]
fn rejected_short_row_cannot_borrow_the_same_profile_from_neighbors() {
    let mut rows: Vec<_> = (0..3).map(row).collect();
    rows[1].start_ms = 3_000;
    rows[1].end_ms = 3_500;
    rows[2].start_ms = 3_500;
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0, 0.0),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(0.95, 0.31225),
            voiced: 8_000,
        },
        Observed {
            index: 2,
            embedding: voice(1.0, 0.0),
            voiced: 48_000,
        },
    ];
    let positives = vec![("profile-a".into(), voice(1.0, 0.0))];
    let negatives = vec![("profile-a".into(), voice(0.0, 1.0))];
    // Only a heard row can be rejected by a profile's negatives, so this pins the guard on
    // the path that fills heard rows, which is off by default (LUM-0310).
    let opts = Opts {
        assign_z: f32::INFINITY,
        heard_fill: HeardFill::Any,
        ..Opts::default()
    };
    let run = |negatives: &[LibraryProfile]| {
        attribute_observed_rows_cancellable(
            &rows,
            LibraryEvidence {
                profiles: &positives,
                negatives,
            },
            opts,
            &observed,
            &[],
            &[],
            &[],
            &|| false,
        )
        .unwrap()
    };
    let control = run(&[]);
    assert_eq!(control[1].reason, Reason::Enclosed);
    assert_eq!(control[1].speaker.as_deref(), Some("profile-a"));
    let result = run(&negatives);
    assert_eq!(result[1].speaker, None);
    assert_eq!(result[1].cluster, None);
    assert_eq!(result[0].speaker.as_deref(), Some("profile-a"));
    assert_eq!(result[2].speaker.as_deref(), Some("profile-a"));
}
#[test]
fn a_centroid_negative_blocks_a_name_even_when_individual_rows_do_not() {
    let rows: Vec<_> = (0..2).map(row).collect();
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(0.98, 0.199),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(0.98, -0.199),
            voiced: 48_000,
        },
    ];
    let profiles = vec![("profile-a".into(), voice(1.0, 0.0))];
    let opts = Opts {
        library_similarity: 0.99,
        ..Opts::default()
    };
    assert!(observed
        .iter()
        .all(|o| cosine(&o.embedding, &profiles[0].1) < opts.library_similarity));
    let run = |negatives: &[LibraryProfile]| {
        attribute_observed_rows_cancellable(
            &rows,
            LibraryEvidence {
                profiles: &profiles,
                negatives,
            },
            opts,
            &observed,
            &[],
            &[],
            &[],
            &|| false,
        )
        .unwrap()
    };
    assert!(run(&[])
        .iter()
        .all(|v| v.speaker.as_deref() == Some("profile-a")));
    assert!(run(&profiles)
        .iter()
        .all(|v| v.speaker.is_none() && v.rejected_profile_ids == ["profile-a"]));
}

#[test]
fn cancellation_is_polled_inside_a_large_linkage_scan() {
    let sim = vec![vec![1.0; 32]; 32];
    let calls = Cell::new(0);
    let cancelled = || {
        calls.set(calls.get() + 1);
        calls.get() >= 36
    };
    let result = average_linkage_matrix_cancellable(
        &sim,
        0.5,
        |_, _| false,
        &mut AttributionWork::new(&cancelled),
    );
    assert_eq!(result.unwrap_err(), "cancelled");
    assert_eq!(
        calls.get(),
        36,
        "stopped during the first pair scan, before any merge"
    );
}

fn assert_negative_only_snapshot_rejects_stored_name(old_model: Option<&str>, voiced: usize) {
    use crate::db::{DbHandle, SpeakerRow, TranscriptSegmentRow};
    use crate::speaker_rederivation::{
        plan_rederivation, row_replay::project_verdicts, ReplayRequest,
    };
    let db = DbHandle::open_in_memory().unwrap();
    let rejected = db
        .upsert_voice_profile_by_name("Synthetic rejected")
        .unwrap();
    let unaffected = db
        .upsert_voice_profile_by_name("Synthetic unaffected")
        .unwrap();
    let model = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
    if let Some(old_model) = old_model {
        db.save_voice_profile_acoustic_embedding(&rejected, &voice(1.0, 0.0), old_model, 2)
            .unwrap();
    }
    db.save_voice_profile_acoustic_embedding(&unaffected, &voice(0.0, 1.0), model, 2)
        .unwrap();
    db.insert_voice_profile_negative_embedding(&rejected, &voice(1.0, 0.0), model)
        .unwrap();
    let snapshot = db.get_voice_library_snapshot(model).unwrap();
    assert!(snapshot.profiles.iter().all(|(id, _, _)| id != &rejected));
    assert!(snapshot.negatives.iter().any(|(id, _)| id == &rejected));

    let mut rows: Vec<_> = (0..4).map(row).collect();
    rows[1].locked_speaker = Some("stored-rejected".into());
    let stored: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| TranscriptSegmentRow {
            id: row.id.clone(),
            meeting_id: "synthetic-negative-only".into(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            text: "line".into(),
            language: None,
            confidence: None,
            speaker_id: Some(
                if index == 2 {
                    "stored-unaffected"
                } else {
                    "stored-rejected"
                }
                .into(),
            ),
            turn_key: Some(format!("turn-{:032x}", index + 1)),
            presentation: None,
            speaker_updated_at: None,
            speaker_update_reason: (index == 1).then(|| "manual_sentence_assign".into()),
            created_at: 0,
        })
        .collect();
    let speakers: Vec<_> = [
        ("stored-rejected", &rejected),
        ("stored-unaffected", &unaffected),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (id, profile))| SpeakerRow {
        id: id.into(),
        meeting_id: "synthetic-negative-only".into(),
        label: format!("S{}", index + 1),
        name: Some(format!("Synthetic {}", index + 1)),
        voice_profile_id: Some(profile.clone()),
        match_source: "acoustic".into(),
        created_at: 0,
        updated_at: None,
    })
    .collect();
    let request = ReplayRequest {
        meeting_id: "synthetic-negative-only",
        audio_path: std::path::PathBuf::new(),
        finals: &stored,
        profile_names: snapshot
            .profiles
            .iter()
            .map(|(id, name, _)| (id.clone(), name.clone()))
            .collect(),
        profile_embeddings: snapshot
            .profiles
            .into_iter()
            .map(|(id, _, embedding)| (id, embedding))
            .collect(),
        profile_negatives: snapshot.negatives,
        reader_named_speakers: Vec::new(),
    };
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0, 0.0),
            voiced,
        },
        Observed {
            index: 2,
            embedding: voice(0.0, 1.0),
            voiced: 48_000,
        },
    ];
    let control = decide(&rows, &observed, &request.profile_embeddings, &[]);
    let control_plan = plan_rederivation(
        &stored,
        &project_verdicts(&request, &rows, &control),
        &speakers,
    );
    assert!(control_plan
        .rewrites
        .iter()
        .filter(|r| r.segment_id == "row-0")
        .all(|r| r.speaker_id.as_deref() == Some("stored-rejected")));

    let verdicts = decide(
        &rows,
        &observed,
        &request.profile_embeddings,
        &request.profile_negatives,
    );
    assert_eq!(verdicts[0].rejected_profile_ids, vec![rejected]);
    let plan = plan_rederivation(
        &stored,
        &project_verdicts(&request, &rows, &verdicts),
        &speakers,
    );
    let rewrite = plan
        .rewrites
        .iter()
        .find(|r| r.segment_id == "row-0")
        .expect("negative-only profile must not return through stored ownership");
    assert_ne!(rewrite.speaker_id.as_deref(), Some("stored-rejected"));
    if let Some(owner) = &rewrite.speaker_id {
        assert!(plan
            .new_speakers
            .iter()
            .any(|speaker| &speaker.id == owner && speaker.voice_profile_id.is_none()));
    }
    assert!(
        !plan.rewrites.iter().any(|r| r.segment_id == "row-1"),
        "manual row remains protected"
    );
    for (row, owner) in [("row-2", "stored-unaffected"), ("row-3", "stored-rejected")] {
        assert!(plan
            .rewrites
            .iter()
            .filter(|r| r.segment_id == row)
            .all(|r| r.speaker_id.as_deref() == Some(owner)));
    }
}

#[test]
fn negative_only_profile_without_positive_centroid_cannot_return_through_planner() {
    assert_negative_only_snapshot_rejects_stored_name(None, 48_000);
}

#[test]
fn negative_only_profile_with_old_model_centroid_cannot_return_through_planner() {
    assert_negative_only_snapshot_rejects_stored_name(Some("synthetic-old-model"), 48_000);
}

#[test]
fn negative_only_profile_without_a_cluster_clears_rejected_stored_owner() {
    assert_negative_only_snapshot_rejects_stored_name(None, 8_000);
}

#[test]
fn selected_duplicate_profile_keeps_its_own_negative_authority() {
    let rows = vec![row(0)];
    let observed = vec![Observed {
        index: 0,
        embedding: voice(1.0, 0.0),
        voiced: 48_000,
    }];
    let positives = vec![
        ("winner".into(), voice(1.0, 0.0)),
        ("duplicate".into(), voice(0.999, 0.04)),
    ];
    assert!(cosine(&positives[0].1, &positives[1].1) >= DUPLICATE_PROFILE_COSINE);
    assert_eq!(
        decide(&rows, &observed, &positives, &[])[0]
            .speaker
            .as_deref(),
        Some("winner")
    );
    let rejected = decide(
        &rows,
        &observed,
        &positives,
        &[("winner".into(), voice(1.0, 0.0))],
    );
    assert_eq!(
        rejected[0].speaker, None,
        "the selected rejected winner cannot evade the veto through a duplicate"
    );
    assert_eq!(rejected[0].rejected_profile_ids, ["winner"]);
    let other_rejected = decide(
        &rows,
        &observed,
        &positives,
        &[("duplicate".into(), voice(1.0, 0.0))],
    );
    assert_eq!(other_rejected[0].speaker.as_deref(), Some("winner"));
}
