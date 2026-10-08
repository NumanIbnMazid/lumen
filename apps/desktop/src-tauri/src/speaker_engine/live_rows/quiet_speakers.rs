//! A quiet person with a distinct voice is shown at Stop (LUM-0326).
//!
//! At Stop the speaker floor (LUM-0318) judges every anonymous speaker afresh and saves the ones
//! holding less line time than 3% of the meeting (2 to 20 s) as "Unknown speaker", phantom or
//! real. On the app's own recordings of a public meeting, two of four people talked 15 to 19 s
//! each; both were numbered while recording and saved as "Unknown speaker" at Stop. In the
//! meetings measured, the groups under the floor that sounded unlike everyone shown without being
//! a person were mixes of people talking over each other, and their own turns did not sound
//! alike; a quiet person's do. On the replay bench (72 runs) keeping such a speaker changed no
//! run; on the app's recordings of that meeting it kept both people, with about one short line
//! per meeting showing under the wrong quiet person.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::Row;
use super::Unit;
use crate::speaker_engine::row_attribution::{covered_ms, speaker_floor_ms, SAMPLE_RATE};

/// Line time a speaker under the floor must hold before its voice can show it (LUM-0326).
pub(crate) const QUIET_SPEAKER_MIN_MS: i64 = 10_000;

/// How close, in plain cosine, a quiet speaker's voice average may come to any shown speaker's.
pub(crate) const QUIET_SPEAKER_MAX_SIMILARITY: f32 = 0.35;

/// How alike a quiet speaker's own turns must sound: the mean plain cosine over every pair of
/// them.
pub(crate) const QUIET_SPEAKER_MIN_SELF_SIMILARITY: f32 = 0.45;

/// How many of its turns, each a second or longer, that comparison needs.
pub(crate) const QUIET_SPEAKER_MIN_TURNS: usize = 3;

/// A second of a turn's audio (`RowObservation::voiced` counts the samples its voice was
/// computed from): a shorter turn says too little about its voice.
const ONE_SECOND: usize = SAMPLE_RATE;

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn unit_length(mut v: Vec<f32>) -> Option<Vec<f32>> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return None;
    }
    v.iter_mut().for_each(|x| *x /= norm);
    Some(v)
}

/// The anonymous speakers under the floor whose voice is clearly their own, among the ids `rows`
/// now show: each holds at least [`QUIET_SPEAKER_MIN_MS`] of lines, its voice average (each turn
/// weighted by its length) is below [`QUIET_SPEAKER_MAX_SIMILARITY`] to every shown speaker's, and
/// its own turns agree (mean pairwise cosine at least [`QUIET_SPEAKER_MIN_SELF_SIMILARITY`] over
/// at least [`QUIET_SPEAKER_MIN_TURNS`] turns of a second or more). A turn is one of `units`, and
/// it belongs to the id showing most of its line time. `named` holds the ids shown whatever they
/// hold (a name, automatic or a reader's, or a line a reader moved onto them): they count as shown
/// and are never candidates. Turns are read in order and the result is sorted, so neither depends
/// on map order.
pub(crate) fn quiet_speakers(rows: &[Row], units: &[Unit], named: &HashSet<&str>) -> Vec<String> {
    let floor = speaker_floor_ms(covered_ms(
        rows.iter().map(|row| (row.start_ms, row.end_ms)).collect(),
    ));
    let mut spans: HashMap<&str, Vec<(i64, i64)>> = HashMap::new();
    let mut unit_owner: BTreeMap<usize, HashMap<&str, i64>> = BTreeMap::new();
    for row in rows {
        let Some(id) = row.display.displayed.as_deref() else {
            continue;
        };
        spans
            .entry(id)
            .or_default()
            .push((row.start_ms, row.end_ms));
        for &(unit, ms) in &row.units {
            *unit_owner.entry(unit).or_default().entry(id).or_default() += ms;
        }
    }
    let held: HashMap<&str, i64> = spans
        .into_iter()
        .map(|(id, spans)| (id, covered_ms(spans)))
        .collect();
    let mut voices: HashMap<&str, Vec<(usize, Vec<f32>)>> = HashMap::new();
    for (unit, owners) in unit_owner {
        let Some(observation) = units.get(unit).and_then(|u| u.observation.as_ref()) else {
            continue;
        };
        let Some(voice) = unit_length(observation.embedding.clone()) else {
            continue;
        };
        if let Some((id, _)) = owners
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        {
            voices
                .entry(id)
                .or_default()
                .push((observation.voiced, voice));
        }
    }
    let average = |lines: &[(usize, Vec<f32>)]| -> Option<Vec<f32>> {
        let mut acc = vec![0.0f32; lines.first()?.1.len()];
        for (voiced, voice) in lines {
            for (a, x) in acc.iter_mut().zip(voice) {
                *a += *voiced as f32 * x;
            }
        }
        unit_length(acc)
    };
    let shown: Vec<Vec<f32>> = held
        .iter()
        .filter(|(id, ms)| named.contains(*id) || **ms >= floor)
        .filter_map(|(id, _)| voices.get(id).and_then(|lines| average(lines)))
        .collect();
    let mut quiet: Vec<String> = held
        .iter()
        .filter(|(id, ms)| !named.contains(*id) && **ms < floor && **ms >= QUIET_SPEAKER_MIN_MS)
        .filter(|(id, _)| {
            let Some(lines) = voices.get(*id) else {
                return false;
            };
            let Some(voice) = average(lines) else {
                return false;
            };
            let distinct = shown
                .iter()
                .all(|other| dot(&voice, other) < QUIET_SPEAKER_MAX_SIMILARITY);
            let long: Vec<&Vec<f32>> = lines
                .iter()
                .filter(|(voiced, _)| *voiced >= ONE_SECOND)
                .map(|(_, voice)| voice)
                .collect();
            if long.len() < QUIET_SPEAKER_MIN_TURNS {
                return false;
            }
            let mut sum = 0.0f32;
            let mut pairs = 0usize;
            for (i, a) in long.iter().enumerate() {
                for b in &long[i + 1..] {
                    sum += dot(a, b);
                    pairs += 1;
                }
            }
            distinct && sum / pairs as f32 >= QUIET_SPEAKER_MIN_SELF_SIMILARITY
        })
        .map(|(id, _)| (*id).to_string())
        .collect();
    quiet.sort();
    quiet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker_engine::live_rows::stable_ids::RowDisplay;
    use crate::speaker_engine::row_attribution::RowObservation;

    fn voice(parts: &[(usize, f32)]) -> Vec<f32> {
        let mut v = vec![0.0f32; 256];
        for &(axis, x) in parts {
            v[axis] = x;
        }
        unit_length(v).expect("a voice")
    }

    /// One planned line: its id, bounds, voice and how many samples of it were voiced.
    struct Line {
        id: &'static str,
        start_ms: i64,
        end_ms: i64,
        voice: Vec<f32>,
        voiced: usize,
    }

    /// Two people taking turns on 200 lines of 3 s each (600 s, so the floor is 18 s), then
    /// `extra`. Each line is a unit of its own.
    fn meeting(extra: Vec<Line>) -> (Vec<Row>, Vec<Unit>) {
        let mut lines: Vec<Line> = (0..200)
            .map(|i| Line {
                id: if i % 2 == 0 { "S1" } else { "S2" },
                start_ms: i as i64 * 3_000,
                end_ms: i as i64 * 3_000 + 3_000,
                voice: voice(&[(i % 2, 1.0)]),
                voiced: 48_000,
            })
            .collect();
        lines.extend(extra);
        let units = lines
            .iter()
            .map(|l| Unit {
                start_ms: l.start_ms,
                end_ms: l.end_ms,
                observation: Some(RowObservation {
                    embedding: l.voice.clone(),
                    voiced: l.voiced,
                }),
                closed: true,
            })
            .collect();
        let rows = lines
            .iter()
            .enumerate()
            .map(|(i, l)| row(l.id, l.start_ms, l.end_ms, vec![(i, l.end_ms - l.start_ms)]))
            .collect();
        (rows, units)
    }

    /// A row shown as `id` over `units`.
    fn row(id: &str, start_ms: i64, end_ms: i64, units: Vec<(usize, i64)>) -> Row {
        Row {
            id: format!("r{start_ms}"),
            start_ms,
            end_ms,
            units,
            display: RowDisplay {
                displayed: Some(id.to_string()),
                ..RowDisplay::default()
            },
            committed_ms: end_ms,
            locked: None,
            lock_votes: false,
        }
    }

    /// `n` lines of `ms` each from 700 s, shown as `id`, in `voice_of(i)`.
    fn lines(
        id: &'static str,
        n: usize,
        ms: i64,
        voice_of: impl Fn(usize) -> Vec<f32>,
    ) -> Vec<Line> {
        (0..n)
            .map(|i| {
                let start = 700_000 + i as i64 * (ms + 500);
                Line {
                    id,
                    start_ms: start,
                    end_ms: start + ms,
                    voice: voice_of(i),
                    voiced: (ms * 16) as usize,
                }
            })
            .collect()
    }

    /// `lines` moved `by_ms` later.
    fn shifted(lines: Vec<Line>, by_ms: i64) -> Vec<Line> {
        lines
            .into_iter()
            .map(|mut l| {
                l.start_ms += by_ms;
                l.end_ms += by_ms;
                l
            })
            .collect()
    }

    fn quiet(extra: Vec<Line>, named: &[&str]) -> Vec<String> {
        let (rows, units) = meeting(extra);
        quiet_speakers(&rows, &units, &named.iter().copied().collect())
    }

    #[test]
    fn a_quiet_speaker_whose_voice_is_its_own_is_reported() {
        // 12 s against an 18 s floor, a voice unlike both people, its four turns alike.
        let got = quiet(lines("S3", 4, 3_000, |_| voice(&[(5, 1.0)])), &[]);
        assert_eq!(got, vec!["S3".to_string()]);
    }

    #[test]
    fn a_quiet_speaker_needs_ten_seconds() {
        // 9 s: three lines of 3 s, otherwise the same.
        assert!(quiet(lines("S3", 3, 3_000, |_| voice(&[(5, 1.0)])), &[]).is_empty());
        // 10 s exactly is enough.
        let ten = quiet(lines("S3", 4, 2_500, |_| voice(&[(5, 1.0)])), &[]);
        assert_eq!(ten, vec!["S3".to_string()]);
    }

    #[test]
    fn a_quiet_speaker_close_to_a_shown_voice_is_not_reported() {
        // Plain cosine 0.40 to the first person, over the 0.35 bar; and 0.30, under it.
        let near = |cos: f32| move |_: usize| voice(&[(0, cos), (5, (1.0 - cos * cos).sqrt())]);
        assert!(quiet(lines("S3", 4, 3_000, near(0.40)), &[]).is_empty());
        assert_eq!(
            quiet(lines("S3", 4, 3_000, near(0.30)), &[]),
            vec!["S3".to_string()]
        );
    }

    #[test]
    fn a_group_whose_turns_do_not_sound_alike_is_not_reported() {
        // Four turns in four unrelated voices: unlike everyone shown, but no voice of its own.
        assert!(quiet(lines("S3", 4, 3_000, |i| voice(&[(5 + i, 1.0)])), &[]).is_empty());
        // Turns at plain cosine 0.50 to each other pass the 0.45 bar.
        let alike = |i: usize| voice(&[(5, 0.5f32.sqrt()), (6 + i, 0.5f32.sqrt())]);
        assert_eq!(
            quiet(lines("S3", 4, 3_000, alike), &[]),
            vec!["S3".to_string()]
        );
    }

    #[test]
    fn a_quiet_speaker_needs_three_turns_of_a_second_or_more() {
        // Two 4 s turns and four 0.6 s ones: 10.4 s, but only two turns are long enough.
        let mut extra = lines("S3", 2, 4_000, |_| voice(&[(5, 1.0)]));
        extra.extend(shifted(lines("S3", 4, 600, |_| voice(&[(5, 1.0)])), 20_000));
        assert!(quiet(extra, &[]).is_empty());
    }

    #[test]
    fn a_quiet_speakers_voice_weighs_each_turn_by_its_length() {
        // Three 3 s turns in a voice of its own and two 0.5 s turns in the first person's voice,
        // 10 s in all. Weighted by length, the average sits at plain cosine 0.11 to the first
        // person and is its own; counted turn by turn it would sit at 0.55.
        let mut extra = lines("S3", 3, 3_000, |_| voice(&[(5, 1.0)]));
        extra.extend(shifted(lines("S3", 2, 500, |_| voice(&[(0, 1.0)])), 20_000));
        assert_eq!(quiet(extra, &[]), vec!["S3".to_string()]);
    }

    #[test]
    fn a_turn_under_two_speakers_belongs_to_the_one_with_more_of_it() {
        // An 8 s turn in the first person's voice lies 7 s under their line and 1 s under the
        // quiet speaker's. It is the first person's, so the quiet voice stays its own. "A3"
        // sorts before "S1" and "S3" after it, so only the time can decide.
        for quiet_id in ["A3", "S3"] {
            let (mut rows, mut units) = meeting(lines(quiet_id, 4, 3_000, |_| voice(&[(5, 1.0)])));
            let turn = units.len();
            units.push(Unit {
                start_ms: 800_000,
                end_ms: 808_000,
                observation: Some(RowObservation {
                    embedding: voice(&[(0, 1.0)]),
                    voiced: 128_000,
                }),
                closed: true,
            });
            rows.push(row("S1", 800_000, 807_000, vec![(turn, 7_000)]));
            rows.push(row(quiet_id, 807_000, 808_000, vec![(turn, 1_000)]));
            assert_eq!(
                quiet_speakers(&rows, &units, &HashSet::new()),
                vec![quiet_id.to_string()]
            );
        }
    }

    #[test]
    fn a_named_speaker_is_never_reported_and_counts_as_shown() {
        let named = quiet(lines("S3", 4, 3_000, |_| voice(&[(5, 1.0)])), &["S3"]);
        assert!(named.is_empty());
        // A named speaker holding only 3 s is shown all the same, so a quiet voice close to it
        // is not unlike everyone shown.
        let mut extra = lines("N1", 1, 3_000, |_| voice(&[(5, 1.0)]));
        extra.extend(shifted(
            lines("S3", 4, 3_000, |_| voice(&[(5, 1.0)])),
            10_000,
        ));
        assert!(quiet(extra, &["N1"]).is_empty());
    }

    #[test]
    fn a_speaker_holding_the_floor_is_not_a_quiet_one() {
        // 21 s against an 18 s floor: it is shown anyway.
        assert!(quiet(lines("S3", 7, 3_000, |_| voice(&[(5, 1.0)])), &[]).is_empty());
    }

    #[test]
    fn a_voice_that_is_not_a_number_reports_nobody() {
        let mut broken = voice(&[(5, 1.0)]);
        broken[9] = f32::NAN;
        assert!(quiet(lines("S3", 4, 3_000, |_| broken.clone()), &[]).is_empty());
    }
}
