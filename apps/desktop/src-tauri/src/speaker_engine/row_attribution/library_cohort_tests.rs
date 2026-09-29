//! LUM-0300 — an enrolled name goes only on a voice that stands out as that person against people
//! they are not. When the enrolled person is absent, a stranger who resembles them is the
//! profile's best fit with no rival, so only this check can refuse the name.
use super::*;
use crate::speaker_engine::{
    embedder::EMBEDDING_MODEL_TAG, reference_cohort::reference_cohort_for,
};

fn references() -> &'static [&'static [f32]] {
    reference_cohort_for(EMBEDDING_MODEL_TAG)
}

fn axis(dimension: usize) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[dimension] = 1.0;
    v
}

/// A unit voice at cosine `cos` to `toward`, the rest of it along `away` (made orthogonal to
/// `toward`), so `away`'s likeness can be dialled in without changing the fit to `toward`.
fn blend(toward: &[f32], cos: f32, away: &[f32]) -> Vec<f32> {
    let along = cosine(away, toward);
    let mut rest: Vec<f32> = away
        .iter()
        .zip(toward)
        .map(|(a, t)| a - along * t)
        .collect();
    normalise(&mut rest);
    let sin = (1.0 - cos * cos).sqrt();
    toward
        .iter()
        .zip(&rest)
        .map(|(t, r)| cos * t + sin * r)
        .collect()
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

/// Rows alternating between two voices, every one long enough to found a group.
fn meeting(first: &[f32], second: &[f32]) -> (Vec<AttributionRow>, Vec<Observed>) {
    let voices: Vec<&[f32]> = (0..10)
        .map(|i| if i % 2 == 0 { first } else { second })
        .collect();
    let rows = (0..voices.len())
        .map(|i| row(i, i as i64 * 4_000, i as i64 * 4_000 + 3_000))
        .collect();
    let observed = voices
        .iter()
        .enumerate()
        .map(|(i, v)| observation(i, v.to_vec(), 48_000))
        .collect();
    (rows, observed)
}

fn without_the_check() -> Opts {
    Opts {
        library_cohort_z: f32::NEG_INFINITY,
        library_cohort_z_settled: f32::NEG_INFINITY,
        ..Opts::default()
    }
}

#[test]
fn a_stranger_does_not_take_an_absent_persons_name() {
    // The enrolled person is not in the meeting. The stranger fits their profile at 0.45 — over
    // the raw floor, with no rival profile and no better group to lose to — but resembles one of
    // the reference voices far more, so the match does not stand out.
    let profile = axis(0);
    let stranger = blend(&profile, 0.45, references()[0]);
    let other = axis(2);
    let library = vec![("profile-p".to_string(), profile.clone())];
    let z = library_match_z(&stranger, 0.45, 0, &library, &[0], references()).unwrap();
    assert!(
        z < MIN_COHORT_Z_FOR_TEST,
        "premise: the stranger does not stand out (z {z:.2})"
    );

    let (rows, observed) = meeting(&stranger, &other);
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    for verdict in verdicts.iter().step_by(2) {
        assert!(verdict.cluster.is_some(), "the stranger is still a speaker");
        assert_eq!(verdict.speaker, None, "but not the absent person");
        assert!(verdict
            .rejected_profile_ids
            .contains(&"profile-p".to_string()));
    }
    // The raw floor, the margin and the share all let it through.
    let unguarded = attribute_observed_rows(&rows, &library, without_the_check(), &observed);
    assert!(unguarded
        .iter()
        .step_by(2)
        .all(|verdict| verdict.speaker.as_deref() == Some("profile-p")));
}

#[test]
fn the_enrolled_person_keeps_their_name_when_they_resemble_a_reference_voice() {
    // The enrolled person's own voice fits their profile at 0.8 while resembling that same
    // reference voice: their match still stands far above it.
    let profile = axis(0);
    let own = blend(&profile, 0.8, references()[0]);
    let library = vec![("profile-p".to_string(), profile)];
    let (rows, observed) = meeting(&own, &axis(2));
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts
        .iter()
        .step_by(2)
        .all(|verdict| verdict.speaker.as_deref() == Some("profile-p")));
    assert!(verdicts
        .iter()
        .skip(1)
        .step_by(2)
        .all(|v| v.speaker.is_none()));
}

#[test]
fn every_other_enrolled_person_is_an_impostor_the_match_must_beat() {
    // With six people enrolled the cohort is the library itself. The stranger fits P at 0.45 and
    // the five others between 0.05 and 0.30: a clear margin over the runner-up, yet under three
    // spreads above the others, so it does not stand out.
    let p = axis(0);
    let others: Vec<Vec<f32>> = (1..=5).map(axis).collect();
    let fits = [0.05f32, 0.10, 0.20, 0.25, 0.30];
    let mut stranger: Vec<f32> = p.iter().map(|x| x * 0.45).collect();
    for (other, fit) in others.iter().zip(fits) {
        for (s, o) in stranger.iter_mut().zip(other) {
            *s += fit * o;
        }
    }
    let rest = (1.0 - 0.45f32.powi(2) - fits.iter().map(|f| f * f).sum::<f32>()).sqrt();
    stranger[10] = rest;
    let mut library = vec![("profile-p".to_string(), p)];
    library.extend(
        others
            .into_iter()
            .enumerate()
            .map(|(i, v)| (format!("profile-{i}"), v)),
    );
    let person: Vec<usize> = (0..library.len()).collect();
    let z = library_match_z(&stranger, 0.45, 0, &library, &person, references()).unwrap();
    assert!(
        z < MIN_COHORT_Z_FOR_TEST,
        "premise: the stranger does not stand out (z {z:.2})"
    );
    let (rows, observed) = meeting(&stranger, &axis(20));
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts.iter().step_by(2).all(|v| v.speaker.is_none()));
    let unguarded = attribute_observed_rows(&rows, &library, without_the_check(), &observed);
    assert!(unguarded
        .iter()
        .step_by(2)
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
}

#[test]
fn a_strangers_single_line_is_not_vouched_for_by_an_absent_persons_profile() {
    // A lone short line cannot found a group; the library may vouch for it only when the match
    // stands out. A stranger's line stays unowned; the enrolled person's own line is still named.
    let profile = axis(0);
    let library = vec![("profile-p".to_string(), profile.clone())];
    let rows = [row(0, 0, 3_000), row(1, 4_000, 4_500)];
    let stranger = blend(&profile, 0.45, references()[0]);
    let observed = [
        observation(0, axis(2), 48_000),
        observation(1, stranger, 8_000),
    ];
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_eq!(verdicts[1].cluster, None);
    assert_eq!(verdicts[1].speaker, None);
    let unguarded = attribute_observed_rows(&rows, &library, without_the_check(), &observed);
    assert_eq!(unguarded[1].reason, Reason::LibraryVouched);
    assert_eq!(unguarded[1].speaker.as_deref(), Some("profile-p"));

    let own = [
        observation(0, axis(2), 48_000),
        observation(1, blend(&profile, 0.8, references()[0]), 8_000),
    ];
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &own);
    assert_eq!(verdicts[1].reason, Reason::LibraryVouched);
    assert_eq!(verdicts[1].speaker.as_deref(), Some("profile-p"));
}

const MIN_COHORT_Z_FOR_TEST: f32 = crate::speaker_engine::gates::MIN_COHORT_Z_FOR_MATCH;
