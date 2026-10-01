use super::*;
use crate::db::TranscriptSegmentRow;
use crate::speaker_engine::row_attribution::Reason;

fn stored() -> Vec<TranscriptSegmentRow> {
    [
        ("before", 0, 2000),
        ("uncertain", 2100, 2300),
        ("after", 2400, 4400),
    ]
    .into_iter()
    .map(|(id, start_ms, end_ms)| TranscriptSegmentRow {
        presentation: None,
        id: id.into(),
        meeting_id: "synthetic-meeting".into(),
        start_ms,
        end_ms,
        text: "synthetic words".into(),
        language: Some("en".into()),
        confidence: None,
        speaker_id: (id != "uncertain").then(|| "speaker-a".into()),
        turn_key: Some(format!("turn-{}", "1".repeat(32))),
        speaker_updated_at: Some(42),
        speaker_update_reason: Some(
            if id == "uncertain" {
                "acoustic_source_uncertain"
            } else {
                "local_first_window"
            }
            .into(),
        ),
        created_at: 0,
    })
    .collect()
}

fn project(finals: &[TranscriptSegmentRow], middle: Reason) -> Vec<ReplayedRow> {
    let request = ReplayRequest {
        meeting_id: "synthetic-meeting",
        audio_path: "/not-read-by-projection.wav".into(),
        finals,
        profile_embeddings: vec![],
        profile_names: vec![("profile-a".into(), "Synthetic A".into())],
        profile_negatives: vec![],
    };
    let rows: Vec<_> = finals
        .iter()
        .map(|row| AttributionRow {
            id: row.id.clone(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            locked_speaker: super::super::is_manual_reason(row.speaker_update_reason.as_deref())
                .then(|| row.speaker_id.clone())
                .flatten(),
        })
        .collect();
    let verdicts: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| RowVerdict {
            rejected_profile_ids: Vec::new(),
            refused_clusters: Vec::new(),
            id: row.id.clone(),
            cluster: Some(0),
            speaker: Some(
                if middle == Reason::Locked && i == 1 {
                    "manual-choice"
                } else {
                    "profile-a"
                }
                .into(),
            ),
            score: 0.9,
            reason: if i == 1 { middle } else { Reason::Founded },
        })
        .collect();
    project_verdicts(&request, &rows, &verdicts)
}

#[test]
fn saved_source_uncertainty_withholds_neighbor_fill_and_breaks_turns() {
    let output = project(&stored(), Reason::Enclosed);
    assert_eq!(
        output.len(),
        2,
        "fallback must not publish the source-uncertain row"
    );
    assert_eq!(output[0].segment_id, "before");
    assert_eq!(output[1].segment_id, "after");
    assert_ne!(
        output[0].turn_group, output[1].turn_group,
        "known neighbors cannot bridge the uncertain row"
    );
}

#[test]
fn saved_late_boundary_unknown_withholds_unsupported_fill_and_breaks_turns() {
    for reason in [
        Reason::Enclosed,
        Reason::Ambiguous,
        Reason::NoVoicedAudio,
        Reason::ResemblesKnown,
    ] {
        let mut finals = stored();
        finals[1].speaker_update_reason = Some("late_acoustic_boundary_unknown".into());
        let output = project(&finals, reason);
        assert_eq!(
            output.len(),
            2,
            "unsupported verdict {reason:?} must preserve uncertainty"
        );
        assert_eq!(output[0].segment_id, "before");
        assert_eq!(output[1].segment_id, "after");
        assert_ne!(output[0].turn_group, output[1].turn_group);
    }
}

#[test]
fn saved_source_uncertainty_accepts_fresh_row_evidence_and_manual_choices() {
    for source_reason in [
        "acoustic_source_uncertain",
        "late_acoustic_boundary_unknown",
    ] {
        assert_fresh_row_evidence_and_manual_choices(source_reason);
    }
}

fn assert_fresh_row_evidence_and_manual_choices(source_reason: &str) {
    let mut finals = stored();
    finals[1].speaker_update_reason = Some(source_reason.into());
    for reason in [
        Reason::Founded,
        Reason::Recognised,
        Reason::Corroborated,
        Reason::LibraryVouched,
    ] {
        let output = project(&finals, reason);
        let row = output
            .iter()
            .find(|row| row.segment_id == "uncertain")
            .unwrap();
        assert!(
            row.cluster_id.is_some(),
            "fresh row evidence must still resolve uncertainty"
        );
        assert_eq!(row.recognised_profile_id.as_deref(), Some("profile-a"));
    }
    let mut corrected = finals;
    corrected[1].speaker_id = Some("manual-choice".into());
    corrected[1].speaker_update_reason = Some("manual_sentence_assign".into());
    let output = project(&corrected, Reason::Locked);
    let row = output
        .iter()
        .find(|row| row.segment_id == "uncertain")
        .unwrap();
    assert_eq!(row.cluster_id.as_deref(), Some("manual-choice"));
    assert!(row.recognised_profile_id.is_none());
}

#[test]
fn saved_source_uncertainty_is_row_local_and_does_not_lock_ordinary_unknowns() {
    for reason in [Reason::Enclosed, Reason::Ambiguous, Reason::NoVoicedAudio] {
        assert_eq!(project(&stored(), reason).len(), 2);
    }
    for reason in [
        None,
        Some("local_first_window"),
        Some("acoustic_source_uncertain_suffix"),
        Some("late_acoustic_boundary_unknown_suffix"),
    ] {
        let mut ordinary = stored();
        ordinary[1].speaker_update_reason = reason.map(str::to_string);
        assert_eq!(project(&ordinary, Reason::Enclosed).len(), 3);
    }
    for source_reason in [
        "acoustic_source_uncertain",
        "late_acoustic_boundary_unknown",
    ] {
        let mut renamed = stored();
        renamed[1].speaker_update_reason = Some(source_reason.into());
        renamed[1].speaker_id = Some("explicit-owner".into());
        assert_eq!(project(&renamed, Reason::Enclosed).len(), 3);
    }
}

#[test]
fn saved_source_uncertainty_survives_repeated_sql_apply_and_document_sync() {
    assert_repeated_sql_apply_and_document_sync("acoustic_source_uncertain");
}

#[test]
fn saved_late_boundary_unknown_survives_repeated_sql_apply_and_document_sync() {
    assert_repeated_sql_apply_and_document_sync("late_acoustic_boundary_unknown");
}

fn assert_repeated_sql_apply_and_document_sync(source_reason: &str) {
    use crate::db::{DbHandle, SpeakerRederivationRewrite};
    use crate::speaker_rederivation::{plan_rederivation, REDERIVED_SPEAKER_REASON};
    use rusqlite::params;

    let db = DbHandle::open_in_memory().unwrap();
    let meeting = "synthetic-meeting";
    db.insert_meeting(meeting).unwrap();
    let speaker = db.insert_speaker(meeting, "S1").unwrap();
    let mut initial = stored();
    let uncertain_id = "00000000-0000-0000-0000-000000000001";
    initial[1].id = uncertain_id.into();
    initial[1].speaker_update_reason = Some(source_reason.into());
    initial[1].presentation = Some(crate::db::transcript_document::TranscriptPresentationJson {
        turn_key: format!("turn-{}", "2".repeat(32)),
        source_id: uncertain_id.into(),
        source_order: 1,
        source_bytes: initial[1].text.len() as u32,
        byte_start: 0,
        byte_end: initial[1].text.len() as u32,
    });
    for row in &mut initial {
        if row.speaker_id.is_some() {
            row.speaker_id = Some(speaker.id.clone());
        }
    }
    db.with_test_conn(|conn| {
        for row in &initial {
            conn.execute("INSERT INTO transcript_segment (id,meeting_id,start_ms,end_ms,text,language,speaker_id,turn_key,speaker_updated_at,speaker_update_reason,created_at,presentation) VALUES (?1,?2,?3,?4,?5,'en',?6,?7,?8,?9,0,?10)",params![row.id,meeting,row.start_ms,row.end_ms,row.text,row.speaker_id,row.turn_key,row.speaker_updated_at,row.speaker_update_reason,row.presentation.as_ref().map(|value| serde_json::to_string(value).unwrap())]).unwrap();
        }
    });
    db.sync_transcript_document_snapshot(meeting, "synthetic-fixture")
        .unwrap();
    let original = db.get_transcript_segments(meeting).unwrap();
    let uncertain_before = original
        .iter()
        .find(|row| row.id == uncertain_id)
        .unwrap()
        .clone();
    for pass in 0..2 {
        let finals = db.get_transcript_segments(meeting).unwrap();
        let replayed = project(&finals, Reason::Enclosed);
        let plan = plan_rederivation(&finals, &replayed, &db.get_speakers(meeting).unwrap());
        assert!(plan
            .rewrites
            .iter()
            .all(|row| row.segment_id != uncertain_id));
        if pass == 0 {
            assert!(
                !plan.rewrites.is_empty(),
                "surrounding rows must actually exercise key rewrites"
            );
        }
        let rewrites: Vec<_> = plan
            .rewrites
            .iter()
            .map(|row| SpeakerRederivationRewrite {
                segment_id: row.segment_id.clone(),
                speaker_id: row.speaker_id.clone(),
                turn_key: row.turn_key.clone(),
            })
            .collect();
        db.apply_speaker_rederivation(meeting, &plan.new_speakers, &plan.named_speakers, &rewrites)
            .unwrap()
            .unwrap();
        db.sync_transcript_document_snapshot(meeting, REDERIVED_SPEAKER_REASON)
            .unwrap();
        let after = db.get_transcript_segments(meeting).unwrap();
        let uncertain = after.iter().find(|row| row.id == uncertain_id).unwrap();
        assert!(uncertain_before.presentation.is_some());
        assert_eq!(uncertain.presentation, uncertain_before.presentation);
        assert_eq!(uncertain.speaker_id, uncertain_before.speaker_id);
        assert_eq!(
            uncertain.speaker_update_reason,
            uncertain_before.speaker_update_reason
        );
        assert_eq!(
            uncertain.speaker_updated_at,
            uncertain_before.speaker_updated_at
        );
        assert_eq!(uncertain.turn_key, uncertain_before.turn_key);
        assert_eq!(
            (&uncertain.text, uncertain.start_ms, uncertain.end_ms),
            (
                &uncertain_before.text,
                uncertain_before.start_ms,
                uncertain_before.end_ms
            )
        );
        assert_ne!(after[0].turn_key, after[2].turn_key);
        let blob: Vec<u8> = db.with_test_conn(|conn| {
            conn.query_row(
                "SELECT content FROM transcript_document WHERE meeting_id=?1",
                [meeting],
                |row| row.get(0),
            )
            .unwrap()
        });
        let doc: crate::db::transcript_document::TranscriptJson =
            serde_json::from_reader(flate2::read::GzDecoder::new(&blob[..])).unwrap();
        let stored = doc
            .segments
            .iter()
            .find(|row| row.id == uncertain_id)
            .unwrap();
        assert_eq!(stored.speaker_update_reason.as_deref(), Some(source_reason));
        assert_eq!(stored.speaker_updated_at, Some(42));
        assert!(stored.speaker_id.is_none());
        assert_eq!(stored.presentation, uncertain_before.presentation);
    }
    let finals = db.get_transcript_segments(meeting).unwrap();
    let fresh = project(&finals, Reason::Recognised);
    let plan = plan_rederivation(&finals, &fresh, &db.get_speakers(meeting).unwrap());
    assert!(
        plan.rewrites
            .iter()
            .any(|row| row.segment_id == uncertain_id && row.speaker_id.is_some()),
        "fresh own-row evidence remains allowed after any number of refusals"
    );
}
