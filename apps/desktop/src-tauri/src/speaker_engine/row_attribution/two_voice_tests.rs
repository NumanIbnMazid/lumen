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
    decide_with(rows, voices, bar, &[])
}

/// [`decide`] with an enrolled library.
fn decide_with(
    rows: &[(Vec<f32>, usize)],
    voices: &[VoiceCounts],
    bar: Option<f32>,
    library: &[LibraryProfile],
) -> Vec<RowVerdict> {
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
    attribute_observed_rows_with_evidence(&attribution_rows, library, opts, &observed, &[], voices)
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
fn a_group_the_library_names_is_kept() {
    // An enrolled person is no phantom: with one speaker enrolled, dissolving such groups
    // took the person's name away from their lines on the replay legs.
    let c = voice(&[(2, 1.0)]);
    let rows = after_a((c.clone(), LONG));
    let voices = [SOLO, SOLO, SOLO, MIXED];
    let named = decide_with(&rows, &voices, Some(0.5), &[("pc".to_string(), c)]);
    // Kept, it is a founder; dissolved, the library could still vouch for the lone line,
    // which is closed when the person already has a group, as in a real meeting.
    assert_eq!(named[3].reason, Reason::Founded);
    assert_eq!(named[3].speaker.as_deref(), Some("pc"));
    assert_ne!(named[3].cluster, named[0].cluster);
    assert_eq!(decide(&rows, &voices, Some(0.5))[3].cluster, None);
}

#[test]
fn a_group_the_library_only_resembles_is_dissolved() {
    // The profile is the group's best match and has no rival, but at a plain cosine of 0.27
    // it is under the floor the naming step names from: kept, the group would stay an
    // anonymous "Speaker N" — the phantom the rule removes.
    let c = voice(&[(2, 1.0)]);
    let profile = voice(&[(2, 0.27), (8, (1.0f32 - 0.27 * 0.27).sqrt())]);
    assert!(cosine(&c, &profile) < Opts::default().library_cohort_floor);
    assert!(cosine(&c, &profile) >= Opts::default().library_similarity);
    let rows = after_a((c, LONG));
    let on = decide_with(
        &rows,
        &[SOLO, SOLO, SOLO, MIXED],
        Some(0.5),
        &[("pc".to_string(), profile)],
    );
    assert_ne!(on[3].reason, Reason::Founded);
    assert_ne!(on[3].speaker.as_deref(), Some("pc"));
}

#[test]
fn a_group_of_four_founders_needs_the_settled_share_of_the_best_fit() {
    // Four crosstalk founders fit the enrolled person half as well as their main group does.
    // The naming step asks a group of four or more rows for 0.6 of the best fit, so the group
    // is not kept for the library, though the brief share (0.4) would have kept it.
    let p = voice(&[(0, 1.0)]);
    let x = voice(&[(0, 0.5), (9, 0.75f32.sqrt())]);
    let rows = vec![
        (p.clone(), LONG),
        (p.clone(), LONG),
        (p.clone(), LONG),
        (x.clone(), LONG),
        (x.clone(), LONG),
        (x.clone(), LONG),
        (x, LONG),
    ];
    let voices = [SOLO, SOLO, SOLO, MIXED, MIXED, MIXED, MIXED];
    let on = decide_with(&rows, &voices, Some(0.5), &[("pp".to_string(), p)]);
    assert!(on[..3].iter().all(|v| v.reason == Reason::Founded));
    assert!(on[3..].iter().all(|v| v.reason != Reason::Founded));
}

#[test]
fn a_group_whose_match_was_rejected_is_not_kept_for_the_library() {
    // A negative example for the profile refuses the name in the naming step, so it must
    // not keep the group here either.
    let c = voice(&[(2, 1.0)]);
    let rows = after_a((c.clone(), LONG));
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
    let profile = [("pc".to_string(), c.clone())];
    let rejected = [("pc".to_string(), c)];
    let on = attribute_observed_rows_cancellable(
        &attribution_rows,
        LibraryEvidence {
            profiles: &profile,
            negatives: &rejected,
        },
        Opts {
            two_voice_bar: Some(0.5),
            ..Opts::default()
        },
        &observed,
        &[],
        &[],
        &[SOLO, SOLO, SOLO, MIXED],
        &|| false,
    )
    .expect("pass");
    assert_ne!(on[3].reason, Reason::Founded);
    assert_ne!(on[3].speaker.as_deref(), Some("pc"));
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
fn the_rule_is_on_at_its_measured_bar_and_a_row_with_no_counts_is_not_judged() {
    assert_eq!(Opts::default().two_voice_bar, Some(TWO_VOICE_BAR));
    assert_eq!(TWO_VOICE_BAR, 0.4);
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
    assert!(half.reaches(0.5));
    assert!(!half.reaches(0.51));
    assert!(
        !VoiceCounts::default().reaches(0.0),
        "nothing heard is never two voices"
    );
    assert!(!VoiceCounts { one: 0, two: 10 }.reaches(f32::NAN));
    assert!(VoiceCounts { one: 0, two: 10 }.reaches(1.0));
    assert!(!VoiceCounts { one: 1, two: 10 }.reaches(1.0));
}

#[test]
fn the_saved_pass_judges_rows_by_the_voice_counts_its_contexts_read() {
    // Every context hears the fourth row, 12-15 s, as two voices: its group of one is
    // dissolved in the saved pass, and founds without the rule.
    let rows: Vec<AttributionRow> = (0..4)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4_000,
            end_ms: i * 4_000 + 3_000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<Observed> = (0..4)
        .map(|index| Observed {
            index,
            embedding: if index == 3 { voice(&[(2, 1.0)]) } else { a() },
            voiced: LONG,
        })
        .collect();
    let read = |start: usize, end: usize| {
        let at = |ms: usize| (ms * 16).clamp(start, end) - start;
        let run = |a, b, mask| crate::speaker_engine::segmentation::StrictMaskRun {
            start: a,
            end: b,
            mask,
        };
        Ok(crate::speaker_engine::segmentation::ContextReading {
            turns: Vec::new(),
            voices: vec![
                run(0, at(12_000), 0b001),
                run(at(12_000), at(15_000), 0b011),
                run(at(15_000), end - start, 0b001),
            ],
        })
    };
    let saved = |bar: Option<f32>| {
        attribute_saved_rows(
            &rows,
            LibraryEvidence {
                profiles: &[],
                negatives: &[],
            },
            &[],
            Opts {
                two_voice_bar: bar,
                ..Opts::default()
            },
            15_000 * 16,
            read,
            || Ok(observed.clone()),
            &|| false,
        )
        .expect("saved pass")
    };
    let off = saved(None);
    assert_eq!(off[3].reason, Reason::Founded);
    assert_ne!(off[3].cluster, off[0].cluster);
    let on = saved(Some(TWO_VOICE_BAR));
    assert_eq!(on[3].cluster, None);
    assert!(on[..3]
        .iter()
        .all(|v| v.cluster == on[0].cluster && v.cluster.is_some()));
}

/// The saved pass — a saved meeting attributed again — reads the counts from the same model run
/// as its separations and applies the rule. Needs the speaker models and a registered
/// whole-meeting leg: `LUMEN_TWO_VOICE_WAV` (16 kHz mono) and `LUMEN_TWO_VOICE_ROWS`
/// (`[{start_ms, end_ms}]`), for example a whole AMI meeting and its turns from the evaluation
/// cache.
#[test]
#[ignore = "needs the speaker models and a whole-meeting fixture; see the doc comment"]
fn the_saved_pass_applies_the_rule() {
    let wav = std::env::var("LUMEN_TWO_VOICE_WAV").expect("LUMEN_TWO_VOICE_WAV");
    let rows_path = std::env::var("LUMEN_TWO_VOICE_ROWS").expect("LUMEN_TWO_VOICE_ROWS");
    let pcm = crate::speaker_engine::der_eval::load_16k(std::path::Path::new(&wav)).expect("wav");
    let spans: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(&rows_path).expect("rows")).expect("rows json");
    let rows: Vec<AttributionRow> = spans
        .iter()
        .enumerate()
        .map(|(i, r)| AttributionRow {
            id: i.to_string(),
            start_ms: r["start_ms"].as_i64().expect("start_ms"),
            end_ms: r["end_ms"].as_i64().expect("end_ms"),
            locked_speaker: None,
        })
        .collect();
    let embedder = SpeakerEmbedder::load(
        &crate::speaker_engine::embedder::embedding_model_path().expect("embedding model"),
    )
    .expect("load embedder");
    let segmenter = crate::speaker_engine::segmentation::PyannoteSegmenter::load(
        &crate::speaker_engine::segmentation::segmentation_model_path()
            .expect("segmentation model"),
    )
    .expect("load segmenter");
    let run = |bar: Option<f32>| {
        attribute_rows_with_library_evidence(
            &pcm,
            &rows,
            LibraryEvidence {
                profiles: &[],
                negatives: &[],
            },
            &embedder,
            &segmenter,
            &[],
            Opts {
                two_voice_bar: bar,
                ..Opts::default()
            },
            &|| false,
        )
        .expect("saved pass")
    };
    let groups = |v: &[RowVerdict]| {
        v.iter()
            .filter_map(|v| v.cluster)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    let (off, on) = (run(None), run(Some(TWO_VOICE_BAR)));
    println!(
        "two-voice saved pass: groups {} -> {}, unnamed rows {} -> {}",
        groups(&off),
        groups(&on),
        off.iter().filter(|v| v.cluster.is_none()).count(),
        on.iter().filter(|v| v.cluster.is_none()).count()
    );
    assert!(groups(&on) < groups(&off));
    assert!(off
        .iter()
        .zip(&on)
        .any(|(a, b)| a.cluster.is_some() && b.cluster.is_none()));
}
