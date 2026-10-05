//! LUM-0311 — rows the segmentation model heard as two people talking at once found no speaker
//! on their own: a founded group made only of them is dissolved, and they take no part in
//! corroboration. They still join a person's founded group alongside that person's own lines.
//!
//! On three whole public meetings, three quarters of the speech in extra "Speaker N" groups was
//! crosstalk, against a quarter in people's main groups: a line holding two voices resembles
//! neither person enough to join them, so it founded a group of its own.

use super::*;

/// A unit voice from components on a few of the 256 axes.
fn voice(parts: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    for &(axis, x) in parts {
        v[axis] = x;
    }
    normalise(&mut v);
    v
}

/// Long enough to found (3 s), and short enough not to (1 s).
const LONG: usize = 48_000;
const SHORT: usize = 16_000;

/// Heard as one voice throughout, and as two voices for two thirds of the row.
const SOLO: VoiceCounts = VoiceCounts {
    one: 48_000,
    two: 0,
};
const MIXED: VoiceCounts = VoiceCounts {
    one: 16_000,
    two: 32_000,
};

/// One row per voice, in time order, each a second after the last ends.
fn decide(rows: &[(Vec<f32>, usize)], voices: &[VoiceCounts], bar: Option<f32>) -> Vec<RowVerdict> {
    let attribution_rows: Vec<AttributionRow> = (0..rows.len())
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i as i64 * 4_000,
            end_ms: i as i64 * 4_000 + 3_000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<Observed> = rows
        .iter()
        .enumerate()
        .map(|(index, (embedding, voiced))| Observed {
            index,
            embedding: embedding.clone(),
            voiced: *voiced,
        })
        .collect();
    let opts = Opts {
        two_voice_bar: bar,
        ..Opts::default()
    };
    attribute_observed_rows_with_evidence(&attribution_rows, &[], opts, &observed, &[], voices)
}

fn a() -> Vec<f32> {
    voice(&[(0, 1.0)])
}

/// Three long rows of one person, then `last`.
fn after_a(last: (Vec<f32>, usize)) -> Vec<(Vec<f32>, usize)> {
    vec![(a(), LONG), (a(), LONG), (a(), LONG), last]
}

/// Short rows of one brief speaker, `degrees` either side of axis 3: they corroborate.
fn brief(degrees: f32) -> (Vec<f32>, usize) {
    let (c, s) = (degrees.to_radians().cos(), degrees.to_radians().sin());
    (voice(&[(3, c), (4, s)]), SHORT)
}

#[test]
fn a_group_made_only_of_two_voice_rows_is_no_speaker() {
    let rows = after_a((voice(&[(2, 1.0)]), LONG));
    let voices = [SOLO, SOLO, SOLO, MIXED];

    let off = decide(&rows, &voices, None);
    assert_eq!(
        off[3].reason,
        Reason::Founded,
        "without the rule it founds its own group"
    );
    assert_ne!(off[3].cluster, off[0].cluster);

    let on = decide(&rows, &voices, Some(0.5));
    assert_eq!(on[3].cluster, None);
    assert_eq!(on[3].reason, Reason::Ambiguous);
    assert!(on[..3]
        .iter()
        .all(|v| v.cluster == on[0].cluster && v.cluster.is_some()));
}

#[test]
fn a_row_heard_as_two_voices_joins_its_persons_group_through_founding() {
    // Taken out of founding, a line resembling two people could only be recognised, which it
    // rarely is decisively; a person's own long lines fell to unnamed on the whole meetings.
    let rows = after_a((voice(&[(0, 0.98), (5, 0.2)]), LONG));
    let on = decide(&rows, &[SOLO, SOLO, SOLO, MIXED], Some(0.5));
    assert!(on[0].cluster.is_some());
    assert!(on
        .iter()
        .all(|v| v.cluster == on[0].cluster && v.reason == Reason::Founded));
}

#[test]
fn rows_heard_as_two_voices_corroborate_no_speaker_on_their_own() {
    // Two short rows that resemble each other and nobody established: on their own voices
    // they are somebody the meeting has not met yet, unless both are crosstalk.
    let mut rows = after_a(brief(30.0));
    rows.push(brief(-30.0));

    let off = decide(&rows, &[SOLO, SOLO, SOLO, MIXED, MIXED], None);
    assert_eq!(off[3].reason, Reason::Corroborated);
    assert_eq!(off[3].cluster, off[4].cluster);

    let on = decide(&rows, &[SOLO, SOLO, SOLO, MIXED, MIXED], Some(0.5));
    assert!(on[3..]
        .iter()
        .all(|v| v.cluster.is_none() && v.reason == Reason::Ambiguous));

    // A row heard as two voices does not count toward the two rows corroboration needs.
    let one = decide(&rows, &[SOLO, SOLO, SOLO, MIXED, SOLO], Some(0.5));
    assert!(one[3..].iter().all(|v| v.cluster.is_none()));
}

#[test]
fn a_row_heard_as_two_voices_may_join_the_group_others_corroborate() {
    // Two one-voice rows of a brief speaker corroborate; a two-voice row that decisively
    // matches their group joins it afterwards, as any leftover row may.
    let mut rows = after_a(brief(30.0));
    rows.push(brief(-30.0));
    rows.push(brief(0.0));
    let on = decide(&rows, &[SOLO, SOLO, SOLO, SOLO, SOLO, MIXED], Some(0.5));
    assert_eq!(on[3].reason, Reason::Corroborated);
    assert_eq!(on[3].cluster, on[4].cluster);
    assert_eq!(on[5].cluster, on[3].cluster);
    assert_ne!(on[3].cluster, on[0].cluster);
}

#[test]
fn a_dissolved_group_does_not_gather_again_around_another_line() {
    // On one AMI cut, a founded group made only of two-voice rows was dissolved and came
    // back in corroboration around three short one-voice lines of another person.
    let c = voice(&[(2, 1.0)]);
    let rows = vec![
        (a(), LONG),
        (a(), LONG),
        (a(), LONG),
        (c.clone(), LONG),
        (c, LONG),
        (voice(&[(2, 0.97), (6, 0.24)]), SHORT),
    ];
    let voices = [SOLO, SOLO, SOLO, MIXED, MIXED, SOLO];
    let off = decide(&rows, &voices, None);
    assert!(off[3].cluster.is_some());
    assert_eq!(off[5].cluster, off[3].cluster);

    let on = decide(&rows, &voices, Some(0.5));
    assert!(on[3..].iter().all(|v| v.cluster.is_none()));
    assert!(on[..3]
        .iter()
        .all(|v| v.cluster == on[0].cluster && v.cluster.is_some()));
}

#[test]
fn a_two_voice_group_becomes_a_speaker_once_one_of_its_rows_is_heard_as_one_voice() {
    let rows = vec![(a(), LONG), (a(), LONG)];
    let off = decide(&rows, &[MIXED, MIXED], None);
    assert!(off.iter().all(|v| v.cluster.is_some()));
    let on = decide(&rows, &[MIXED, MIXED], Some(0.5));
    assert!(on.iter().all(|v| v.cluster.is_none()));

    let rows = vec![(a(), LONG), (a(), LONG), (a(), LONG)];
    let on = decide(&rows, &[MIXED, MIXED, SOLO], Some(0.5));
    assert!(on[0].cluster.is_some());
    assert!(on
        .iter()
        .all(|v| v.cluster == on[0].cluster && v.reason == Reason::Founded));
}

#[test]
fn a_dissolved_group_leaves_no_gap_in_the_speaker_numbers() {
    let (c, d) = (voice(&[(2, 1.0)]), voice(&[(4, 1.0)]));
    let rows = vec![
        (a(), LONG),
        (a(), LONG),
        (c.clone(), LONG),
        (c, LONG),
        (d.clone(), LONG),
        (d, LONG),
    ];
    let voices = [SOLO, SOLO, MIXED, MIXED, SOLO, SOLO];
    let off = decide(&rows, &voices, None);
    let groups = |v: &[RowVerdict]| {
        v.iter()
            .filter_map(|v| v.cluster)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(groups(&off).len(), 3);

    let on = decide(&rows, &voices, Some(0.5));
    assert_eq!(groups(&on), [0, 1].into_iter().collect());
    assert!(on[2..4].iter().all(|v| v.cluster.is_none()));
    assert_eq!(on[0].cluster, on[1].cluster);
    assert_eq!(on[4].cluster, on[5].cluster);
    assert_ne!(on[0].cluster, on[4].cluster);
}

#[test]
fn the_rule_is_off_by_default_and_a_row_with_no_counts_is_not_judged() {
    assert_eq!(Opts::default().two_voice_bar, None);
    let rows = after_a((voice(&[(2, 1.0)]), LONG));
    let without = decide(&rows, &[], None);
    let mixed_off = decide(&rows, &[SOLO, SOLO, SOLO, MIXED], None);
    let unheard_on = decide(&rows, &[SOLO, SOLO], Some(0.5));
    for verdicts in [&mixed_off, &unheard_on] {
        assert_eq!(
            verdicts
                .iter()
                .map(|v| (v.cluster, v.reason))
                .collect::<Vec<_>>(),
            without
                .iter()
                .map(|v| (v.cluster, v.reason))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_share_reaches_the_bar_inclusively_and_only_for_heard_speech() {
    let half = VoiceCounts { one: 10, two: 10 };
    assert!(half.mostly_two(0.5));
    assert!(!half.mostly_two(0.51));
    assert!(
        !VoiceCounts::default().mostly_two(0.0),
        "nothing heard is never two voices"
    );
    assert!(!VoiceCounts { one: 0, two: 10 }.mostly_two(f32::NAN));
    assert!(VoiceCounts { one: 0, two: 10 }.mostly_two(1.0));
    assert!(!VoiceCounts { one: 1, two: 10 }.mostly_two(1.0));
}
