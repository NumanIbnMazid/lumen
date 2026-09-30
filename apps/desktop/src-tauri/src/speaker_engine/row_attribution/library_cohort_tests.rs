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

/// A voice fitting `p` at `fit` and five other enrolled people at the fixed fits below:
/// against those five, the match's cohort z is `(fit - 0.18) / 0.0927`.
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

/// P plus five other enrolled people, so the comparison is the library itself.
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

fn z_of(voice: &[f32], library: &[LibraryProfile]) -> f32 {
    let person: Vec<usize> = (0..library.len()).collect();
    library_match_z(
        voice,
        cosine(voice, &library[0].1),
        0,
        library,
        &person,
        references(),
    )
    .unwrap()
}

/// `count` rows of `voice`, then `count` rows of an unrelated voice.
fn rows_of(voice: &[f32], count: usize) -> (Vec<AttributionRow>, Vec<Observed>) {
    let other = axis(40);
    let voices: Vec<&[f32]> = (0..count * 2)
        .map(|i| if i < count { voice } else { other.as_slice() })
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

#[test]
fn a_match_just_short_of_the_bar_is_refused_but_not_held_against_the_person() {
    // z 3.25: under the bar, so no name — but not refuted, so no veto for the saved pass.
    let (library, others) = six_people();
    let voice = against_five(&axis(0), &others, 0.18 + 3.25 * 0.0927, 10);
    let z = z_of(&voice, &library);
    assert!(
        z > LIBRARY_VETO_Z && z < MIN_COHORT_Z_FOR_TEST,
        "premise: z {z:.2}"
    );
    let (rows, observed) = rows_of(&voice, 5);
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    for verdict in verdicts.iter().take(5) {
        assert_eq!(verdict.speaker, None);
        assert!(!verdict
            .rejected_profile_ids
            .contains(&"profile-p".to_string()));
    }
}

#[test]
fn a_match_clearly_over_the_bar_is_named() {
    let (library, others) = six_people();
    let voice = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let z = z_of(&voice, &library);
    assert!(z > MIN_COHORT_Z_FOR_TEST && z < 4.5, "premise: z {z:.2}");
    let (rows, observed) = rows_of(&voice, 5);
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts
        .iter()
        .take(5)
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
}

#[test]
fn a_well_heard_group_is_held_to_the_relaxed_bar() {
    // z 3.4: named once the group has ten rows (bar 3.3), not with nine (bar 3.5).
    let (library, others) = six_people();
    let voice = against_five(&axis(0), &others, 0.18 + 3.4 * 0.0927, 10);
    let z = z_of(&voice, &library);
    assert!(z > 3.3 && z < MIN_COHORT_Z_FOR_TEST, "premise: z {z:.2}");
    for (count, named) in [(10, true), (9, false)] {
        let (rows, observed) = rows_of(&voice, count);
        let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
        assert!(
            verdicts
                .iter()
                .take(count)
                .all(|v| v.speaker.is_some() == named),
            "{count} rows"
        );
    }
}

#[test]
fn an_enrolled_reference_voice_is_not_counted_among_the_people_it_is_not() {
    // The bundled reference voices include LibriSpeech readers who may be enrolled. Their own
    // reference must leave the comparison, or their own voice is judged against itself.
    let refs = references();
    let without = |v: &[f32]| {
        let all: Vec<f32> = refs.iter().map(|r| cosine(v, r)).collect();
        crate::speaker_engine::gates::cohort_z_score(1.0, &all).unwrap()
    };
    let profile: Vec<f32> = refs
        .iter()
        .map(|r| r.to_vec())
        .min_by(|a, b| without(a).total_cmp(&without(b)))
        .unwrap();
    assert!(without(&profile) < MIN_COHORT_Z_FOR_TEST, "premise");
    let library = vec![("profile-r".to_string(), profile.clone())];
    let (rows, observed) = meeting(&profile, &axis(2));
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts
        .iter()
        .step_by(2)
        .all(|v| v.speaker.as_deref() == Some("profile-r")));
}

#[test]
fn a_second_enrolment_of_the_same_person_is_not_an_impostor() {
    let (mut library, _) = six_people();
    library.push((
        "profile-p-again".to_string(),
        blend(&axis(0), 0.95, &axis(9)),
    ));
    let (rows, observed) = meeting(&axis(0), &axis(20));
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts.iter().step_by(2).all(|v| v
        .speaker
        .as_deref()
        .is_some_and(|name| name.starts_with("profile-p"))));
}

#[test]
fn a_faint_match_is_refused_however_far_it_stands_out() {
    // Cosine 0.28 to the only profile: over the old 0.25 floor, far above every reference
    // voice, but under the matcher's 0.30 — a tight comparison can make any cosine look big.
    let profile = axis(0);
    let voice = blend(&profile, 0.28, &axis(50));
    let library = vec![("profile-p".to_string(), profile)];
    let (rows, observed) = meeting(&voice, &axis(2));
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts.iter().step_by(2).all(|v| v.speaker.is_none()));
    let unguarded = attribute_observed_rows(
        &rows,
        &library,
        Opts {
            library_cohort_floor: 0.0,
            ..Opts::default()
        },
        &observed,
    );
    assert!(unguarded
        .iter()
        .step_by(2)
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
}

#[test]
fn two_groups_heard_at_once_that_fit_one_person_both_lose_the_name() {
    // X stands out (z 4.0), Y does not (z 3.25). Their lines overlap in time, so they are
    // two people; both fit P, so neither may take P's name. Refusing Y alone would hand P's
    // name to X.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 3.25 * 0.0927, 11);
    let mut rows = Vec::new();
    let mut observed = Vec::new();
    for i in 0..5 {
        let t = i as i64 * 6_000;
        rows.push(row(2 * i, t, t + 3_000));
        observed.push(observation(2 * i, x.clone(), 48_000));
        rows.push(row(2 * i + 1, t + 1_500, t + 4_500));
        observed.push(observation(2 * i + 1, y.clone(), 48_000));
    }
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_ne!(verdicts[0].cluster, verdicts[1].cluster, "two groups");
    assert!(verdicts.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn a_match_well_under_the_veto_bar_is_held_against_the_person() {
    // z 2.8: this voice is plainly somebody else, so the refusal is kept for the saved pass.
    let (library, others) = six_people();
    let voice = against_five(&axis(0), &others, 0.18 + 2.8 * 0.0927, 10);
    let z = z_of(&voice, &library);
    assert!(z > 2.5 && z < LIBRARY_VETO_Z, "premise: z {z:.2}");
    let (rows, observed) = rows_of(&voice, 5);
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    for verdict in verdicts.iter().take(5) {
        assert_eq!(verdict.speaker, None);
        assert!(verdict
            .rejected_profile_ids
            .contains(&"profile-p".to_string()));
    }
}

#[test]
fn a_one_line_group_under_the_floor_is_not_held_against_the_person() {
    // One line at cosine 0.28, standing far out from every reference voice: refused its name
    // (under 0.30), but one observation is not evidence that it is somebody else.
    let profile = axis(0);
    let library = vec![("profile-p".to_string(), profile.clone())];
    let rows = [row(0, 0, 3_000), row(1, 4_000, 7_000)];
    let observed = [
        observation(0, axis(2), 48_000),
        observation(1, blend(&profile, 0.28, &axis(50)), 48_000),
    ];
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(
        verdicts[1].cluster.is_some(),
        "the line founds a group of its own"
    );
    assert_eq!(verdicts[1].speaker, None);
    assert!(!verdicts[1]
        .rejected_profile_ids
        .contains(&"profile-p".to_string()));
}

#[test]
fn a_group_of_several_lines_under_the_floor_is_held_against_the_person() {
    // The same faint fit (cosine 0.28, far out from every reference voice) heard on five
    // lines is evidence of somebody else, so the refusal is kept for the saved pass.
    let profile = axis(0);
    let library = vec![("profile-p".to_string(), profile.clone())];
    let (rows, observed) = rows_of(&blend(&profile, 0.28, &axis(50)), 5);
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    for verdict in verdicts.iter().take(5) {
        assert_eq!(verdict.speaker, None);
        assert!(verdict
            .rejected_profile_ids
            .contains(&"profile-p".to_string()));
    }
}

#[test]
fn the_overlap_claim_holds_whichever_line_comes_first() {
    // The same two groups as above, with the refused group's line starting first.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 3.25 * 0.0927, 11);
    let mut rows = Vec::new();
    let mut observed = Vec::new();
    for i in 0..5 {
        let t = i as i64 * 6_000;
        rows.push(row(2 * i, t, t + 3_000));
        observed.push(observation(2 * i, y.clone(), 48_000));
        rows.push(row(2 * i + 1, t + 1_500, t + 4_500));
        observed.push(observation(2 * i + 1, x.clone(), 48_000));
    }
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_ne!(verdicts[0].cluster, verdicts[1].cluster, "two groups");
    assert!(verdicts.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn a_group_refused_for_its_share_does_not_claim_the_name() {
    // Y fits P at 0.31 — under 0.6 of X's 0.55, so another group is P far more clearly. Only a
    // group that fits the share can claim the name in the overlap rule; X keeps it.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let mut y: Vec<f32> = axis(0).iter().map(|v| v * 0.31).collect();
    for other in &others {
        for (a, o) in y.iter_mut().zip(other) {
            *a += 0.05 * o;
        }
    }
    y[11] = (1.0 - 0.31f32.powi(2) - 5.0 * 0.05f32.powi(2)).sqrt();
    let mut rows = Vec::new();
    let mut observed = Vec::new();
    for i in 0..5 {
        let t = i as i64 * 6_000;
        rows.push(row(2 * i, t, t + 3_000));
        observed.push(observation(2 * i, x.clone(), 48_000));
        rows.push(row(2 * i + 1, t + 1_500, t + 4_500));
        observed.push(observation(2 * i + 1, y.clone(), 48_000));
    }
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_ne!(verdicts[0].cluster, verdicts[1].cluster, "two groups");
    assert!(verdicts
        .iter()
        .step_by(2)
        .all(|v| v.speaker.as_deref() == Some("profile-p")));
    assert!(verdicts
        .iter()
        .skip(1)
        .step_by(2)
        .all(|v| v.speaker.is_none()));
}

#[test]
fn a_lone_line_under_the_floor_is_not_vouched_for() {
    // The rescue of a single line applies the matcher's floor too.
    let profile = axis(0);
    let library = vec![("profile-p".to_string(), profile.clone())];
    let rows = [row(0, 0, 3_000), row(1, 4_000, 4_500)];
    let observed = [
        observation(0, axis(2), 48_000),
        observation(1, blend(&profile, 0.28, &axis(50)), 8_000),
    ];
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_eq!(verdicts[1].cluster, None, "not vouched for: stays unowned");
    let unguarded = attribute_observed_rows(
        &rows,
        &library,
        Opts {
            library_cohort_floor: 0.0,
            ..Opts::default()
        },
        &observed,
    );
    assert_eq!(unguarded[1].reason, Reason::LibraryVouched);
}
