//! LUM-0315: a group the two-voice rule keeps only because the voice library approved its
//! crosstalk founders claims a name more weakly than a person's own group. It overlaps the person
//! it resembles by nature, so in the overlap rule it gives the name up alone, and a kept group
//! that ends without the name is dissolved. On the library bench such groups clashed with the
//! enrolled person's own group, of hundreds of seconds, and both lost the name.
use super::*;

fn axis(dimension: usize) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[dimension] = 1.0;
    v
}

/// A voice fitting `p` at `fit` and five other enrolled people at fixed fits, so its cohort z
/// against the library is `(fit - 0.18) / 0.0927` (as in the LUM-0300 tests).
fn against_five(p: &[f32], others: &[Vec<f32>], fit: f32, spare: usize) -> Vec<f32> {
    const FITS: [f32; 5] = [0.05, 0.10, 0.20, 0.25, 0.30];
    let mut v: Vec<f32> = p.iter().map(|x| x * fit).collect();
    for (other, f) in others.iter().zip(FITS) {
        for (a, o) in v.iter_mut().zip(other) {
            *a += f * o;
        }
    }
    let used: f32 = fit * fit + FITS.iter().map(|f| f * f).sum::<f32>();
    v[spare] = (1.0 - used).sqrt();
    v
}

/// P plus five other enrolled people.
fn six_people() -> (Vec<LibraryProfile>, Vec<Vec<f32>>) {
    let others: Vec<Vec<f32>> = (1..=5).map(axis).collect();
    let mut library = vec![("profile-p".to_string(), axis(0))];
    library.extend(
        others
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("profile-{i}"), v.clone())),
    );
    (library, others)
}

const SOLO: VoiceCounts = VoiceCounts {
    one: 48_000,
    two: 0,
};
const MIXED: VoiceCounts = VoiceCounts {
    one: 16_000,
    two: 32_000,
};

/// Five pairs of 3 s lines, the second of each pair starting 1.5 s into the first, so the two
/// voices are heard at the same moments; `first` and `second` give each line's voice counts.
fn overlapping(
    x: &[f32],
    y: &[f32],
    first: VoiceCounts,
    second: VoiceCounts,
) -> (Vec<AttributionRow>, Vec<Observed>, Vec<VoiceCounts>) {
    let (mut rows, mut observed, mut voices) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..5 {
        let t = i as i64 * 6_000;
        for (offset, voice, counts) in [(0, x, first), (1_500, y, second)] {
            let index = rows.len();
            rows.push(AttributionRow {
                id: format!("row-{index}"),
                start_ms: t + offset,
                end_ms: t + offset + 3_000,
                locked_speaker: None,
            });
            observed.push(Observed {
                index,
                embedding: voice.to_vec(),
                voiced: 48_000,
            });
            voices.push(counts);
        }
    }
    (rows, observed, voices)
}

fn decide(
    rows: &[AttributionRow],
    observed: &[Observed],
    voices: &[VoiceCounts],
    library: &[LibraryProfile],
) -> Vec<RowVerdict> {
    attribute_observed_rows_with_evidence(rows, library, Opts::default(), observed, &[], voices)
}

#[test]
fn a_kept_crosstalk_group_gives_up_the_name_alone() {
    // X is P's own group; Y's lines were heard as two voices, and the library approved them as P
    // when groups were founded, so the two-voice rule kept Y. Both fit P and are heard at the same
    // moments. Before, both lost P's name; now Y gives it up alone, and, left without it, is
    // dissolved.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, SOLO, MIXED);
    let verdicts = decide(&rows, &observed, &voices, &library);
    let (own, crosstalk): (Vec<_>, Vec<_>) =
        verdicts.iter().enumerate().partition(|(i, _)| i % 2 == 0);
    assert!(own
        .iter()
        .all(|(_, v)| v.speaker.as_deref() == Some("profile-p") && v.cluster == Some(0)));
    assert!(crosstalk
        .iter()
        .all(|(_, v)| v.speaker.is_none() && v.cluster.is_none() && v.reason == Reason::Ambiguous));
}

#[test]
fn the_crosstalk_group_was_kept_and_claimed_the_name() {
    // The same meeting with the two-voice rule off: Y founds its own group, and the overlap rule
    // takes P's name from both, which is what the kept group used to do to X.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, SOLO, MIXED);
    let off = attribute_observed_rows_with_evidence(
        &rows,
        &library,
        Opts {
            two_voice_bar: None,
            ..Opts::default()
        },
        &observed,
        &[],
        &voices,
    );
    assert_ne!(off[0].cluster, off[1].cluster, "two groups");
    assert!(off.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn two_kept_crosstalk_groups_heard_at_once_both_lose_the_name_and_are_dissolved() {
    // Neither is the person's own group, so neither is preferred.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, MIXED, MIXED);
    let verdicts = decide(&rows, &observed, &voices, &library);
    assert!(verdicts
        .iter()
        .all(|v| v.speaker.is_none() && v.cluster.is_none()));
}

#[test]
fn a_dissolved_kept_group_leaves_no_gap_in_the_group_numbers() {
    // A third, unrelated person speaks after the overlap; their group is numbered right after P's.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (mut rows, mut observed, mut voices) = overlapping(&x, &y, SOLO, MIXED);
    let stranger = axis(40);
    for i in 0..3 {
        let index = rows.len();
        let t = 40_000 + i as i64 * 4_000;
        rows.push(AttributionRow {
            id: format!("row-{index}"),
            start_ms: t,
            end_ms: t + 3_000,
            locked_speaker: None,
        });
        observed.push(Observed {
            index,
            embedding: stranger.clone(),
            voiced: 48_000,
        });
        voices.push(SOLO);
    }
    let verdicts = decide(&rows, &observed, &voices, &library);
    let groups: std::collections::BTreeSet<usize> =
        verdicts.iter().filter_map(|v| v.cluster).collect();
    assert_eq!(groups, [0, 1].into_iter().collect());
    assert!(verdicts[10..].iter().all(|v| v.cluster == Some(1)));
}

#[test]
fn a_kept_crosstalk_group_gives_up_the_name_alone_whichever_line_comes_first() {
    // The same meeting with the crosstalk line first in every pair: the rule must not depend on
    // which of the two groups the overlap check meets first.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&y, &x, MIXED, SOLO);
    let verdicts = decide(&rows, &observed, &voices, &library);
    let own: Vec<&RowVerdict> = verdicts.iter().skip(1).step_by(2).collect();
    assert!(own
        .iter()
        .all(|v| v.speaker.as_deref() == Some("profile-p") && v.cluster == own[0].cluster));
    assert!(verdicts
        .iter()
        .step_by(2)
        .all(|v| v.speaker.is_none() && v.cluster.is_none() && v.reason == Reason::Ambiguous));
}

#[test]
fn a_kept_group_holding_a_line_a_reader_decided_is_left_alone() {
    // A line the reader corrected folds into the group it sounds like. Dissolving that group
    // would take the correction's group away, so the group stays (unnamed), and the corrected
    // line keeps the reader's speaker and its reason.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (mut rows, mut observed, mut voices) = overlapping(&x, &y, SOLO, MIXED);
    let index = rows.len();
    rows.push(AttributionRow {
        id: format!("row-{index}"),
        start_ms: 40_000,
        end_ms: 43_000,
        locked_speaker: Some("reader-choice".into()),
    });
    observed.push(Observed {
        index,
        embedding: y.clone(),
        voiced: 48_000,
    });
    voices.push(SOLO);
    let verdicts = decide(&rows, &observed, &voices, &library);
    let locked = &verdicts[index];
    assert_eq!(locked.reason, Reason::Locked);
    assert_eq!(locked.speaker.as_deref(), Some("reader-choice"));
    assert!(
        locked.cluster.is_some(),
        "the correction folded into the kept group"
    );
    let crosstalk: Vec<&RowVerdict> = verdicts[..index].iter().skip(1).step_by(2).collect();
    assert!(crosstalk
        .iter()
        .all(|v| v.cluster == locked.cluster && v.speaker.is_none()));
    assert!(verdicts[..index]
        .iter()
        .step_by(2)
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
}

#[test]
fn a_refused_group_is_renumbered_with_the_rest() {
    // A short line in the stranger's voice overlaps the stranger's own line, so it cannot join
    // that group: the group is recorded as refused. With the kept group dissolved, the stranger's
    // group is renumbered from 2 to 1, and the refusal must follow it.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (mut rows, mut observed, mut voices) = overlapping(&x, &y, SOLO, MIXED);
    let stranger = axis(40);
    let mut push = |start_ms: i64, end_ms: i64, voiced: usize| {
        let index = rows.len();
        rows.push(AttributionRow {
            id: format!("row-{index}"),
            start_ms,
            end_ms,
            locked_speaker: None,
        });
        observed.push(Observed {
            index,
            embedding: stranger.clone(),
            voiced,
        });
        voices.push(SOLO);
        index
    };
    for i in 0..3 {
        let t = 40_000 + i as i64 * 4_000;
        push(t, t + 3_000, 48_000);
    }
    let short = push(41_000, 42_000, 16_000);
    let verdicts = decide(&rows, &observed, &voices, &library);
    assert!(verdicts[10..13].iter().all(|v| v.cluster == Some(1)));
    assert_eq!(verdicts[short].cluster, None);
    assert_eq!(verdicts[short].refused_clusters, vec![1]);
}

#[test]
fn a_group_dissolved_when_groups_form_does_not_shift_which_group_was_kept() {
    // A crosstalk group nobody enrolled resembles comes first and is dissolved when groups form,
    // so the kept group's number moves down by one; the kept mark must move with it.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let z = axis(50);
    let (mut rows, mut observed, mut voices) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..3 {
        let index = rows.len();
        let t = i as i64 * 4_000;
        rows.push(AttributionRow {
            id: format!("row-{index}"),
            start_ms: t,
            end_ms: t + 3_000,
            locked_speaker: None,
        });
        observed.push(Observed {
            index,
            embedding: z.clone(),
            voiced: 48_000,
        });
        voices.push(MIXED);
    }
    let (later_rows, later_observed, later_voices) = overlapping(&x, &y, SOLO, MIXED);
    let offset = rows.len();
    for (mut r, mut o) in later_rows.into_iter().zip(later_observed) {
        r.id = format!("row-{}", o.index + offset);
        r.start_ms += 20_000;
        r.end_ms += 20_000;
        o.index += offset;
        rows.push(r);
        observed.push(o);
    }
    voices.extend(later_voices);
    let verdicts = decide(&rows, &observed, &voices, &library);
    assert!(verdicts[..3].iter().all(|v| v.cluster.is_none()));
    assert!(verdicts[3..]
        .iter()
        .step_by(2)
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
    assert!(verdicts[4..]
        .iter()
        .step_by(2)
        .all(|v| v.speaker.is_none() && v.cluster.is_none()));
}

#[test]
fn a_saved_meeting_does_not_hand_a_dissolved_line_the_person_its_group_gave_up() {
    // Every line was saved under P. The re-derivation keeps P on P's own lines, and the crosstalk
    // lines carry the name their group gave up, so the planner moves them off P instead of
    // leaving them under the person the pass refused them.
    use crate::db::TranscriptSegmentRow;
    use crate::speaker_rederivation::{
        plan_rederivation, row_replay::project_verdicts, ReplayRequest,
    };
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, SOLO, MIXED);
    let stored: Vec<TranscriptSegmentRow> = rows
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
            speaker_id: Some("speaker-p".into()),
            turn_key: Some(format!("turn-{:032x}", i + 1)),
            presentation: None,
            speaker_updated_at: None,
            speaker_update_reason: None,
            created_at: 0,
        })
        .collect();
    let speakers = vec![crate::db::SpeakerRow {
        id: "speaker-p".into(),
        meeting_id: "synthetic-planner".into(),
        label: "S1".into(),
        name: Some("Synthetic P".into()),
        voice_profile_id: Some("profile-p".into()),
        match_source: "acoustic".into(),
        created_at: 0,
        updated_at: None,
    }];
    let request = ReplayRequest {
        meeting_id: "synthetic-planner",
        audio_path: std::path::PathBuf::new(),
        finals: &stored,
        profile_embeddings: library.clone(),
        profile_negatives: Vec::new(),
        profile_names: library
            .iter()
            .map(|(id, _)| (id.clone(), format!("Synthetic {id}")))
            .collect(),
        reader_named_speakers: Vec::new(),
    };
    let verdicts = decide(&rows, &observed, &voices, &library);
    assert!(verdicts
        .iter()
        .skip(1)
        .step_by(2)
        .all(|v| v.rejected_profile_ids.iter().any(|p| p == "profile-p")));
    let replay = project_verdicts(&request, &rows, &verdicts);
    let plan = plan_rederivation(&stored, &replay, &speakers);
    for (i, row) in rows.iter().enumerate() {
        let rewritten = plan.rewrites.iter().find(|r| r.segment_id == row.id);
        if i % 2 == 0 {
            assert!(
                rewritten.is_none_or(|r| r.speaker_id.as_deref() == Some("speaker-p")),
                "P's own line keeps P"
            );
        } else {
            let r = rewritten.expect("a dissolved crosstalk line must leave P");
            assert_ne!(r.speaker_id.as_deref(), Some("speaker-p"));
        }
    }
}
