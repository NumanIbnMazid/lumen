//! LUM-0300 — an enrolled name goes only on the group that is that person, not on a group that
//! merely sounds like them. With one person enrolled there is no runner-up profile, so the margin
//! over the runner-up cannot say no; the share of the best fit in the meeting has to.
use super::*;

/// A unit vector at `degrees` in the first two dimensions: the cosine of two such voices is the
/// cosine of the angle between them.
fn voice(degrees: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = degrees.to_radians().cos();
    v[1] = degrees.to_radians().sin();
    normalise(&mut v);
    v
}

/// A unit vector from components along the first three dimensions.
fn voice3(x: f32, y: f32, z: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = x;
    v[1] = y;
    v[2] = z;
    normalise(&mut v);
    v
}

fn clusters_of(verdicts: &[RowVerdict], voices: &[Vec<f32>], of: &[f32]) -> Vec<Option<usize>> {
    verdicts
        .iter()
        .zip(voices)
        .filter(|(_, v)| cosine(v, of) > 0.999)
        .map(|(verdict, _)| verdict.cluster)
        .collect()
}

fn rows(count: usize) -> Vec<AttributionRow> {
    (0..count)
        .map(|index| AttributionRow {
            id: format!("row-{index}"),
            start_ms: index as i64 * 4_000,
            end_ms: index as i64 * 4_000 + 3_000,
            locked_speaker: None,
        })
        .collect()
}

fn observed(voices: &[Vec<f32>]) -> Vec<Observed> {
    voices
        .iter()
        .enumerate()
        .map(|(index, embedding)| Observed {
            index,
            embedding: embedding.clone(),
            voiced: 48_000,
        })
        .collect()
}

fn decide(voices: &[Vec<f32>], profiles: &[LibraryProfile], opts: Opts) -> Vec<RowVerdict> {
    attribute_observed_rows_cancellable(
        &rows(voices.len()),
        LibraryEvidence {
            profiles,
            negatives: &[],
        },
        opts,
        &observed(voices),
        &[],
        &[],
        &[],
        &|| false,
    )
    .unwrap()
}

/// Rows alternating between the enrolled voice (0°) and another, `other_degrees` away.
fn meeting(enrolled_rows: usize, other_rows: usize, other_degrees: f32) -> Vec<Vec<f32>> {
    let mut voices = Vec::new();
    for i in 0..enrolled_rows.max(other_rows) {
        if i < enrolled_rows {
            voices.push(voice(0.0));
        }
        if i < other_rows {
            voices.push(voice(other_degrees));
        }
    }
    voices
}

fn names(verdicts: &[RowVerdict], voices: &[Vec<f32>], degrees: f32) -> Vec<Option<String>> {
    verdicts
        .iter()
        .zip(voices)
        .filter(|(_, v)| cosine(v, &voice(degrees)) > 0.999)
        .map(|(verdict, _)| verdict.speaker.clone())
        .collect()
}

#[test]
fn a_similar_voice_does_not_take_the_only_enrolled_name() {
    // Cosine 0.34 to the enrolled voice: not enough to found one group with it, but over the
    // library's floor, and with one profile there is no runner-up to lose to.
    let voices = meeting(5, 5, 70.0);
    let profiles = vec![("profile-a".to_string(), voice(0.0))];
    let verdicts = decide(&voices, &profiles, Opts::default());
    assert!(
        names(&verdicts, &voices, 0.0)
            .iter()
            .all(|name| name.as_deref() == Some("profile-a")),
        "the enrolled person keeps their name"
    );
    assert!(
        names(&verdicts, &voices, 70.0).iter().all(Option::is_none),
        "the other voice stays anonymous: {:?}",
        names(&verdicts, &voices, 70.0)
    );
    // Without the rule the other voice took the enrolled name.
    let unguarded = decide(
        &voices,
        &profiles,
        Opts {
            library_share_of_best: 0.0,
            library_share_of_best_brief: 0.0,
            ..Opts::default()
        },
    );
    assert!(names(&unguarded, &voices, 70.0)
        .iter()
        .all(|name| name.as_deref() == Some("profile-a")));
}

#[test]
fn one_person_split_in_two_keeps_one_name() {
    // Two groups the founding bar keeps apart (they fit each other at 0.41) that both fit the
    // profile at 0.64: one voice split in two, which the naming step exists to keep whole.
    let first = voice3(1.0, 1.2, 0.0);
    let second = voice3(1.0, 0.0, 1.2);
    let mut voices = Vec::new();
    for _ in 0..5 {
        voices.push(first.clone());
        voices.push(second.clone());
    }
    let profiles = vec![("profile-a".to_string(), voice3(1.0, 0.0, 0.0))];
    let verdicts = decide(&voices, &profiles, Opts::default());
    let a = clusters_of(&verdicts, &voices, &first);
    let b = clusters_of(&verdicts, &voices, &second);
    assert!(
        a[0].is_some() && b[0].is_some() && a[0] != b[0],
        "two groups: {a:?} {b:?}"
    );
    assert!(verdicts
        .iter()
        .all(|verdict| verdict.speaker.as_deref() == Some("profile-a")));
}

#[test]
fn a_well_heard_group_is_held_to_the_settled_share() {
    // Five rows fitting the profile at 0.43 of the enrolled person's own group (below the 0.45
    // raw floor at which two groups may merge): well heard, so the settled share (0.6) applies,
    // not the brief one (0.4).
    let own = voice3(1.0, 0.0, 0.0);
    let other = voice3(1.0, 0.0, 2.1);
    let mut voices = Vec::new();
    for _ in 0..5 {
        voices.push(own.clone());
        voices.push(other.clone());
    }
    let profiles = vec![("profile-a".to_string(), own.clone())];
    let verdicts = decide(&voices, &profiles, Opts::default());
    let other_clusters = clusters_of(&verdicts, &voices, &other);
    let own_clusters = clusters_of(&verdicts, &voices, &own);
    assert!(
        other_clusters.iter().all(Option::is_some) && other_clusters[0] != own_clusters[0],
        "the other voice has its own group: {other_clusters:?} vs {own_clusters:?}"
    );
    assert!(verdicts
        .iter()
        .zip(&voices)
        .filter(|(_, v)| cosine(v, &other) > 0.999)
        .all(|(verdict, _)| verdict.speaker.is_none()));
    // Its rows carry the refusal, so a later saved-meeting pass cannot hand the name back.
    assert!(verdicts
        .iter()
        .zip(&voices)
        .filter(|(_, v)| cosine(v, &other) > 0.999)
        .all(|(verdict, _)| verdict
            .rejected_profile_ids
            .contains(&"profile-a".to_string())));
}

#[test]
fn every_enrolment_of_one_person_shares_one_best_fit() {
    // Alice enrolled twice (the two enrolments agree at 0.97, so they are one person): a
    // similar voice must not take the second enrolment's name because its own best fit was
    // counted per enrolment.
    let alice = voice3(1.0, 0.0, 0.0);
    let alice_again = voice3(1.0, 0.25, 0.0);
    let stranger = voice3(0.34, 0.94, 0.0);
    let mut voices = Vec::new();
    for _ in 0..5 {
        voices.push(alice.clone());
        voices.push(stranger.clone());
    }
    let profiles = vec![
        ("alice-1".to_string(), alice.clone()),
        ("alice-2".to_string(), alice_again),
    ];
    let verdicts = decide(&voices, &profiles, Opts::default());
    assert!(verdicts
        .iter()
        .zip(&voices)
        .filter(|(_, v)| cosine(v, &stranger) > 0.999)
        .all(|(verdict, _)| verdict.speaker.is_none()));
    assert!(verdicts
        .iter()
        .zip(&voices)
        .filter(|(_, v)| cosine(v, &alice) > 0.999)
        .all(|(verdict, _)| verdict.speaker.is_some()));
    // The refusal names both enrolments, so a saved speaker linked to either one is refused.
    assert!(verdicts
        .iter()
        .zip(&voices)
        .filter(|(_, v)| cosine(v, &stranger) > 0.999)
        .all(|(verdict, _)| verdict
            .rejected_profile_ids
            .contains(&"alice-1".to_string())
            && verdict
                .rejected_profile_ids
                .contains(&"alice-2".to_string())));
}

#[test]
fn a_person_split_unevenly_keeps_their_name_on_the_weaker_group() {
    // One person heard as two groups that fit the profile unequally (0.71 and 0.53: a share of
    // 0.75, the least the enrolled person's own well-heard groups reached on AMI) and fit each
    // other at 0.38, so they stay apart. The settled share must stay below that.
    let stronger = voice3(1.0, 1.0, 0.0);
    let weaker = voice3(1.0, 0.0, 1.6);
    let mut voices = Vec::new();
    for _ in 0..5 {
        voices.push(stronger.clone());
        voices.push(weaker.clone());
    }
    let profiles = vec![("profile-a".to_string(), voice3(1.0, 0.0, 0.0))];
    let verdicts = decide(&voices, &profiles, Opts::default());
    let a = clusters_of(&verdicts, &voices, &stronger);
    let b = clusters_of(&verdicts, &voices, &weaker);
    assert!(
        a[0].is_some() && b[0].is_some() && a[0] != b[0],
        "two groups: {a:?} {b:?}"
    );
    assert!(verdicts
        .iter()
        .all(|verdict| verdict.speaker.as_deref() == Some("profile-a")));
    // A settled share above the person's own spread strips the weaker group.
    let strict = decide(
        &voices,
        &profiles,
        Opts {
            library_share_of_best: 0.95,
            ..Opts::default()
        },
    );
    assert!(strict
        .iter()
        .zip(&voices)
        .filter(|(_, v)| cosine(v, &weaker) > 0.999)
        .all(|(verdict, _)| verdict.speaker.is_none()));
}

#[test]
fn a_briefly_heard_group_is_held_to_the_brief_share() {
    // Two rows only: their fit rests on too little audio to hold them to the settled share. At
    // 0.42 of the best they keep the name; at 0.34 they do not.
    let profiles = vec![("profile-a".to_string(), voice(0.0))];
    let near = meeting(5, 2, 65.0);
    let verdicts = decide(&near, &profiles, Opts::default());
    assert!(names(&verdicts, &near, 65.0)
        .iter()
        .all(|name| name.as_deref() == Some("profile-a")));
    let far = meeting(5, 2, 70.0);
    let verdicts = decide(&far, &profiles, Opts::default());
    assert!(names(&verdicts, &far, 70.0).iter().all(Option::is_none));
}

#[test]
fn another_enrolled_persons_group_does_not_raise_the_bar() {
    // Q's group resembles P (0.82) far more than P's own group does (0.48), but it is Q: it
    // fits Q better than any other profile. P's own group is still P's best fit, and keeps
    // P's name.
    let profiles = vec![
        ("profile-p".to_string(), voice(0.0)),
        ("profile-q".to_string(), voice(40.0)),
    ];
    let mut voices = Vec::new();
    for _ in 0..5 {
        voices.push(voice(-61.0));
        voices.push(voice(35.0));
    }
    let verdicts = decide(&voices, &profiles, Opts::default());
    assert!(names(&verdicts, &voices, -61.0)
        .iter()
        .all(|name| name.as_deref() == Some("profile-p")));
    assert!(names(&verdicts, &voices, 35.0)
        .iter()
        .all(|name| name.as_deref() == Some("profile-q")));
}
