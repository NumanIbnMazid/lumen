//! LUM-0313 — a row left over after corroboration joins the corroborated group it decisively
//! matches, and never a founded one.
//!
//! Corroboration links leftover rows to each other row by row. On one rendering of the speaker
//! harness's dominant 24k VoIP meeting, a 600 ms reply by a brief speaker averaged just under the
//! bar against that speaker's other short rows, while against their group's centroid it cleared
//! the bar and beat every other group by far. These tests build that geometry from the engine's
//! own scores, so they keep describing it if the reference cohort changes.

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

/// The normalised score the pass compares, exactly as [`attribute_observed_rows`] computes it.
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

fn mean_voice(a: &[f32], b: &[f32]) -> Vec<f32> {
    let mut v: Vec<f32> = a.iter().zip(b).map(|(x, y)| x + y).collect();
    normalise(&mut v);
    v
}

/// Seven rows in time order: a founded speaker on the long rows 0, 1, 3 and 6, and three short
/// rows 2, 4 and 5. Row 5 sits between a short row and a founded one, so its neighbours never
/// agree on who it is.
fn decide(short: [Vec<f32>; 3], founded: &[f32], join: bool) -> Vec<RowVerdict> {
    decide_in(short, founded, (16_000, 17_000), &[], join)
}

/// [`decide`] with row 5's bounds and the enrolled library chosen by the test.
fn decide_in(
    short: [Vec<f32>; 3],
    founded: &[f32],
    reply_ms: (i64, i64),
    library: &[LibraryProfile],
    join: bool,
) -> Vec<RowVerdict> {
    let bounds = [
        (0, 3_000),
        (4_000, 7_000),
        (8_000, 9_000),
        (10_000, 13_000),
        (14_000, 15_000),
        reply_ms,
        (18_000, 21_000),
    ];
    let long = |i: usize| matches!(i, 0 | 1 | 3 | 6);
    let rows: Vec<AttributionRow> = bounds
        .iter()
        .enumerate()
        .map(|(i, &(start_ms, end_ms))| AttributionRow {
            id: format!("row-{i}"),
            start_ms,
            end_ms,
            locked_speaker: None,
        })
        .collect();
    let mut short = short.into_iter();
    let observed: Vec<Observed> = (0..rows.len())
        .map(|index| Observed {
            index,
            embedding: if long(index) {
                founded.to_vec()
            } else {
                short.next().unwrap()
            },
            voiced: if long(index) { 48_000 } else { 16_000 },
        })
        .collect();
    let opts = Opts {
        join_leftover_groups: join,
        ..Opts::default()
    };
    attribute_observed_rows(&rows, library, opts, &observed)
}

/// Two short rows of one brief speaker, 30 degrees either side of axis 3: they corroborate.
fn brief_pair() -> (Vec<f32>, Vec<f32>) {
    let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
    (voice(&[(3, c), (4, s)]), voice(&[(3, c), (4, -s)]))
}

/// The first `degrees` on a fine grid where `fits` holds, so a test states the geometry it
/// needs instead of a number that only holds for today's cohort.
fn first_angle(fits: impl Fn(f32) -> bool) -> Option<f32> {
    (0..900).map(|tenth| tenth as f32 / 10.0).find(|&d| fits(d))
}

/// The case the pass exists for: a founded voice, two short lines of a brief speaker that
/// corroborate, and a short reply that misses them line by line but matches their group's
/// centroid decisively. Shared with the live engine's tests.
pub(crate) fn reply_case() -> [Vec<f32>; 4] {
    let founded = voice(&[(0, 1.0)]);
    let (g1, g2) = brief_pair();
    let group = mean_voice(&g1, &g2);
    let reply = |d: f32| voice(&[(3, d.to_radians().cos()), (5, d.to_radians().sin())]);
    let degrees = first_angle(|d| {
        let r = reply(d);
        (z(&r, &g1) + z(&r, &g2)) / 2.0 < CORROBORATE_Z
            && z(&r, &group) >= CORROBORATE_Z + 0.05
            && z(&r, &group) - z(&r, &founded) >= ASSIGN_Z_MARGIN + 0.05
    })
    .expect("a reply that misses corroboration but clearly matches the group's centroid");
    [founded, g1, g2, reply(degrees)]
}

#[test]
fn a_leftover_row_joins_the_corroborated_group_it_decisively_matches() {
    let [founded, g1, g2, reply] = reply_case();

    let off = decide([g1.clone(), g2.clone(), reply.clone()], &founded, false);
    assert!(off[2].cluster.is_some(), "the two brief rows corroborate");
    assert_eq!(off[2].cluster, off[4].cluster);
    assert_eq!(
        off[5].cluster, None,
        "without the pass the reply is left over"
    );
    assert_eq!(off[5].reason, Reason::Ambiguous);

    let on = decide([g1, g2, reply], &founded, true);
    assert_eq!(on[5].cluster, on[2].cluster);
    assert_eq!(on[5].reason, Reason::Corroborated);
    assert_ne!(on[5].cluster, on[0].cluster);
}

#[test]
fn a_leftover_row_never_joins_a_founded_group_at_the_corroboration_bar() {
    // The reply's best match is the founded speaker, under the recognition bar but above the
    // corroboration bar, decisively ahead of the brief speaker's group.
    let founded = voice(&[(0, 1.0)]);
    let (g1, g2) = brief_pair();
    let group = mean_voice(&g1, &g2);
    let reply = |d: f32| voice(&[(0, d.to_radians().cos()), (5, d.to_radians().sin())]);
    let degrees = first_angle(|d| {
        let r = reply(d);
        let to_founded = z(&r, &founded);
        (CORROBORATE_Z + 0.05..ASSIGN_Z).contains(&to_founded)
            && to_founded - z(&r, &group) >= ASSIGN_Z_MARGIN + 0.05
            && (z(&r, &g1) + z(&r, &g2)) / 2.0 < CORROBORATE_Z
    })
    .expect("a reply close to the founded speaker, but not enough to be recognised");

    let on = decide([g1, g2, reply(degrees)], &founded, true);
    assert_eq!(on[5].cluster, None, "{:?}", on[5]);
    assert_eq!(on[5].reason, Reason::Ambiguous);
}

#[test]
fn a_leftover_row_between_two_groups_joins_neither() {
    // Two brief speakers, each corroborated by a pair of short rows. The reply misses both
    // groups row by row and matches both centroids above the bar, but neither by the
    // recognition margin over the other, so it joins neither.
    let founded = voice(&[(0, 1.0)]);
    let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
    let (a1, a2) = (voice(&[(3, c), (4, s)]), voice(&[(3, c), (4, -s)]));
    let (b1, b2) = (voice(&[(6, c), (7, s)]), voice(&[(6, c), (7, -s)]));
    let (ga, gb) = (mean_voice(&a1, &a2), mean_voice(&b1, &b2));
    // The reply leans `tilt` degrees from the first group towards the second; the cohort
    // scores the two groups' axes a little differently, so equal scores need a search too.
    let reply = |d: f32, tilt: f32| {
        let (cd, sd) = (d.to_radians().cos(), d.to_radians().sin());
        let (ct, st) = (tilt.to_radians().cos(), tilt.to_radians().sin());
        voice(&[(3, cd * ct), (6, cd * st), (5, sd)])
    };
    // Cohort statistics for the fixed voices are computed once; the search is long.
    let cohort = super::super::reference_cohort::reference_cohort_for(
        super::super::embedder::EMBEDDING_MODEL_TAG,
    );
    let stats = |v: &[f32]| cohort_stats(v, cohort, COHORT_TOP_N);
    let fixed = [&a1, &a2, &b1, &b2, &ga, &gb].map(|v| (v, stats(v)));
    let fits = |r: &[f32]| {
        let rs = stats(r);
        let [za1, za2, zb1, zb2, zga, zgb] = fixed.map(|(v, vs)| asnorm(cosine(r, v), rs, vs));
        (za1 + za2) / 2.0 < CORROBORATE_Z
            && (zb1 + zb2) / 2.0 < CORROBORATE_Z
            && zga.min(zgb) >= CORROBORATE_Z + 0.05
            && (zga - zgb).abs() < ASSIGN_Z_MARGIN - 0.05
    };
    let (degrees, tilt) = (0..180)
        .flat_map(|d| (30..=60).map(move |t| (d as f32 / 2.0, t as f32)))
        .find(|&(d, t)| fits(&reply(d, t)))
        .expect("a reply that misses both groups row by row but matches both centroids alike");

    // Founded rows are long and even; the short rows are a1, b1, a2, b2 and then the reply,
    // which sits between b2 and a founded row so its neighbours never agree.
    let voices = [
        founded.clone(),
        a1,
        founded.clone(),
        b1,
        founded.clone(),
        a2,
        founded.clone(),
        b2,
        reply(degrees, tilt),
        founded,
    ];
    let long = |i: usize| (i % 2 == 0 && i != 8) || i == 9;
    let rows: Vec<AttributionRow> = (0..voices.len())
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i as i64 * 4_000,
            end_ms: i as i64 * 4_000 + if long(i) { 3_000 } else { 1_000 },
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<Observed> = voices
        .into_iter()
        .enumerate()
        .map(|(index, embedding)| Observed {
            index,
            embedding,
            voiced: if long(index) { 48_000 } else { 16_000 },
        })
        .collect();
    let opts = Opts {
        join_leftover_groups: true,
        ..Opts::default()
    };
    let verdicts = attribute_observed_rows(&rows, &[], opts, &observed);
    assert!(verdicts[1].cluster.is_some() && verdicts[3].cluster.is_some());
    assert_ne!(
        verdicts[1].cluster, verdicts[3].cluster,
        "two brief speakers"
    );
    assert_eq!(verdicts[8].cluster, None, "{:?}", verdicts[8]);
    assert_eq!(verdicts[8].reason, Reason::Ambiguous);
}

#[test]
fn a_leftover_row_never_joins_a_group_holding_a_line_it_overlaps() {
    // The reply overlaps the brief speaker's second line, so the two cannot be one person.
    let [founded, g1, g2, reply] = reply_case();
    let on = decide_in([g1, g2, reply], &founded, (14_500, 15_500), &[], true);
    assert!(on[2].cluster.is_some(), "the two brief rows corroborate");
    assert_eq!(on[5].cluster, None, "{:?}", on[5]);
}

#[test]
fn a_founded_group_within_the_margin_keeps_a_leftover_row_out() {
    // The reply's best match is the brief speaker's group, but the founded speaker is within
    // the recognition margin of it. The margin is taken against every group, founded ones
    // included, so the reply stays out.
    let founded = voice(&[(0, 1.0)]);
    let (g1, g2) = brief_pair();
    let group = mean_voice(&g1, &g2);
    let cohort = super::super::reference_cohort::reference_cohort_for(
        super::super::embedder::EMBEDDING_MODEL_TAG,
    );
    let stats = |v: &[f32]| cohort_stats(v, cohort, COHORT_TOP_N);
    let fixed = [&founded, &g1, &g2, &group].map(|v| (v, stats(v)));
    let reply = |d: f32, t: f32| {
        let (cd, sd) = (d.to_radians().cos(), d.to_radians().sin());
        let (ct, st) = (t.to_radians().cos(), t.to_radians().sin());
        voice(&[(0, cd * ct), (3, cd * st), (5, sd)])
    };
    let fits = |r: &[f32]| {
        let rs = stats(r);
        let [za, z1, z2, zg] = fixed.map(|(v, vs)| asnorm(cosine(r, v), rs, vs));
        zg >= CORROBORATE_Z + 0.05
            && za < ASSIGN_Z
            && (0.0..ASSIGN_Z_MARGIN - 0.05).contains(&(zg - za))
            && (z1 + z2) / 2.0 < CORROBORATE_Z
    };
    let (d, t) = (0..180)
        .flat_map(|d| (0..=90).map(move |t| (d as f32 / 2.0, t as f32)))
        .find(|&(d, t)| fits(&reply(d, t)))
        .expect("a reply nearest the brief group, with the founded speaker within the margin");

    let on = decide([g1, g2, reply(d, t)], &founded, true);
    assert!(on[2].cluster.is_some(), "the two brief rows corroborate");
    assert_eq!(on[5].cluster, None, "{:?}", on[5]);
    assert_eq!(on[5].reason, Reason::Ambiguous);
}

#[test]
fn a_leftover_row_the_library_names_as_someone_else_is_left_for_the_library() {
    // The brief speaker is enrolled as Q and the reply's own voice as P. The reply's best group
    // is Q's, but the library decisively says it is P, so the pass leaves it alone and the
    // library vouches for it as P.
    let [founded, g1, g2, reply] = reply_case();
    let library: Vec<LibraryProfile> = vec![
        ("Q".into(), mean_voice(&g1, &g2)),
        ("P".into(), reply.clone()),
    ];
    let on = decide_in([g1, g2, reply], &founded, (16_000, 17_000), &library, true);
    assert_eq!(on[2].speaker.as_deref(), Some("Q"), "{:?}", on[2]);
    assert_eq!(on[5].speaker.as_deref(), Some("P"), "{:?}", on[5]);
}

#[test]
fn a_leftover_row_whose_score_is_not_a_number_joins_nothing() {
    // Every comparison with a non-number is false, so the rule must be written as what
    // qualifies; written as what disqualifies, such a row would fall through to a join.
    let [founded, g1, g2, _] = reply_case();
    let on = decide([g1, g2, vec![f32::NAN; 256]], &founded, true);
    assert!(on[2].cluster.is_some(), "the two brief rows corroborate");
    assert_eq!(on[5].cluster, None, "{:?}", on[5]);
}
