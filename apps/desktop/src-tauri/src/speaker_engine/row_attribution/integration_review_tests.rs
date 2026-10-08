use super::*;

fn voice(x: f32, y: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = x;
    v[1] = y;
    normalise(&mut v);
    v
}
fn row(index: usize, start_ms: i64, end_ms: i64) -> AttributionRow {
    AttributionRow {
        id: format!("row-{index}"),
        start_ms,
        end_ms,
        locked_speaker: None,
    }
}
fn observation(index: usize, embedding: Vec<f32>, voiced: usize) -> Observed {
    Observed {
        index,
        embedding,
        voiced,
    }
}
fn decide(
    rows: &[AttributionRow],
    observed: &[Observed],
    profiles: &[LibraryProfile],
) -> Vec<RowVerdict> {
    attribute_observed_rows_cancellable(
        rows,
        LibraryEvidence {
            profiles,
            negatives: &[],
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
fn short_assignment_respects_founder_overlap_with_half_open_control() {
    for (start, end, overlaps) in [(1_000, 1_500, true), (3_000, 3_500, false)] {
        let rows = [row(0, 0, 3_000), row(1, start, end)];
        let observed = [
            observation(0, voice(1.0, 0.0), 48_000),
            observation(1, voice(1.0, 0.0), 8_000),
        ];
        let result = decide(&rows, &observed, &[("profile-a".into(), voice(1.0, 0.0))]);
        assert_eq!(result[0].speaker.as_deref(), Some("profile-a"));
        if overlaps {
            assert_ne!(
                result[0].cluster, result[1].cluster,
                "short assignment cannot bypass founder cannot-link"
            );
            assert_eq!(result[1].speaker, None);
        } else {
            assert_eq!(result[0].cluster, result[1].cluster);
            assert_eq!(result[1].reason, Reason::Recognised);
        }
    }
}

#[test]
fn short_assignment_checks_previously_assigned_short_members() {
    let rows = [row(0, 0, 3_000), row(1, 4_000, 4_500), row(2, 4_250, 4_750)];
    let observed = [
        observation(0, voice(1.0, 0.0), 48_000),
        observation(1, voice(1.0, 0.0), 8_000),
        observation(2, voice(1.0, 0.0), 8_000),
    ];
    let result = decide(&rows, &observed, &[]);
    assert_eq!(result[0].cluster, result[1].cluster);
    assert_ne!(
        result[1].cluster, result[2].cluster,
        "later short rows must check current cluster membership"
    );
}

#[test]
fn library_rescue_reuse_respects_overlap_with_nonoverlap_control() {
    for (start, end, overlaps) in [(4_250, 4_750, true), (4_500, 5_000, false)] {
        let rows = [row(0, 0, 3_000), row(1, 4_000, 4_500), row(2, start, end)];
        let observed = [
            observation(0, voice(1.0, 0.0), 48_000),
            observation(1, voice(0.0, 1.0), 8_000),
            observation(2, voice(0.0, 1.0), 8_000),
        ];
        let result = decide(&rows, &observed, &[("profile-b".into(), voice(0.0, 1.0))]);
        assert_eq!(result[1].speaker.as_deref(), Some("profile-b"));
        if overlaps {
            assert_eq!(result[1].reason, Reason::LibraryVouched);
            assert_ne!(
                result[1].cluster, result[2].cluster,
                "library rescue cannot join simultaneous rows"
            );
            assert_eq!(result[2].speaker, None);
        } else {
            assert_eq!(result[1].cluster, result[2].cluster);
            assert_eq!(result[2].speaker.as_deref(), Some("profile-b"));
        }
    }
}

#[test]
fn neighbor_fill_cannot_cross_overlapping_members() {
    for (start, end, overlaps) in [(2_500, 3_500, true), (3_000, 4_000, false)] {
        let right_start = if overlaps { 3_000 } else { 4_000 };
        let rows = [
            row(0, 0, 3_000),
            row(1, start, end),
            row(2, right_start, right_start + 3_000),
        ];
        let observed = [
            observation(0, voice(1.0, 0.0), 48_000),
            observation(2, voice(1.0, 0.0), 48_000),
        ];
        let result = decide(&rows, &observed, &[]);
        assert_eq!(result[0].cluster, result[2].cluster);
        if overlaps {
            assert_eq!(
                result[1].cluster, None,
                "agreeing neighbors cannot defeat overlap exclusion"
            );
        } else {
            assert_eq!(result[1].cluster, result[0].cluster);
            assert_eq!(result[1].reason, Reason::Enclosed);
        }
    }
}

#[test]
fn locked_row_association_respects_overlap_without_losing_supplied_owner() {
    let mut rows = [row(0, 0, 3_000), row(1, 1_000, 1_500)];
    rows[1].locked_speaker = Some("manual-speaker".into());
    let observed = [
        observation(0, voice(1.0, 0.0), 48_000),
        observation(1, voice(1.0, 0.0), 8_000),
    ];
    let result = decide(&rows, &observed, &[]);
    assert_eq!(result[1].reason, Reason::Locked);
    assert_eq!(result[1].speaker.as_deref(), Some("manual-speaker"));
    assert_ne!(result[0].cluster, result[1].cluster);
}

#[test]
fn all_short_fallback_preserves_manual_verdict_through_projection() {
    use crate::speaker_rederivation::{row_replay::project_verdicts, ReplayRequest};
    let mut rows = [row(0, 0, 500), row(1, 1_000, 1_500)];
    rows[0].locked_speaker = Some("manual-speaker".into());
    let observed = [
        observation(0, voice(1.0, 0.0), 8_000),
        observation(1, voice(1.0, 0.0), 8_000),
    ];
    let profiles = [("profile-a".into(), voice(1.0, 0.0))];
    let verdicts = decide(&rows, &observed, &profiles);
    assert_eq!(verdicts[0].reason, Reason::Locked);
    assert_eq!(verdicts[0].speaker.as_deref(), Some("manual-speaker"));
    assert_eq!(verdicts[1].speaker.as_deref(), Some("profile-a"));
    let stored = stored_rows(&rows);
    let request = ReplayRequest {
        meeting_id: "synthetic-all-short",
        audio_path: Default::default(),
        finals: &stored,
        profile_embeddings: profiles.to_vec(),
        profile_names: vec![("profile-a".into(), "Synthetic A".into())],
        profile_negatives: vec![],
        reader_named_speakers: Vec::new(),
    };
    let projected = project_verdicts(&request, &rows, &verdicts);
    assert_eq!(projected[0].recognised_name, None);
    assert_eq!(projected[0].recognised_profile_id, None);
    assert_eq!(
        projected[1].recognised_profile_id.as_deref(),
        Some("profile-a")
    );
}

#[test]
fn exclusively_locked_short_rows_remain_supplied_evidence() {
    let mut rows = [row(0, 0, 500), row(1, 1_000, 1_500)];
    for (i, r) in rows.iter_mut().enumerate() {
        r.locked_speaker = Some(format!("manual-{i}"));
    }
    let observed = [
        observation(0, voice(1.0, 0.0), 8_000),
        observation(1, voice(1.0, 0.0), 8_000),
    ];
    let result = decide(&rows, &observed, &[("profile-a".into(), voice(1.0, 0.0))]);
    for (r, v) in rows.iter().zip(&result) {
        assert_eq!(v.reason, Reason::Locked);
        assert_eq!(v.speaker, r.locked_speaker);
    }
}

#[test]
fn profile_naming_does_not_alias_cannot_linked_clusters() {
    let rows = [row(0, 0, 3_000), row(1, 1_000, 4_000)];
    let observed = [
        observation(0, voice(1.0, 0.0), 48_000),
        observation(1, voice(1.0, 0.0), 48_000),
    ];
    let result = decide(&rows, &observed, &[("profile-a".into(), voice(1.0, 0.0))]);
    assert_ne!(result[0].cluster, result[1].cluster);
    assert_eq!(
        result
            .iter()
            .filter(|v| v.speaker.as_deref() == Some("profile-a"))
            .count(),
        0,
        "naming cannot erase the independently established cannot-link"
    );
}

#[test]
fn conflicting_profile_withholding_is_independent_of_row_order() {
    for reverse in [false, true] {
        let mut rows = vec![row(0, 0, 3_000), row(1, 1_000, 4_000)];
        if reverse {
            rows.reverse();
        }
        let observed: Vec<_> = (0..2)
            .map(|i| observation(i, voice(1.0, 0.0), 48_000))
            .collect();
        let result = decide(&rows, &observed, &[("profile-a".into(), voice(1.0, 0.0))]);
        assert_ne!(result[0].cluster, result[1].cluster);
        for verdict in result {
            assert_eq!(verdict.speaker, None);
            assert_eq!(verdict.rejected_profile_ids, ["profile-a"]);
        }
    }
}

#[test]
fn nonoverlapping_clusters_may_still_reuse_a_profile() {
    let rows = [row(0, 0, 3_000), row(1, 3_000, 6_000)];
    let observed = [
        observation(0, voice(1.0, 0.0), 48_000),
        observation(1, voice(0.0, 1.0), 48_000),
    ];
    let result = decide(&rows, &observed, &[("profile-a".into(), voice(1.0, 1.0))]);
    assert_ne!(
        result[0].cluster, result[1].cluster,
        "control exercises name reuse across distinct acoustic clusters"
    );
    for verdict in result {
        assert_eq!(verdict.speaker.as_deref(), Some("profile-a"));
        assert!(verdict.rejected_profile_ids.is_empty());
    }
}

fn stored_rows(rows: &[AttributionRow]) -> Vec<crate::db::TranscriptSegmentRow> {
    rows.iter()
        .map(|r| crate::db::TranscriptSegmentRow {
            id: r.id.clone(),
            meeting_id: "synthetic-cannot-link".into(),
            start_ms: r.start_ms,
            end_ms: r.end_ms,
            text: "synthetic line".into(),
            language: None,
            confidence: None,
            speaker_id: r.locked_speaker.clone().or_else(|| Some("stored-a".into())),
            turn_key: None,
            presentation: None,
            speaker_updated_at: None,
            speaker_update_reason: r
                .locked_speaker
                .as_ref()
                .map(|_| "manual_sentence_assign".into()),
            created_at: 0,
        })
        .collect()
}

#[test]
fn conflicting_profile_cannot_return_through_planner_and_manual_owner_is_preserved() {
    use crate::speaker_rederivation::{
        plan_rederivation, row_replay::project_verdicts, ReplayRequest,
    };
    let mut rows = [row(0, 0, 3_000), row(1, 1_000, 4_000), row(2, 6_000, 6_500)];
    rows[2].locked_speaker = Some("manual-stored".into());
    let observed = [
        observation(0, voice(1.0, 0.0), 48_000),
        observation(1, voice(1.0, 0.0), 48_000),
        observation(2, voice(1.0, 0.0), 8_000),
    ];
    let profiles = [("profile-a".into(), voice(1.0, 0.0))];
    let verdicts = decide(&rows, &observed, &profiles);
    assert_eq!(verdicts[2].reason, Reason::Locked);
    assert_eq!(verdicts[2].speaker.as_deref(), Some("manual-stored"));
    let stored = stored_rows(&rows);
    let request = ReplayRequest {
        meeting_id: "synthetic-cannot-link",
        audio_path: Default::default(),
        finals: &stored,
        profile_embeddings: profiles.to_vec(),
        profile_names: vec![("profile-a".into(), "Synthetic A".into())],
        profile_negatives: vec![],
        reader_named_speakers: Vec::new(),
    };
    let projected = project_verdicts(&request, &rows, &verdicts);
    assert!(projected.iter().all(|r| r.recognised_profile_id.is_none()));
    let speakers: Vec<_> = ["stored-a", "manual-stored"]
        .into_iter()
        .enumerate()
        .map(|(i, id)| crate::db::SpeakerRow {
            id: id.into(),
            meeting_id: request.meeting_id.into(),
            label: format!("S{}", i + 1),
            name: Some(format!("Synthetic {}", i + 1)),
            voice_profile_id: Some("profile-a".into()),
            match_source: "acoustic".into(),
            created_at: 0,
            updated_at: None,
        })
        .collect();
    let plan = plan_rederivation(&stored, &projected, &speakers);
    for id in ["row-0", "row-1"] {
        let change = plan
            .rewrites
            .iter()
            .find(|r| r.segment_id == id)
            .expect("conflicting stored profile must not return through overlap votes");
        assert_ne!(change.speaker_id.as_deref(), Some("stored-a"));
        assert_ne!(change.speaker_id.as_deref(), Some("manual-stored"));
    }
    assert_eq!(plan.protected_rows, 1);
    assert!(plan.rewrites.iter().all(|r| r.segment_id != "row-2"));
}

#[test]
fn cannot_link_short_refusal_survives_saved_projection_planner_and_database() {
    use crate::db::{DbHandle, SpeakerRederivationRewrite};
    use crate::speaker_rederivation::{
        plan_rederivation, row_replay::project_verdicts, ReplayRequest,
    };
    for linked_library in [false, true] {
        for unrelated_stored_owner in [false, true] {
            let db = DbHandle::open_in_memory().unwrap();
            let mid = "synthetic-saved-overlap";
            db.insert_meeting(mid).unwrap();
            let profile_a = db.upsert_voice_profile_by_name("Synthetic A").unwrap();
            let profile_b = db.upsert_voice_profile_by_name("Synthetic B").unwrap();
            let owner_a = db.insert_speaker(mid, "S1").unwrap().id;
            let owner_b = db.insert_speaker(mid, "S2").unwrap().id;
            let manual = db.insert_speaker(mid, "S3").unwrap().id;
            if linked_library {
                db.with_test_conn(|conn| {
                    for (owner, profile) in [
                        (&owner_a, &profile_a),
                        (&owner_b, &profile_b),
                        (&manual, &profile_a),
                    ] {
                        conn.execute(
                            "UPDATE speaker SET voice_profile_id=?1 WHERE id=?2",
                            rusqlite::params![profile, owner],
                        )
                        .unwrap();
                    }
                });
            }
            let mut rows = [
                row(0, 0, 3_000),
                row(1, 1_000, 1_500),
                row(2, 6_000, 6_500),
                row(3, 7_000, 7_500),
            ];
            rows[3].locked_speaker = Some(manual.clone());
            let short_owner = if unrelated_stored_owner {
                &owner_b
            } else {
                &owner_a
            };
            db.with_test_conn(|conn| {
            for (i, r) in rows.iter().enumerate() {
                let owner = match i { 1 => short_owner, 3 => &manual, _ => &owner_a };
                conn.execute("INSERT INTO transcript_segment (id,meeting_id,start_ms,end_ms,text,speaker_id,speaker_update_reason,created_at) VALUES (?1,?2,?3,?4,'synthetic line',?5,?6,0)",
                    rusqlite::params![r.id, mid, r.start_ms, r.end_ms, owner, r.locked_speaker.as_ref().map(|_| "manual_sentence_assign")]).unwrap();
            }
        });
            let stored = db.get_transcript_segments(mid).unwrap();
            let observed = [
                observation(0, voice(1.0, 0.0), 48_000),
                observation(1, voice(1.0, 0.0), 8_000),
                observation(3, voice(1.0, 0.0), 8_000),
            ];
            let profiles = if linked_library {
                vec![
                    (profile_a.clone(), voice(1.0, 0.0)),
                    (profile_b.clone(), voice(0.0, 1.0)),
                ]
            } else {
                Vec::new()
            };
            let verdicts = decide(&rows, &observed, &profiles);
            assert_eq!(verdicts[1].cluster, None);
            assert_eq!(verdicts[1].speaker, None);
            let request = ReplayRequest {
                meeting_id: mid,
                audio_path: Default::default(),
                finals: &stored,
                profile_embeddings: profiles.to_vec(),
                profile_names: if linked_library {
                    vec![
                        (profile_a.clone(), "Synthetic A".into()),
                        (profile_b.clone(), "Synthetic B".into()),
                    ]
                } else {
                    Vec::new()
                },
                profile_negatives: vec![],
                reader_named_speakers: Vec::new(),
            };
            let projected = project_verdicts(&request, &rows, &verdicts);
            let plan = plan_rederivation(&stored, &projected, &db.get_speakers(mid).unwrap());
            let rewrites: Vec<_> = plan
                .rewrites
                .iter()
                .map(|r| SpeakerRederivationRewrite {
                    segment_id: r.segment_id.clone(),
                    speaker_id: r.speaker_id.clone(),
                    turn_key: r.turn_key.clone(),
                })
                .collect();
            assert!(db
                .apply_speaker_rederivation(
                    mid,
                    &plan.new_speakers,
                    &plan.named_speakers,
                    &rewrites
                )
                .unwrap()
                .is_some());
            let saved = db.get_transcript_segments(mid).unwrap();
            let owner = |id: &str| {
                saved
                    .iter()
                    .find(|r| r.id == id)
                    .unwrap()
                    .speaker_id
                    .as_deref()
            };
            assert_eq!(
                owner("row-0"),
                Some(owner_a.as_str()),
                "supported founder stays owned"
            );
            assert_eq!(
                owner("row-2"),
                Some(owner_a.as_str()),
                "absent observation is not an explicit refusal"
            );
            assert_eq!(
                owner("row-3"),
                Some(manual.as_str()),
                "manual owner stays protected"
            );
            if unrelated_stored_owner {
                assert_eq!(
                    owner("row-1"),
                    Some(owner_b.as_str()),
                    "refusal of A must not clear unrelated B"
                );
            } else {
                assert_eq!(owner("row-1"), None, "saved fallback must not reinstate the profile of the overlapping refused candidate");
            }
        }
    }
}

#[test]
fn cannot_link_refusal_preserves_a_valid_different_anonymous_cluster_owner() {
    use crate::speaker_rederivation::{
        plan_rederivation, row_replay::project_verdicts, ReplayRequest,
    };
    let rows = [row(0, 0, 3_000), row(1, 1_000, 1_500), row(2, 2_000, 2_500)];
    let observed = [
        observation(0, voice(1.0, 0.0), 48_000),
        observation(1, voice(1.0, 0.0), 8_000),
        observation(2, voice(1.0, 0.0), 8_000),
    ];
    let verdicts = decide(&rows, &observed, &[]);
    assert_ne!(verdicts[0].cluster, verdicts[1].cluster);
    assert_eq!(verdicts[1].cluster, verdicts[2].cluster);
    assert!(!verdicts[1].refused_clusters.is_empty());
    let mut stored = stored_rows(&rows);
    stored[1].speaker_id = Some("stored-b".into());
    stored[2].speaker_id = Some("stored-b".into());
    let request = ReplayRequest {
        meeting_id: "synthetic-cannot-link",
        audio_path: Default::default(),
        finals: &stored,
        profile_embeddings: vec![],
        profile_names: vec![],
        profile_negatives: vec![],
        reader_named_speakers: Vec::new(),
    };
    let speakers: Vec<_> = ["stored-a", "stored-b"]
        .into_iter()
        .enumerate()
        .map(|(i, id)| crate::db::SpeakerRow {
            id: id.into(),
            meeting_id: request.meeting_id.into(),
            label: format!("S{}", i + 1),
            name: None,
            voice_profile_id: None,
            match_source: "acoustic".into(),
            created_at: 0,
            updated_at: None,
        })
        .collect();
    let projected = project_verdicts(&request, &rows, &verdicts);
    let plan = plan_rederivation(&stored, &projected, &speakers);
    for id in ["row-1", "row-2"] {
        assert!(plan
            .rewrites
            .iter()
            .filter(|r| r.segment_id == id)
            .all(|r| r.speaker_id.as_deref() == Some("stored-b")));
    }
}
