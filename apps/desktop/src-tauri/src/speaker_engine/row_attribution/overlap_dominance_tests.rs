//! LUM-0319: in the overlap rule, a group holding far more of the meeting than another group heard
//! at the same moment keeps an enrolled person's name, when it also fits that person at least as
//! well. On whole public meetings the person's own group, of hundreds of seconds, lost the name to
//! fragments of a few seconds.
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

/// `main_lines` lines of 3 s in voice `x`, one every 4 s, and one 3 s line in voice `y` starting
/// 1.5 s into the first of them, so the two are heard at the same moment.
fn main_and_fragment(
    x: &[f32],
    y: &[f32],
    main_lines: usize,
) -> (Vec<AttributionRow>, Vec<Observed>) {
    let (mut rows, mut observed) = (Vec::new(), Vec::new());
    let mut push = |start_ms: i64, voice: &[f32]| {
        let index = rows.len();
        rows.push(AttributionRow {
            id: format!("row-{index}"),
            start_ms,
            end_ms: start_ms + 3_000,
            locked_speaker: None,
        });
        observed.push(Observed {
            index,
            embedding: voice.to_vec(),
            voiced: 48_000,
        });
    };
    for i in 0..main_lines {
        push(i as i64 * 4_000, x);
    }
    push(1_500, y);
    (rows, observed)
}

fn decide(
    rows: &[AttributionRow],
    observed: &[Observed],
    library: &[LibraryProfile],
    opts: Opts,
) -> Vec<RowVerdict> {
    attribute_observed_rows_with_evidence(rows, library, opts, observed, &[], &[])
}

const FIT: f32 = 0.18 + 4.0 * 0.0927;

#[test]
fn the_persons_own_group_keeps_the_name_against_a_small_overlapping_fragment() {
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, FIT, 10);
    let y = against_five(&axis(0), &others, FIT, 11);
    let (rows, observed) = main_and_fragment(&x, &y, 10);
    let verdicts = decide(&rows, &observed, &library, Opts::default());
    let (fragment, own) = verdicts.split_last().unwrap();
    assert!(own
        .iter()
        .all(|v| v.speaker.as_deref() == Some("profile-p") && v.cluster == own[0].cluster));
    assert_ne!(
        fragment.cluster, own[0].cluster,
        "the fragment is its own group"
    );
    assert_eq!(fragment.speaker, None);
    assert!(
        fragment
            .rejected_profile_ids
            .iter()
            .any(|p| p == "profile-p"),
        "a later saved-meeting pass cannot hand the fragment the name it lost"
    );
}

#[test]
fn a_group_needs_ten_times_the_others_speech_to_keep_the_name() {
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, FIT, 10);
    let y = against_five(&axis(0), &others, FIT, 11);
    // Nine lines against one: both lose the name, as before.
    let (rows, observed) = main_and_fragment(&x, &y, 9);
    let verdicts = decide(&rows, &observed, &library, Opts::default());
    assert!(verdicts.iter().all(|v| v.speaker.is_none()));
    // Ten against one: the larger group keeps it.
    let (rows, observed) = main_and_fragment(&x, &y, 10);
    let verdicts = decide(&rows, &observed, &library, Opts::default());
    assert_eq!(verdicts[0].speaker.as_deref(), Some("profile-p"));
}

#[test]
fn a_larger_group_that_fits_the_person_worse_does_not_keep_the_name() {
    // The fragment is the closer fit to P, so size alone does not settle who P is.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 3.6 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.4 * 0.0927, 11);
    let (rows, observed) = main_and_fragment(&x, &y, 12);
    let verdicts = decide(&rows, &observed, &library, Opts::default());
    assert!(verdicts.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn without_the_size_test_both_groups_lose_the_name() {
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, FIT, 10);
    let y = against_five(&axis(0), &others, FIT, 11);
    let (rows, observed) = main_and_fragment(&x, &y, 12);
    let verdicts = decide(
        &rows,
        &observed,
        &library,
        Opts {
            overlap_dominance: None,
            ..Opts::default()
        },
    );
    assert!(verdicts.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn a_group_kept_only_for_the_library_gives_up_the_name_however_large_it_is() {
    // LUM-0315's rule comes first: twelve crosstalk lines the library approved as P, against one
    // line of P's own voice heard at the same moment. The crosstalk group holds twelve times the
    // speech but is no evidence that P's own line is somebody else, so it gives the name up and,
    // left without it, is dissolved.
    let (library, others) = six_people();
    let own = against_five(&axis(0), &others, FIT, 10);
    let crosstalk = against_five(&axis(0), &others, FIT, 11);
    let (rows, observed) = main_and_fragment(&crosstalk, &own, 12);
    let mut voices = vec![
        VoiceCounts {
            one: 16_000,
            two: 32_000,
        };
        12
    ];
    voices.push(VoiceCounts {
        one: 48_000,
        two: 0,
    });
    let verdicts = attribute_observed_rows_with_evidence(
        &rows,
        &library,
        Opts::default(),
        &observed,
        &[],
        &voices,
    );
    let (own_line, crosstalk_lines) = verdicts.split_last().unwrap();
    assert_eq!(own_line.speaker.as_deref(), Some("profile-p"));
    assert!(crosstalk_lines
        .iter()
        .all(|v| v.speaker.is_none() && v.cluster.is_none()));
}

#[test]
fn the_persons_own_group_keeps_the_name_whichever_line_comes_first() {
    // The fragment's line listed first, so the overlap check meets the fragment's group first.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, FIT, 10);
    let y = against_five(&axis(0), &others, FIT, 11);
    let (mut rows, mut observed) = main_and_fragment(&x, &y, 10);
    rows.rotate_right(1);
    observed.rotate_right(1);
    for (index, o) in observed.iter_mut().enumerate() {
        o.index = index;
    }
    let verdicts = decide(&rows, &observed, &library, Opts::default());
    let (fragment, own) = verdicts.split_first().unwrap();
    assert!(own
        .iter()
        .all(|v| v.speaker.as_deref() == Some("profile-p") && v.cluster == own[0].cluster));
    assert_eq!(fragment.speaker, None);
    assert!(fragment
        .rejected_profile_ids
        .iter()
        .any(|p| p == "profile-p"));
}

#[test]
fn the_size_test_counts_line_time_not_lines() {
    // Four 12 s lines against one 3 s line: sixteen times the speech in four times the lines.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, FIT, 10);
    let y = against_five(&axis(0), &others, FIT, 11);
    let (mut rows, mut observed) = (Vec::new(), Vec::new());
    for (i, (start_ms, end_ms, voice)) in [
        (0, 12_000, &x),
        (13_000, 25_000, &x),
        (26_000, 38_000, &x),
        (39_000, 51_000, &x),
        (1_500, 4_500, &y),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(AttributionRow {
            id: format!("row-{i}"),
            start_ms,
            end_ms,
            locked_speaker: None,
        });
        observed.push(Observed {
            index: i,
            embedding: voice.clone(),
            voiced: 48_000,
        });
    }
    let verdicts = decide(&rows, &observed, &library, Opts::default());
    assert!(verdicts[..4]
        .iter()
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
    assert_eq!(verdicts[4].speaker, None);
}

fn claim(kept_for_library: bool, named: bool, held_ms: f64, fit: f32) -> NameClaim {
    NameClaim {
        kept_for_library,
        named,
        held_ms,
        fit,
    }
}

#[test]
fn who_loses_a_contested_name() {
    let ten = Some(OVERLAP_DOMINANCE);
    let big = claim(false, true, 30_000.0, 0.55);
    let small = claim(false, true, 3_000.0, 0.55);
    // The larger named group keeps the name, whichever comes first.
    assert_eq!(overlap_losers(big, small, ten), (false, true));
    assert_eq!(overlap_losers(small, big, ten), (true, false));
    // Under ten times, or fitting the person worse, both lose it.
    let nine = claim(false, true, 27_000.0, 0.55);
    assert_eq!(overlap_losers(nine, small, ten), (true, true));
    let worse = claim(false, true, 30_000.0, 0.50);
    assert_eq!(overlap_losers(worse, small, ten), (true, true));
    // A group that only contests the name never keeps it, however large.
    let contesting = claim(false, false, 300_000.0, 0.60);
    assert_eq!(overlap_losers(contesting, small, ten), (true, true));
    // Kept against ordinary: the kept group gives it up alone, whatever the sizes.
    let kept_big = claim(true, true, 300_000.0, 0.60);
    assert_eq!(overlap_losers(kept_big, small, ten), (true, false));
    // Two kept groups follow the size test like two ordinary ones.
    let kept_small = claim(true, true, 3_000.0, 0.55);
    assert_eq!(overlap_losers(kept_big, kept_small, ten), (false, true));
    // Switched off, both lose it.
    assert_eq!(overlap_losers(big, small, None), (true, true));
}
