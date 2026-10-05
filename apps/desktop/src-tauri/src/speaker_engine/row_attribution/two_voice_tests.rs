//! LUM-0311 — a row the segmentation model heard as two people talking at once may not found a
//! speaker or corroborate one, but can still be recognised into a speaker the meeting has.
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

#[test]
fn a_row_heard_as_two_voices_founds_no_speaker() {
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
fn a_row_heard_as_two_voices_still_joins_the_speaker_it_matches() {
    let rows = after_a((voice(&[(0, 0.98), (5, 0.2)]), LONG));
    let voices = [SOLO, SOLO, SOLO, MIXED];

    let off = decide(&rows, &voices, None);
    assert_eq!(off[3].cluster, off[0].cluster);
    assert_eq!(off[3].reason, Reason::Founded);

    let on = decide(&rows, &voices, Some(0.5));
    assert_eq!(on[3].cluster, on[0].cluster);
    assert_eq!(on[3].reason, Reason::Recognised);
}

#[test]
fn rows_heard_as_two_voices_corroborate_no_speaker() {
    // Two short rows that resemble each other and nobody established: on their own voices
    // they are somebody the meeting has not met yet, unless both are crosstalk.
    let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
    let mut rows = after_a((voice(&[(3, c), (4, s)]), SHORT));
    rows.push((voice(&[(3, c), (4, -s)]), SHORT));

    let off = decide(&rows, &[SOLO, SOLO, SOLO, MIXED, MIXED], None);
    assert_eq!(off[3].reason, Reason::Corroborated);
    assert_eq!(off[3].cluster, off[4].cluster);

    let on = decide(&rows, &[SOLO, SOLO, SOLO, MIXED, MIXED], Some(0.5));
    assert!(on[3..]
        .iter()
        .all(|v| v.cluster.is_none() && v.reason == Reason::Ambiguous));

    let solo = decide(&rows, &[SOLO; 5], Some(0.5));
    assert_eq!(
        solo[3].reason,
        Reason::Corroborated,
        "only crosstalk is held back"
    );
    assert_eq!(solo[3].cluster, solo[4].cluster);
}

#[test]
fn when_every_row_is_two_voices_nobody_is_founded() {
    // The fallback that lets every row take part when none is long enough to found
    // still leaves out a row heard as two voices.
    let rows = vec![(a(), LONG), (a(), LONG)];
    let off = decide(&rows, &[MIXED, MIXED], None);
    assert!(off.iter().all(|v| v.cluster.is_some()));

    let on = decide(&rows, &[MIXED, MIXED], Some(0.5));
    assert!(on.iter().all(|v| v.cluster.is_none()));

    // A short row heard as one voice may found through the fallback, and the long
    // two-voice rows are then recognised into it.
    let rows = vec![(a(), LONG), (a(), LONG), (a(), SHORT)];
    let on = decide(&rows, &[MIXED, MIXED, SOLO], Some(0.5));
    assert_eq!(on[2].reason, Reason::Founded);
    assert!(on.iter().all(|v| v.cluster == on[2].cluster));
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
