//! LUM-0311 — founding judges the plain cosine between two groups on average.
//!
//! Over a whole meeting, one row of a person that sounds unlike one other row of theirs (a
//! noisy or talked-over line) kept the person in two groups for good under the per-pair
//! floor. The group-average floor joins them, and still keeps apart two people whose rows
//! are only moderately alike throughout.

use super::*;

/// A voice at `degrees` on one circle: the plain cosine of two voices is the cosine of
/// the angle between them.
fn voice(degrees: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = degrees.to_radians().cos();
    v[1] = degrees.to_radians().sin();
    v
}

/// A voice whose plain cosine to the voice at 0 degrees is exactly `cosine`.
fn at_cosine(cosine: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = cosine;
    v[1] = (1.0 - cosine * cosine).sqrt();
    v
}

/// Six sequential founding rows, three seconds each, at these angles.
fn decide(angles: [f32; 6], opts: Opts) -> Vec<RowVerdict> {
    decide_voices(angles.map(voice), opts)
}

/// Six sequential founding rows, three seconds each, with these voices.
fn decide_voices(voices: [Vec<f32>; 6], opts: Opts) -> Vec<RowVerdict> {
    let rows: Vec<AttributionRow> = (0..6)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i as i64 * 3_000,
            end_ms: i as i64 * 3_000 + 3_000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<Observed> = voices
        .into_iter()
        .enumerate()
        .map(|(index, embedding)| Observed {
            index,
            embedding,
            voiced: 48_000,
        })
        .collect();
    attribute_observed_rows(&rows, &[], opts, &observed)
}

/// Founding as it was before LUM-0311: every pair of rows must clear the plain-cosine floor.
fn per_pair() -> Opts {
    Opts {
        found_group_raw_floor: None,
        ..Opts::default()
    }
}

#[test]
fn one_row_unlike_one_other_no_longer_splits_a_person() {
    // Rows 0-2 and 3-5 are one person; row 5 is 70 degrees from row 0 (plain cosine 0.34,
    // under the 0.45 floor) though close to rows 3-4. Between the two halves the plain
    // cosine averages 0.66.
    let angles = [0.0, 0.0, 10.0, 40.0, 40.0, 70.0];
    let before = decide(angles, per_pair());
    assert_ne!(
        before[0].cluster, before[5].cluster,
        "under the per-pair floor rows 0 and 5 can never share a group"
    );
    let grouped = decide(angles, Opts::default());
    assert!(grouped[0].cluster.is_some());
    assert!(
        grouped.iter().all(|v| v.cluster == grouped[0].cluster),
        "{:?}",
        grouped.iter().map(|v| v.cluster).collect::<Vec<_>>()
    );
}

#[test]
fn two_people_only_moderately_alike_stay_two_groups() {
    // Two people 60 degrees apart: every pair between them has a plain cosine of 0.50,
    // above the per-pair floor, so the per-pair rule merges them; on average they are under
    // the group floor and stay apart.
    let angles = [0.0, 0.0, 0.0, 60.0, 60.0, 60.0];
    let before = decide(angles, per_pair());
    assert!(before.iter().all(|v| v.cluster == before[0].cluster));
    let grouped = decide(angles, Opts::default());
    assert_eq!(grouped[0].cluster, grouped[2].cluster);
    assert_eq!(grouped[3].cluster, grouped[5].cluster);
    assert_ne!(grouped[0].cluster, grouped[3].cluster);
}

#[test]
fn an_average_exactly_at_the_floor_joins_and_just_under_it_does_not() {
    // Every pair between the two halves sits at the given plain cosine, so that is the
    // halves' average: the gate bars only an average under the floor.
    let halves = |cosine: f32| {
        decide_voices(
            [1.0, 1.0, 1.0, cosine, cosine, cosine].map(at_cosine),
            Opts::default(),
        )
    };
    let at_floor = halves(FOUND_GROUP_RAW_FLOOR);
    assert!(
        at_floor.iter().all(|v| v.cluster == at_floor[0].cluster),
        "{:?}",
        at_floor.iter().map(|v| v.cluster).collect::<Vec<_>>()
    );
    let under = halves(FOUND_GROUP_RAW_FLOOR - 0.01);
    assert_ne!(under[0].cluster, under[3].cluster);
}
