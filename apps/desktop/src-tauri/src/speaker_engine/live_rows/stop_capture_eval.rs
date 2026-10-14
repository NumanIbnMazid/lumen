//! The pass at Stop, repeated from what the app's engine held, with one input swapped at a time
//! for what the replay bench would have given it (LUM-0333).
//!
//! A replay of the lines a meeting saved does not end with the speakers the app saved. The pass
//! at Stop groups a meeting from each unit's span and voice and from what the speaker-change
//! model heard between units, so one of those differs between the app and the bench. This reads
//! the app's own capture ([`super::stop_capture`]), repeats the pass on it (which must give the
//! app's speakers back, or the capture is incomplete), then runs it again with the voices heard
//! from the audio file, with the speaker changes read from the audio file, and with both, and
//! says how far each moves the result from the app's and against the reference.
//!
//! One more input differs between the app and a bench replay and has an arm of its own: what
//! each line showed before Stop. A line the pass cannot place keeps it, and which group takes a
//! speaker's name goes by the line time each group holds of each shown speaker.
//!
//! The app and the file do not keep one clock in a driven run. The app is already streaming
//! while it loads the file, so its lines sit later than their audio (by 4 to 6 s for a long
//! file), and it loses a few seconds whenever the vendor ends a session and it has to wait to
//! reconnect. Read at the app's times, the file gives the voices of whoever spoke seconds
//! later, and the reference is scored against the wrong lines. So the clock is an input here
//! (`LUMEN_LRA_CLOCK`), and the scan finds it from the voices alone.
//!
//! The units themselves are not swapped here: a replay of saved lines cuts its own, and only a
//! whole replay can show what that changes (`LUMEN_LRA_CAPTURE` with the app's capture cuts
//! the app's units and fails if it does not).
//!
//! ```text
//! LUMEN_LRA_ENGINE_CAPTURE=… the file the app wrote (speaker-engine-at-stop.json)
//! LUMEN_LRA_WAV=…            the audio that played as the microphone, 16 kHz mono
//! LUMEN_LRA_TRUTH=…          [{start,end,speaker}] reference segments (seconds)
//! LUMEN_LRA_CLOCK=…          how far the app's clock ran ahead of the audio file: `<lead_ms>`,
//!                            or `<from_ms>:<lead_ms>,…` when it changed during the run
//!                            (default: one clock). The capture is moved onto the file's
//!                            clock before anything else
//! LUMEN_LRA_CLOCK_SCAN=1     print, for every ten minutes of the meeting, the lead at which
//!                            the app's voices and the file's are most alike, to find the
//!                            clock or to check the one given
//! LUMEN_LRA_REPLAY_CAPTURE=… optional: what a whole replay of this capture held at Stop (its
//!                            `LUMEN_LRA_ENGINE_CAPTURE_OUT`, run with the same clock). Adds
//!                            an arm that also gives the pass the replay's live history, and
//!                            says how far that ends like the replay itself
//! LUMEN_LRA_LABEL=…          free-text label printed with every line
//! ```

use std::collections::BTreeSet;
use std::path::Path;

use super::eval::{apply_show_floor, env, score, Replay, ReplayRow, ShowFloor, TruthSegment};
use super::stable_ids::max_weight_assignment;
use super::stop_capture::StopCapture;
use super::LiveRowAttributor;
use crate::speaker_engine::embedder::{self, SpeakerEmbedder};
use crate::speaker_engine::row_attribution::{
    self, LibraryEvidence, LocalEvidence, Opts, RowObservation, SAMPLE_RATE,
};
use crate::speaker_engine::segmentation::PyannoteSegmenter;

/// The speaker floor the app applies at Stop, as the bench models it (LUM-0318).
const STOP_FLOOR: ShowFloor = ShowFloor::Growing {
    pct: row_attribution::SPEAKER_FLOOR_SHARE_PERCENT as f64,
    min_ms: row_attribution::SPEAKER_FLOOR_MIN_MS,
    max_ms: row_attribution::SPEAKER_FLOOR_MAX_MS,
};

/// The capture's lines in its own order, for scoring.
fn lines(capture: &StopCapture) -> Vec<ReplayRow> {
    capture
        .rows
        .iter()
        .map(|row| ReplayRow {
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            arrival_ms: row.committed_ms,
            turn: None,
        })
        .collect()
}

/// What the lines show after the pass at Stop on `a`, and the quiet speakers it reported.
fn finish(
    a: &mut LiveRowAttributor,
    capture: &StopCapture,
    evidence: &LocalEvidence,
) -> (Vec<Option<String>>, Vec<String>) {
    let library = LibraryEvidence {
        profiles: &capture.library,
        negatives: &capture.library_negatives,
    };
    let mut minted = 0;
    let outcome = a
        .finish(
            library,
            &evidence.separations,
            &evidence.agreements,
            &evidence.voices,
            &|| false,
            || {
                minted += 1;
                format!("again-{minted}")
            },
        )
        .expect("the pass at Stop");
    let mut shown: Vec<Option<String>> = a
        .rows()
        .iter()
        .map(|row| row.display.displayed.clone())
        .collect();
    fold(&mut shown, &outcome.absorbed);
    (shown, outcome.quiet_speakers)
}

/// Every line of a speaker the pass folded into another shows the other, as the app's
/// transcript does once the pass is on it. A line the pass could not place keeps the speaker
/// it showed, so without this it would still show the one that is gone.
pub(super) fn fold(shown: &mut [Option<String>], absorbed: &[(String, String)]) {
    for (from, into) in absorbed {
        for id in shown.iter_mut().flatten() {
            if id == from {
                id.clone_from(into);
            }
        }
    }
}

/// Line time (ms) on which two labellings of the same lines agree, and all line time, once the
/// speakers of one are matched one to one with the other's. A line that shows nobody in both
/// agrees; nobody in one and a speaker in the other does not.
pub(super) fn agreement(
    line_ms: &[i64],
    left: &[Option<String>],
    right: &[Option<String>],
) -> (i64, i64) {
    let ids = |shown: &[Option<String>]| -> Vec<String> {
        shown
            .iter()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let (left_ids, right_ids) = (ids(left), ids(right));
    let mut weights = vec![vec![0.0; right_ids.len()]; left_ids.len()];
    let (mut same, mut total) = (0i64, 0i64);
    for ((ms, l), r) in line_ms.iter().zip(left).zip(right) {
        total += ms;
        match (l, r) {
            (None, None) => same += ms,
            (Some(l), Some(r)) => {
                let i = left_ids.binary_search(l).expect("left id");
                let j = right_ids.binary_search(r).expect("right id");
                weights[i][j] += *ms as f64;
            }
            _ => {}
        }
    }
    for (i, j) in max_weight_assignment(&weights).into_iter().enumerate() {
        if let Some(j) = j {
            same += weights[i][j] as i64;
        }
    }
    (same, total)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    dot / (norm(a) * norm(b)).max(f32::MIN_POSITIVE)
}

/// Each unit's voice as the bench hears it: its whole span, from the audio file.
fn voices_from_file(
    pcm: &[f32],
    capture: &StopCapture,
    embedder: &SpeakerEmbedder,
    opts: Opts,
) -> Vec<Option<RowObservation>> {
    capture
        .units
        .iter()
        .map(|unit| {
            let samples = row_attribution::row_samples(pcm, unit.start_ms, unit.end_ms);
            row_attribution::observe_row_samples(samples, embedder, opts)
                .filter(|heard| crate::speaker_engine::is_usable_embedding(&heard.embedding))
        })
        .collect()
}

/// What the speaker-change model hears under the units in the audio file, read as the bench
/// reads it at Stop.
fn evidence_from_file(
    pcm: &[f32],
    a: &LiveRowAttributor,
    segmenter: &PyannoteSegmenter,
) -> LocalEvidence {
    let stream_end_ms = i64::try_from(pcm.len() * 1000 / SAMPLE_RATE).unwrap_or(i64::MAX);
    let heard = super::runtime::heard_samples(a.units(), stream_end_ms);
    let mut windows = super::runtime::WindowCache::default();
    super::runtime::read_local_evidence(a.units(), heard, true, &mut windows, |start, end| {
        pcm.get(start..end).map(|pcm| segmenter.read_context(pcm))
    })
}

#[derive(Debug, serde::Serialize)]
struct Arm {
    arm: &'static str,
    /// Share of line time under the same speaker as the app's own pass.
    same_as_app_pct: f64,
    differs_from_app_s: f64,
    right_pct: f64,
    wrong_pct: f64,
    nobody_pct: f64,
    /// Speakers left after the floor at Stop.
    shown: usize,
    /// Speakers the pass put on lines, before the floor.
    groups: usize,
}

#[allow(clippy::too_many_arguments)]
fn judge(
    arm: &'static str,
    label: &str,
    scoring_lines: &[ReplayRow],
    truth: &[TruthSegment],
    named: &std::collections::HashMap<String, String>,
    app: &[Option<String>],
    shown: Vec<Option<String>>,
    quiet_speakers: Vec<String>,
) -> Arm {
    let line_ms: Vec<i64> = scoring_lines
        .iter()
        .map(|line| (line.end_ms - line.start_ms).max(0))
        .collect();
    let (same, total) = agreement(&line_ms, app, &shown);
    let groups = shown.iter().flatten().collect::<BTreeSet<_>>().len();
    let mut replay = Replay {
        snapshots: Vec::new(),
        verdicts: Vec::new(),
        names: Vec::new(),
        arrival: scoring_lines.iter().map(|line| line.arrival_ms).collect(),
        final_display: shown,
        final_names: std::collections::HashMap::new(),
        flips: 0,
        passes: 0,
        refused: 0,
        absorbed: Vec::new(),
        units: Vec::new(),
        quiet_speakers,
        final_covered_all: true,
        final_pass: std::time::Duration::ZERO,
        live_passes: Vec::new(),
        folds: 0,
        fold_moves: 0,
        left_to_window: (0, [0; 4]),
    };
    // A speaker the reader or the library named is shown whatever it holds, so the floor is
    // applied with those names in place; the score then matches every speaker to a person by
    // the lines it holds, named or not, since nobody in the reference is enrolled by name.
    replay.final_names.clone_from(named);
    apply_show_floor(&mut replay, scoring_lines, STOP_FLOOR);
    replay.final_names.clear();
    let s = score(scoring_lines, truth, &replay, &[]);
    let result = Arm {
        arm,
        same_as_app_pct: 100.0 * same as f64 / (total.max(1)) as f64,
        differs_from_app_s: (total - same) as f64 / 1000.0,
        right_pct: s.final_correct_pct,
        wrong_pct: s.final_wrong_pct,
        nobody_pct: s.final_unnamed_pct,
        shown: s.final_clusters,
        groups,
    };
    println!(
        "ECR {label} arm={arm}: same as the app {:.1}% ({:.0} s differ) | right {:.1}% wrong {:.1}% nobody {:.1}% | shown {} of {} groups",
        result.same_as_app_pct,
        result.differs_from_app_s,
        result.right_pct,
        result.wrong_pct,
        result.nobody_pct,
        result.shown,
        result.groups
    );
    result
}

fn pairs(found: &[(usize, usize)]) -> BTreeSet<(usize, usize)> {
    found.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect()
}

#[test]
#[ignore = "needs the installed speaker models, an engine capture and its audio; see module docs"]
fn the_pass_at_stop_from_an_engine_capture() {
    let label = env("LUMEN_LRA_LABEL").unwrap_or_default();
    let clock = super::eval::file_clock();
    // As the app wrote it, for the clock scan; everything else reads it on the file's clock.
    let as_written = StopCapture::read(Path::new(
        &env("LUMEN_LRA_ENGINE_CAPTURE").expect("LUMEN_LRA_ENGINE_CAPTURE"),
    ));
    let capture = as_written.clone().onto(&clock);
    let pcm = crate::speaker_engine::der_eval::load_16k(Path::new(
        &env("LUMEN_LRA_WAV").expect("LUMEN_LRA_WAV"),
    ))
    .expect("meeting wav");
    let truth: Vec<TruthSegment> = serde_json::from_slice(
        &std::fs::read(env("LUMEN_LRA_TRUTH").expect("LUMEN_LRA_TRUTH")).expect("truth"),
    )
    .expect("truth segments");
    let embedder =
        SpeakerEmbedder::load(&embedder::embedding_model_path().expect("embedding model"))
            .expect("load embedder");
    let segmenter = PyannoteSegmenter::load(
        &crate::speaker_engine::segmentation::segmentation_model_path()
            .expect("segmentation model"),
    )
    .expect("load segmenter");
    let opts = Opts::default();
    assert!(
        capture
            .voice_model
            .as_deref()
            .is_none_or(|model| model == embedder::EMBEDDING_MODEL_TAG),
        "the capture's voices are another model's ({:?}); they cannot be compared with this build's",
        capture.voice_model
    );
    // Speakers shown whatever they hold: the reader's and the library's, as they stood after
    // the app's pass.
    let mut named: std::collections::HashMap<String, String> = capture
        .named_by_library
        .iter()
        .map(|(id, profile)| (id.clone(), profile.clone()))
        .collect();
    for (id, profile) in &capture.result.names {
        match profile {
            Some(profile) => named.insert(id.clone(), profile.clone()),
            None => named.remove(id),
        };
    }
    for id in capture.named_by_reader.keys() {
        named.entry(id.clone()).or_default();
    }
    let scoring_lines = lines(&capture);
    let mut app: Vec<Option<String>> = capture
        .rows
        .iter()
        .map(|row| row.shown_after.clone())
        .collect();
    fold(&mut app, &capture.result.absorbed);
    let line_s = |keep: &dyn Fn(usize) -> bool| -> f64 {
        let ms: i64 = capture
            .rows
            .iter()
            .filter(|row| row.units.iter().any(|&(unit, _)| keep(unit)))
            .map(|row| (row.end_ms - row.start_ms).max(0))
            .sum();
        ms as f64 / 1000.0
    };
    println!(
        "ECR {label} capture: {} units, {} lines ({:.0} s of lines), stream end {} ms, live window {} units, the app's pass took {} ms, clock {}",
        capture.units.len(),
        capture.rows.len(),
        line_s(&|_| true),
        capture.stream_end_ms,
        capture.live_window_units,
        capture.result.pass_ms,
        env("LUMEN_LRA_CLOCK").unwrap_or_else(|| "as the app's".into())
    );

    // While the meeting ran: speakers on lines about every ten minutes, and how many of them
    // the reader saw, counting a speaker from the moment its lines first held the floor as it
    // stood then (the roster keeps a number once given). Then the window and the pass time.
    if !capture.live.is_empty() {
        let mut promoted: BTreeSet<&str> = BTreeSet::new();
        let mut marks: Vec<String> = Vec::new();
        let mut next_mark = 0i64;
        for sample in &capture.live {
            let lines: i64 = sample.shown.iter().map(|(_, ms)| ms).sum::<i64>() + sample.nobody_ms;
            let floor = (lines * row_attribution::SPEAKER_FLOOR_SHARE_PERCENT / 100).clamp(
                row_attribution::SPEAKER_FLOOR_MIN_MS,
                row_attribution::SPEAKER_FLOOR_MAX_MS,
            );
            for (id, ms) in &sample.shown {
                if *ms >= floor {
                    promoted.insert(id.as_str());
                }
            }
            if sample.at_ms >= next_mark {
                let seen = sample
                    .shown
                    .iter()
                    .filter(|(id, _)| promoted.contains(id.as_str()))
                    .count();
                marks.push(format!(
                    "{}min:{}/{} w{}/{} {}ms",
                    sample.at_ms / 60_000,
                    seen,
                    sample.shown.len(),
                    sample.pass_units,
                    sample.window_units,
                    sample.pass_ms
                ));
                next_mark = sample.at_ms + 600_000;
            }
        }
        let mut pass_ms: Vec<u64> = capture.live.iter().map(|sample| sample.pass_ms).collect();
        pass_ms.sort_unstable();
        let windows: Vec<usize> = capture
            .live
            .iter()
            .map(|sample| sample.window_units)
            .collect();
        println!(
            "ECR {label} while recording ({} samples; minute:seen/on lines, units the pass took/the cap, pass time): {}",
            capture.live.len(),
            marks.join(" | ")
        );
        println!(
            "ECR {label} live window: smallest {} units, at the end {}; a sampled pass took {} ms in the middle and {} ms at most",
            windows.iter().min().copied().unwrap_or(0),
            windows.last().copied().unwrap_or(0),
            pass_ms[pass_ms.len() / 2],
            pass_ms.last().copied().unwrap_or(0)
        );
    }

    // What the lines showed just before Stop, every speaker counted: the live view as the
    // meeting ended.
    {
        let before: Vec<Option<String>> = capture
            .rows
            .iter()
            .map(|row| row.shown_before.clone())
            .collect();
        let line_ms: Vec<i64> = scoring_lines
            .iter()
            .map(|line| (line.end_ms - line.start_ms).max(0))
            .collect();
        let (same, total) = agreement(&line_ms, &app, &before);
        let speakers = before.iter().flatten().collect::<BTreeSet<_>>().len();
        let replay = Replay {
            snapshots: Vec::new(),
            verdicts: Vec::new(),
            names: Vec::new(),
            arrival: scoring_lines.iter().map(|line| line.arrival_ms).collect(),
            final_display: before,
            final_names: std::collections::HashMap::new(),
            flips: 0,
            passes: 0,
            refused: 0,
            absorbed: Vec::new(),
            units: Vec::new(),
            quiet_speakers: Vec::new(),
            final_covered_all: true,
            final_pass: std::time::Duration::ZERO,
            live_passes: Vec::new(),
            folds: 0,
            fold_moves: 0,
            left_to_window: (0, [0; 4]),
        };
        let s = score(&scoring_lines, &truth, &replay, &[]);
        println!(
            "ECR {label} just before Stop: {speakers} speakers on lines | right {:.1}% wrong {:.1}% nobody {:.1}% with every speaker counted | {:.1}% of line time under the speaker the pass at Stop then gave it",
            s.final_correct_pct,
            s.final_wrong_pct,
            s.final_unnamed_pct,
            100.0 * same as f64 / total.max(1) as f64
        );
    }

    // The app's own result, scored as every arm is.
    let mut arms = vec![judge(
        "app",
        &label,
        &scoring_lines,
        &truth,
        &named,
        &app,
        app.clone(),
        capture.result.quiet_speakers.clone(),
    )];

    // The pass again on exactly what the app held, on the app's own clock. It must give the
    // app's speakers back, or the file is incomplete; no clock comes into that.
    let app_evidence = capture.local_evidence();
    let mut a = as_written.attributor(opts);
    let (shown, quiet) = finish(&mut a, &as_written, &app_evidence);
    arms.push(judge(
        "repeat",
        &label,
        &scoring_lines,
        &truth,
        &named,
        &app,
        shown,
        quiet,
    ));

    // The same on the capture moved onto the file's clock, which every swap below starts from.
    // One lead changes nothing the pass reads; a step of the clock can (see `onto`).
    let straddled = as_written
        .units
        .iter()
        .filter(|unit| clock.lead_at(unit.start_ms) != clock.lead_at(unit.end_ms))
        .count();
    let split = as_written
        .rows
        .iter()
        .filter(|row| {
            row.units.iter().any(|&(unit, _)| {
                clock.lead_at(as_written.units[unit].start_ms) != clock.lead_at(row.start_ms)
            })
        })
        .count();
    if let Some(&(first, _)) = clock.steps().first().filter(|(from, _)| *from > 0) {
        println!(
            "ECR {label} clock: nothing is known before {first} ms, so that stretch stays on the app's clock"
        );
    }
    let mut a = capture.attributor(opts);
    let (shown, quiet) = finish(&mut a, &capture, &app_evidence);
    arms.push(judge(
        "repeat-on-the-files-clock",
        &label,
        &scoring_lines,
        &truth,
        &named,
        &app,
        shown,
        quiet,
    ));

    // Lines the pass cannot place keep the speaker they showed before it, so part of what the
    // app saved is carried over from the meeting as it ran, and a bench replay shows other
    // speakers before Stop. How much: the lines with no voice under them that show after the
    // pass exactly what they showed before, and the pass again with every uncorrected line
    // showing nobody.
    let unheard = |row: &super::stop_capture::CapturedRow| {
        row.units
            .iter()
            .all(|&(unit, _)| capture.units[unit].voice.is_none())
    };
    let carried: Vec<&super::stop_capture::CapturedRow> = capture
        .rows
        .iter()
        .filter(|row| unheard(row) && row.shown_after.is_some())
        .filter(|row| row.shown_after == row.shown_before)
        .collect();
    println!(
        "ECR {label} carried over: {} lines with no voice under them ({:.1} s) show after the pass what they showed before it; {} lines have no voice under them in all",
        carried.len(),
        carried
            .iter()
            .map(|row| (row.end_ms - row.start_ms).max(0))
            .sum::<i64>() as f64
            / 1000.0,
        capture.rows.iter().filter(|row| unheard(row)).count()
    );
    let mut nothing_shown = as_written.clone();
    for row in nothing_shown.rows.iter_mut().filter(|row| !row.corrected) {
        row.shown_before = None;
    }
    let mut a = nothing_shown.attributor(opts);
    let (shown, quiet) = finish(&mut a, &as_written, &app_evidence);
    arms.push(judge(
        "nothing-shown-before",
        &label,
        &scoring_lines,
        &truth,
        &named,
        &app,
        shown,
        quiet,
    ));

    // What the bench would have heard for the same units.
    let file_voices = voices_from_file(&pcm, &capture, &embedder, opts);
    let file_evidence = evidence_from_file(&pcm, &capture.attributor(opts), &segmenter);

    let app_has = |unit: usize| capture.units[unit].voice.is_some();
    let file_has = |unit: usize| file_voices[unit].is_some();
    let count =
        |keep: &dyn Fn(usize) -> bool| (0..capture.units.len()).filter(|&u| keep(u)).count();
    println!(
        "ECR {label} voices: the app heard {} of {} units, the file gives {}; both {}, the app only {} ({:.0} s of lines), the file only {} ({:.0} s of lines), neither {}",
        count(&app_has),
        capture.units.len(),
        count(&file_has),
        count(&|u| app_has(u) && file_has(u)),
        count(&|u| app_has(u) && !file_has(u)),
        line_s(&|u| app_has(u) && !file_has(u)),
        count(&|u| !app_has(u) && file_has(u)),
        line_s(&|u| !app_has(u) && file_has(u)),
        count(&|u| !app_has(u) && !file_has(u)),
    );
    let mut alike: Vec<f32> = Vec::new();
    let mut shorter = 0usize;
    for (unit, heard) in capture.units.iter().zip(&file_voices) {
        if let (Some(app_voice), Some(app_voiced), Some(file)) = (&unit.voice, unit.voiced, heard) {
            alike.push(cosine(app_voice, &file.embedding));
            if (app_voiced as f64) < 0.9 * file.voiced as f64 {
                shorter += 1;
            }
        }
    }
    alike.sort_by(f32::total_cmp);
    let at = |share: f64| {
        alike
            .get(((alike.len() as f64 - 1.0) * share).round() as usize)
            .copied()
            .unwrap_or(f32::NAN)
    };
    println!(
        "ECR {label} voices heard by both: cosine between the app's and the file's, lowest tenth {:.3}, median {:.3}, highest tenth {:.3}; under 0.9 in {} of {}; the app's voice came from under nine tenths of the file's audio in {}",
        at(0.1),
        at(0.5),
        at(0.9),
        alike.iter().filter(|c| **c < 0.9).count(),
        alike.len(),
        shorter
    );
    if env("LUMEN_LRA_CLOCK_SCAN").as_deref() == Some("1") {
        // Ten minutes at a time, on the app's clock: the lead at which the voices the app
        // heard under its longer units are most like the file's, found coarse to fine.
        const STRETCH_MS: i64 = 600_000;
        const SAMPLED: usize = 24;
        let alike_at = |units: &[usize], lead_of: &dyn Fn(i64) -> i64| -> f32 {
            let (mut sum, mut heard) = (0.0, 0usize);
            for &u in units {
                let unit = &as_written.units[u];
                let lead_ms = lead_of(unit.start_ms);
                let samples = row_attribution::row_samples(
                    &pcm,
                    unit.start_ms - lead_ms,
                    unit.end_ms - lead_ms,
                );
                if let (Some(app_voice), Some(file)) = (
                    &unit.voice,
                    row_attribution::observe_row_samples(samples, &embedder, opts),
                ) {
                    sum += cosine(app_voice, &file.embedding);
                    heard += 1;
                }
            }
            sum / heard.max(1) as f32
        };
        let alike = |units: &[usize], lead_ms: i64| alike_at(units, &|_| lead_ms);
        let mut from_ms = 0;
        while from_ms < as_written.stream_end_ms {
            let stretch: Vec<usize> = (0..as_written.units.len())
                .filter(|&u| {
                    let unit = &as_written.units[u];
                    unit.voice.is_some()
                        && (from_ms..from_ms + STRETCH_MS).contains(&unit.start_ms)
                        && unit.end_ms - unit.start_ms >= 2_000
                })
                .collect();
            let sample: Vec<usize> = stretch
                .iter()
                .copied()
                .step_by(stretch.len().div_ceil(SAMPLED).max(1))
                .collect();
            if !sample.is_empty() {
                let best = |leads: &mut dyn Iterator<Item = i64>| -> (f32, i64) {
                    leads
                        .map(|lead| (alike(&sample, lead), lead))
                        .max_by(|a, b| a.0.total_cmp(&b.0))
                        .expect("leads to try")
                };
                let (_, coarse) = best(&mut (-12..=12).map(|k| k * 1_000));
                let (_, nearer) = best(&mut (-4..=4).map(|k| coarse + k * 200));
                let (cosine_there, lead) = best(&mut (-3..=3).map(|k| nearer + k * 50));
                // Each unit at the lead the clock gives it: a stretch can hold a step.
                println!(
                    "ECR {label} clock from {:>3} min: the app's voices are most like the file's with the app {lead} ms ahead (mean cosine {cosine_there:.3} over {} units; {:.3} at the clock given)",
                    from_ms / 60_000,
                    sample.len(),
                    alike_at(&sample, &|start_ms| clock.lead_at(start_ms))
                );
            }
            from_ms += STRETCH_MS;
        }
    }
    let (app_apart, file_apart) = (
        pairs(&capture.separations),
        pairs(&file_evidence.separations),
    );
    let (app_alike, file_alike) = (pairs(&capture.agreements), pairs(&file_evidence.agreements));
    let counts_differ = capture
        .voices
        .iter()
        .zip(&file_evidence.voices)
        .filter(|(app, file)| **app != (file.one, file.two))
        .count();
    println!(
        "ECR {label} speaker changes: pairs heard as two people, the app {} and the file {} ({} in both); as one person, the app {} and the file {} ({} in both); units whose one-voice and two-voice counts differ {} of {}",
        app_apart.len(),
        file_apart.len(),
        app_apart.intersection(&file_apart).count(),
        app_alike.len(),
        file_alike.len(),
        app_alike.intersection(&file_alike).count(),
        counts_differ,
        capture.units.len()
    );

    // One input swapped at a time.
    let swapped = |voices: &dyn Fn(usize) -> bool, evidence: &LocalEvidence| {
        let mut a = capture.attributor(opts);
        for unit in (0..capture.units.len()).filter(|&u| voices(u)) {
            a.units[unit].observation = file_voices[unit].clone();
        }
        finish(&mut a, &capture, evidence)
    };
    type Swap<'a> = (
        &'static str,
        Box<dyn Fn(usize) -> bool + 'a>,
        &'a LocalEvidence,
    );
    let swaps: Vec<Swap> = vec![
        ("file-voices", Box::new(|_| true), &app_evidence),
        // Only where both heard a voice: a unit the app heard and the file does not keeps the
        // app's voice here and loses it in "file-voices", so the two partial arms add up to
        // the whole one only when no unit is "the app only".
        (
            "file-voices-where-the-app-heard-one",
            Box::new(|u| app_has(u) && file_has(u)),
            &app_evidence,
        ),
        (
            "file-voices-where-the-app-heard-none",
            Box::new(|u| !app_has(u)),
            &app_evidence,
        ),
        ("file-speaker-changes", Box::new(|_| false), &file_evidence),
        (
            "file-voices-and-speaker-changes",
            Box::new(|_| true),
            &file_evidence,
        ),
    ];
    for (arm, voices, evidence) in swaps {
        let (shown, quiet) = swapped(&*voices, evidence);
        arms.push(judge(
            arm,
            &label,
            &scoring_lines,
            &truth,
            &named,
            &app,
            shown,
            quiet,
        ));
    }
    // The one input a whole replay has that no arm above gives the pass: its own live history.
    // With the file's voices, the file's speaker changes and what the replay's lines showed
    // before Stop, the pass on the app's capture should end as the replay ended.
    if let Some(path) = env("LUMEN_LRA_REPLAY_CAPTURE") {
        let replay = StopCapture::read(Path::new(&path));
        // A replay commits the app's lines in order of arrival (`engine_capture_rows`).
        let mut order: Vec<usize> = (0..capture.rows.len()).collect();
        order.sort_by_key(|&line| capture.rows[line].committed_ms);
        assert_eq!(
            replay.rows.len(),
            order.len(),
            "the replay's capture holds other lines"
        );
        let mut with_its_history = capture.clone();
        let mut replay_ended: Vec<Option<String>> = vec![None; order.len()];
        for (&line, theirs) in order.iter().zip(&replay.rows) {
            let mine = &capture.rows[line];
            assert_eq!(
                (mine.start_ms, mine.end_ms),
                (theirs.start_ms, theirs.end_ms),
                "the replay's capture is not a replay of this capture on this clock"
            );
            with_its_history.rows[line].shown_before = theirs.shown_before.clone();
            replay_ended[line] = theirs.shown_after.clone();
        }
        fold(&mut replay_ended, &replay.result.absorbed);
        let mut a = with_its_history.attributor(opts);
        for (unit, voice) in file_voices.iter().enumerate() {
            a.units[unit].observation = voice.clone();
        }
        let (shown, quiet) = finish(&mut a, &with_its_history, &file_evidence);
        let line_ms: Vec<i64> = scoring_lines
            .iter()
            .map(|line| (line.end_ms - line.start_ms).max(0))
            .collect();
        let (same, total) = agreement(&line_ms, &replay_ended, &shown);
        // Lines, not line time: a line of no length weighs nothing above. Each speaker here
        // is taken for the replay's speaker it shares most line time with.
        let mut shared: std::collections::BTreeMap<(&str, &str), i64> = Default::default();
        for ((ms, mine), theirs) in line_ms.iter().zip(&shown).zip(&replay_ended) {
            if let (Some(mine), Some(theirs)) = (mine, theirs) {
                *shared.entry((mine.as_str(), theirs.as_str())).or_default() += ms;
            }
        }
        let mut taken_for: std::collections::BTreeMap<&str, (&str, i64)> = Default::default();
        for (&(mine, theirs), &ms) in &shared {
            let best = taken_for.entry(mine).or_insert((theirs, ms));
            if ms > best.1 {
                *best = (theirs, ms);
            }
        }
        let lines_differing = shown
            .iter()
            .zip(&replay_ended)
            .filter(|(mine, theirs)| match (mine, theirs) {
                (None, None) => false,
                (Some(mine), Some(theirs)) => {
                    taken_for.get(mine.as_str()).map(|best| best.0) != Some(theirs.as_str())
                }
                _ => true,
            })
            .count();
        println!(
            "ECR {label} the replay's history: the pass with the file's voices, the file's speaker changes and what the replay's lines showed before Stop ends like the replay on {:.1}% of line time ({:.0} s differ; {lines_differing} of {} lines differ)",
            100.0 * same as f64 / total.max(1) as f64,
            (total - same) as f64 / 1000.0,
            shown.len()
        );
        arms.push(judge(
            "file-voices-speaker-changes-and-the-replays-history",
            &label,
            &scoring_lines,
            &truth,
            &named,
            &app,
            shown,
            quiet,
        ));
    }
    println!(
        "ECR-JSON {}",
        serde_json::to_string(&serde_json::json!({"label": label, "arms": arms}))
            .expect("arms json")
    );
    let (repeat, moved) = (&arms[1], &arms[2]);
    assert!(
        repeat.differs_from_app_s == 0.0,
        "the pass repeated from the capture differs from the app's on {} s of lines: the capture is incomplete",
        repeat.differs_from_app_s
    );
    assert!(
        moved.differs_from_app_s == 0.0,
        "the pass on the capture moved onto the file's clock differs from the app's on {} s of lines (a step of the clock falls inside {straddled} units; {split} lines are moved by another lead than their unit): every arm that starts from the moved capture is off by that much",
        moved.differs_from_app_s
    );
}

#[test]
fn lines_of_a_speaker_folded_into_another_show_the_other() {
    let s = |id: &str| Some(id.to_owned());
    let mut shown = vec![s("a"), s("b"), None, s("c")];
    fold(
        &mut shown,
        &[("b".into(), "a".into()), ("a".into(), "c".into())],
    );
    assert_eq!(shown, vec![s("c"), s("c"), None, s("c")]);
}

#[test]
fn agreement_matches_speakers_one_to_one_whatever_they_are_called() {
    let s = |id: &str| Some(id.to_owned());
    let line_ms = [4_000, 3_000, 2_000, 1_000];
    // The same grouping under other names agrees everywhere, nobody included.
    assert_eq!(
        agreement(
            &line_ms,
            &[s("a"), s("a"), s("b"), None],
            &[s("x"), s("x"), s("y"), None]
        ),
        (10_000, 10_000)
    );
    // One speaker split in two: only the larger part still agrees. A line that shows a speaker
    // in one and nobody in the other does not.
    assert_eq!(
        agreement(
            &line_ms,
            &[s("a"), s("a"), s("b"), s("b")],
            &[s("x"), s("y"), s("z"), None]
        ),
        (6_000, 10_000)
    );
    // Two speakers joined into one: only the larger keeps its match.
    assert_eq!(
        agreement(
            &line_ms,
            &[s("a"), s("b"), s("b"), None],
            &[s("x"), s("x"), s("x"), None]
        ),
        (6_000, 10_000)
    );
}
