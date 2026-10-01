//! LUM-0311 — a small unnamed group whose voice strongly resembles an established group is shown
//! unnamed, not as somebody new; a newcomer, a named group and a larger group are left alone.
//!
//! Rows sit on one circle, so the plain cosine of two rows is the cosine of the angle between
//! them. Founding keeps rows 60 degrees from the established speaker apart (their plain cosine,
//! 0.50, is under the group floor), so they form a group of their own; whether that group is
//! hidden is then the rule's decision alone.

use super::*;

const BAR: f32 = 8.0;

fn voice(degrees: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = degrees.to_radians().cos();
    v[1] = degrees.to_radians().sin();
    v
}

/// The normalised score the rule compares, as [`attribute_observed_rows`] computes it.
fn z(a: &[f32], b: &[f32]) -> f32 {
    let cohort = super::super::reference_cohort::reference_cohort_for(
        super::super::embedder::EMBEDDING_MODEL_TAG,
    );
    asnorm(
        cosine(a, b),
        cohort_stats(a, cohort, COHORT_TOP_N),
        cohort_stats(b, cohort, COHORT_TOP_N),
    )
}

/// Three-second founding rows at these angles, one after another.
fn decide(angles: &[f32], library: &[LibraryProfile], hide: Option<f32>) -> Vec<RowVerdict> {
    let spans: Vec<(f32, i64)> = angles.iter().map(|&a| (a, 3_000)).collect();
    decide_spans(&spans, None, library, hide)
}

/// Rows of these angles and lengths (ms), a second apart, voiced throughout; `locked` puts the
/// reader's name on one row.
fn decide_spans(
    spans: &[(f32, i64)],
    locked: Option<(usize, &str)>,
    library: &[LibraryProfile],
    hide: Option<f32>,
) -> Vec<RowVerdict> {
    let mut rows = Vec::new();
    let mut start_ms = 0;
    for (i, &(_, ms)) in spans.iter().enumerate() {
        rows.push(AttributionRow {
            id: format!("row-{i}"),
            start_ms,
            end_ms: start_ms + ms,
            locked_speaker: locked.filter(|&(k, _)| k == i).map(|(_, name)| name.into()),
        });
        start_ms += ms + 1_000;
    }
    let observed: Vec<Observed> = spans
        .iter()
        .enumerate()
        .map(|(index, &(a, ms))| Observed {
            index,
            embedding: voice(a),
            voiced: ms as usize * 16,
        })
        .collect();
    let opts = Opts {
        hide_lookalike_z: hide,
        ..Opts::default()
    };
    attribute_observed_rows(&rows, library, opts, &observed)
}

#[test]
fn a_small_group_that_sounds_like_an_established_one_is_shown_unnamed() {
    assert!(
        z(&voice(60.0), &voice(0.0)) >= BAR,
        "precondition: the voices are alike"
    );
    let angles = [0.0, 0.0, 0.0, 0.0, 60.0, 60.0];
    let kept = decide(&angles, &[], None);
    assert!(kept[4].cluster.is_some());
    assert_ne!(
        kept[4].cluster, kept[0].cluster,
        "founding keeps the two apart"
    );
    let hidden = decide(&angles, &[], Some(BAR));
    assert!(hidden[0].cluster.is_some(), "the established group stays");
    for v in &hidden[4..] {
        assert_eq!(v.cluster, None, "{v:?}");
        assert_eq!(v.reason, Reason::ResemblesKnown);
    }
}

#[test]
fn a_small_newcomer_whose_voice_is_unlike_everyone_stays() {
    assert!(
        z(&voice(90.0), &voice(0.0)) < BAR,
        "precondition: the voices differ"
    );
    let on = decide(&[0.0, 0.0, 0.0, 0.0, 90.0, 90.0], &[], Some(BAR));
    assert!(on[4].cluster.is_some());
    assert_ne!(on[4].cluster, on[0].cluster);
}

#[test]
fn a_small_group_the_library_names_is_never_hidden() {
    let library: Vec<LibraryProfile> = vec![("Q".into(), voice(60.0))];
    let on = decide(&[0.0, 0.0, 0.0, 0.0, 60.0, 60.0], &library, Some(BAR));
    assert_eq!(on[4].speaker.as_deref(), Some("Q"), "{:?}", on[4]);
    assert!(on[4].cluster.is_some());
}

#[test]
fn a_group_of_exactly_three_lines_and_ten_seconds_is_still_small() {
    let spans = [
        (0.0, 3_000),
        (0.0, 3_000),
        (0.0, 3_000),
        (0.0, 3_000),
        (60.0, 3_000),
        (60.0, 3_000),
        (60.0, 4_000),
    ];
    let kept = decide_spans(&spans, None, &[], None);
    assert!(kept[4].cluster.is_some());
    assert!(
        kept[4..].iter().all(|v| v.cluster == kept[4].cluster),
        "one group"
    );
    let on = decide_spans(&spans, None, &[], Some(BAR));
    for v in &on[4..] {
        assert_eq!(v.cluster, None, "{v:?}");
        assert_eq!(v.reason, Reason::ResemblesKnown);
    }
}

#[test]
fn a_group_of_more_lines_than_the_limit_stays() {
    // Four lines, eight seconds in all.
    let spans = [
        (0.0, 3_000),
        (0.0, 3_000),
        (0.0, 3_000),
        (0.0, 3_000),
        (60.0, 2_000),
        (60.0, 2_000),
        (60.0, 2_000),
        (60.0, 2_000),
    ];
    let on = decide_spans(&spans, None, &[], Some(BAR));
    assert!(on[4].cluster.is_some(), "{:?}", on[4]);
    assert_ne!(on[4].cluster, on[0].cluster);
}

#[test]
fn a_group_of_more_speech_than_the_limit_stays() {
    // Two lines, eleven seconds in all.
    let spans = [
        (0.0, 3_000),
        (0.0, 3_000),
        (0.0, 3_000),
        (0.0, 3_000),
        (60.0, 5_500),
        (60.0, 5_500),
    ];
    let on = decide_spans(&spans, None, &[], Some(BAR));
    assert!(on[4].cluster.is_some(), "{:?}", on[4]);
    assert_ne!(on[4].cluster, on[0].cluster);
}

#[test]
fn a_small_group_holding_a_line_the_reader_named_is_never_hidden() {
    let spans = [0.0, 0.0, 0.0, 0.0, 60.0, 60.0, 60.0].map(|a| (a, 3_000));
    let on = decide_spans(&spans, Some((4, "R")), &[], Some(BAR));
    assert_eq!(on[4].speaker.as_deref(), Some("R"));
    assert_eq!(on[4].reason, Reason::Locked);
    assert_eq!(
        on[4].cluster, on[5].cluster,
        "the named line joins its group"
    );
    assert!(on[5].cluster.is_some(), "{:?}", on[5]);
    assert_ne!(on[5].cluster, on[0].cluster);
}

#[test]
fn a_bar_that_is_not_a_number_hides_nothing() {
    let on = decide(&[0.0, 0.0, 0.0, 0.0, 60.0, 60.0], &[], Some(f32::NAN));
    assert!(on[4].cluster.is_some(), "{:?}", on[4]);
}
