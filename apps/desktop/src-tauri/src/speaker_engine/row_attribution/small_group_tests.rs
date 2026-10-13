//! LUM-0324: a group holding less line time than the speaker floor joins the shown group its
//! voice clearly matches, at Stop. These tests build the groups by hand, so each one pins one
//! rule of the join.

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

/// A voice at plain cosine `cos` to axis 0, leaning toward axis `toward`.
fn near_first(cos: f32, toward: usize) -> Vec<f32> {
    voice(&[(0, cos), (toward, (1.0 - cos * cos).sqrt())])
}

/// One planned row: its bounds, its group, and its voice (`None`: no voice was heard).
struct Planned {
    start_ms: i64,
    end_ms: i64,
    cluster: usize,
    voice: Option<Vec<f32>>,
}

/// Groups 0 and 1 are shown: ten 3 s rows each, voices on axes 0 and 1, about 60 s of lines in
/// all, so the floor is its least amount, 2 s. `extra` adds rows after them.
fn meeting(extra: Vec<Planned>) -> Vec<Planned> {
    let mut rows = Vec::new();
    for i in 0..20 {
        let start = i as i64 * 3_500;
        rows.push(Planned {
            start_ms: start,
            end_ms: start + 3_000,
            cluster: i % 2,
            voice: Some(voice(&[(i % 2, 1.0)])),
        });
    }
    rows.extend(extra);
    rows
}

/// A small group `cluster`: one row from `start_ms` to `end_ms` with `voice`.
fn small_at(cluster: usize, start_ms: i64, end_ms: i64, voice: Vec<f32>) -> Planned {
    Planned {
        start_ms,
        end_ms,
        cluster,
        voice: Some(voice),
    }
}

/// A small group 2: one 1 s row with `voice`, well clear of the others in time.
fn small(voice: Vec<f32>) -> Planned {
    small_at(2, 80_000, 81_000, voice)
}

/// Run the join on `planned`, with `edit` applied to the verdicts first.
fn join(planned: &[Planned], edit: impl FnOnce(&mut [RowVerdict])) -> Vec<RowVerdict> {
    join_with(
        planned,
        edit,
        &[],
        &local_separation::CorroboratedSeparations::default(),
    )
}

/// [`join`] with rows under a reader's decision and separations chosen by the test.
fn join_with(
    planned: &[Planned],
    edit: impl FnOnce(&mut [RowVerdict]),
    reader_rows: &[ReaderRow],
    separations: &local_separation::CorroboratedSeparations,
) -> Vec<RowVerdict> {
    let rows: Vec<AttributionRow> = planned
        .iter()
        .enumerate()
        .map(|(i, p)| AttributionRow {
            id: format!("row-{i}"),
            start_ms: p.start_ms,
            end_ms: p.end_ms,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<Observed> = planned
        .iter()
        .enumerate()
        .filter_map(|(index, p)| {
            p.voice.clone().map(|embedding| Observed {
                index,
                embedding,
                voiced: ((p.end_ms - p.start_ms) * 16) as usize,
            })
        })
        .collect();
    let mut verdicts: Vec<RowVerdict> = planned
        .iter()
        .enumerate()
        .map(|(i, p)| RowVerdict {
            id: format!("row-{i}"),
            cluster: Some(p.cluster),
            speaker: None,
            score: 0.0,
            reason: Reason::Founded,
            rejected_profile_ids: Vec::new(),
            refused_clusters: Vec::new(),
        })
        .collect();
    edit(&mut verdicts);
    let cancelled = || false;
    let mut work = AttributionWork::new(&cancelled);
    small_groups::join_small_groups(
        &rows,
        &observed,
        &mut verdicts,
        reader_rows,
        separations,
        &mut work,
    )
    .expect("the join runs");
    verdicts
}

/// Name every non-reader row of group `cluster`.
fn name_group(verdicts: &mut [RowVerdict], cluster: usize, name: &str) {
    for verdict in verdicts
        .iter_mut()
        .filter(|v| v.cluster == Some(cluster) && v.reason != Reason::Locked)
    {
        verdict.speaker = Some(name.into());
    }
}

#[test]
fn a_small_group_joins_the_shown_group_its_voice_clearly_matches() {
    let verdicts = join(&meeting(vec![small(near_first(0.8, 5))]), |_| {});
    assert_eq!(verdicts[20].cluster, Some(0));
    assert!(verdicts[..20]
        .iter()
        .enumerate()
        .all(|(i, v)| v.cluster == Some(i % 2)));
}

#[test]
fn a_small_group_takes_the_name_of_the_group_it_joins() {
    let verdicts = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        name_group(v, 0, "profile-a")
    });
    assert_eq!(verdicts[20].cluster, Some(0));
    assert_eq!(verdicts[20].speaker.as_deref(), Some("profile-a"));
}

#[test]
fn a_readers_label_on_the_target_is_never_taken_as_its_name() {
    // On the saved path a corrected row is Locked and carries the reader's stored speaker.
    let reader_first = |v: &mut [RowVerdict]| {
        v[0].reason = Reason::Locked;
        v[0].speaker = Some("spk-reader".into());
    };
    let unnamed = join(&meeting(vec![small(near_first(0.8, 5))]), reader_first);
    assert_eq!(unnamed[20].cluster, Some(0));
    assert_eq!(unnamed[20].speaker, None);
    let named = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        reader_first(v);
        name_group(v, 0, "profile-a");
    });
    assert_eq!(named[20].cluster, Some(0));
    assert_eq!(named[20].speaker.as_deref(), Some("profile-a"));
    // The neighbour fill can copy a reader's label onto a row between two of their rows.
    let filled = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        v[2].reason = Reason::Enclosed;
        v[2].speaker = Some("spk-reader".into());
    });
    assert_eq!(filled[20].cluster, Some(0));
    assert_eq!(filled[20].speaker, None);
}

#[test]
fn a_small_group_no_shown_group_clearly_matches_stays() {
    // Under the cosine bar against both shown groups.
    let far = join(&meeting(vec![small(near_first(0.45, 5))]), |_| {});
    assert_eq!(far[20].cluster, Some(2));
    // Close to both shown groups at once: no margin over the runner-up.
    let between = voice(&[(0, 1.0), (1, 1.0), (5, 0.3)]);
    let torn = join(&meeting(vec![small(between)]), |_| {});
    assert_eq!(torn[20].cluster, Some(2));
}

#[test]
fn the_margin_over_the_runner_up_is_five_hundredths() {
    // Plain cosine 0.60 to group 0, and 0.56 or 0.54 to group 1.
    let leaning = |second: f32| {
        voice(&[
            (0, 0.60),
            (1, second),
            (5, (1.0f32 - 0.36 - second * second).sqrt()),
        ])
    };
    let short = join(&meeting(vec![small(leaning(0.56))]), |_| {});
    assert_eq!(short[20].cluster, Some(2), "0.04 ahead is not enough");
    let clear = join(&meeting(vec![small(leaning(0.54))]), |_| {});
    assert_eq!(clear[20].cluster, Some(0), "0.06 ahead is");
}

#[test]
fn a_small_groups_voice_counts_each_line_by_how_much_of_it_was_heard() {
    // A 1.35 s line at plain cosine 0.70 to the first person and a 0.15 s line in another voice.
    // Weighted by heard speech the group's voice stays at 0.70 to the first person's and it joins;
    // an even mix of the two lines would sit at 0.49, under the bar.
    let verdicts = join(
        &meeting(vec![
            small_at(2, 80_000, 81_350, near_first(0.7, 5)),
            small_at(2, 82_000, 82_150, voice(&[(7, 1.0)])),
        ]),
        |_| {},
    );
    assert_eq!(verdicts[20].cluster, Some(0));
    assert_eq!(verdicts[21].cluster, Some(0));
}

#[test]
fn with_one_shown_group_nothing_joins() {
    // A quiet second person in a one-speaker meeting has no runner-up to beat.
    let mut planned: Vec<Planned> = (0..20)
        .map(|i| {
            let start = i as i64 * 3_500;
            Planned {
                start_ms: start,
                end_ms: start + 3_000,
                cluster: 0,
                voice: Some(voice(&[(0, 1.0)])),
            }
        })
        .collect();
    planned.push(small(near_first(0.8, 5)));
    let verdicts = join(&planned, |_| {});
    assert_eq!(verdicts[20].cluster, Some(2));
}

#[test]
fn a_group_holding_the_floor_is_shown_and_never_moves() {
    // Exactly 2 s, this meeting's floor: shown, so it stays.
    let at_floor = join(
        &meeting(vec![small_at(2, 80_000, 82_000, near_first(0.8, 5))]),
        |_| {},
    );
    assert_eq!(at_floor[20].cluster, Some(2));
    // Two 3 s rows hold 6 s, well over it.
    let shown_small = |start: i64| small_at(2, start, start + 3_000, near_first(0.8, 5));
    let over = join(
        &meeting(vec![shown_small(80_000), shown_small(84_000)]),
        |_| {},
    );
    assert_eq!(over[20].cluster, Some(2));
    assert_eq!(over[21].cluster, Some(2));
}

#[test]
fn a_named_small_group_never_moves() {
    let verdicts = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        v[20].speaker = Some("profile-c".into());
    });
    assert_eq!(verdicts[20].cluster, Some(2));
    assert_eq!(verdicts[20].speaker.as_deref(), Some("profile-c"));
}

#[test]
fn a_small_group_holding_a_readers_decision_never_moves() {
    let locked = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        v[20].reason = Reason::Locked;
    });
    assert_eq!(locked[20].cluster, Some(2));
    // The live engine hands the pass a reader's corrections as ordinary rows.
    let mut reader_rows: Vec<ReaderRow> = vec![None; 21];
    reader_rows[20] = Some("named".to_string());
    let marked = join_with(
        &meeting(vec![small(near_first(0.8, 5))]),
        |_| {},
        &reader_rows,
        &local_separation::CorroboratedSeparations::default(),
    );
    assert_eq!(marked[20].cluster, Some(2));
}

#[test]
fn a_small_group_overlapping_its_match_stays() {
    // The small row overlaps one of group 0's rows in time: one person cannot say both.
    let verdicts = join(
        &meeting(vec![small_at(2, 1_000, 2_000, near_first(0.8, 5))]),
        |_| {},
    );
    assert_eq!(verdicts[20].cluster, Some(2));
}

#[test]
fn a_small_group_held_apart_from_its_match_stays() {
    // The turn model told the small row apart from one of group 0's rows.
    let verdicts = join_with(
        &meeting(vec![small(near_first(0.8, 5))]),
        |_| {},
        &[],
        &local_separation::CorroboratedSeparations::direct_for_tests(&[(20, 4)]),
    );
    assert_eq!(verdicts[20].cluster, Some(2));
}

#[test]
fn two_small_groups_that_overlap_each_other_do_not_both_join() {
    let verdicts = join(
        &meeting(vec![
            small_at(2, 80_000, 81_000, near_first(0.8, 5)),
            small_at(3, 80_500, 81_500, near_first(0.8, 6)),
        ]),
        |_| {},
    );
    assert_eq!(verdicts[20].cluster, Some(0), "the first joins");
    assert_eq!(
        verdicts[21].cluster,
        Some(3),
        "the second would talk over it"
    );
}

#[test]
fn a_small_group_overlapping_a_row_with_the_targets_name_stays() {
    // The naming step can give one profile to two groups that never overlap. The small row
    // overlaps the second group's row, so it cannot take that name through the first.
    let verdicts = join(
        &meeting(vec![
            small(near_first(0.8, 5)),
            small_at(3, 80_500, 81_500, voice(&[(7, 1.0)])),
        ]),
        |v| {
            name_group(v, 0, "profile-a");
            v[21].speaker = Some("profile-a".into());
        },
    );
    assert_eq!(verdicts[20].cluster, Some(2));
    assert_eq!(verdicts[20].speaker, None);
}

#[test]
fn a_small_group_that_refused_its_match_stays() {
    let refused = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        v[20].refused_clusters = vec![0];
    });
    assert_eq!(refused[20].cluster, Some(2));
    let rejected_name = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        name_group(v, 0, "profile-a");
        v[20].rejected_profile_ids = vec!["profile-a".into()];
    });
    assert_eq!(rejected_name[20].cluster, Some(2));
}

#[test]
fn a_refusal_of_a_joined_group_carries_over_to_its_target() {
    let verdicts = join(&meeting(vec![small(near_first(0.8, 5))]), |v| {
        v[1].refused_clusters = vec![2];
    });
    assert_eq!(verdicts[20].cluster, Some(0));
    assert_eq!(verdicts[1].refused_clusters, vec![0]);
}

#[test]
fn a_small_group_with_no_voice_heard_or_a_broken_voice_stays() {
    let mut silent = small(near_first(0.8, 5));
    silent.voice = None;
    assert_eq!(join(&meeting(vec![silent]), |_| {})[20].cluster, Some(2));
    let mut broken = near_first(0.8, 5);
    broken[9] = f32::NAN;
    assert_eq!(
        join(&meeting(vec![small(broken)]), |_| {})[20].cluster,
        Some(2)
    );
}

#[test]
fn line_time_and_the_floor_count_overlapping_lines_once() {
    assert_eq!(
        covered_ms(vec![(0, 1_000), (500, 1_500), (3_000, 4_000)]),
        2_500
    );
    assert_eq!(speaker_floor_ms(10_000), SPEAKER_FLOOR_MIN_MS);
    assert_eq!(speaker_floor_ms(200_000), 6_000);
    assert_eq!(speaker_floor_ms(10_000_000), SPEAKER_FLOOR_MAX_MS);
}

/// One 2.2 s line whose voice is at plain cosine 0.52 to the first person's, then two people on
/// 13 lines of 3 s each: under the 0.55 floor that founding asks of two groups, over the join's
/// 0.50. About 80 s of lines put the speaker floor at 2.4 s, so the lone line's group is held
/// back. It comes first, so its group takes a low number.
fn lone_line_meeting() -> (Vec<AttributionRow>, Vec<Observed>) {
    let mut rows = vec![AttributionRow {
        id: "row-0".into(),
        start_ms: 0,
        end_ms: 2_200,
        locked_speaker: None,
    }];
    let mut observed = vec![Observed {
        index: 0,
        embedding: near_first(0.52, 5),
        voiced: 35_200,
    }];
    for i in 1..27 {
        let start = 3_000 + i as i64 * 3_500;
        rows.push(AttributionRow {
            id: format!("row-{i}"),
            start_ms: start,
            end_ms: start + 3_000,
            locked_speaker: None,
        });
        observed.push(Observed {
            index: i,
            embedding: voice(&[(i % 2, 1.0)]),
            voiced: 48_000,
        });
    }
    (rows, observed)
}

#[test]
fn the_group_a_small_group_leaves_closes_up_in_the_numbering() {
    let (rows, observed) = lone_line_meeting();
    let off = attribute_observed_rows(
        &rows,
        &[],
        Opts {
            join_small_groups: false,
            ..Opts::default()
        },
        &observed,
    );
    assert_ne!(
        off[0].cluster, off[2].cluster,
        "founding keeps the lone line apart"
    );
    assert_eq!(off[0].cluster, Some(0), "its group comes first");
    let on = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
    assert_eq!(
        on[0].cluster, on[2].cluster,
        "at Stop it joins the first person"
    );
    let used: std::collections::BTreeSet<usize> = on.iter().filter_map(|v| v.cluster).collect();
    assert_eq!(
        used,
        [0, 1].into_iter().collect(),
        "no gap where its group was"
    );
}

#[test]
fn the_saved_pass_leaves_a_small_speaker_the_reader_named_where_it_is() {
    // In a saved meeting a rename marks the speaker, not its lines, so the re-derivation says
    // which lines are that speaker's.
    let (rows, observed) = lone_line_meeting();
    let read = |_: usize, _: usize| {
        Ok::<_, String>(crate::speaker_engine::segmentation::ContextReading {
            turns: Vec::new(),
            voices: Vec::new(),
        })
    };
    let saved = |reader_rows: &[ReaderRow]| {
        attribute_saved_rows(
            &rows,
            LibraryEvidence {
                profiles: &[],
                negatives: &[],
            },
            reader_rows,
            Opts::default(),
            100_000 * 16,
            read,
            || Ok(observed.clone()),
            &|| false,
        )
        .expect("saved pass")
    };
    let unmarked = saved(&[]);
    assert_eq!(
        unmarked[0].cluster, unmarked[2].cluster,
        "unmarked, the lone line joins"
    );
    let mut marked: Vec<ReaderRow> = vec![None; rows.len()];
    marked[0] = Some("named".to_string());
    let named = saved(&marked);
    assert_ne!(
        named[0].cluster, named[2].cluster,
        "a speaker the reader named keeps its line"
    );
}
