//! LUM-0315 — a group the two-voice rule keeps only because the voice library approved its
//! crosstalk founders claims a name more weakly than a person's own group. It overlaps the person
//! it resembles by nature, so in the overlap rule it gives the name up alone, and a kept group
//! that ends without the name is dissolved. On the library bench such groups had taken the
//! enrolled person's name off hundreds of seconds of that person's own lines.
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

const SOLO: VoiceCounts = VoiceCounts {
    one: 48_000,
    two: 0,
};
const MIXED: VoiceCounts = VoiceCounts {
    one: 16_000,
    two: 32_000,
};

/// Five pairs of 3 s lines, the second of each pair starting 1.5 s into the first, so the two
/// voices are heard at the same moments; `first` and `second` give each line's voice counts.
fn overlapping(
    x: &[f32],
    y: &[f32],
    first: VoiceCounts,
    second: VoiceCounts,
) -> (Vec<AttributionRow>, Vec<Observed>, Vec<VoiceCounts>) {
    let (mut rows, mut observed, mut voices) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..5 {
        let t = i as i64 * 6_000;
        for (offset, voice, counts) in [(0, x, first), (1_500, y, second)] {
            let index = rows.len();
            rows.push(AttributionRow {
                id: format!("row-{index}"),
                start_ms: t + offset,
                end_ms: t + offset + 3_000,
                locked_speaker: None,
            });
            observed.push(Observed {
                index,
                embedding: voice.to_vec(),
                voiced: 48_000,
            });
            voices.push(counts);
        }
    }
    (rows, observed, voices)
}

fn decide(
    rows: &[AttributionRow],
    observed: &[Observed],
    voices: &[VoiceCounts],
    library: &[LibraryProfile],
) -> Vec<RowVerdict> {
    attribute_observed_rows_with_evidence(rows, library, Opts::default(), observed, &[], voices)
}

#[test]
fn a_kept_crosstalk_group_gives_up_the_name_alone() {
    // X is P's own group; Y's lines were heard as two voices, and the library approved them as P
    // when groups were founded, so the two-voice rule kept Y. Both fit P and are heard at the same
    // moments. Before, both lost P's name; now Y gives it up alone, and, left without it, is
    // dissolved.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, SOLO, MIXED);
    let verdicts = decide(&rows, &observed, &voices, &library);
    let (own, crosstalk): (Vec<_>, Vec<_>) =
        verdicts.iter().enumerate().partition(|(i, _)| i % 2 == 0);
    assert!(own
        .iter()
        .all(|(_, v)| v.speaker.as_deref() == Some("profile-p") && v.cluster == Some(0)));
    assert!(crosstalk
        .iter()
        .all(|(_, v)| v.speaker.is_none() && v.cluster.is_none() && v.reason == Reason::Ambiguous));
}

#[test]
fn the_crosstalk_group_was_kept_and_claimed_the_name() {
    // The same meeting with the two-voice rule off: Y founds its own group, and the overlap rule
    // takes P's name from both, which is what the kept group used to do to X.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, SOLO, MIXED);
    let off = attribute_observed_rows_with_evidence(
        &rows,
        &library,
        Opts {
            two_voice_bar: None,
            ..Opts::default()
        },
        &observed,
        &[],
        &voices,
    );
    assert_ne!(off[0].cluster, off[1].cluster, "two groups");
    assert!(off.iter().all(|v| v.speaker.is_none()));
}

#[test]
fn two_kept_crosstalk_groups_heard_at_once_both_lose_the_name_and_are_dissolved() {
    // Neither is the person's own group, so neither is preferred.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (rows, observed, voices) = overlapping(&x, &y, MIXED, MIXED);
    let verdicts = decide(&rows, &observed, &voices, &library);
    assert!(verdicts
        .iter()
        .all(|v| v.speaker.is_none() && v.cluster.is_none()));
}

#[test]
fn a_dissolved_kept_group_leaves_no_gap_in_the_group_numbers() {
    // A third, unrelated person speaks after the overlap; their group is numbered right after P's.
    let (library, others) = six_people();
    let x = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 10);
    let y = against_five(&axis(0), &others, 0.18 + 4.0 * 0.0927, 11);
    let (mut rows, mut observed, mut voices) = overlapping(&x, &y, SOLO, MIXED);
    let stranger = axis(40);
    for i in 0..3 {
        let index = rows.len();
        let t = 40_000 + i as i64 * 4_000;
        rows.push(AttributionRow {
            id: format!("row-{index}"),
            start_ms: t,
            end_ms: t + 3_000,
            locked_speaker: None,
        });
        observed.push(Observed {
            index,
            embedding: stranger.clone(),
            voiced: 48_000,
        });
        voices.push(SOLO);
    }
    let verdicts = decide(&rows, &observed, &voices, &library);
    let groups: std::collections::BTreeSet<usize> =
        verdicts.iter().filter_map(|v| v.cluster).collect();
    assert_eq!(groups, [0, 1].into_iter().collect());
    assert!(verdicts[10..].iter().all(|v| v.cluster == Some(1)));
}
