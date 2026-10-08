use super::*;
use crate::speaker_engine::segmentation::{SegmentedTurn, SpeakerTurn, StrictMaskRun, TurnOrigin};
use std::cell::Cell;

fn row(start_ms: i64, end_ms: i64) -> AttributionRow {
    AttributionRow {
        id: format!("{start_ms}"),
        start_ms,
        end_ms,
        locked_speaker: None,
    }
}

fn span(start: usize, end: usize, local_speaker: u8) -> SegmentedTurn {
    SegmentedTurn {
        turn: SpeakerTurn {
            start,
            end,
            embed_start: start,
            embed_end: end,
            embed_crossed_speaker: false,
        },
        origin: TurnOrigin {
            window: 0,
            local_speaker,
        },
    }
}

/// A reading with these turns and no voice runs.
fn turns(spans: Vec<SegmentedTurn>) -> ContextReading {
    ContextReading {
        turns: spans,
        voices: Vec::new(),
    }
}

/// A reading whose model heard `mask` over each `[start, end)`, in samples from the
/// context's start, and no turns.
fn heard(runs: &[(usize, usize, u8)]) -> ContextReading {
    ContextReading {
        turns: Vec::new(),
        voices: runs
            .iter()
            .map(|&(start, end, mask)| StrictMaskRun { start, end, mask })
            .collect(),
    }
}

#[test]
fn only_single_voice_support_in_one_context_can_exclude_rows() {
    let rows = [row(0, 1500), row(2000, 3500)];
    let distinct = || vec![span(0, 24000, 1), span(32000, 56000, 2)];
    let pairs = |spans: Vec<SegmentedTurn>| {
        collect(&rows, 64000, |_, _| Ok(turns(spans.clone())), &|| false)
            .unwrap()
            .separations
    };
    assert_eq!(pairs(distinct()), vec![(0, 1)]);
    assert!(pairs(vec![span(0, 24000, 1), span(32000, 56000, 1)]).is_empty());
    let mut mixed = distinct();
    mixed.push(span(23000, 24000, 2));
    assert!(pairs(mixed).is_empty());
    assert!(pairs(vec![span(0, 19000, 1), span(32000, 56000, 2)]).is_empty());
}

#[test]
fn contexts_before_the_first_row_are_not_visited() {
    // Rows from 100 s on: the scan starts at the context beginning at 95 s, the
    // first that can hold one, instead of walking the 19 before it. The context
    // from 105 s holds only the second row and is read for its voices (LUM-0311).
    let rows = [row(100_000, 103_000), row(104_000, 107_000)];
    let visited = Cell::new(0);
    let mut starts = Vec::new();
    collect(
        &rows,
        110 * 16_000,
        |start, _| {
            starts.push(start);
            Ok(ContextReading::default())
        },
        &|| {
            visited.set(visited.get() + 1);
            false
        },
    )
    .unwrap();
    assert_eq!(starts, vec![95 * 16_000, 100 * 16_000, 105 * 16_000]);
    assert!(visited.get() <= 8, "visited {} polls", visited.get());
}

#[test]
fn local_indices_do_not_cross_contexts() {
    let rows = [
        row(0, 1500),
        row(2000, 3500),
        row(11000, 12500),
        row(13000, 14500),
    ];
    let calls = Cell::new(0);
    let pairs = collect(
        &rows,
        240000,
        |start, end| {
            assert!(end - start <= 160000);
            calls.set(calls.get() + 1);
            let speaker = if start == 0 { 1 } else { 2 };
            Ok(turns(vec![span(0, end - start, speaker)]))
        },
        &|| false,
    )
    .unwrap()
    .separations;
    assert!(pairs.is_empty());
    assert!(calls.get() > 1);
}

#[test]
fn cancellation_prevents_more_model_work_and_discards_partial_evidence() {
    let rows = [
        row(0, 1500),
        row(2000, 3500),
        row(11000, 12500),
        row(13000, 14500),
    ];
    let calls = Cell::new(0);
    let error = collect(
        &rows,
        240000,
        |_, _| {
            calls.set(calls.get() + 1);
            Ok(turns(vec![span(0, 24000, 1), span(32000, 56000, 2)]))
        },
        &|| calls.get() > 0,
    )
    .unwrap_err();
    assert_eq!(error, "cancelled");
    assert_eq!(calls.get(), 1);
    let error = collect(
        &rows,
        240000,
        |_, _| panic!("must not infer after cancellation"),
        &|| true,
    )
    .unwrap_err();
    assert_eq!(error, "cancelled");
}

#[test]
fn evidence_budget_refuses_partial_constraints() {
    let rows = [row(0, 1500), row(2000, 3500), row(4000, 5500)];
    let error = collect_bounded(
        &rows,
        96000,
        |_, _| {
            Ok(turns(vec![
                span(0, 24000, 1),
                span(32000, 56000, 2),
                span(64000, 88000, 4),
            ]))
        },
        &|| false,
        1,
    )
    .unwrap_err();
    assert_eq!(error, "too_many_local_separations");
}

#[test]
fn model_failure_does_not_publish_partial_constraints() {
    let rows = [
        row(0, 1500),
        row(2000, 3500),
        row(11000, 12500),
        row(13000, 14500),
    ];
    let error = collect(
        &rows,
        240000,
        |start, _| {
            if start > 0 {
                Err("model inference failed".into())
            } else {
                Ok(turns(vec![span(0, 24000, 1), span(32000, 56000, 2)]))
            }
        },
        &|| false,
    )
    .unwrap_err();
    assert_eq!(error, "model inference failed");
}

#[test]
fn dense_same_voice_rows_are_rejected_before_unbounded_candidate_work() {
    let rows: Vec<_> = (0..513).map(|_| row(0, 1500)).collect();
    let calls = Cell::new(0);
    let result = collect(
        &rows,
        24000,
        |_, _| {
            calls.set(calls.get() + 1);
            Ok(turns(vec![span(0, 24000, 1)]))
        },
        &|| false,
    );
    assert_eq!(result.unwrap_err(), "too_many_context_rows");
    assert_eq!(calls.get(), 0);
}

#[test]
fn each_row_counts_the_speech_heard_as_one_voice_and_as_two() {
    // LUM-0311. Six seconds, two rows of three. The first context hears one voice for
    // 1.5 s, two voices for 1.5 s, half a second of silence, then one voice to the
    // end; the context from 5 s hears its second as one voice, so it counts again.
    let rows = [row(0, 3000), row(3000, 6000)];
    let evidence = collect(
        &rows,
        96_000,
        |start, end| {
            Ok(if start == 0 {
                heard(&[
                    (0, 24_000, 0b001),
                    (24_000, 48_000, 0b011),
                    (48_000, 56_000, 0),
                    (56_000, 96_000, 0b010),
                ])
            } else {
                heard(&[(0, end - start, 0b100)])
            })
        },
        &|| false,
    )
    .unwrap();
    assert!(evidence.separations.is_empty());
    assert_eq!(
        evidence.voices,
        vec![
            VoiceCounts {
                one: 24_000,
                two: 24_000
            },
            VoiceCounts {
                one: 40_000 + 16_000,
                two: 0
            },
        ]
    );
}

#[test]
fn a_context_holding_one_row_is_read_for_its_voices() {
    // Separations need two rows in a context; voices need only the row.
    let rows = [row(0, 3000)];
    let mut reads = 0;
    let evidence = collect(
        &rows,
        48_000,
        |_, end| {
            reads += 1;
            Ok(heard(&[(0, end, 0b110)]))
        },
        &|| false,
    )
    .unwrap();
    assert_eq!(reads, 1);
    assert!(evidence.separations.is_empty());
    assert_eq!(
        evidence.voices,
        vec![VoiceCounts {
            one: 0,
            two: 48_000
        }]
    );
}

#[test]
fn rows_under_the_plain_cosine_floor_are_two_groups_however_high_their_score() {
    // The normalised score says "one voice", but the plain cosine is not even
    // plausible: the rows stay two groups, so a change heard between them counts.
    let rows = [row(0, 3000), row(4000, 7000)];
    let observations = vec![
        Observed {
            index: 0,
            embedding: vec![1.0, 0.0],
            voiced: 48000,
        },
        Observed {
            index: 1,
            embedding: vec![0.0, 1.0],
            voiced: 48000,
        },
    ];
    let floor = Opts::default().found_raw_floor;
    let corroborated = |cosine: f32| {
        corroborate(
            &rows,
            &observations,
            &[vec![1.0, cosine], vec![cosine, 1.0]],
            &[vec![10.0, 10.0], vec![10.0, 10.0]],
            &[(0.0, 1.0); 2],
            Opts::default(),
            &[(0, 1)],
            &[],
            &|| false,
        )
        .unwrap()
        .conflicts(0, 1)
    };
    assert!(corroborated(floor - 0.05));
    // A plausible cosine with the same score makes them one group, whose own
    // halves a heard change cannot split.
    assert!(!corroborated(floor + 0.05));
}

#[test]
fn corroboration_checks_cancellation_between_anchor_comparisons() {
    let rows = [row(0, 3000), row(4000, 7000)];
    let observations = vec![
        Observed {
            index: 0,
            embedding: vec![1.0, 0.0],
            voiced: 48000,
        },
        Observed {
            index: 1,
            embedding: vec![0.8, 0.6],
            voiced: 48000,
        },
    ];
    let polls = Cell::new(0);
    let result = corroborate(
        &rows,
        &observations,
        &[vec![1.0, 0.8], vec![0.8, 1.0]],
        &[vec![1.0, 0.8], vec![0.8, 1.0]],
        &[(0.0, 1.0); 2],
        Opts::default(),
        &[(0, 1)],
        &[],
        &|| {
            polls.set(polls.get() + 1);
            polls.get() >= 3
        },
    );
    assert!(matches!(result,Err(message) if message=="cancelled"));
    assert_eq!(polls.get(), 3);
}

#[test]
fn a_context_records_the_rows_it_heard_as_one_speaker() {
    // LUM-0320. Rows 0 and 1 are local speaker 1, row 2 local speaker 2.
    let rows = [row(0, 1500), row(2000, 3500), row(4000, 5500)];
    let evidence = collect(
        &rows,
        96000,
        |_, _| {
            Ok(turns(vec![
                span(0, 24000, 1),
                span(32000, 56000, 1),
                span(64000, 88000, 2),
            ]))
        },
        &|| false,
    )
    .unwrap();
    assert_eq!(evidence.separations, vec![(0, 2), (1, 2)]);
    assert_eq!(evidence.agreements, vec![(0, 1)]);
}

/// Four long rows in two tight neighbourhoods, 0-1 and 2-3, unlike each other, with the
/// separations and same-speaker readings the turn model reported between them.
fn two_neighbourhoods(
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    opts: Opts,
) -> CorroboratedSeparations {
    let rows = [
        row(0, 3000),
        row(4000, 7000),
        row(8000, 11000),
        row(12000, 15000),
    ];
    let observations: Vec<Observed> = (0..4)
        .map(|index| Observed {
            index,
            embedding: if index < 2 {
                vec![1.0, 0.0]
            } else {
                vec![0.0, 1.0]
            },
            voiced: 48000,
        })
        .collect();
    let alike = |a: usize, b: usize| (a < 2) == (b < 2);
    let matrix = |same: f32, other: f32| -> Vec<Vec<f32>> {
        (0..4)
            .map(|a| {
                (0..4)
                    .map(|b| if alike(a, b) { same } else { other })
                    .collect()
            })
            .collect()
    };
    corroborate(
        &rows,
        &observations,
        &matrix(0.9, 0.1),
        &matrix(10.0, 0.0),
        &[(0.0, 1.0); 4],
        opts,
        separations,
        agreements,
        &|| false,
    )
    .unwrap()
}

#[test]
fn one_separation_nothing_contradicts_keeps_two_neighbourhoods_apart() {
    let apart = two_neighbourhoods(&[(0, 2)], &[], Opts::default());
    assert!(apart.conflicts(0, 2));
    assert!(apart.conflicts(1, 3), "the whole neighbourhoods stay apart");
}

#[test]
fn same_speaker_readings_outvote_a_lone_separation() {
    // LUM-0320: the model heard the neighbourhoods as one speaker twice and as two once.
    let together = two_neighbourhoods(&[(0, 2)], &[(0, 3), (1, 2)], Opts::default());
    assert!(!together.conflicts(1, 3));
    assert!(
        !together.conflicts(0, 2),
        "an outvoted separation does not keep even its own rows apart"
    );
}

#[test]
fn separations_that_are_not_outvoted_keep_the_neighbourhoods_apart() {
    let tie = two_neighbourhoods(&[(0, 2)], &[(1, 3)], Opts::default());
    assert!(tie.conflicts(0, 3), "a tie still keeps them apart");
    let more = two_neighbourhoods(&[(0, 2), (1, 2)], &[(0, 3)], Opts::default());
    assert!(more.conflicts(1, 3));
    assert!(more.conflicts(0, 2));
}

#[test]
fn a_majority_of_fewer_readings_than_the_pass_asks_for_leaves_the_separations_counting() {
    // LUM-0322: a live pass asks for a minimum number of same-speaker readings. Two against
    // one separation are a majority, but not enough when the pass asks for three.
    let opts = Opts {
        min_turn_agreements: 3,
        ..Opts::default()
    };
    let apart = two_neighbourhoods(&[(0, 2)], &[(0, 3), (1, 2)], opts);
    assert!(apart.conflicts(1, 3));
    assert!(apart.conflicts(0, 2));
    let together = two_neighbourhoods(&[(0, 2)], &[(0, 3), (1, 2), (1, 3)], opts);
    assert!(!together.conflicts(1, 3));
    assert!(!together.conflicts(0, 2));
}

#[test]
fn enough_readings_still_need_to_outnumber_the_separations() {
    // Two readings meet a minimum of two, but tie with two separations, and a tie counts.
    let opts = Opts {
        min_turn_agreements: 2,
        ..Opts::default()
    };
    let tie = two_neighbourhoods(&[(0, 2), (1, 3)], &[(0, 3), (1, 2)], opts);
    assert!(tie.conflicts(0, 3));
    assert!(tie.conflicts(1, 2));
}

#[test]
fn without_turn_agreements_one_separation_keeps_neighbourhoods_apart_however_often_they_agree() {
    let opts = Opts {
        turn_agreements: false,
        ..Opts::default()
    };
    let apart = two_neighbourhoods(&[(0, 2)], &[(0, 3), (1, 2), (1, 3)], opts);
    assert!(apart.conflicts(1, 3));
    assert!(apart.conflicts(0, 2));
}

#[test]
fn agreements_count_only_for_their_own_pair_of_neighbourhoods() {
    // Three tight neighbourhoods: 0-1, 2-3 and 4-5. One separation between the first and the
    // third; two same-speaker readings between the first and the second. The readings say
    // nothing about the first and third, so that separation still counts.
    let rows: Vec<AttributionRow> = (0..6).map(|i| row(i * 4000, i * 4000 + 3000)).collect();
    let group = |index: usize| index / 2;
    let observations: Vec<Observed> = (0..6)
        .map(|index| Observed {
            index,
            embedding: (0..3)
                .map(|g| if g == group(index) { 1.0 } else { 0.0 })
                .collect(),
            voiced: 48000,
        })
        .collect();
    let matrix = |same: f32, other: f32| -> Vec<Vec<f32>> {
        (0..6)
            .map(|a| {
                (0..6)
                    .map(|b| if group(a) == group(b) { same } else { other })
                    .collect()
            })
            .collect()
    };
    let result = corroborate(
        &rows,
        &observations,
        &matrix(0.9, 0.1),
        &matrix(10.0, 0.0),
        &[(0.0, 1.0); 6],
        Opts::default(),
        &[(0, 4)],
        &[(0, 2), (1, 3)],
        &|| false,
    )
    .unwrap();
    assert!(result.conflicts(0, 4));
    assert!(result.conflicts(1, 5));
}

#[test]
fn a_pair_heard_in_two_overlapping_stretches_counts_once() {
    // Both lines sit in the stretch from 0 s and in the one from 5 s, heard as one voice in each.
    let rows = [row(6000, 8000), row(8500, 10000)];
    let evidence = collect(
        &rows,
        240000,
        |start, end| Ok(turns(vec![span(0, end - start, 1)])),
        &|| false,
    )
    .unwrap();
    assert_eq!(evidence.agreements, vec![(0, 1)]);
}

#[test]
fn the_saved_pass_lets_same_speaker_readings_outvote_a_lone_call() {
    // One person's six lines alternate between two neighbourhoods. The stretch from 5 s hears the
    // middle line as a second voice; every other stretch hears one voice. Between the two
    // neighbourhoods that is two separated pairs against four pairs heard as one speaker.
    let rows: Vec<AttributionRow> = (0..6).map(|i| row(i * 4000, i * 4000 + 3000)).collect();
    let near = vec![1.0, 0.0];
    let far = vec![0.9, (1.0f32 - 0.81).sqrt()];
    let observed: Vec<Observed> = (0..6)
        .map(|index| Observed {
            index,
            embedding: if index % 2 == 0 {
                near.clone()
            } else {
                far.clone()
            },
            voiced: 48000,
        })
        .collect();
    let read = |start: usize, end: usize| {
        Ok(if start == 80000 {
            turns(vec![
                span(0, 40000, 1),
                span(40000, 104000, 2),
                span(104000, end - start, 1),
            ])
        } else {
            turns(vec![span(0, end - start, 1)])
        })
    };
    let saved = |turn_agreements: bool| {
        attribute_saved_rows(
            &rows,
            LibraryEvidence {
                profiles: &[],
                negatives: &[],
            },
            &[],
            Opts {
                turn_agreements,
                ..Opts::default()
            },
            23 * 16000,
            read,
            || Ok(observed.clone()),
            &|| false,
        )
        .expect("saved pass")
    };
    let together = saved(true);
    assert!(together[0].cluster.is_some());
    assert!(together.iter().all(|v| v.cluster == together[0].cluster));
    let apart = saved(false);
    assert_ne!(apart[0].cluster, apart[1].cluster);
}
