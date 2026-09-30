use super::*;
use crate::speaker_engine::segmentation::{SpeakerTurn, TurnOrigin};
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

#[test]
fn only_single_voice_support_in_one_context_can_exclude_rows() {
    let rows = [row(0, 1500), row(2000, 3500)];
    let distinct = || vec![span(0, 24000, 1), span(32000, 56000, 2)];
    assert_eq!(
        collect(&rows, 64000, |_, _| Ok(distinct()), &|| false).unwrap(),
        vec![(0, 1)]
    );
    let same = vec![span(0, 24000, 1), span(32000, 56000, 1)];
    assert!(collect(&rows, 64000, |_, _| Ok(same.clone()), &|| false)
        .unwrap()
        .is_empty());
    let mut mixed = distinct();
    mixed.push(span(23000, 24000, 2));
    assert!(collect(&rows, 64000, |_, _| Ok(mixed.clone()), &|| false)
        .unwrap()
        .is_empty());
    let short = vec![span(0, 19000, 1), span(32000, 56000, 2)];
    assert!(collect(&rows, 64000, |_, _| Ok(short.clone()), &|| false)
        .unwrap()
        .is_empty());
}

#[test]
fn contexts_before_the_first_row_are_not_visited() {
    // Rows from 100 s on: the scan starts at the context beginning at 95 s, the
    // first that can hold one, instead of walking the 19 before it.
    let rows = [row(100_000, 103_000), row(104_000, 107_000)];
    let visited = Cell::new(0);
    let mut starts = Vec::new();
    collect(
        &rows,
        110 * 16_000,
        |start, _| {
            starts.push(start);
            Ok(Vec::new())
        },
        &|| {
            visited.set(visited.get() + 1);
            false
        },
    )
    .unwrap();
    assert_eq!(starts, vec![95 * 16_000, 100 * 16_000]);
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
            Ok(vec![span(0, end - start, speaker)])
        },
        &|| false,
    )
    .unwrap();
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
            Ok(vec![span(0, 24000, 1), span(32000, 56000, 2)])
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
            Ok(vec![
                span(0, 24000, 1),
                span(32000, 56000, 2),
                span(64000, 88000, 4),
            ])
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
                Ok(vec![span(0, 24000, 1), span(32000, 56000, 2)])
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
            Ok(vec![span(0, 24000, 1)])
        },
        &|| false,
    );
    assert_eq!(result.unwrap_err(), "too_many_context_rows");
    assert_eq!(calls.get(), 0);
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
        &|| {
            polls.set(polls.get() + 1);
            polls.get() >= 3
        },
    );
    assert!(matches!(result,Err(message) if message=="cancelled"));
    assert_eq!(polls.get(), 3);
}
