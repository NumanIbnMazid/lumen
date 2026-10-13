//! LUM-0328: a meeting too long for one pass is decided in windows that overlap, and one tying
//! pass says which of the speakers found are one person. These tests make small meetings long
//! by lowering [`Opts::window_rows`], so the windowed answer can be put beside the one pass
//! that still fits.

use std::collections::BTreeSet;

use super::long_meeting::{
    decided, decision_of, holds_the_floor, join, kept_apart, pair_up, plan, refused_by_group,
    stand_ins, tying_shares, window_for, StandIn, Standing, Stretch,
};
use super::*;

/// One person's voice: its own axis, with a small lean that differs from row to row so two
/// rows of one person are alike without being the same vector.
fn voice(person: usize, row: usize) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[person] = 1.0;
    v[64 + row % 64] = 0.15;
    normalise(&mut v);
    v
}

/// Rows three seconds long, one after another, each spoken by the person named.
fn meeting(people: &[usize]) -> (Vec<AttributionRow>, Vec<Observed>) {
    let rows = (0..people.len())
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i as i64 * 3_000,
            end_ms: i as i64 * 3_000 + 3_000,
            locked_speaker: None,
        })
        .collect();
    let observed = people
        .iter()
        .enumerate()
        .map(|(index, &person)| Observed {
            index,
            embedding: voice(person, index),
            voiced: 48_000,
        })
        .collect();
    (rows, observed)
}

/// Rows one after another, each in the voice and of the length (ms) given.
fn meeting_of(lines: &[(Vec<f32>, i64)]) -> (Vec<AttributionRow>, Vec<Observed>) {
    let (mut rows, mut observed) = (Vec::new(), Vec::new());
    let mut start = 0;
    for (index, (embedding, len)) in lines.iter().enumerate() {
        rows.push(AttributionRow {
            id: format!("row-{index}"),
            start_ms: start,
            end_ms: start + len,
            locked_speaker: None,
        });
        observed.push(Observed {
            index,
            embedding: embedding.clone(),
            voiced: (len * 16) as usize,
        });
        start += len;
    }
    (rows, observed)
}

/// A unit voice from components on a few of the 256 axes.
fn unit(parts: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; 256];
    for &(axis, x) in parts {
        v[axis] = x;
    }
    normalise(&mut v);
    v
}

fn lcg(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*state >> 33) as f32 / (1u64 << 31) as f32) - 1.0
}

fn noisy(base: &[f32], state: &mut u64, amount: f32) -> Vec<f32> {
    let mut v: Vec<f32> = base.iter().map(|x| x + amount * lcg(state)).collect();
    normalise(&mut v);
    v
}

fn no_library() -> LibraryEvidence<'static> {
    LibraryEvidence {
        profiles: &[],
        negatives: &[],
    }
}

fn windowed(window_rows: usize) -> Opts {
    Opts {
        window_rows,
        ..Opts::default()
    }
}

fn decide(rows: &[AttributionRow], observed: &[Observed], opts: Opts) -> Vec<RowVerdict> {
    attribute_meeting(
        rows,
        no_library(),
        opts,
        observed,
        &[],
        &[],
        &[],
        &[],
        &|| false,
    )
    .expect("the meeting is decided")
}

fn decide_with(
    rows: &[AttributionRow],
    observed: &[Observed],
    separations: &[(usize, usize)],
    library: &[LibraryProfile],
    opts: Opts,
) -> Vec<RowVerdict> {
    attribute_meeting(
        rows,
        LibraryEvidence {
            profiles: library,
            negatives: &[],
        },
        opts,
        observed,
        separations,
        &[],
        &[],
        &[],
        &|| false,
    )
    .expect("the meeting is decided")
}

/// The rows grouped by cluster, groups in the order they first appear: two answers with the
/// same groups compare equal whatever the clusters are numbered.
fn groups(verdicts: &[RowVerdict]) -> Vec<Vec<usize>> {
    let mut by_cluster: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (row, verdict) in verdicts.iter().enumerate() {
        if let Some(cluster) = verdict.cluster {
            by_cluster.entry(cluster).or_default().push(row);
        }
    }
    let mut groups: Vec<Vec<usize>> = by_cluster.into_values().collect();
    groups.sort();
    groups
}

/// Four people taking turns of two to five rows, `rows` rows in all.
fn four_people(rows: usize) -> Vec<usize> {
    let mut people = Vec::with_capacity(rows);
    let mut turn = 0usize;
    while people.len() < rows {
        let person = (turn * 7 + turn / 3) % 4;
        for _ in 0..2 + turn % 4 {
            people.push(person);
        }
        turn += 1;
    }
    people.truncate(rows);
    people
}

#[test]
fn a_meeting_that_fits_one_pass_takes_the_ordinary_pass() {
    let people = four_people(60);
    let (rows, observed) = meeting(&people);
    assert_eq!(window_for(rows.len(), no_library(), Opts::default()), None);
    let ordinary = attribute_observed_rows_with_reader_rows(
        &rows,
        no_library(),
        Opts::default(),
        &observed,
        &[],
        &[],
        &[],
        &[],
        &|| false,
    )
    .unwrap();
    assert_eq!(decide(&rows, &observed, Opts::default()), ordinary);
}

#[test]
fn decided_in_windows_a_meeting_has_the_speakers_one_pass_gives_it() {
    let people = four_people(150);
    let (rows, observed) = meeting(&people);
    let one_pass = decide(&rows, &observed, Opts::default());
    assert_eq!(groups(&one_pass).len(), 4);
    for window in [40, 41, 64, 149] {
        assert_eq!(
            window_for(rows.len(), no_library(), windowed(window)),
            Some(window)
        );
        let in_windows = decide(&rows, &observed, windowed(window));
        assert_eq!(
            groups(&in_windows),
            groups(&one_pass),
            "windows of {window} rows"
        );
        assert!(in_windows.iter().all(|v| v.reason == Reason::Founded));
    }
}

#[test]
fn speakers_are_numbered_in_the_order_they_are_first_heard() {
    let people = four_people(150);
    let (rows, observed) = meeting(&people);
    let verdicts = decide(&rows, &observed, windowed(40));
    let mut first_heard: Vec<usize> = Vec::new();
    for verdict in &verdicts {
        let cluster = verdict.cluster.unwrap();
        if !first_heard.contains(&cluster) {
            first_heard.push(cluster);
        }
    }
    assert_eq!(first_heard, vec![0, 1, 2, 3]);
}

/// Person 0 talks with person 1 for the first forty rows and the last forty; in between, people
/// 2 and 3 talk for eighty. With windows of forty rows no window holds both of person 0's
/// stretches, nor a row of theirs next to the middle.
fn away_and_back() -> Vec<usize> {
    let mut people = Vec::new();
    for i in 0..40 {
        people.push(i / 4 % 2);
    }
    for i in 0..80 {
        people.push(2 + i / 4 % 2);
    }
    for i in 0..40 {
        people.push(i / 4 % 2);
    }
    people
}

#[test]
fn a_person_heard_at_both_ends_of_a_meeting_is_one_speaker() {
    let people = away_and_back();
    let (rows, observed) = meeting(&people);
    let verdicts = decide(&rows, &observed, windowed(40));
    assert_eq!(
        groups(&verdicts).len(),
        4,
        "four people, though two are heard in two stretches eighty rows apart"
    );
    // Rows 0 and 152 are person 0; rows 4 and 159 are person 1.
    assert_eq!(verdicts[0].cluster, verdicts[152].cluster);
    assert_eq!(verdicts[4].cluster, verdicts[159].cluster);
    assert_ne!(verdicts[0].cluster, verdicts[4].cluster);
    assert_eq!(
        groups(&verdicts),
        groups(&decide(&rows, &observed, Opts::default()))
    );
}

#[test]
fn two_people_heard_far_apart_stay_two_speakers() {
    // The same meeting, but the pair who talk at the end are two new people.
    let mut people = away_and_back();
    for person in &mut people[120..] {
        *person += 4;
    }
    let (rows, observed) = meeting(&people);
    let verdicts = decide(&rows, &observed, windowed(40));
    assert_eq!(groups(&verdicts).len(), 6);
    assert_ne!(verdicts[0].cluster, verdicts[152].cluster);
    assert_ne!(verdicts[4].cluster, verdicts[159].cluster);
}

#[test]
fn two_voices_too_unlike_to_be_one_person_are_not_tied_together() {
    // The person at the end sounds something like person 0: a plain cosine of 0.5, under the
    // 0.55 two groups must average to be one person. The tying pass keeps them apart, as one
    // pass over them all would.
    let people = away_and_back();
    let (rows, mut observed) = meeting(&people);
    for o in observed
        .iter_mut()
        .skip(120)
        .filter(|o| people[o.index] == 0)
    {
        let mut v = vec![0.0; 256];
        v[0] = 0.5;
        v[9] = (1.0f32 - 0.25).sqrt();
        o.embedding = v;
    }
    let verdicts = decide(&rows, &observed, windowed(40));
    assert_ne!(verdicts[0].cluster, verdicts[120].cluster);
    assert_eq!(
        groups(&verdicts),
        groups(&decide(&rows, &observed, Opts::default()))
    );
}

#[test]
fn rows_in_any_order_get_the_same_answer() {
    let people = away_and_back();
    let (rows, observed) = meeting(&people);
    let in_order = decide(&rows, &observed, windowed(40));
    // Reversed: row i of the shuffled meeting is row 159 - i of the original.
    let n = rows.len();
    let shuffled_rows: Vec<AttributionRow> = rows.iter().rev().cloned().collect();
    let shuffled_observed: Vec<Observed> = observed
        .iter()
        .map(|o| Observed {
            index: n - 1 - o.index,
            embedding: o.embedding.clone(),
            voiced: o.voiced,
        })
        .collect();
    let shuffled = decide(&shuffled_rows, &shuffled_observed, windowed(40));
    for (i, verdict) in in_order.iter().enumerate() {
        let other = &shuffled[n - 1 - i];
        assert_eq!(verdict.id, other.id);
        assert_eq!(verdict.cluster, other.cluster, "row {i}");
    }
}

#[test]
fn each_window_reads_its_own_rows_counts_and_the_readers_marks() {
    // A fifth voice speaks six rows late in the meeting, every one of them heard as two people
    // at once: a group made only of such rows is no speaker (LUM-0311), so they end with none.
    // The counts are by row index. Read at a window's own indices instead, they would dissolve
    // somebody else's group and leave this one standing.
    let mut people = four_people(150);
    for person in &mut people[110..116] {
        *person = 9;
    }
    let (rows, observed) = meeting(&people);
    let mut voices = vec![VoiceCounts { one: 100, two: 0 }; rows.len()];
    for counts in &mut voices[110..116] {
        *counts = VoiceCounts { one: 0, two: 100 };
    }
    let verdicts = attribute_meeting(
        &rows,
        no_library(),
        windowed(40),
        &observed,
        &[],
        &[],
        &voices,
        &[],
        &|| false,
    )
    .unwrap();
    for (row, verdict) in verdicts.iter().enumerate() {
        assert_eq!(
            verdict.cluster.is_none(),
            (110..116).contains(&row),
            "row {row}"
        );
    }
    assert_eq!(groups(&verdicts).len(), 4);
}

#[test]
fn a_separation_between_two_rows_holds_in_every_window_that_has_both() {
    // Rows 100 and 101 are the same voice, but the turn model heard a change of speaker between
    // them, in a stretch the two voices otherwise share. The pass keeps the two rows' groups
    // apart only where the rows also prefer different groups, so here the pair must simply
    // arrive at the right rows: decided in windows, the meeting matches one pass given the pair.
    let people = four_people(150);
    let (rows, observed) = meeting(&people);
    let separations = [(100usize, 101usize)];
    let with = |opts: Opts| {
        attribute_meeting(
            &rows,
            no_library(),
            opts,
            &observed,
            &separations,
            &[],
            &[],
            &[],
            &|| false,
        )
        .unwrap()
    };
    assert_eq!(groups(&with(windowed(40))), groups(&with(Opts::default())));
}

#[test]
fn a_readers_own_row_keeps_the_readers_label() {
    let people = away_and_back();
    let (mut rows, observed) = meeting(&people);
    rows[130].locked_speaker = Some("the-readers-speaker".into());
    let verdicts = decide(&rows, &observed, windowed(40));
    assert_eq!(verdicts[130].reason, Reason::Locked);
    assert_eq!(
        verdicts[130].speaker.as_deref(),
        Some("the-readers-speaker")
    );
    // Its voice still counts for the group it belongs to, and nobody else takes the label.
    assert_eq!(verdicts[130].cluster, verdicts[131].cluster);
    assert!(verdicts
        .iter()
        .enumerate()
        .all(|(row, v)| row == 130 || v.speaker.is_none()));
}

#[test]
fn an_enrolled_person_is_named_once_for_the_whole_meeting() {
    // Person 0 is enrolled. They talk at both ends of the meeting; every row of theirs carries
    // the name, and nobody else's does.
    let people = away_and_back();
    let (rows, observed) = meeting(&people);
    let library = vec![("profile-zero".to_string(), voice(0, 7))];
    let verdicts = attribute_meeting(
        &rows,
        LibraryEvidence {
            profiles: &library,
            negatives: &[],
        },
        windowed(40),
        &observed,
        &[],
        &[],
        &[],
        &[],
        &|| false,
    )
    .unwrap();
    for (row, verdict) in verdicts.iter().enumerate() {
        assert_eq!(
            verdict.speaker.as_deref(),
            (people[row] == 0).then_some("profile-zero"),
            "row {row}"
        );
    }
}

#[test]
fn stopping_part_way_returns_no_verdicts() {
    let people = four_people(150);
    let (rows, observed) = meeting(&people);
    let calls = std::cell::Cell::new(0usize);
    let result = attribute_meeting(
        &rows,
        no_library(),
        windowed(40),
        &observed,
        &[],
        &[],
        &[],
        &[],
        &|| {
            calls.set(calls.get() + 1);
            calls.get() > 400
        },
    );
    assert_eq!(result.unwrap_err(), "cancelled");
}

#[test]
fn the_window_is_the_most_rows_one_pass_takes() {
    let empty = no_library();
    // Whatever one pass admits takes one pass: with no library that is 724 rows, a few more
    // than a window.
    assert!(admit_attribution(724, empty).is_ok());
    assert_eq!(window_for(724, empty, Opts::default()), None);
    // One row more is not admitted: windows of the full size.
    assert!(admit_attribution(725, empty).is_err());
    assert_eq!(
        window_for(725, empty, Opts::default()),
        Some(MEETING_WINDOW_ROWS)
    );
    // A window under the shipped one makes a meeting with more rows than it long, which is
    // how these tests and the replay harness reach the windows on a short meeting.
    assert_eq!(window_for(41, empty, windowed(40)), Some(40));
    assert_eq!(window_for(40, empty, windowed(40)), None);
    assert!(admit_meeting(MAX_MEETING_ROWS, empty, Opts::default()).is_ok());
    // A library too large for a full window gets smaller ones, also for a meeting that is
    // itself no longer than a window.
    let many: Vec<LibraryProfile> = (0..200)
        .map(|i| (format!("profile-{i}"), voice(i % 60, i)))
        .collect();
    let large = LibraryEvidence {
        profiles: &many,
        negatives: &[],
    };
    assert!(admit_attribution(MEETING_WINDOW_ROWS, large).is_err());
    let window = window_for(MEETING_WINDOW_ROWS, large, Opts::default()).unwrap();
    assert!(window < MEETING_WINDOW_ROWS);
    assert!(admit_attribution(window, large).is_ok());
    // Past every bound, or with a library no pass can take, nothing is decided.
    assert_eq!(
        window_for(MAX_MEETING_ROWS + 1, empty, Opts::default()),
        None
    );
    assert_eq!(
        admit_meeting(MAX_MEETING_ROWS + 1, empty, Opts::default()).unwrap_err(),
        ATTRIBUTION_LIMIT
    );
    let far_too_many: Vec<LibraryProfile> = (0..9_000)
        .map(|i| (format!("profile-{i}"), voice(i % 60, i)))
        .collect();
    let refused = LibraryEvidence {
        profiles: &far_too_many,
        negatives: &[],
    };
    assert_eq!(window_for(2_000, refused, Opts::default()), None);
    assert_eq!(
        admit_meeting(2_000, refused, Opts::default()).unwrap_err(),
        ATTRIBUTION_LIMIT
    );
}

#[test]
fn more_speakers_than_the_tying_pass_takes_keep_their_windows_answer() {
    // Forty people, each heard in one stretch of the meeting; a tying pass of twenty rows takes
    // ten of them, two rows each. They are still forty speakers, in the order heard.
    let people: Vec<usize> = (0..400).map(|i| i / 10).collect();
    let (rows, observed) = meeting(&people);
    let verdicts = decide(&rows, &observed, windowed(20));
    assert_eq!(groups(&verdicts).len(), 40);
    for (row, verdict) in verdicts.iter().enumerate() {
        assert_eq!(verdict.cluster, Some(people[row]), "row {row}");
    }
}

#[test]
fn short_of_room_the_tying_pass_takes_the_speakers_holding_most() {
    // One person talks for thirty lines at each end of the meeting, and twelve people talk for
    // ten lines each in between: fourteen speakers, and a tying pass with room for ten. The
    // two that hold most are the first person's two halves, so they are in it and are tied.
    let mut people = vec![0; 30];
    people.extend((0..120).map(|i| 1 + i / 10));
    people.extend([0; 30]);
    let (rows, observed) = meeting(&people);
    let verdicts = decide(&rows, &observed, windowed(20));
    assert_eq!(groups(&verdicts).len(), 13);
    assert_eq!(verdicts[0].cluster, verdicts[179].cluster);
}

#[test]
fn a_speaker_the_tying_pass_leaves_out_keeps_the_name_its_windows_gave() {
    // The same forty people. The last is enrolled, and no row of theirs is in the tying pass,
    // so their name is the one their own windows gave them. Six of their ten lines carry a
    // reader's label instead: that label stays on those lines and names no other line.
    let people: Vec<usize> = (0..400).map(|i| i / 10).collect();
    let (mut rows, observed) = meeting(&people);
    for row in &mut rows[392..398] {
        row.locked_speaker = Some("the-readers-speaker".into());
    }
    let library = vec![("profile-last".to_string(), voice(39, 7))];
    let verdicts = decide_with(&rows, &observed, &[], &library, windowed(20));
    for (row, verdict) in verdicts.iter().enumerate() {
        let expected = match row {
            392..=397 => Some("the-readers-speaker"),
            390..=399 => Some("profile-last"),
            _ => None,
        };
        assert_eq!(verdict.speaker.as_deref(), expected, "row {row}");
    }
}

#[test]
fn the_tying_pass_never_takes_more_rows_than_a_window() {
    for window in [16, 20, 40, 41, 320, 700] {
        for speakers in [1, 2, 3, 7, 10, 29, 30, 100, 400, 5_000] {
            let (taken, each) = tying_shares(speakers, window);
            assert!(
                taken * each <= window,
                "{speakers} speakers, window {window}"
            );
            assert!(taken <= speakers);
            assert!((2..=24).contains(&each));
        }
    }
    // Room for every speaker at a full share.
    assert_eq!(tying_shares(6, 700), (6, 24));
    // Thirty speakers in 700 rows: 23 rows each.
    assert_eq!(tying_shares(30, 700), (30, 23));
    // More speakers than half a window: the rest are left out.
    assert_eq!(tying_shares(400, 20), (10, 2));
    assert_eq!(tying_shares(0, 700), (0, 0));
}

#[test]
fn the_rows_that_stand_for_a_speaker_are_its_longest_clean_ones() {
    let row = |row: usize, voiced: usize, two_voices: bool| StandIn {
        row,
        voiced,
        founds: voiced >= 32_000,
        two_voices,
        readers_own: false,
        position: row,
    };
    let mut candidates = vec![
        row(0, 20_000, false), // too short to found a speaker
        row(1, 40_000, true),  // two people at once
        row(2, 48_000, false),
        row(3, 90_000, true), // the longest, but two people at once
        row(4, 64_000, false),
        row(5, 48_000, false), // as long as row 2, later
    ];
    // Founding rows first; among them one voice before two; then the longest; then the earliest.
    assert_eq!(stand_ins(candidates.clone(), 6), vec![4, 2, 5, 3, 1, 0]);
    assert_eq!(stand_ins(candidates.clone(), 2), vec![4, 2]);
    // A reader's own row stands for nobody, however long.
    candidates[4].readers_own = true;
    assert_eq!(stand_ins(candidates, 2), vec![2, 5]);
}

#[test]
fn the_windows_are_half_a_window_apart_and_each_owns_its_middle() {
    let stretch = |first: usize, owned: std::ops::Range<usize>| Stretch { first, owned };
    assert_eq!(
        plan(100, 40),
        vec![
            stretch(0, 0..30),
            stretch(20, 30..50),
            stretch(40, 50..70),
            stretch(60, 70..100),
        ]
    );
    // The last window ends with the meeting, wherever that leaves its start.
    assert_eq!(
        plan(95, 40),
        vec![
            stretch(0, 0..30),
            stretch(20, 30..50),
            stretch(40, 50..67),
            stretch(55, 67..95),
        ]
    );
    assert_eq!(plan(41, 40), vec![stretch(0, 0..20), stretch(1, 20..41)]);
    // Every position is decided once, by a window that holds it.
    for rows in 3..200 {
        for window in 2..rows {
            let mut next = 0;
            for s in plan(rows, window) {
                assert_eq!(s.owned.start, next, "{rows} rows, window {window}");
                assert!(s.owned.start >= s.first && s.owned.end <= s.first + window);
                assert!(s.first + window <= rows);
                next = s.owned.end;
            }
            assert_eq!(next, rows);
        }
    }
}

#[test]
fn groups_and_speakers_pair_one_to_one_heaviest_first() {
    let shared: BTreeMap<(usize, usize), i64> = [
        ((0, 7), 10), // group 0 shares most with speaker 7
        ((0, 8), 3),
        ((1, 7), 6), // group 1 would take speaker 7 too, but group 0 shares more with it
        ((1, 8), 5),
        ((2, 7), 1), // group 2 shares only with a speaker already taken
    ]
    .into_iter()
    .collect();
    assert_eq!(pair_up(&shared, 4), vec![Some(7), Some(8), None, None]);
}

#[test]
fn a_tie_needs_most_of_what_stands_for_a_speaker() {
    // Three groups in the tying pass; each went to the speaker of the same number. A row is
    // its speaker, the group the pass gave it, and its length.
    let standing = Standing::of(
        [
            (0, Some(0), 100),
            (1, Some(1), 20),
            (1, Some(0), 80), // speaker 1: 80 of 100 sit with speaker 0
            (2, Some(2), 21),
            (2, Some(0), 79), // speaker 2: 79 of 100, not enough
            (3, Some(0), 10), // speaker 3: one row of three sits with speaker 0,
            (3, None, 10),    // and the pass gave the other two no group
            (3, None, 10),
            (4, Some(2), 60), // speaker 4: every row sits with speaker 2
        ],
        5,
    );
    assert_eq!(
        standing.ties(&[Some(0), Some(1), Some(2)], &|_| true),
        vec![(1, 0), (4, 2)],
        "the heaviest first; rows the pass gave no group count against a tie"
    );
    // A speaker's home is the group holding most of what stands for them; speakers 2 and 3
    // are spread too thin to have one.
    assert_eq!(
        standing.homes().into_keys().collect::<Vec<_>>(),
        vec![(0, 0), (0, 1), (2, 4)]
    );
}

/// Two people whose voices are alike (plain cosine `alike`) taking turns line by line, with a
/// change of speaker heard between every two neighbouring lines. The first person's longer
/// lines are in the first half of the meeting and the second person's in the second half, so
/// the lines that stand for each in the tying pass sit far apart, with no heard change between
/// them. Returns the rows, what was heard in them, and the changes.
fn lookalikes(alike: f32) -> (Vec<AttributionRow>, Vec<Observed>, Vec<(usize, usize)>) {
    lookalikes_with(alike, 3_900)
}

/// The same, with the second person's longer lines `second_long` ms long (the first person's
/// are 3,900): whichever of the two stands heavier in a group of the tying pass holds it.
fn lookalikes_with(
    alike: f32,
    second_long: i64,
) -> (Vec<AttributionRow>, Vec<Observed>, Vec<(usize, usize)>) {
    let n = 160;
    let a = unit(&[(0, 1.0)]);
    let b = unit(&[(0, alike), (1, (1.0 - alike * alike).sqrt())]);
    let mut state = 0x0303_u64;
    let (mut rows, mut observed) = (Vec::new(), Vec::new());
    for i in 0..n {
        let person = i % 2;
        let len: i64 = match (person, i < n / 2) {
            (0, true) => 3_900,
            (1, false) => second_long,
            _ => 3_000,
        };
        let start = i as i64 * 4_000;
        rows.push(AttributionRow {
            id: format!("r{i}"),
            start_ms: start,
            end_ms: start + len,
            locked_speaker: None,
        });
        observed.push(Observed {
            index: i,
            embedding: noisy(if person == 0 { &a } else { &b }, &mut state, 0.02),
            voiced: (len * 16) as usize,
        });
    }
    (rows, observed, (0..n - 1).map(|i| (i, i + 1)).collect())
}

#[test]
fn two_voices_alike_that_every_window_keeps_apart_are_not_tied_together() {
    // What keeps two look-alike voices apart is the change of speaker heard between
    // neighbouring lines (LUM-0303). The tying pass holds a sample of each speaker's lines and
    // rarely two that touch, so by its own lights the two are one person. Every window held
    // them side by side as two, and that stands.
    let (rows, observed, separations) = lookalikes(0.75);
    let one_pass = decide_with(&rows, &observed, &separations, &[], Opts::default());
    assert_eq!(groups(&one_pass).len(), 2);
    assert_ne!(one_pass[0].cluster, one_pass[1].cluster);
    let in_windows = decide_with(&rows, &observed, &separations, &[], windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    // Without the heard changes they are one group either way, so the changes reached every
    // window, each at its own rows.
    let unheard = decide_with(&rows, &observed, &[], &[], windowed(40));
    assert_eq!(groups(&unheard).len(), 1);
}

/// A person whose voice wavers for their first twenty lines (two turns of voice that are each
/// like their settled voice, plain cosine 0.8, and unlike each other, 0.46), then eighty lines
/// of two other people, then the person again in their settled voice with a third. The window
/// that holds the wavering lines has no settled line to bridge them, so it hears two people.
/// Returns the rows and what was heard in them; lines 0 and 2 are the two wavering voices and
/// line 104 the settled one.
fn a_voice_that_wavers_then_settles() -> (Vec<AttributionRow>, Vec<Observed>) {
    let settled = unit(&[(0, 1.0)]);
    let wavering = [
        unit(&[(0, 0.8), (1, 0.6)]),
        unit(&[(0, 0.8), (1, -0.3), (2, 0.27f32.sqrt())]),
    ];
    let lines: Vec<(Vec<f32>, i64)> = (0..140)
        .map(|i| {
            let voice = match i {
                0..=19 => wavering[i / 2 % 2].clone(),
                20..=99 => voice(10 + i / 4 % 2, i),
                _ if i / 4 % 2 == 0 => settled.clone(),
                _ => voice(12, i),
            };
            (voice, 3_000)
        })
        .collect();
    meeting_of(&lines)
}

#[test]
fn a_person_one_window_heard_as_two_is_one_speaker_when_the_meeting_says_so() {
    // A pass leans towards splitting, and a window sees less than the meeting. Nothing between
    // the two halves' lines keeps them apart (no overlap, no change of speaker heard), so the
    // tying pass, which holds the settled voice beside both, makes them one speaker, as one
    // pass over the meeting does.
    let (rows, observed) = a_voice_that_wavers_then_settles();
    let one_pass = decide(&rows, &observed, Opts::default());
    assert_eq!(one_pass[0].cluster, one_pass[2].cluster);
    assert_eq!(one_pass[0].cluster, one_pass[104].cluster);
    // The first forty lines alone: two people.
    let (start_rows, start_observed) = (&rows[..40], &observed[..40]);
    let alone = decide(start_rows, start_observed, Opts::default());
    assert_ne!(alone[0].cluster, alone[2].cluster);

    let in_windows = decide(&rows, &observed, windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
}

#[test]
fn a_change_of_speaker_heard_between_two_halves_keeps_them_apart_unless_outvoted() {
    // The same meeting. One change of speaker heard between a line of each wavering voice
    // (lines 17 and 18, neither of which stands in the tying pass) keeps the two apart, as it
    // keeps two groups apart inside one pass (LUM-0303). When more pairs of their lines were
    // heard as one speaker than as two, the change does not count (LUM-0320) and they are one
    // speaker again. A pair of lines counts once however often it was heard.
    let (rows, observed) = a_voice_that_wavers_then_settles();
    let decided = |changes: &[(usize, usize)], agreements: &[(usize, usize)]| {
        attribute_meeting(
            &rows,
            no_library(),
            windowed(40),
            &observed,
            changes,
            agreements,
            &[],
            &[],
            &|| false,
        )
        .unwrap()
    };
    let apart = decided(&[(17, 18)], &[]);
    assert_ne!(apart[0].cluster, apart[2].cluster);
    // The tying pass is told the two are kept apart, so it holds them in two groups, and the
    // settled voice joins one of them, as in one pass over the meeting.
    assert!(apart[104].cluster == apart[0].cluster || apart[104].cluster == apart[2].cluster);
    let one_pass = attribute_meeting(
        &rows,
        no_library(),
        Opts::default(),
        &observed,
        &[(17, 18)],
        &[],
        &[],
        &[],
        &|| false,
    )
    .unwrap();
    assert_eq!(groups(&apart), groups(&one_pass));
    let as_often = decided(&[(17, 18)], &[(13, 14)]);
    assert_ne!(as_often[0].cluster, as_often[2].cluster);
    // Two changes and two same-speaker readings, the readings between lines that stand in the
    // tying pass (1 and 2, 5 and 6) and the changes between lines that do not. Still apart:
    // what the meeting decided is not outvoted again by the sample.
    let sampled = decided(&[(17, 18), (13, 14)], &[(1, 2), (5, 6)]);
    assert_ne!(sampled[0].cluster, sampled[2].cluster);
    assert!(
        sampled[104].cluster == sampled[0].cluster || sampled[104].cluster == sampled[2].cluster
    );
    for changes in [vec![(17, 18)], vec![(17, 18), (18, 17), (17, 18)]] {
        let outvoted = decided(&changes, &[(13, 14), (5, 6)]);
        assert_eq!(outvoted[0].cluster, outvoted[2].cluster);
        assert_eq!(outvoted[0].cluster, outvoted[104].cluster);
    }
}

#[test]
fn what_keeps_two_speakers_apart_is_heard_between_their_lines_or_refused() {
    // Five lines of five speakers.
    let speaker_of: Vec<Option<usize>> = (0..5).map(Some).collect();
    let nothing: Vec<Vec<usize>> = vec![Vec::new(); 5];
    let pairs = |apart: &super::long_meeting::Apart| -> Vec<(usize, usize)> {
        (0..5)
            .flat_map(|a| (a + 1..5).map(move |b| (a, b)))
            .filter(|&(a, b)| apart.holds(a, b))
            .collect()
    };
    // Nothing heard, nothing refused: nobody is kept apart.
    let apart = kept_apart(Opts::default(), &[], &[], &speaker_of, &nothing);
    assert_eq!(pairs(&apart), vec![]);
    // A change of speaker heard between two lines.
    let apart = kept_apart(Opts::default(), &[(3, 2)], &[], &speaker_of, &nothing);
    assert_eq!(pairs(&apart), vec![(2, 3)]);
    // A line that refused another speaker's group in its own window.
    let mut refused = nothing.clone();
    refused[4] = vec![2];
    let apart = kept_apart(Opts::default(), &[], &[], &speaker_of, &refused);
    assert_eq!(pairs(&apart), vec![(2, 4)]);
    // A line with no speaker keeps nobody apart.
    let mut unowned = speaker_of.clone();
    unowned[1] = None;
    let apart = kept_apart(Opts::default(), &[(1, 2)], &[], &unowned, &nothing);
    assert_eq!(pairs(&apart), vec![]);
}

#[test]
fn a_change_of_speaker_heard_between_two_lines_holds_at_those_lines_only() {
    // The same two look-alikes, but the changes of speaker were heard only in the first half
    // of the meeting. There the two are kept apart. A window in the second half holds none of
    // the heard changes, so there they are one group: a change heard at lines 60 and 61 says
    // nothing about lines 130 and 131, wherever those sit in their own window.
    let (rows, observed, mut separations) = lookalikes(0.75);
    separations.retain(|&(a, _)| a < 80);
    let in_windows = decide_with(&rows, &observed, &separations, &[], windowed(40));
    assert_ne!(in_windows[10].cluster, in_windows[11].cluster);
    assert_eq!(in_windows[10].cluster, in_windows[12].cluster);
    assert!(in_windows[130].cluster.is_some());
    assert_eq!(in_windows[130].cluster, in_windows[131].cluster);
}

#[test]
fn a_look_alike_never_takes_an_enrolled_persons_name_through_the_tying_pass() {
    // The first person is enrolled. On a sample the tying pass takes the two for one group,
    // which fits the enrolled profile. Every window held them apart and refused the second
    // person the name, and that stands whichever of the two stands heavier in that group:
    // the tying pass could not tell them apart, so it names neither.
    let library = vec![("profile-a".to_string(), unit(&[(0, 1.0)]))];
    for second_long in [3_900, 3_950, 3_850] {
        let (rows, observed, separations) = lookalikes_with(0.58, second_long);
        let one_pass = decide_with(&rows, &observed, &separations, &library, Opts::default());
        let in_windows = decide_with(&rows, &observed, &separations, &library, windowed(40));
        assert_eq!(groups(&in_windows), groups(&one_pass));
        for (row, verdict) in in_windows.iter().enumerate() {
            let expected = (row % 2 == 0).then_some("profile-a");
            assert_eq!(verdict.speaker.as_deref(), expected, "row {row}");
            assert_eq!(
                verdict.rejected_profile_ids, one_pass[row].rejected_profile_ids,
                "row {row}, second person's long lines {second_long} ms"
            );
        }
        assert_eq!(
            in_windows[1].rejected_profile_ids,
            vec!["profile-a".to_string()]
        );
    }
}

#[test]
fn a_look_alike_back_after_a_silence_joins_the_right_one_of_two_kept_apart() {
    // Two look-alikes talk to each other for eighty lines, a change of speaker heard between
    // every two neighbours. A third person talks for forty. Then the second look-alike talks
    // alone for forty. The lines that stand for the two in the tying pass do not touch, so on
    // its own it would take all three stretches for one group and tie the late one to
    // whichever of the two stood heavier. Told that the meeting keeps the two apart, it holds
    // them in two groups and the late stretch goes to the voice it is: the second, as in one
    // pass over the meeting.
    let a = unit(&[(0, 1.0)]);
    let b = unit(&[(0, 0.75), (1, (1.0f32 - 0.75 * 0.75).sqrt())]);
    let mut state = 0x0303_u64;
    for late_long in [3_000, 3_950] {
        // The first look-alike's longer lines are in the first forty, the second's in the next
        // forty.
        let lines: Vec<(Vec<f32>, i64)> = (0..160)
            .map(|i| match (i, i % 2) {
                (0..=39, 0) | (40..=79, 1) => {
                    let voice = if i % 2 == 0 { &a } else { &b };
                    (noisy(voice, &mut state, 0.02), 3_900)
                }
                (0..=79, 0) => (noisy(&a, &mut state, 0.02), 3_000),
                (0..=79, _) => (noisy(&b, &mut state, 0.02), 3_000),
                (80..=119, _) => (voice(20, i), 3_000),
                _ => (noisy(&b, &mut state, 0.02), late_long),
            })
            .collect();
        let (rows, observed) = meeting_of(&lines);
        let separations: Vec<(usize, usize)> = (0..79).map(|i| (i, i + 1)).collect();
        let one_pass = decide_with(&rows, &observed, &separations, &[], Opts::default());
        assert_eq!(one_pass[1].cluster, one_pass[140].cluster);
        assert_ne!(one_pass[0].cluster, one_pass[1].cluster);
        let in_windows = decide_with(&rows, &observed, &separations, &[], windowed(40));
        assert_eq!(
            groups(&in_windows),
            groups(&one_pass),
            "late lines {late_long} ms"
        );
    }
}

#[test]
fn a_few_stray_lines_in_a_group_give_a_speaker_no_claim_on_it() {
    // Speaker 0 stands 85 in group 1 and 15 in group 0; speaker 1 stands 100 in group 1;
    // speaker 2 stands 6, all in group 0. Group 1 goes to speaker 1 and speaker 0 is tied into
    // it. Group 0 is speaker 2's alone: speaker 0's stray 15 do not make it theirs, so
    // speaker 2 is not carried along into speaker 1.
    let standing = Standing::of(
        [
            (0, Some(1), 85),
            (0, Some(0), 15),
            (1, Some(1), 100),
            (2, Some(0), 6),
        ],
        3,
    );
    let nobody = kept_apart(Opts::default(), &[], &[], &[], &[]);
    let (holders, homes) = standing.holders(2, &nobody, &|_| true);
    assert_eq!(holders, vec![Some(2), Some(1)]);
    assert_eq!(
        homes.into_keys().collect::<Vec<_>>(),
        vec![(0, 2), (1, 0), (1, 1)]
    );
    assert_eq!(standing.ties(&holders, &|_| true), vec![(0, 1)]);
}

#[test]
fn a_group_home_to_two_speakers_kept_apart_decides_nothing() {
    // Homes by (group, speaker). Group 0 is home to speakers 0, 1 and 2; group 1 to speakers
    // 3 and 4; group 2 to speaker 5 alone.
    let homes: BTreeMap<(usize, usize), i64> = [
        ((0, 0), 90),
        ((0, 1), 80),
        ((0, 2), 30),
        ((1, 3), 70),
        ((1, 4), 20),
        ((2, 5), 50),
    ]
    .into_iter()
    .collect();
    let keys = |homes: BTreeMap<(usize, usize), i64>| homes.into_keys().collect::<Vec<_>>();
    // Nobody kept apart: every home stands.
    let nobody = kept_apart(Opts::default(), &[], &[], &[], &[]);
    assert_eq!(keys(decided(homes.clone(), &nobody, &|_| true)).len(), 6);
    // Speakers 1 and 2 are kept apart (a change heard between line 1 and line 2): the whole
    // of group 0 is left out, speaker 0 with it, since the pass could not say which of the two
    // it is. Speakers kept apart from somebody in another group change nothing.
    let speaker_of: Vec<Option<usize>> = (0..6).map(Some).collect();
    let no_refusals = vec![Vec::new(); 6];
    let apart = kept_apart(
        Opts::default(),
        &[(1, 2), (3, 5)],
        &[],
        &speaker_of,
        &no_refusals,
    );
    assert_eq!(
        keys(decided(homes.clone(), &apart, &|_| true)),
        vec![(1, 3), (1, 4), (2, 5)]
    );
    // When speaker 2 holds too little of the meeting to be a speaker at all it is a leftover,
    // not a second person, and the group stands.
    assert_eq!(
        keys(decided(homes, &apart, &|speaker| speaker != 2)).len(),
        6
    );
}

/// Two hundred lines: the first person and a second take turns for eighty, the second and a
/// third for fifty, the first and the third for seventy. Lines 47 and 61 are in a voice much
/// like the first person's (plain cosine 0.8), with a change of speaker heard on both sides of
/// each; line 61 is `last_odd` ms long. The first person's lines of the last seventy are in
/// the voice `late`. Decided in windows of forty.
fn a_person_heard_twice_with_two_odd_lines_beside_them(
    last_odd: i64,
    late: &[(usize, f32)],
) -> Vec<RowVerdict> {
    let first = unit(&[(0, 1.0)]);
    let late = unit(late);
    let odd = unit(&[(0, 0.8), (30, 0.6)]);
    let mut state = 0x0303_u64;
    let lines: Vec<(Vec<f32>, i64)> = (0..200usize)
        .map(|i| {
            let person = match i {
                0..=79 => [0, 1][i % 2],
                80..=129 => [1, 2][i % 2],
                _ => [0, 2][i % 2],
            };
            match (i, person) {
                (47, _) => (noisy(&odd, &mut state, 0.02), 3_000),
                (61, _) => (noisy(&odd, &mut state, 0.02), last_odd),
                (130.., 0) => (noisy(&late, &mut state, 0.02), 3_900),
                (_, 0) => (noisy(&first, &mut state, 0.02), 3_900),
                _ => (voice(10 + person, i), 3_000),
            }
        })
        .collect();
    let (rows, observed) = meeting_of(&lines);
    let changes = [(46, 47), (47, 48), (60, 61), (61, 62)];
    decide_with(&rows, &observed, &changes, &[], windowed(40))
}

#[test]
fn a_leftover_kept_apart_from_a_person_does_not_stop_their_pieces_being_joined() {
    // The window that owns line 61 holds both odd lines and hears them as a group of their
    // own. The window before held only line 47 and took it for the first person, and a
    // speaker goes on to one group of the next window, so line 61 is left a new speaker of one
    // line, kept apart from the first person by the change heard beside it. The tying pass
    // holds that one line and puts it in a group with the first person's lines, early and
    // late.
    //
    // The meeting's lines cover about eleven minutes, so a speaker needs 20 s of them
    // (LUM-0318). Nineteen are a leftover: the group stands, the first person's two pieces are
    // one speaker, and the leftover is not joined to somebody it is kept apart from.
    let same_voice = [(0, 1.0)];
    let leftover = a_person_heard_twice_with_two_odd_lines_beside_them(19_000, &same_voice);
    assert_eq!(leftover[0].cluster, leftover[198].cluster);
    assert_ne!(leftover[61].cluster, leftover[0].cluster);
    assert_eq!(groups(&leftover).len(), 4);
    // Twenty-one seconds are a speaker, kept apart from the first person and in one group
    // with both their pieces. The tying pass could not say whose the late piece is, so the
    // group decides nothing and the pieces stay two speakers.
    let speaker = a_person_heard_twice_with_two_odd_lines_beside_them(21_000, &same_voice);
    assert_ne!(speaker[0].cluster, speaker[198].cluster);
    assert_ne!(speaker[61].cluster, speaker[0].cluster);
    assert_ne!(speaker[61].cluster, speaker[198].cluster);
    assert_eq!(groups(&speaker).len(), 5);
}

#[test]
fn a_leftover_is_told_apart_too_so_a_look_alike_keeps_their_later_speech() {
    // The late lines are in the odd lines' own voice (plain cosine 1.0 to them, 0.8 to the
    // first person): somebody who said two lines early and talks at length later. Line 61 is
    // kept apart from the first person by the change heard beside it. Whether that line is a
    // leftover (19 s, under the 20 s floor) or a speaker (21 s), the tying pass is told to
    // keep it from the first person, so the late lines go with it and are not joined to the
    // first person. One pass over the whole meeting decides the same.
    let odd_voice = [(0, 0.8), (30, 0.6)];
    for last_odd in [19_000, 21_000] {
        let lines = a_person_heard_twice_with_two_odd_lines_beside_them(last_odd, &odd_voice);
        assert_ne!(lines[0].cluster, lines[198].cluster, "{last_odd} ms");
        assert_eq!(lines[61].cluster, lines[198].cluster, "{last_odd} ms");
    }
    // The price (LUM-0334). Nothing here can tell that case from the first person's own late
    // lines being a little nearer a sliver split off them (plain cosine 0.98 to the odd
    // lines, 0.9 to the early ones): those go with the leftover too, and the person stays two
    // speakers.
    let drifted = [(0, 0.9), (30, 0.44)];
    let split = a_person_heard_twice_with_two_odd_lines_beside_them(19_000, &drifted);
    assert_ne!(split[0].cluster, split[198].cluster);
    assert_eq!(split[61].cluster, split[198].cluster);
}

#[test]
fn a_speaker_is_one_that_holds_the_speaker_floor_of_the_whole_meeting() {
    // Two hundred lines of three seconds cover ten minutes: the floor is 3% of that, 18 s.
    // Six lines hold it, five do not, wherever in the meeting they are.
    let (rows, _) = meeting(&[0; 200]);
    let members = vec![
        (0..189).collect::<Vec<usize>>(),
        vec![189, 190, 191, 192, 193],
        vec![194, 195, 196, 197, 198, 199],
        Vec::new(),
    ];
    assert_eq!(
        holds_the_floor(&rows, &members),
        vec![true, false, true, false]
    );
    // In a meeting of an hour the floor is its most, 20 s: six lines no longer hold it, seven do.
    let (rows, _) = meeting(&[0; 1200]);
    let members = vec![(0..6).collect::<Vec<usize>>(), (6..13).collect()];
    assert_eq!(holds_the_floor(&rows, &members), vec![false, true]);
}

#[test]
fn a_tie_never_joins_two_speakers_kept_apart_whoever_is_joined_already() {
    // Four speakers at home in one group that goes to speaker 0. Speaker 3 is kept apart from
    // speaker 1 (a change heard between their lines). Speaker 1 is joined first, so speaker 3
    // stays out though nothing keeps it apart from speaker 0 itself. Speaker 2 is joined.
    let speaker_of: Vec<Option<usize>> = (0..4).map(Some).collect();
    let apart = kept_apart(
        Opts::default(),
        &[(1, 3)],
        &[],
        &speaker_of,
        &vec![Vec::new(); 4],
    );
    let ties = [(1, 0), (3, 0), (2, 0)];
    let under = |decisions: [&[&'static str]; 4]| -> Vec<BTreeSet<&'static str>> {
        decisions
            .iter()
            .map(|held| held.iter().copied().collect())
            .collect()
    };
    let no_reader = under([&[], &[], &[], &[]]);
    assert_eq!(join(4, &ties, &apart, &no_reader), vec![0, 0, 0, 3]);
    let nobody = kept_apart(Opts::default(), &[], &[], &[], &[]);
    assert_eq!(join(4, &ties, &nobody, &no_reader), vec![0, 0, 0, 0]);
    // Two speakers under different decisions of the reader are the reader's to join: speaker
    // 2 holds a line the reader gave to "b", speaker 0 one of the speaker the reader named "a".
    assert_eq!(
        join(4, &ties, &nobody, &under([&["a"], &[], &["b"], &[]])),
        vec![0, 0, 2, 0]
    );
    // Under the same decision they are one speaker the reader named, heard twice.
    assert_eq!(
        join(4, &ties, &nobody, &under([&["a"], &[], &["a"], &[]])),
        vec![0, 0, 0, 0]
    );
    // What is already joined counts: speaker 1 brings "b" to speaker 0, so speaker 2 under
    // "a" stays out, and speaker 3 under "b" comes in.
    assert_eq!(
        join(
            4,
            &[(1, 0), (2, 0), (3, 0)],
            &nobody,
            &under([&[], &["b"], &["a"], &["b"]])
        ),
        vec![0, 0, 2, 0]
    );
    // A speaker under two decisions at once (they hold exactly as much of it) is tied to
    // neither: sharing one of the two is not enough.
    assert_eq!(
        join(4, &ties, &nobody, &under([&["a", "b"], &[], &["a"], &[]])),
        vec![0, 0, 2, 0]
    );
}

#[test]
fn a_speaker_sits_under_the_decision_that_holds_most_of_its_line_time() {
    let of = |rows: &[(Option<&'static str>, i64)]| -> Vec<&'static str> {
        decision_of(rows.iter().copied()).into_iter().collect()
    };
    // No row under a decision.
    assert!(of(&[(None, 5_000), (None, 3_000)]).is_empty());
    // One stray line under another name does not count beside the speaker's own.
    assert_eq!(
        of(&[
            (Some("a"), 3_000),
            (Some("b"), 1_000),
            (Some("a"), 3_000),
            (None, 9_000)
        ]),
        vec!["a"]
    );
    // By time, not by lines: two short lines under "a" hold less than one long one under "b".
    assert_eq!(
        of(&[(Some("a"), 1_000), (Some("a"), 1_000), (Some("b"), 3_000)]),
        vec!["b"]
    );
    // Exactly as much under each: both.
    assert_eq!(
        of(&[(Some("b"), 2_000), (Some("a"), 2_000)]),
        vec!["a", "b"]
    );
    // A line the reader marked as nobody counts for none, however long.
    assert_eq!(of(&[(Some(""), 50_000), (Some("a"), 1_000)]), vec!["a"]);
    assert!(of(&[(Some(""), 50_000)]).is_empty());
}

#[test]
fn a_group_is_refused_a_name_only_when_every_line_of_it_is() {
    let verdict = |cluster: Option<usize>, rejected: &[&str]| RowVerdict {
        id: String::new(),
        cluster,
        speaker: None,
        score: 0.0,
        reason: Reason::NoVoicedAudio,
        rejected_profile_ids: rejected.iter().map(|id| (*id).to_string()).collect(),
        refused_clusters: Vec::new(),
    };
    let verdicts = [
        verdict(Some(0), &["a", "b"]),
        verdict(Some(0), &["a"]),
        verdict(Some(1), &["b"]),
        verdict(None, &["c"]),
        verdict(Some(2), &[]),
        verdict(Some(2), &["a"]),
    ];
    let names =
        |ids: &[&str]| -> BTreeSet<String> { ids.iter().map(|id| (*id).to_string()).collect() };
    assert_eq!(
        refused_by_group(&verdicts, 4),
        vec![names(&["a"]), names(&["b"]), names(&[]), names(&[])]
    );
}

#[test]
fn an_undecided_group_names_nobody_and_refuses_nobody_a_name() {
    // Speakers 0 and 1 are at home in group 0. Speaker 2 stands 85 in group 1 and 15 in group
    // 0. Group 0 is named "p" and refused as "q"; group 1 is named "r" and refused as "s".
    let standing = Standing::of(
        [
            (0, Some(0), 100),
            (1, Some(0), 60),
            (2, Some(1), 85),
            (2, Some(0), 15),
        ],
        3,
    );
    let names = [Some("p".to_string()), Some("r".to_string())];
    let refused: Vec<BTreeSet<String>> = ["q", "s"]
        .iter()
        .map(|id| [(*id).to_string()].into_iter().collect())
        .collect();
    let one = |id: &str| -> BTreeSet<String> { [id.to_string()].into_iter().collect() };
    // Nobody kept apart: group 0 goes to speaker 0 with its name, speaker 1 is tied into it,
    // and both are refused what the group is refused. Speaker 2's stray 15 in group 0 bring it
    // neither that name nor that refusal.
    let nobody = kept_apart(Opts::default(), &[], &[], &[], &[]);
    let tied = standing.tied(&names, &refused, &nobody, &|_| true);
    assert_eq!(
        tied.name,
        vec![
            Some(Some("p".to_string())),
            None,
            Some(Some("r".to_string()))
        ]
    );
    assert_eq!(tied.refused, vec![one("q"), one("q"), one("s")]);
    assert_eq!(tied.ties, vec![(1, 0)]);
    // Speakers 0 and 1 kept apart, both speakers: group 0 decides nothing. Neither is named
    // by it or refused by it, and nobody is tied.
    let speaker_of: Vec<Option<usize>> = (0..3).map(Some).collect();
    let apart = kept_apart(
        Opts::default(),
        &[(0, 1)],
        &[],
        &speaker_of,
        &vec![Vec::new(); 3],
    );
    let tied = standing.tied(&names, &refused, &apart, &|_| true);
    assert_eq!(tied.name, vec![None, None, Some(Some("r".to_string()))]);
    assert_eq!(
        tied.refused,
        vec![BTreeSet::new(), BTreeSet::new(), one("s")]
    );
    assert!(tied.ties.is_empty());
}

#[test]
fn a_leftover_never_takes_the_place_of_a_real_piece() {
    // Three speakers at home in one group: two pieces of one person that hold the floor, and
    // a leftover that does not but whose few lines stand heavier than a piece's.
    let is_speaker = |speaker: usize| speaker != 2;
    let speaker_of: Vec<Option<usize>> = (0..3).map(Some).collect();
    let kept = |a: usize, b: usize| {
        kept_apart(
            Opts::default(),
            &[(a, b)],
            &[],
            &speaker_of,
            &vec![Vec::new(); 3],
        )
    };
    let no_reader = vec![BTreeSet::new(); 3];
    let group = [None];
    let nothing = [BTreeSet::new()];
    // The pieces stand 30 and 12, the leftover 19, kept apart from the second piece. The
    // piece is tied first, and the leftover stays out.
    let standing = Standing::of([(0, Some(0), 30), (1, Some(0), 12), (2, Some(0), 19)], 3);
    let apart = kept(1, 2);
    let tied = standing.tied(&group, &nothing, &apart, &is_speaker);
    assert_eq!(tied.ties, vec![(1, 0), (2, 0)]);
    assert_eq!(join(3, &tied.ties, &apart, &no_reader), vec![0, 0, 2]);
    // The pieces stand 16 and 12, the leftover 19, kept apart from the first piece. The group
    // goes to the first piece, not to the leftover.
    let standing = Standing::of([(0, Some(0), 16), (1, Some(0), 12), (2, Some(0), 19)], 3);
    let apart = kept(0, 2);
    let tied = standing.tied(&group, &nothing, &apart, &is_speaker);
    assert_eq!(tied.name, vec![Some(None), None, None]);
    assert_eq!(join(3, &tied.ties, &apart, &no_reader), vec![0, 0, 2]);
    // With leftovers only, the heaviest holds the group as before.
    let tied = standing.tied(&group, &nothing, &apart, &|_| false);
    assert_eq!(tied.name, vec![None, None, Some(None)]);
}

#[test]
fn a_name_one_window_gave_is_not_kept_against_the_whole_meeting() {
    // Person 0 is enrolled and talks at the start. The person who talks at the end sounds
    // something like them (plain cosine 0.5). With nobody else to compare, the last windows take
    // that person for the enrolled one. Beside the enrolled person's own lines the name is
    // refused them (LUM-0300), in one pass over the meeting and in the tying pass alike, and the
    // refusal is on their lines either way.
    let people = away_and_back();
    let (rows, mut observed) = meeting(&people);
    let like_them: Vec<usize> = (120..160).filter(|row| people[*row] == 0).collect();
    for &row in &like_them {
        observed[row].embedding = unit(&[(0, 0.5), (9, (1.0f32 - 0.25).sqrt())]);
    }
    let library = vec![("profile-zero".to_string(), voice(0, 7))];
    // The end of the meeting decided alone: the look-alike is named.
    let end_rows: Vec<AttributionRow> = rows[100..].to_vec();
    let end_observed: Vec<Observed> = observed[100..]
        .iter()
        .map(|o| Observed {
            index: o.index - 100,
            embedding: o.embedding.clone(),
            voiced: o.voiced,
        })
        .collect();
    let alone = decide_with(&end_rows, &end_observed, &[], &library, Opts::default());
    assert_eq!(alone[20].speaker.as_deref(), Some("profile-zero"));

    let one_pass = decide_with(&rows, &observed, &[], &library, Opts::default());
    let in_windows = decide_with(&rows, &observed, &[], &library, windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    for row in 0..rows.len() {
        assert_eq!(in_windows[row].speaker, one_pass[row].speaker, "row {row}");
        assert_eq!(
            in_windows[row].rejected_profile_ids, one_pass[row].rejected_profile_ids,
            "row {row}"
        );
    }
    assert_eq!(in_windows[0].speaker.as_deref(), Some("profile-zero"));
    for &row in &like_them {
        assert_eq!(in_windows[row].speaker, None, "row {row}");
        assert_eq!(
            in_windows[row].rejected_profile_ids,
            vec!["profile-zero".to_string()],
            "row {row}"
        );
    }
}

#[test]
fn a_name_some_of_a_speakers_lines_refuse_is_not_given_to_the_speaker() {
    // Ten people talk in turn, forty lines of eight seconds each. Then a look-alike of the
    // enrolled person (plain cosine 0.5) talks alone for forty-four lines, and only then the
    // enrolled person joins them for the last sixteen. While alone the look-alike is taken for
    // the enrolled person; beside that person their lines refuse the name. The tying pass has
    // room for ten speakers and these two hold least, so each keeps what most of its own
    // windows said, and most of the look-alike's said the enrolled person's name. A name some
    // of a speaker's own lines refuse is not that speaker's.
    let like_them = unit(&[(0, 0.5), (40, (1.0f32 - 0.25).sqrt())]);
    let mut lines: Vec<(Vec<f32>, i64)> = (0..400).map(|i| (voice(1 + i / 40, i), 8_000)).collect();
    lines.extend((0..44).map(|_| (like_them.clone(), 3_000)));
    let theirs = |row: usize| row >= 444 && (row - 444) / 2 % 2 == 0;
    lines.extend((444..460).map(|row| {
        let voice = if theirs(row) {
            voice(0, row)
        } else {
            like_them.clone()
        };
        (voice, 3_000)
    }));
    let (rows, observed) = meeting_of(&lines);
    let library = vec![("profile-zero".to_string(), voice(0, 7))];
    let one_pass = decide_with(&rows, &observed, &[], &library, Opts::default());
    let in_windows = decide_with(&rows, &observed, &[], &library, windowed(20));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    for (row, verdict) in in_windows.iter().enumerate() {
        assert_eq!(
            verdict.speaker.as_deref(),
            theirs(row).then_some("profile-zero"),
            "row {row}"
        );
        assert_eq!(verdict.speaker, one_pass[row].speaker, "row {row}");
    }
    // Decided alone, the look-alike's first lines are named; their last lines refuse the name.
    let (alone_rows, alone_observed) = meeting_of(&lines[400..444]);
    let alone = decide_with(&alone_rows, &alone_observed, &[], &library, Opts::default());
    assert_eq!(alone[0].speaker.as_deref(), Some("profile-zero"));
    assert!(in_windows[459]
        .rejected_profile_ids
        .contains(&"profile-zero".to_string()));
}

/// One enrolled person and a look-alike of theirs, with two others, in turns of four lines. The
/// enrolled person's voice is clear on the long line that opens each of their turns in the first
/// half of the meeting and thin on every other line of theirs (plain cosine 0.8 and 0.3 to their
/// profile; the two kinds are one voice to each other, 0.81). The look-alike fits the profile at
/// 0.55 throughout. So in the second half, where the enrolled person has only thin lines, the
/// look-alike fits the profile far better than they do. `odd` puts that voice on two of the
/// enrolled person's short lines (51 and 67, neither among the lines that stand for them in the
/// tying pass). Returns the lines and the profile.
fn an_enrolled_person_who_fades(odd: Option<&[f32]>) -> (Vec<(Vec<f32>, i64)>, Vec<f32>) {
    let clear = unit(&[(0, 0.8), (1, 0.6)]);
    let thin = unit(&[(0, 0.3), (1, (1.0f32 - 0.09).sqrt())]);
    let look_alike = unit(&[(0, 0.55), (2, (1.0f32 - 0.55 * 0.55).sqrt())]);
    let lines = (0..160)
        .map(|i| match (i / 4 % 4, i % 16, i < 80) {
            (0, 0, true) => (clear.clone(), 4_000),
            (0, 3, true) if i >= 48 => (odd.map_or(thin.clone(), <[f32]>::to_vec), 3_000),
            (0, _, _) => (thin.clone(), 3_000),
            (1, _, _) => (look_alike.clone(), 3_000),
            (person, _, _) => (voice(10 + person, i), 3_000),
        })
        .collect();
    (lines, unit(&[(0, 1.0)]))
}

#[test]
fn the_whole_meetings_name_stands_against_one_windows_refusal() {
    // Decided alone, the second half refuses the enrolled person their own name: beside the
    // look-alike their thin lines fit the profile far worse (LUM-0300), and the refusal is on
    // their lines. The tying pass holds their clear lines too and names them, as one pass over
    // the meeting does. One window's comparison does not overrule the meeting's: the name is
    // theirs on every line, and no line of theirs lists it as refused.
    let (lines, profile) = an_enrolled_person_who_fades(None);
    let (rows, observed) = meeting_of(&lines);
    let library = vec![("profile-x".to_string(), profile)];
    let theirs = |row: usize| row / 4 % 4 == 0;
    let (late_rows, late_observed) = meeting_of(&lines[80..]);
    let late = decide_with(&late_rows, &late_observed, &[], &library, Opts::default());
    assert_eq!(late[0].speaker, None);
    assert_eq!(late[0].rejected_profile_ids, vec!["profile-x".to_string()]);

    let one_pass = decide_with(&rows, &observed, &[], &library, Opts::default());
    assert_eq!(one_pass[0].speaker.as_deref(), Some("profile-x"));
    let in_windows = decide_with(&rows, &observed, &[], &library, windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    for (row, verdict) in in_windows.iter().enumerate() {
        assert_eq!(verdict.speaker, one_pass[row].speaker, "row {row}");
        if theirs(row) {
            assert_eq!(verdict.speaker.as_deref(), Some("profile-x"), "row {row}");
            assert!(verdict.rejected_profile_ids.is_empty(), "row {row}");
        }
    }
}

#[test]
fn a_name_the_readers_rejected_examples_speak_against_is_not_given() {
    // The same meeting, but two of the enrolled person's short lines are in a voice the reader
    // has said is not that person (a rejected example in the library). One pass names no group
    // holding such a line after that person. The tying pass does not hold those two lines and
    // would give the name; the reader's word on any line of the speaker still stands.
    let not_them = unit(&[(0, 0.3), (1, 0.75), (5, (1.0f32 - 0.09 - 0.5625).sqrt())]);
    let (lines, profile) = an_enrolled_person_who_fades(Some(&not_them));
    let (rows, observed) = meeting_of(&lines);
    let profiles = vec![("profile-x".to_string(), profile)];
    let rejected = vec![("profile-x".to_string(), unit(&[(5, 1.0)]))];
    let decided = |opts: Opts, negatives: &[LibraryProfile]| {
        attribute_meeting(
            &rows,
            LibraryEvidence {
                profiles: &profiles,
                negatives,
            },
            opts,
            &observed,
            &[],
            &[],
            &[],
            &[],
            &|| false,
        )
        .unwrap()
    };
    // Without the rejected example the person is named, in one pass and in windows.
    assert_eq!(
        decided(windowed(40), &[])[0].speaker.as_deref(),
        Some("profile-x")
    );
    let one_pass = decided(Opts::default(), &rejected);
    let in_windows = decided(windowed(40), &rejected);
    assert_eq!(groups(&in_windows), groups(&one_pass));
    assert_eq!(one_pass[0].cluster, one_pass[3].cluster, "one group still");
    for row in (0..160).filter(|row| row / 4 % 4 == 0) {
        assert_eq!(one_pass[row].speaker, None, "row {row}");
        assert_eq!(in_windows[row].speaker, None, "row {row}");
    }
}

#[test]
fn only_a_names_own_rejected_examples_and_refusals_are_weighed() {
    // The same meeting with a second person enrolled who is not in it. Two of the first
    // person's short lines match a voice the reader said is not that second person. That says
    // nothing against the first person's name: they keep it on every line. And what is taken
    // off their lines is only the refusal of their own name; the other refusal stays.
    let not_the_other = unit(&[(0, 0.3), (1, 0.75), (5, (1.0f32 - 0.09 - 0.5625).sqrt())]);
    let (lines, profile) = an_enrolled_person_who_fades(Some(&not_the_other));
    let (rows, observed) = meeting_of(&lines);
    let profiles = vec![
        ("profile-x".to_string(), profile),
        ("profile-y".to_string(), unit(&[(30, 1.0)])),
    ];
    let rejected = vec![("profile-y".to_string(), unit(&[(5, 1.0)]))];
    let decided = |opts: Opts| {
        attribute_meeting(
            &rows,
            LibraryEvidence {
                profiles: &profiles,
                negatives: &rejected,
            },
            opts,
            &observed,
            &[],
            &[],
            &[],
            &[],
            &|| false,
        )
        .unwrap()
    };
    let one_pass = decided(Opts::default());
    let in_windows = decided(windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    for row in (0..160).filter(|row| row / 4 % 4 == 0) {
        assert_eq!(
            in_windows[row].speaker.as_deref(),
            Some("profile-x"),
            "row {row}"
        );
        assert!(!in_windows[row]
            .rejected_profile_ids
            .contains(&"profile-x".to_string()));
    }
    for row in [51, 67] {
        assert_eq!(
            in_windows[row].rejected_profile_ids,
            vec!["profile-y".to_string()],
            "row {row}"
        );
    }
}

#[test]
fn the_lines_that_say_most_about_a_speaker_name_them() {
    // Two people are enrolled. One speaker's long lines are clearly the first of them; their
    // many shorter lines lean the same way but sit too near the second to call (the name needs
    // a clear margin over the runner-up). No window names the speaker, nor does one pass over
    // the meeting. The tying pass takes each speaker's longest lines, and on those the name is
    // clear, so it is the speaker's name on every line.
    let clear = unit(&[(0, 0.7), (1, 0.3), (5, 0.42f32.sqrt())]);
    let unclear = unit(&[
        (0, 0.58),
        (1, 0.56),
        (5, (1.0f32 - 0.58 * 0.58 - 0.56 * 0.56).sqrt()),
    ]);
    // Turns of four lines, four people; the speaker is the first, and every third turn of
    // theirs opens with a long line.
    let lines: Vec<(Vec<f32>, i64)> = (0..160)
        .map(|i| match (i / 4 % 4, i % 48) {
            (0, 0) => (clear.clone(), 4_000),
            (0, _) => (unclear.clone(), 3_000),
            (person, _) => (voice(10 + person, i), 3_000),
        })
        .collect();
    let (rows, observed) = meeting_of(&lines);
    let library = vec![
        ("profile-first".to_string(), unit(&[(0, 1.0)])),
        ("profile-second".to_string(), unit(&[(1, 1.0)])),
    ];
    let one_pass = decide_with(&rows, &observed, &[], &library, Opts::default());
    assert!(one_pass.iter().all(|v| v.speaker.is_none()));
    let in_windows = decide_with(&rows, &observed, &[], &library, windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    for (row, verdict) in in_windows.iter().enumerate() {
        assert_eq!(
            verdict.speaker.as_deref(),
            (row / 4 % 4 == 0).then_some("profile-first"),
            "row {row}"
        );
    }
}

/// The first person talks for twenty lines, a second for ten, and from line thirty a third,
/// whose stretch holds one-second lines of the first person at `strays`. Decided in windows of
/// forty: the first window owns lines 0 to 29, so the third person's group there stands for
/// nobody yet, and the strays sit under the first person; the second window has no group of the
/// first person's, so there the strays sit in the third person's group. Returns the groups of
/// the first, second and third person and everybody's group by line.
fn with_strays(strays: &[usize]) -> ([Option<usize>; 3], Vec<Option<usize>>) {
    let a = unit(&[(0, 1.0)]);
    let b = unit(&[(0, 0.45), (1, (1.0f32 - 0.45 * 0.45).sqrt())]);
    let c = unit(&[(2, 1.0)]);
    let mut state = 0x0328_u64;
    let (mut rows, mut observed) = (Vec::new(), Vec::new());
    for i in 0..80usize {
        let stray = strays.contains(&i);
        let voice = match i {
            _ if stray => &a,
            0..=19 => &a,
            20..=29 => &c,
            _ => &b,
        };
        let len = if stray { 1_000 } else { 3_000 };
        let start = i as i64 * 3_500;
        rows.push(AttributionRow {
            id: format!("r{i}"),
            start_ms: start,
            end_ms: start + len,
            locked_speaker: None,
        });
        observed.push(Observed {
            index: i,
            embedding: noisy(voice, &mut state, 0.02),
            voiced: (len * 16) as usize,
        });
    }
    let verdicts = decide(&rows, &observed, windowed(40));
    (
        [
            verdicts[0].cluster,
            verdicts[25].cluster,
            verdicts[40].cluster,
        ],
        verdicts.iter().map(|v| v.cluster).collect(),
    )
}

#[test]
fn stray_lines_do_not_carry_a_newcomer_onto_another_speaker() {
    // One stray second, at line 35, is all the third person's group shares with a speaker of
    // the window before; the other nine lines it shares stood for nobody there. That is not
    // most of what it shares, so the third person is a new speaker.
    //
    // Then seven stray seconds, lines 33 to 39, against the third person's three lines of
    // three seconds: more lines, less speech. Lines count by their length, so it is still not
    // most.
    for strays in [vec![35], (33..40).collect::<Vec<usize>>()] {
        let ([first, second, third], clusters) = with_strays(&strays);
        assert!(first.is_some() && second.is_some() && third.is_some());
        assert!(first != second && first != third && second != third);
        for (row, cluster) in clusters.iter().enumerate() {
            let expected = match row {
                _ if strays.contains(&row) => continue,
                0..=19 => first,
                20..=29 => second,
                _ => third,
            };
            assert_eq!(*cluster, expected, "row {row}, strays {strays:?}");
        }
    }
}

#[test]
fn two_speakers_under_different_decisions_of_the_reader_are_never_tied_together() {
    // The same person at both ends of the meeting, eighty lines of other people between. With
    // neither end or one end under a reader's decision, the two ends are one speaker. With the
    // two ends under different decisions (one a line of the speaker the reader named "a", the
    // other a line the reader gave to "b") they are the reader's to join, not the pass's.
    let people = away_and_back();
    let (rows, observed) = meeting(&people);
    let tied = |marked: &[(usize, &str)]| {
        let mut reader_rows: Vec<ReaderRow> = vec![None; rows.len()];
        for &(row, decision) in marked {
            reader_rows[row] = Some(decision.to_string());
        }
        let verdicts = attribute_meeting(
            &rows,
            no_library(),
            windowed(40),
            &observed,
            &[],
            &[],
            &[],
            &reader_rows,
            &|| false,
        )
        .unwrap();
        verdicts[0].cluster == verdicts[152].cluster
    };
    assert!(tied(&[]));
    assert!(tied(&[(0, "a")]));
    assert!(tied(&[(152, "a")]));
    assert!(!tied(&[(0, "a"), (152, "b")]));
    // One speaker the reader named, heard at both ends, is one decision: naming a speaker
    // must not split them where an unnamed speaker is joined.
    assert!(tied(&[(0, "a"), (152, "a")]));
    // A line the reader marked as nobody they can name says nothing of who the others are.
    assert!(tied(&[(0, ""), (152, "b")]));
    // One line of the speaker showing another name does not put the speaker under it: rows 0
    // to 3 are one turn of theirs, three under "a" and one under "b", and the far end is under
    // "a" too. With three under "b" the two ends are under different decisions.
    assert!(tied(&[(0, "b"), (1, "a"), (2, "a"), (3, "a"), (152, "a")]));
    assert!(!tied(&[(0, "a"), (1, "b"), (2, "b"), (3, "b"), (152, "a")]));
    // Time decides, not the number of lines: two lines under "b" against one under "a" put the
    // turn under "b", until those two are cut to a second each.
    let marks = [(0, "a"), (1, "b"), (2, "b"), (152, "a")];
    assert!(!tied(&marks));
    let mut cut = rows.clone();
    for row in [1, 2] {
        cut[row].end_ms = cut[row].start_ms + 1_000;
    }
    let mut reader_rows: Vec<ReaderRow> = vec![None; cut.len()];
    for (row, decision) in marks {
        reader_rows[row] = Some(decision.to_string());
    }
    let verdicts = attribute_meeting(
        &cut,
        no_library(),
        windowed(40),
        &observed,
        &[],
        &[],
        &[],
        &reader_rows,
        &|| false,
    )
    .unwrap();
    assert_eq!(verdicts[0].cluster, verdicts[152].cluster);

    // A saved meeting hands a corrected line over with its owner on the row. The rule is the
    // same: different owners at the two ends keep them apart, one owner does not.
    let corrected = |first: &str, last: &str| {
        let mut rows = rows.clone();
        rows[0].locked_speaker = Some(first.to_string());
        rows[152].locked_speaker = Some(last.to_string());
        let verdicts = decide(&rows, &observed, windowed(40));
        verdicts[1].cluster == verdicts[153].cluster
    };
    assert_eq!((people[0], people[1]), (people[152], people[153]));
    assert!(!corrected("a", "b"));
    assert!(corrected("a", "a"));
}

#[test]
fn a_speaker_with_short_lines_is_not_small_because_its_sample_is() {
    // Eleven people with eight-second lines, then a twelfth whose twenty lines are two seconds
    // each: forty seconds, well over the speaker floor. Their voice is something like the first
    // person's (plain cosine about 0.52): not one person, but near enough for the small-group
    // join of LUM-0324, which moves only groups under the floor. In the tying pass three lines
    // stand for each speaker, so there the twelfth holds six seconds of 270 and would count as
    // small. The join has already run in every window, on what each speaker really holds, so
    // the tying pass leaves it out.
    let mut lines: Vec<(Vec<f32>, i64)> = (0..220).map(|i| (voice(i / 20, i), 8_000)).collect();
    for i in 220..240 {
        let like_the_first = unit(&[
            (0, 0.53),
            (40, (1.0f32 - 0.53 * 0.53).sqrt()),
            (64 + i % 64, 0.15),
        ]);
        lines.push((like_the_first, 2_000));
    }
    let (rows, observed) = meeting_of(&lines);
    let one_pass = decide(&rows, &observed, Opts::default());
    assert_eq!(groups(&one_pass).len(), 12);
    let in_windows = decide(&rows, &observed, windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    assert_ne!(in_windows[0].cluster, in_windows[230].cluster);
}

#[test]
fn a_group_a_line_refused_is_listed_under_its_number_in_the_whole_meeting() {
    // Line 130 is one second in the first person's voice, said while another line of theirs is
    // still running. It sounds like their group and cannot be in it (one person does not talk
    // twice at once), so it is left with nobody and lists the group as refused. One pass and the
    // windows agree on every group and on what each line refuses, though each window numbers
    // its groups afresh.
    let people = away_and_back();
    let (mut rows, mut observed) = meeting(&people);
    assert_eq!((people[128], people[130]), (0, 0));
    rows[130].start_ms = rows[128].start_ms + 500;
    rows[130].end_ms = rows[130].start_ms + 1_000;
    observed[130].voiced = 16_000;
    let one_pass = decide(&rows, &observed, Opts::default());
    let in_windows = decide(&rows, &observed, windowed(40));
    assert_eq!(groups(&in_windows), groups(&one_pass));
    // The rows of each group a line refused.
    let refused = |verdicts: &[RowVerdict], row: usize| -> Vec<Vec<usize>> {
        verdicts[row]
            .refused_clusters
            .iter()
            .map(|&refused| {
                (0..verdicts.len())
                    .filter(|&other| verdicts[other].cluster == Some(refused))
                    .collect()
            })
            .collect()
    };
    for row in 0..rows.len() {
        assert_eq!(
            refused(&in_windows, row),
            refused(&one_pass, row),
            "row {row}"
        );
    }
    assert_eq!(in_windows[130].cluster, None);
    assert_eq!(in_windows[130].refused_clusters, vec![0]);
    assert_eq!(in_windows[0].cluster, Some(0));
}

#[test]
fn the_saved_pass_takes_a_meeting_longer_than_one_pass() {
    // LUM-0328: 760 lines, more than one pass admits. The saved pass refused them; it now
    // decides every line. The models are stood in for: nothing is heard between lines, and each
    // line's voice is handed over as observed.
    let people = four_people(760);
    let (rows, observed) = meeting(&people);
    assert!(admit_attribution(rows.len(), no_library()).is_err());
    let verdicts = attribute_saved_rows(
        &rows,
        no_library(),
        &[],
        Opts::default(),
        760 * 3 * SAMPLE_RATE,
        |_, _| {
            Ok(crate::speaker_engine::segmentation::ContextReading {
                turns: Vec::new(),
                voices: Vec::new(),
            })
        },
        || Ok(observed.clone()),
        &|| false,
    )
    .expect("a long meeting is decided");
    assert_eq!(verdicts.len(), 760);
    assert_eq!(groups(&verdicts).len(), 4);
    for (row, verdict) in verdicts.iter().enumerate() {
        assert_eq!(verdict.id, rows[row].id);
        assert_eq!(
            verdict.cluster == verdicts[0].cluster,
            people[row] == people[0],
            "row {row}"
        );
    }
}
