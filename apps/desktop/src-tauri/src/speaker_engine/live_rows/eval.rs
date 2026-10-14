//! Offline replay of live row attribution, scored against reference speakers.
//!
//! Replays transcript rows in the order they ARRIVED, runs a pass every
//! `cadence` of simulated time and records what a reader would have seen on
//! every row after every pass. That is the question the product is asked live —
//! not only "is the final answer right" but "was what I read right while I was
//! reading it, how long did it take to get a name, and did names jump around".
//!
//! Free and offline: local ONNX models plus a registered fixture. Real vendor
//! row cuts come from frozen captures (`*-meeting-evidence.json`), which carry
//! each final's bounds and arrival time; synthetic shapes come from the
//! harness's generator.
//!
//! ```text
//! LUMEN_LRA_WAV=…         16 kHz mono meeting audio
//! LUMEN_LRA_CAPTURE=…     frozen capture evidence JSON (finals with arrival), or the file a
//!                         development build wrote of what its engine held at Stop (LUM-0333:
//!                         the app's own lines, when each arrived, and the units it cut), or
//! LUMEN_LRA_ROWS=…        [{start_ms,end_ms}] rows; arrival = end + LUMEN_LRA_LAG_MS
//! LUMEN_LRA_CLOCK=…       with an engine capture: how far the app's clock ran ahead of the
//!                         audio file, `<lead_ms>` or `<from_ms>:<lead_ms>,…` when it changed
//!                         during the run. The capture's times are moved onto the file's clock
//!                         before anything else (default: one clock)
//! LUMEN_LRA_TRUTH=…       [{start,end,speaker}] reference segments (seconds)
//! LUMEN_LRA_PROFILES=…    optional {"speaker": "enrolment.wav"}; first half enrolled
//! LUMEN_LRA_POLICY=…      rows | grouped | turnkey (default rows)
//! LUMEN_LRA_CADENCE_MS=…  pass cadence in simulated time (default 1000)
//! LUMEN_LRA_LABEL=…       free-text label printed with the result
//! LUMEN_LRA_TURN_CAP_MS=… longest turn-key unit (default: the runtime's cap)
//! LUMEN_LRA_SEPARATIONS=1 feed local boundary evidence, as the runtime does (LUM-0303)
//! LUMEN_LRA_LIBRARY_SEPARATES=0|1  override Opts::library_separates
//! LUMEN_LRA_LIBRARY_SIM=…   override Opts::library_similarity (raw cosine floor)
//! LUMEN_LRA_LIBRARY_SHARE=… override Opts::library_share_of_best (0 disables it)
//! LUMEN_LRA_LIBRARY_SHARE_BRIEF=… override Opts::library_share_of_best_brief
//! LUMEN_LRA_LIBRARY_Z=…    override Opts::library_cohort_z (-inf disables it)
//! LUMEN_LRA_LIBRARY_Z_SETTLED=… override Opts::library_cohort_z_settled
//! LUMEN_LRA_LIBRARY_Z_FLOOR=… override Opts::library_cohort_floor (0 disables it)
//! LUMEN_LRA_EMBEDDER_MODEL=… a candidate embedding model (.onnx, 256 dims) to replay with
//! LUMEN_LRA_COHORT_DIR=…  the LibriSpeech fixtures its reference cohort is rebuilt from
//! LUMEN_LRA_JITTER_MS=…   move every row edge by up to ± this many ms (default 0)
//! LUMEN_LRA_JITTER_SEED=… seed for that movement, so a cut is repeatable (default 1; 0 acts as 1)
//! LUMEN_LRA_DUMP=…        write the final rows, speakers and per-row history
//! LUMEN_LRA_EMBED_DUMP=…  write every unit's span and voice, and the reference cohort
//! LUMEN_LRA_FIRST_PASSES=… agreeing passes before a row first shows a speaker
//! LUMEN_LRA_CHANGE_PASSES=… agreeing passes before a shown speaker changes
//! LUMEN_LRA_SETTLED_PASSES=… the same, for a row on screen LUMEN_LRA_SETTLED_MS
//! LUMEN_LRA_SETTLED_MS=…  how long a row is on screen before it counts as read
//! LUMEN_LRA_HEARD_FILL=any|margin|never override Opts::heard_fill (which heard rows neighbours may name)
//! LUMEN_LRA_FOUND_Z=…, LUMEN_LRA_FOUND_RAW_FLOOR=…, LUMEN_LRA_FOUND_GROUP_RAW=…|off, LUMEN_LRA_ASSIGN_Z=…, LUMEN_LRA_ASSIGN_MARGIN=…,
//! LUMEN_LRA_CORROBORATE_Z=…, LUMEN_LRA_CORROBORATE_ROWS=… override the matching Opts field
//! LUMEN_LRA_RETURN_PASSES=… agreeing passes before going back to a speaker
//! LUMEN_LRA_TWO_VOICE_BAR=…|off override Opts::two_voice_bar (needs LUMEN_LRA_SEPARATIONS=1)
//! LUMEN_LRA_OVERLAP_DOMINANCE=<ratio>|off override Opts::overlap_dominance (LUM-0319)
//! LUMEN_LRA_TURN_AGREEMENTS=off  one separation keeps two neighbourhoods apart again, however
//!                         often the model heard them as one speaker (Opts::turn_agreements, LUM-0320)
//! LUMEN_LRA_SMALL_GROUPS=off  a group under the speaker floor no longer joins the shown group
//!                         it clearly matches at Stop (Opts::join_small_groups, LUM-0324)
//! LUMEN_LRA_QUIET_SPEAKERS=off  the final pass no longer reports quiet speakers with a voice of
//!                         their own, so the floor scoring hides them (Opts::show_quiet_speakers,
//!                         LUM-0326)
//! LUMEN_LRA_LIVE_TURN_AGREEMENTS=<n>|off  the fewest same-speaker readings that outvote the
//!                         separations in a live pass; off counts them only at Stop
//!                         (Opts::live_min_turn_agreements, LUM-0322)
//! LUMEN_LRA_SHOW_FLOOR_MS=…  lab (LUM-0318): score an anonymous group as shown only once its
//!                         lines hold this much line time, live and at Stop (once reached it
//!                         stays shown; named groups are unaffected)
//! LUMEN_LRA_SHOW_FLOOR_SHARE=<pct>:<min_ms>:<max_ms>  lab (LUM-0318): the same with a floor of pct%
//!                         of all line time so far, kept between min_ms and max_ms; the final
//!                         display is judged afresh over the whole meeting
//! LUMEN_LRA_WINDOW_CAP=<units>  re-cluster at most this many units per live pass, as the runtime
//!                         does once its passes run slow; the pass at Stop is unaffected (LUM-0328)
//! LUMEN_LRA_EARLIER_LINES=<n>|off  override Opts::earlier_lines: the earlier lines of each
//!                         speaker a live pass takes once its window has moved on (LUM-0330)
//! LUMEN_LRA_RECENT_UNITS=<units>  override Opts::recent_units: the live window once the
//!                         meeting has outgrown a pass; 0 keeps the sliding full window (LUM-0330)
//! LUMEN_LRA_RENAME_AT_MS=<ms>  at this meeting time the reader names the speaker shown on the
//!                         most line time: every line that speaker has is fixed under it and no
//!                         pass renames it, as when a name is given in the app (LUM-0330)
//! LUMEN_LRA_WINDOW_ROWS=<rows>  override Opts::window_rows: the most rows one pass decides
//!                         together, so a meeting with more is decided in windows (LUM-0328)
//! LUMEN_LRA_APPLY_ABSORB=1  when one speaker absorbs another, move every line of the absorbed
//!                         one, as the app does (the transcript buffer moves them and the
//!                         attributor follows); without it only the lines inside the pass's
//!                         window move, which matters once a meeting outgrows the window (LUM-0328)
//! LUMEN_LRA_DUMP_TRACE=off  leave the per-pass trace out of LUMEN_LRA_DUMP: on a meeting of an
//!                         hour or more it is most of a dump of hundreds of megabytes (LUM-0328)
//! LUMEN_LRA_ENGINE_CAPTURE_OUT=…  write what the replay's engine held at Stop, in the format a
//!                         development build writes for its own engine, so the two can be
//!                         compared input by input (LUM-0333)
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use super::stable_ids::max_weight_assignment;
use super::LiveRowAttributor;
use crate::speaker_engine::embedder::{self, SpeakerEmbedder};
use crate::speaker_engine::row_attribution::{
    self, HeardFill, LibraryEvidence, LibraryProfile, Opts, SAMPLE_RATE,
};

#[derive(Debug, Clone, serde::Deserialize)]
pub(super) struct TruthSegment {
    start: f64,
    end: f64,
    speaker: String,
}

/// One final as the replay commits it.
#[derive(Debug, Clone)]
pub(super) struct ReplayRow {
    pub start_ms: i64,
    pub end_ms: i64,
    pub arrival_ms: i64,
    pub turn: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Policy {
    /// One unit per row — the saved pass's shape.
    Rows,
    /// Contiguous short rows share a unit, bounded in length.
    Grouped,
    /// Rows sharing the buffer's turn key share a unit.
    TurnKey,
}

impl Policy {
    fn parse(s: &str) -> Self {
        match s {
            "grouped" => Policy::Grouped,
            "turnkey" => Policy::TurnKey,
            _ => Policy::Rows,
        }
    }
}

/// Short-row grouping bounds for [`Policy::Grouped`].
const OWN_UNIT_MS: i64 = 1_500;
const JOIN_GAP_MS: i64 = 200;
const MAX_UNIT_MS: i64 = 4_000;
/// A turn longer than this is split into consecutive units, so a hand-off
/// inside one vendor turn cannot repaint the whole turn. Defaults to the
/// runtime's own cap so a replay measures what ships.
fn max_turn_unit_ms() -> i64 {
    env("LUMEN_LRA_TURN_CAP_MS").map_or(super::runtime::TURN_UNIT_CAP_MS, |v| {
        v.parse().expect("turn cap")
    })
}

/// Builds units from rows as they arrive.
struct UnitBuilder {
    policy: Policy,
    /// Index of the open (still growable) unit and whether it holds only short rows.
    open: Option<(usize, bool)>,
    by_turn: HashMap<String, usize>,
    /// The most recently created unit; closed when the next one starts.
    last: Option<usize>,
}

impl UnitBuilder {
    fn new(policy: Policy) -> Self {
        Self {
            policy,
            open: None,
            by_turn: HashMap::new(),
            last: None,
        }
    }

    fn start(&mut self, a: &mut LiveRowAttributor, row: &ReplayRow) -> usize {
        if let Some(previous) = self.last {
            a.close_unit(previous);
        }
        let u = a.push_unit(row.start_ms, row.end_ms);
        self.last = Some(u);
        u
    }

    /// Returns the unit this row belongs to; extends or creates as needed.
    fn place(&mut self, a: &mut LiveRowAttributor, row: &ReplayRow) -> usize {
        match self.policy {
            Policy::Rows => self.start(a, row),
            Policy::TurnKey => match row.turn.as_ref() {
                Some(turn) => {
                    if let Some(&u) = self.by_turn.get(turn) {
                        if row.end_ms - a.units()[u].start_ms <= max_turn_unit_ms() {
                            a.extend_unit(u, row.end_ms);
                            return u;
                        }
                    }
                    let u = self.start(a, row);
                    self.by_turn.insert(turn.clone(), u);
                    u
                }
                None => self.start(a, row),
            },
            Policy::Grouped => {
                let short = row.end_ms - row.start_ms < OWN_UNIT_MS;
                if let Some((u, open_short)) = self.open {
                    let unit = &a.units()[u];
                    let gap = row.start_ms - unit.end_ms;
                    if short
                        && open_short
                        && (-50..=JOIN_GAP_MS).contains(&gap)
                        && row.end_ms - unit.start_ms <= MAX_UNIT_MS
                    {
                        a.extend_unit(u, row.end_ms);
                        return u;
                    }
                }
                let u = self.start(a, row);
                self.open = Some((u, short));
                u
            }
        }
    }
}

/// How much line time the LUM-0318 lab asks of an anonymous group before it is shown.
#[derive(Clone, Copy, Debug)]
pub(super) enum ShowFloor {
    /// The same amount all meeting long.
    Fixed(i64),
    /// `pct`% of all line time so far, kept between `min_ms` and `max_ms`; the final display is
    /// judged afresh over the whole meeting, so a group shown live but under the floor at Stop is
    /// saved without a speaker.
    Growing { pct: f64, min_ms: i64, max_ms: i64 },
}

impl ShowFloor {
    fn needed_ms(self, total_ms: i64) -> f64 {
        match self {
            Self::Fixed(ms) => ms as f64,
            Self::Growing {
                pct,
                min_ms,
                max_ms,
            } => (pct / 100.0 * total_ms as f64).clamp(min_ms as f64, max_ms as f64),
        }
    }
}

/// The LUM-0318 lab: what a talk-time floor before a new anonymous speaker is shown would change.
/// In every pass, an id with no library name counts as shown only once the rows showing it hold
/// the floor's line time; until then those rows count as showing nobody. An id that reached the
/// floor stays shown, as the roster remembers a promotion. Named ids are untouched.
pub(super) fn apply_show_floor(replay: &mut Replay, rows: &[ReplayRow], floor: ShowFloor) {
    let quiet: HashSet<String> = replay.quiet_speakers.iter().cloned().collect();
    let line_ms = |row: usize| rows.get(row).map_or(0, |r| (r.end_ms - r.start_ms).max(0));
    let mut promoted: HashSet<String> = HashSet::new();
    let mut gate = |shown: &mut dyn Iterator<Item = (usize, &mut Option<String>)>,
                    names: &HashMap<String, String>,
                    afresh: bool| {
        let shown: Vec<(usize, &mut Option<String>)> = shown.collect();
        let needed = floor.needed_ms(shown.iter().map(|(row, _)| line_ms(*row)).sum());
        let mut held: HashMap<String, i64> = HashMap::new();
        for (row, id) in &shown {
            if let Some(id) = id.as_ref() {
                *held.entry(id.clone()).or_default() += line_ms(*row);
            }
        }
        let mut reached: HashSet<String> = held
            .into_iter()
            .filter(|(_, ms)| *ms as f64 >= needed)
            .map(|(id, _)| id)
            .collect();
        // At Stop the app keeps the quiet speakers the final pass reported (LUM-0326).
        if afresh {
            reached.extend(quiet.iter().cloned());
        } else {
            promoted.extend(reached.iter().cloned());
        }
        let keep = if afresh { &reached } else { &promoted };
        for (_, id) in shown {
            if id
                .as_ref()
                .is_some_and(|id| !names.contains_key(id) && !keep.contains(id))
            {
                *id = None;
            }
        }
    };
    for ((_, snap), names) in replay.snapshots.iter_mut().zip(&replay.names) {
        gate(
            &mut snap.iter_mut().map(|(row, id)| (*row, id)),
            names,
            false,
        );
    }
    gate(
        &mut replay.final_display.iter_mut().enumerate(),
        &replay.final_names,
        matches!(floor, ShowFloor::Growing { .. }),
    );
}

pub(super) fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

/// `LUMEN_LRA_FIRST_PASSES`, `…_CHANGE_PASSES`, `…_SETTLED_PASSES`,
/// `…_SETTLED_MS`, `…_RETURN_PASSES` override the live display rules.
fn display_rules_from_env() -> super::stable_ids::DisplayRules {
    let mut rules = super::stable_ids::DisplayRules::default();
    let passes = |key: &str| env(key).map(|v| v.parse::<u8>().expect(key));
    if let Some(v) = passes("LUMEN_LRA_FIRST_PASSES") {
        rules.first_passes = v;
    }
    if let Some(v) = passes("LUMEN_LRA_CHANGE_PASSES") {
        rules.change_passes = v;
    }
    if let Some(v) = passes("LUMEN_LRA_SETTLED_PASSES") {
        rules.settled_change_passes = v;
    }
    if let Some(v) = env("LUMEN_LRA_SETTLED_MS") {
        rules.settled_after_ms = v.parse().expect("LUMEN_LRA_SETTLED_MS");
    }
    if let Some(v) = passes("LUMEN_LRA_RETURN_PASSES") {
        rules.return_passes = v;
    }
    rules
}

pub(super) fn load_capture_rows(path: &Path) -> Vec<ReplayRow> {
    let bytes = std::fs::read(path).expect("capture evidence");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("capture json");
    if value.get("units").is_some() {
        // What the app's engine itself held at Stop (LUM-0333), in place of saved lines.
        return engine_capture_rows(
            &super::stop_capture::StopCapture::from_json(value).onto(&file_clock()),
        );
    }
    let events = value["events"].as_array().expect("capture events");
    let mut rows: Vec<ReplayRow> = events
        .iter()
        .filter(|e| e["kind"] == "final")
        .map(|e| ReplayRow {
            start_ms: e["start_ms"].as_i64().expect("final start"),
            end_ms: e["end_ms"].as_i64().expect("final end"),
            arrival_ms: e["elapsed_ms"].as_i64().expect("final arrival"),
            turn: e["turn_key"].as_str().map(str::to_owned),
        })
        .filter(|r| r.end_ms > r.start_ms)
        .collect();
    rows.sort_by_key(|r| (r.arrival_ms, r.start_ms));
    rows
}

/// The lines of an engine capture as the replay commits them: each line when the engine was
/// given it, and under a turn of its own unit, so that with [`Policy::TurnKey`] the replay cuts
/// the units the app cut. The lines keep the order the app committed them in (lines of one tick
/// share an arrival, and a unit starts where its first committed line starts), and a line of no
/// length is kept, as the app keeps it.
pub(super) fn engine_capture_rows(capture: &super::stop_capture::StopCapture) -> Vec<ReplayRow> {
    let mut rows: Vec<ReplayRow> = capture
        .rows
        .iter()
        .map(|row| ReplayRow {
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            arrival_ms: row.committed_ms,
            turn: row
                .units
                .iter()
                .max_by_key(|&&(unit, ms)| (ms, std::cmp::Reverse(unit)))
                .map(|(unit, _)| format!("unit-{unit}")),
        })
        .collect();
    // Stable: lines that arrived together stay in the order the app committed them.
    rows.sort_by_key(|row| row.arrival_ms);
    rows
}

/// The engine capture behind `LUMEN_LRA_CAPTURE`, when that is what the file is, with its
/// times on the audio file's clock: the replay hears the file, not the app's stream.
fn engine_capture(path: &Path) -> Option<super::stop_capture::StopCapture> {
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("capture evidence")).expect("json");
    value
        .get("units")
        .is_some()
        .then(|| super::stop_capture::StopCapture::from_json(value).onto(&file_clock()))
}

/// `LUMEN_LRA_CLOCK`: how far the app's clock ran ahead of the audio file in the run an engine
/// capture came from.
pub(super) fn file_clock() -> super::stop_capture::FileClock {
    super::stop_capture::FileClock::parse(&env("LUMEN_LRA_CLOCK").unwrap_or_default())
}

/// A reference cohort in `emb`'s space, built by the shipped cohort's own recipe
/// (`library_recognition::generate_reference_cohort`): the first sixteen
/// committed LibriSpeech excerpts, each embedded from the first half of its
/// audio, capped at the embedder's longest input.
fn cohort_from_fixtures(emb: &SpeakerEmbedder, dir: &Path) -> Vec<Vec<f32>> {
    use crate::speaker_engine::embedder::{MAX_EMBED_SAMPLES, MIN_EMBED_SAMPLES};
    let mut wavs: Vec<_> = std::fs::read_dir(dir)
        .expect("cohort fixtures")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "wav"))
        .collect();
    wavs.sort();
    wavs.iter()
        .take(16)
        .filter_map(|wav| {
            let pcm = crate::speaker_engine::der_eval::load_16k(wav).expect("fixture wav");
            let half = &pcm[..pcm.len() / 2];
            let take = half.len().min(MAX_EMBED_SAMPLES);
            if take < MIN_EMBED_SAMPLES {
                return None;
            }
            let mut v = emb.embed_turn_16k(&half[..take]).ok().flatten()?;
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            v.iter_mut().for_each(|x| *x /= norm);
            Some(v)
        })
        .collect()
}

/// Moves every row edge by up to `±max_ms`, from a seeded generator so a run is
/// repeatable: a stand-in for where a speech service happens to cut its lines
/// from one run to the next, since whether two look-alike voices stay apart can
/// hang on a few hundred ms of edge (LUM-0303). A row keeps at least 60 ms, and
/// arrives no earlier than its new end. Each edge moves on its own, so neighbouring
/// rows can overlap by up to `2 × max_ms`, which no service does; compare runs made
/// under the same jitter. A seed of 0 acts as 1 (the generator needs a non-zero state).
pub(super) fn jitter_rows(rows: Vec<ReplayRow>, max_ms: i64, seed: u64) -> Vec<ReplayRow> {
    if max_ms <= 0 {
        return rows;
    }
    let mut state = seed.max(1);
    let mut shift = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % (2 * max_ms as u64 + 1)) as i64 - max_ms
    };
    rows.into_iter()
        .map(|row| {
            let start = (row.start_ms + shift()).max(0);
            let end = (row.end_ms + shift()).max(start + 60);
            ReplayRow {
                start_ms: start,
                end_ms: end,
                arrival_ms: row.arrival_ms.max(end),
                turn: row.turn,
            }
        })
        .collect()
}

fn load_plain_rows(path: &Path, lag_ms: i64) -> Vec<ReplayRow> {
    #[derive(serde::Deserialize)]
    struct Plain {
        start_ms: i64,
        end_ms: i64,
    }
    let plain: Vec<Plain> =
        serde_json::from_slice(&std::fs::read(path).expect("rows json")).expect("rows");
    let mut rows: Vec<ReplayRow> = plain
        .into_iter()
        .filter(|r| r.end_ms > r.start_ms)
        .map(|r| ReplayRow {
            start_ms: r.start_ms,
            end_ms: r.end_ms,
            arrival_ms: r.end_ms + lag_ms,
            turn: None,
        })
        .collect();
    rows.sort_by_key(|r| (r.arrival_ms, r.start_ms));
    rows
}

/// Enrol each profile from the first half of its wav, chunked, running-mean
/// centroid — the same recipe `row_attribution_eval` uses, so both arms are
/// handed identical libraries.
fn enrol(map: &BTreeMap<String, String>, embedder: &SpeakerEmbedder) -> Vec<LibraryProfile> {
    let mut library = Vec::new();
    for (profile_id, wav_path) in map {
        let pcm = crate::speaker_engine::der_eval::load_16k(Path::new(wav_path))
            .unwrap_or_else(|e| panic!("read enrolment wav {wav_path}: {e}"));
        let half = &pcm[..pcm.len() / 2];
        let mut centroid: Vec<f32> = Vec::new();
        let mut folded = 0f32;
        for chunk in half.chunks(embedder::MAX_EMBED_SAMPLES) {
            if chunk.len() < embedder::MIN_EMBED_SAMPLES {
                continue;
            }
            let Ok(Some(mut e)) = embedder.embed_turn_16k(chunk) else {
                continue;
            };
            crate::speaker_engine::l2_normalize(&mut e);
            if centroid.is_empty() {
                centroid = e;
            } else {
                for (acc, x) in centroid.iter_mut().zip(e.iter()) {
                    *acc = (*acc * folded + *x) / (folded + 1.0);
                }
            }
            folded += 1.0;
        }
        assert!(
            !centroid.is_empty(),
            "profile {profile_id} produced no enrolment"
        );
        crate::speaker_engine::l2_normalize(&mut centroid);
        library.push((profile_id.clone(), centroid));
    }
    library
}

fn samples(pcm: &[f32], start_ms: i64, end_ms: i64) -> &[f32] {
    row_attribution::row_samples(pcm, start_ms, end_ms)
}

/// Truth ms per speaker under a span.
fn truth_under(truth: &[TruthSegment], start_ms: i64, end_ms: i64) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for seg in truth {
        let a = (seg.start * 1000.0).max(start_ms as f64);
        let b = (seg.end * 1000.0).min(end_ms as f64);
        if b > a {
            *out.entry(seg.speaker.clone()).or_insert(0.0) += b - a;
        }
    }
    out
}

/// Everything a reader saw, per pass.
pub(super) struct Replay {
    /// `(time, per-row displayed id)` after each pass; rows not yet committed
    /// are absent from the map.
    pub snapshots: Vec<(i64, HashMap<usize, Option<String>>)>,
    /// Per pass, per committed row: the reason and score its first unit was placed by.
    pub verdicts: Vec<Vec<Option<(&'static str, f32)>>>,
    /// Automatic library name per id, after each pass.
    pub names: Vec<HashMap<String, String>>,
    pub arrival: Vec<i64>,
    pub final_display: Vec<Option<String>>,
    pub final_names: HashMap<String, String>,
    pub flips: u32,
    pub passes: usize,
    pub refused: usize,
    pub absorbed: Vec<(String, String)>,
    /// Every unit at the end: span and, when heard, its voice (LUMEN_LRA_EMBED_DUMP).
    pub units: Vec<super::Unit>,
    /// The quiet speakers the final pass reported (LUM-0326): the floor scoring keeps them.
    pub quiet_speakers: Vec<String>,
    /// Whether the pass at Stop re-clustered every unit of the meeting, and how long it took
    /// (LUM-0328).
    pub final_covered_all: bool,
    pub final_pass: std::time::Duration,
    /// How long each live pass took, in the order they ran (LUM-0330).
    pub live_passes: Vec<std::time::Duration>,
    /// Speakers folded into another while the meeting ran, and the lines those folds moved
    /// that no pass decided: `flips` counts a line only when a pass decides it.
    pub folds: usize,
    pub fold_moves: usize,
    /// Live passes in which an earlier line said nothing, and how many such lines by reason:
    /// no home, a home shared with a speaker heard apart, outranked by the window's lines
    /// (LUM-0330).
    pub left_to_window: (usize, [usize; 4]),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn replay(
    pcm: &[f32],
    rows: &[ReplayRow],
    library: &[LibraryProfile],
    embedder: &SpeakerEmbedder,
    segmenter: Option<&crate::speaker_engine::segmentation::PyannoteSegmenter>,
    policy: Policy,
    cadence_ms: i64,
    opts: Opts,
) -> Replay {
    let mut windows = super::runtime::WindowCache::default();
    let mut a = LiveRowAttributor::new(opts);
    a.set_display_rules(display_rules_from_env());
    if let Some(cap) = env("LUMEN_LRA_WINDOW_CAP") {
        a.set_window_cap(cap.parse().expect("LUMEN_LRA_WINDOW_CAP"));
    }
    let mut builder = UnitBuilder::new(policy);
    let mut next_id = 0u32;
    let mut mint = || {
        next_id += 1;
        format!("id{next_id}")
    };
    let mut names: HashMap<String, String> = HashMap::new();
    let mut observed_ends: HashMap<usize, i64> = HashMap::new();
    let mut committed = 0usize;
    let mut snapshots = Vec::new();
    let mut verdict_log: Vec<Vec<Option<(&'static str, f32)>>> = Vec::new();
    let mut name_log = Vec::new();
    let mut refused = 0usize;
    let mut absorbed = Vec::new();
    let mut quiet_speakers: Vec<String> = Vec::new();
    let mut final_pass = std::time::Duration::ZERO;
    let mut live_passes: Vec<std::time::Duration> = Vec::new();
    let (mut folds, mut fold_moves) = (0usize, 0usize);
    let absorb_everywhere = env("LUMEN_LRA_APPLY_ABSORB").as_deref() == Some("1");
    let mut rename_at_ms: Option<i64> =
        env("LUMEN_LRA_RENAME_AT_MS").map(|ms| ms.parse().expect("LUMEN_LRA_RENAME_AT_MS"));
    let first = rows.first().map_or(0, |r| r.arrival_ms);
    let last = rows.last().map_or(0, |r| r.arrival_ms);
    let library_evidence = LibraryEvidence {
        profiles: library,
        negatives: &[],
    };
    let mut t = first;
    loop {
        let stop = t > last;
        let now = if stop { i64::MAX } else { t };
        while committed < rows.len() && rows[committed].arrival_ms <= now {
            let row = &rows[committed];
            let u = builder.place(&mut a, row);
            // At least 1 ms, as the runtime gives a line of no length: such a line still sits
            // under its unit. Only an engine capture has one; other captures leave them out.
            a.commit_row(
                &committed.to_string(),
                row.start_ms,
                row.end_ms,
                vec![(u, (row.end_ms - row.start_ms).max(1))],
                row.arrival_ms,
                None,
            );
            committed += 1;
        }
        // The reader names the speaker shown on the most line time, as in the app: the lines
        // that speaker has are fixed under it, and they say whose voice the name is.
        if rename_at_ms.is_some_and(|at| !stop && t >= at) {
            rename_at_ms = None;
            let mut held: std::collections::BTreeMap<&str, i64> = std::collections::BTreeMap::new();
            for row in a.rows() {
                if let Some(id) = row.display.displayed.as_deref() {
                    *held.entry(id).or_default() += row.end_ms - row.start_ms;
                }
            }
            let most = held
                .into_iter()
                .max_by_key(|(_, ms)| *ms)
                .map(|(id, _)| id.to_owned());
            if let Some(id) = most {
                let theirs: Vec<usize> = (0..committed)
                    .filter(|&row| a.rows()[row].display.displayed.as_deref() == Some(id.as_str()))
                    .collect();
                for row in &theirs {
                    a.lock_row(&row.to_string(), Some(id.clone()), true);
                }
                a.set_manual_ids(HashMap::from([(id.clone(), None)]));
                println!(
                    "LRA rename: the reader named {id} at {t} ms; {} lines fixed under it",
                    theirs.len()
                );
            }
        }
        // Observe any unit whose span changed since it was last observed.
        for u in 0..a.units().len() {
            let unit = &a.units()[u];
            if unit.observation.is_some() && observed_ends.get(&u) == Some(&unit.end_ms) {
                continue;
            }
            let (s, e) = (unit.start_ms, unit.end_ms);
            let obs = row_attribution::observe_row_samples(samples(pcm, s, e), embedder, opts);
            a.observe_unit(u, obs);
            observed_ends.insert(u, e);
        }
        // Read as the runtime reads them: up to the newest unit's end within the audio
        // streamed so far, and in a live pass only to the last hop boundary.
        let evidence = match segmenter {
            Some(seg) => {
                let stream_end_ms = if stop {
                    i64::try_from(pcm.len() * 1000 / SAMPLE_RATE).unwrap_or(i64::MAX)
                } else {
                    t
                };
                let heard = super::runtime::heard_samples(a.units(), stream_end_ms);
                super::runtime::read_local_evidence(
                    a.units(),
                    heard,
                    stop,
                    &mut windows,
                    |start, end| pcm.get(start..end).map(|pcm| seg.read_context(pcm)),
                )
            }
            None => row_attribution::LocalEvidence::default(),
        };
        let outcome = if stop {
            let before = env("LUMEN_LRA_ENGINE_CAPTURE_OUT").map(|path| {
                let stream_end_ms =
                    i64::try_from(pcm.len() * 1000 / SAMPLE_RATE).unwrap_or(i64::MAX);
                let before = super::stop_capture::Before::take(
                    &a,
                    stream_end_ms,
                    a.window_cap.unwrap_or(super::MAX_WINDOW_UNITS),
                    &observed_ends,
                    library_evidence,
                    &evidence,
                );
                (path, before)
            });
            let started = std::time::Instant::now();
            let outcome = a.finish(
                library_evidence,
                &evidence.separations,
                &evidence.agreements,
                &evidence.voices,
                &|| false,
                &mut mint,
            );
            final_pass = started.elapsed();
            if let (Some((path, before)), Ok(outcome)) = (before, &outcome) {
                super::stop_capture::write(
                    Path::new(&path),
                    &before.capture(&a, outcome, final_pass),
                );
            }
            outcome
        } else {
            let started = std::time::Instant::now();
            let outcome = a.pass(
                t,
                library_evidence,
                &evidence.separations,
                &evidence.agreements,
                &evidence.voices,
                &|| false,
                &mut mint,
            );
            live_passes.push(started.elapsed());
            outcome
        };
        match outcome {
            Ok(outcome) => {
                absorbed.extend(outcome.absorbed.iter().cloned());
                if absorb_everywhere {
                    for (from, into) in &outcome.absorbed {
                        // Lines the pass did not decide still show the folded speaker; the
                        // app moves them too, and a reader sees every one of them change.
                        if !stop {
                            folds += 1;
                            fold_moves += a
                                .rows()
                                .iter()
                                .filter(|row| row.display.displayed.as_deref() == Some(from))
                                .count();
                        }
                        a.rename_id(from, into);
                    }
                }
                if stop {
                    quiet_speakers = outcome.quiet_speakers.clone();
                }
                for (id, profile) in outcome.names {
                    match profile {
                        Some(p) => {
                            names.insert(id, p);
                        }
                        None => {
                            names.remove(&id);
                        }
                    }
                }
            }
            Err(_) => refused += 1,
        }
        let snapshot: HashMap<usize, Option<String>> = (0..committed)
            .map(|i| {
                let row = a.row(&i.to_string()).expect("committed row");
                (i, row.display.displayed.clone())
            })
            .collect();
        verdict_log.push(
            (0..committed)
                .map(|i| a.debug_verdicts.get(&i.to_string()).copied())
                .collect::<Vec<_>>(),
        );
        snapshots.push((if stop { last } else { t }, snapshot));
        name_log.push(names.clone());
        if stop {
            break;
        }
        t += cadence_ms;
    }
    let final_display = (0..rows.len())
        .map(|i| {
            a.row(&i.to_string())
                .and_then(|r| r.display.displayed.clone())
        })
        .collect();
    let flips = a.rows().iter().map(|r| r.display.changes).sum();
    Replay {
        passes: snapshots.len(),
        snapshots,
        verdicts: verdict_log,
        names: name_log,
        arrival: rows.iter().map(|r| r.arrival_ms).collect(),
        final_display,
        final_names: names,
        flips,
        refused,
        absorbed,
        units: a.units().to_vec(),
        quiet_speakers,
        final_covered_all: a.last_pass_covered_all(),
        final_pass,
        live_passes,
        folds,
        fold_moves,
        left_to_window: a.left_to_window,
    }
}

/// How one reference speaker's lines were shown while live — the questions a
/// reader asks when somebody new starts talking (LUM-0299) and whether a
/// library name landed on the wrong voice (LUM-0300). Counts are row-passes: one
/// row shown one way for one pass (about a second at the default cadence).
#[derive(Debug, Clone, serde::Serialize)]
pub(super) struct VoiceOnset {
    pub speaker: String,
    pub enrolled: bool,
    /// Arrival of the first row this speaker holds most of.
    pub first_row_ms: i64,
    /// From that arrival until one of the speaker's rows first shows their own
    /// label: their library name, or the anonymous id that stands for them.
    pub own_label_after_ms: Option<i64>,
    /// Row-passes the speaker's rows showed their own label.
    pub own_row_passes: u32,
    /// Row-passes the speaker's rows showed another speaker's label.
    pub borrowed_row_passes: u32,
    /// Row-passes the speaker's rows showed nobody.
    pub unknown_row_passes: u32,
    /// Row-passes an unenrolled speaker's rows showed an enrolled person's name.
    pub false_name_row_passes: u32,
}

/// Scores for one replay.
#[derive(Debug, Clone, serde::Serialize)]
pub(super) struct Score {
    pub rows: usize,
    pub truth_speakers: usize,
    pub final_clusters: usize,
    /// Share of reference speaker time under rows whose final speaker is right.
    pub final_correct_pct: f64,
    pub final_wrong_pct: f64,
    pub final_unnamed_pct: f64,
    /// Same, averaged over every pass snapshot while rows were on screen.
    pub live_correct_pct: f64,
    pub live_wrong_pct: f64,
    pub live_unnamed_pct: f64,
    /// Of rows ever shown with a speaker, share (by reference time) whose FIRST
    /// shown speaker was right.
    pub first_shown_correct_pct: f64,
    pub flips: u32,
    /// Changes of a shown speaker back to one the row showed earlier —
    /// including a name coming back after it was taken away.
    pub returns: u32,
    /// Rows whose first shown speaker holds less than half of the row's
    /// reference speech.
    pub wrong_first_rows: usize,
    /// One entry per reference speaker: how their lines were shown while live.
    pub voices: Vec<VoiceOnset>,
    /// Median, over the speakers nobody enrolled, of [`VoiceOnset::own_label_after_ms`].
    pub new_voice_own_label_median_ms: Option<i64>,
    /// Row-passes an unenrolled speaker's lines showed an enrolled person's name.
    pub false_name_row_passes: u32,
    pub median_name_latency_ms: Option<i64>,
    pub p90_name_latency_ms: Option<i64>,
    pub never_named_rows: usize,
    pub passes: usize,
    pub refused_passes: usize,
}

pub(super) fn score(
    rows: &[ReplayRow],
    truth: &[TruthSegment],
    replay: &Replay,
    enrolled: &[String],
) -> Score {
    let under: Vec<BTreeMap<String, f64>> = rows
        .iter()
        .map(|r| truth_under(truth, r.start_ms, r.end_ms))
        .collect();
    let truth_speakers: Vec<String> = truth
        .iter()
        .map(|s| s.speaker.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut truth_speakers = truth_speakers;
    truth_speakers.sort();
    let total: f64 = under.iter().flat_map(|m| m.values()).sum();

    // Which reference speaker an id stands for. A library name says so
    // directly. An id without one stands for a speaker nobody enrolled,
    // one-to-one over the final display: an over-split second id for the same
    // person earns nothing. With every speaker enrolled that leaves no
    // anonymous speakers, and without a library every id is anonymous.
    let anonymous_speakers: Vec<String> = truth_speakers
        .iter()
        .filter(|s| !enrolled.contains(s))
        .cloned()
        .collect();
    let mapping: HashMap<String, String> = {
        // Sorted: the assignment below breaks ties by position, and a set's order changes
        // from run to run, so identical replays scored differently (LUM-0310 review).
        let mut ids: Vec<String> = replay
            .final_display
            .iter()
            .flatten()
            .filter(|id| !replay.final_names.contains_key(id.as_str()))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        ids.sort();
        let mut weights = vec![vec![0.0; anonymous_speakers.len()]; ids.len()];
        for (row, shown) in replay.final_display.iter().enumerate() {
            let Some(i) = shown
                .as_ref()
                .and_then(|id| ids.iter().position(|x| x == id))
            else {
                continue;
            };
            for (j, s) in anonymous_speakers.iter().enumerate() {
                weights[i][j] += under[row].get(s).copied().unwrap_or(0.0);
            }
        }
        let assignment = max_weight_assignment(&weights);
        let mut m: HashMap<String, String> = ids
            .iter()
            .zip(assignment)
            .filter_map(|(id, j)| j.map(|j| (id.clone(), anonymous_speakers[j].clone())))
            .collect();
        // Ids absorbed along the way stand for whoever absorbed them.
        for (from, into) in &replay.absorbed {
            if let Some(s) = m.get(into).cloned() {
                m.entry(from.clone()).or_insert(s);
            }
        }
        m
    };
    let speaker_of = |id: &str, names: &HashMap<String, String>| -> Option<String> {
        names.get(id).cloned().or_else(|| mapping.get(id).cloned())
    };
    let judge = |row: usize, shown: &Option<String>, names: &HashMap<String, String>| {
        let t: f64 = under[row].values().sum();
        match shown {
            None => (0.0, 0.0, t),
            Some(id) => match speaker_of(id, names) {
                Some(s) => {
                    let right = under[row].get(&s).copied().unwrap_or(0.0);
                    (right, t - right, 0.0)
                }
                None => (0.0, t, 0.0),
            },
        }
    };

    let (mut fr, mut fw, mut fu) = (0.0, 0.0, 0.0);
    for (row, shown) in replay.final_display.iter().enumerate() {
        let (r, w, u) = judge(row, shown, &replay.final_names);
        fr += r;
        fw += w;
        fu += u;
    }
    let (mut lr, mut lw, mut lu, mut lt) = (0.0, 0.0, 0.0, 0.0);
    let mut first_shown: HashMap<usize, (f64, f64)> = HashMap::new();
    let mut latency: HashMap<usize, i64> = HashMap::new();
    for ((t, snap), names) in replay.snapshots.iter().zip(&replay.names) {
        for (&row, shown) in snap {
            let (r, w, u) = judge(row, shown, names);
            lr += r;
            lw += w;
            lu += u;
            lt += r + w + u;
            if shown.is_some() && !first_shown.contains_key(&row) {
                first_shown.insert(row, (r, r + w));
                latency.insert(row, (t - replay.arrival[row]).max(0));
            }
        }
    }
    let majority: Vec<Option<&String>> = under
        .iter()
        .map(|m| {
            m.iter()
                .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
                .filter(|(_, ms)| **ms > 0.0)
                .map(|(s, _)| s)
        })
        .collect();
    let mut voices: Vec<VoiceOnset> = truth_speakers
        .iter()
        .filter_map(|s| {
            let first_row_ms = (0..rows.len())
                .filter(|&r| majority[r] == Some(s))
                .map(|r| replay.arrival[r])
                .min()?;
            Some(VoiceOnset {
                speaker: s.clone(),
                enrolled: enrolled.contains(s),
                first_row_ms,
                own_label_after_ms: None,
                own_row_passes: 0,
                borrowed_row_passes: 0,
                unknown_row_passes: 0,
                false_name_row_passes: 0,
            })
        })
        .collect();
    for ((t, snap), names) in replay.snapshots.iter().zip(&replay.names) {
        for (&row, shown) in snap {
            let Some(voice) =
                majority[row].and_then(|s| voices.iter_mut().find(|v| &v.speaker == s))
            else {
                continue;
            };
            let Some(id) = shown else {
                voice.unknown_row_passes += 1;
                continue;
            };
            if speaker_of(id, names).as_deref() == Some(voice.speaker.as_str()) {
                voice.own_row_passes += 1;
                if voice.own_label_after_ms.is_none() {
                    voice.own_label_after_ms = Some((t - voice.first_row_ms).max(0));
                }
                continue;
            }
            voice.borrowed_row_passes += 1;
            if !voice.enrolled && names.contains_key(id) {
                voice.false_name_row_passes += 1;
            }
        }
    }
    let mut new_voice_latency: Vec<i64> = voices
        .iter()
        .filter(|v| !v.enrolled)
        .filter_map(|v| v.own_label_after_ms)
        .collect();
    new_voice_latency.sort_unstable();
    let false_name_row_passes = voices.iter().map(|v| v.false_name_row_passes).sum();
    let (fs_right, fs_total) = first_shown
        .values()
        .fold((0.0, 0.0), |(a, b), (r, t)| (a + r, b + t));
    let wrong_first_rows = first_shown
        .values()
        .filter(|(right, total)| *right < 0.5 * *total)
        .count();
    let mut returns = 0u32;
    let mut history: HashMap<usize, (Option<String>, Vec<String>)> = HashMap::new();
    for (_, snap) in &replay.snapshots {
        for (&row, shown) in snap {
            let (last, seen) = history.entry(row).or_default();
            if shown != last {
                if let Some(id) = shown {
                    if seen.contains(id) {
                        returns += 1;
                    } else {
                        seen.push(id.clone());
                    }
                }
                last.clone_from(shown);
            }
        }
    }
    let mut lat: Vec<i64> = latency.values().copied().collect();
    lat.sort_unstable();
    let pct = |x: f64, d: f64| if d > 0.0 { 100.0 * x / d } else { 0.0 };
    let final_clusters = replay
        .final_display
        .iter()
        .flatten()
        .collect::<HashSet<_>>()
        .len();
    Score {
        rows: rows.len(),
        truth_speakers: truth_speakers.len(),
        final_clusters,
        final_correct_pct: pct(fr, total),
        final_wrong_pct: pct(fw, total),
        final_unnamed_pct: pct(fu, total),
        live_correct_pct: pct(lr, lt),
        live_wrong_pct: pct(lw, lt),
        live_unnamed_pct: pct(lu, lt),
        first_shown_correct_pct: pct(fs_right, fs_total),
        flips: replay.flips,
        returns,
        wrong_first_rows,
        new_voice_own_label_median_ms: new_voice_latency.get(new_voice_latency.len() / 2).copied(),
        false_name_row_passes,
        voices,
        median_name_latency_ms: lat.get(lat.len() / 2).copied(),
        p90_name_latency_ms: lat.get(lat.len() * 9 / 10).copied(),
        never_named_rows: rows.len() - first_shown.len(),
        passes: replay.passes,
        refused_passes: replay.refused,
    }
}

#[test]
#[ignore = "needs the installed embedding model; validates the cohort recipe (LUM-0303)"]
fn the_shipped_cohort_regenerates_from_the_fixtures() {
    let emb = SpeakerEmbedder::load(&embedder::embedding_model_path().expect("model"))
        .expect("load embedder");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/audio/librispeech");
    let rebuilt = cohort_from_fixtures(&emb, &dir);
    let shipped = super::super::reference_cohort::REFERENCE_COHORT;
    assert_eq!(rebuilt.len(), shipped.len());
    let worst = rebuilt
        .iter()
        .zip(shipped)
        .map(|(a, b)| a.iter().zip(b.iter()).map(|(x, y)| x * y).sum::<f32>())
        .fold(f32::INFINITY, f32::min);
    println!(
        "[cohort] {} voices, lowest cosine to the shipped vector {worst:.4}",
        rebuilt.len()
    );
    assert!(worst > 0.99, "{worst}");
}

#[test]
#[ignore = "timing of the installed or a candidate embedding model; run optimized on an idle machine"]
fn embedding_cost_per_turn() {
    let model = env("LUMEN_LRA_EMBEDDER_MODEL").map_or_else(
        || embedder::embedding_model_path().expect("model"),
        std::path::PathBuf::from,
    );
    let emb = SpeakerEmbedder::load(&model).expect("load embedder");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/audio/librispeech");
    let pcm = crate::speaker_engine::der_eval::load_16k(&dir.join("1089.wav")).expect("fixture");
    for turn_ms in [1_500usize, 2_600, 6_000] {
        let len = (turn_ms * 16).min(pcm.len());
        let _ = emb.embed_turn_16k(&pcm[..len]);
        let mut took: Vec<f64> = (0..30)
            .map(|i| {
                let at = (i * 1_600) % (pcm.len() - len).max(1);
                let started = std::time::Instant::now();
                let _ = emb.embed_turn_16k(&pcm[at..at + len]);
                started.elapsed().as_secs_f64() * 1_000.0
            })
            .collect();
        took.sort_by(f64::total_cmp);
        println!(
            "[embed-cost] {} {turn_ms} ms turn: median {:.1} ms, p90 {:.1} ms",
            model
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default(),
            took[took.len() / 2],
            took[took.len() * 9 / 10]
        );
    }
}

#[test]
fn a_group_shows_only_once_it_holds_the_floor_and_stays_shown() {
    let row = |start_ms: i64, end_ms: i64| ReplayRow {
        start_ms,
        end_ms,
        arrival_ms: end_ms,
        turn: None,
    };
    // id1 holds 6 s from the first pass; id2 holds 2 s, then 6 s once a second row joins, then
    // loses that row again; id3 holds 1 s; id4 holds 1 s but carries a library name.
    let rows = [
        row(0, 6_000),
        row(6_000, 8_000),
        row(8_000, 12_000),
        row(12_000, 13_000),
        row(13_000, 14_000),
    ];
    let shown = |ids: &[(usize, &str)]| -> HashMap<usize, Option<String>> {
        ids.iter()
            .map(|&(row, id)| (row, Some(id.to_owned())))
            .collect()
    };
    let named = HashMap::from([("id4".to_owned(), "Ana".to_owned())]);
    let mut replay = Replay {
        snapshots: vec![
            (8_000, shown(&[(0, "id1"), (1, "id2")])),
            (12_000, shown(&[(0, "id1"), (1, "id2"), (2, "id2")])),
            (
                14_000,
                shown(&[(0, "id1"), (1, "id2"), (2, "id1"), (3, "id3"), (4, "id4")]),
            ),
        ],
        verdicts: Vec::new(),
        names: vec![HashMap::new(), HashMap::new(), named.clone()],
        arrival: rows.iter().map(|r| r.arrival_ms).collect(),
        final_display: vec![
            Some("id1".into()),
            Some("id2".into()),
            Some("id1".into()),
            Some("id3".into()),
            Some("id4".into()),
        ],
        final_names: named,
        flips: 0,
        passes: 3,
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
    apply_show_floor(&mut replay, &rows, ShowFloor::Fixed(5_000));
    let pass = |i: usize, row: usize| replay.snapshots[i].1[&row].clone();
    // First pass: id1 is over the floor, id2 is not yet.
    assert_eq!(pass(0, 0), Some("id1".into()));
    assert_eq!(pass(0, 1), None);
    // Second pass: id2 reaches 6 s and shows.
    assert_eq!(pass(1, 1), Some("id2".into()));
    // Third pass: id2 is back to 2 s but stays shown; id3 never reaches the floor; a named id
    // shows whatever it holds.
    assert_eq!(pass(2, 1), Some("id2".into()));
    assert_eq!(pass(2, 3), None);
    assert_eq!(pass(2, 4), Some("id4".into()));
    assert_eq!(
        replay.final_display,
        vec![
            Some("id1".into()),
            Some("id2".into()),
            Some("id1".into()),
            None,
            Some("id4".into()),
        ]
    );
}

/// Five lines and four ids under a growing floor (25%, 3 s to 10 s), with `quiet` reported by the
/// final pass as quiet speakers (LUM-0326).
fn floor_meeting(quiet: &[&str]) -> (Vec<ReplayRow>, Replay, ShowFloor) {
    let row = |start_ms: i64, end_ms: i64| ReplayRow {
        start_ms,
        end_ms,
        arrival_ms: end_ms,
        turn: None,
    };
    // A 25% floor between 3 s and 10 s. First pass: 7 s of lines, so the floor is its 3 s minimum.
    // Second pass and Stop: 51 s of lines, so 25% would be 12.75 s and the floor is its 10 s cap.
    let rows = [
        row(0, 4_000),
        row(4_000, 7_000),
        row(7_000, 47_000),
        row(47_000, 50_000),
        row(50_000, 51_000),
    ];
    let shown = |ids: &[(usize, &str)]| -> HashMap<usize, Option<String>> {
        ids.iter()
            .map(|&(row, id)| (row, Some(id.to_owned())))
            .collect()
    };
    let named = HashMap::from([("id4".to_owned(), "Ana".to_owned())]);
    let everyone = [(0, "id1"), (1, "id2"), (2, "id1"), (3, "id3"), (4, "id4")];
    let replay = Replay {
        snapshots: vec![
            (7_000, shown(&[(0, "id1"), (1, "id2")])),
            (51_000, shown(&everyone)),
        ],
        verdicts: Vec::new(),
        names: vec![HashMap::new(), named.clone()],
        arrival: rows.iter().map(|r| r.arrival_ms).collect(),
        final_display: everyone
            .iter()
            .map(|&(_, id)| Some(id.to_owned()))
            .collect(),
        final_names: named,
        flips: 0,
        passes: 2,
        refused: 0,
        absorbed: Vec::new(),
        units: Vec::new(),
        quiet_speakers: quiet.iter().map(|id| (*id).to_owned()).collect(),
        final_covered_all: true,
        final_pass: std::time::Duration::ZERO,
        live_passes: Vec::new(),
        folds: 0,
        fold_moves: 0,
        left_to_window: (0, [0; 4]),
    };
    let floor = ShowFloor::Growing {
        pct: 25.0,
        min_ms: 3_000,
        max_ms: 10_000,
    };
    (rows.to_vec(), replay, floor)
}

#[test]
fn a_growing_floor_rises_with_the_meeting_and_judges_the_saved_transcript_afresh() {
    let (rows, mut replay, floor) = floor_meeting(&[]);
    apply_show_floor(&mut replay, &rows, floor);
    let pass = |i: usize, row: usize| replay.snapshots[i].1[&row].clone();
    // Early, 3 s is enough: id1 (4 s) and id2 (3 s) both show.
    assert_eq!(pass(0, 0), Some("id1".into()));
    assert_eq!(pass(0, 1), Some("id2".into()));
    // Later the floor is 10 s: id2 stays shown live, but a new group with the same 3 s (id3)
    // does not; a named group shows whatever it holds.
    assert_eq!(pass(1, 1), Some("id2".into()));
    assert_eq!(pass(1, 3), None);
    assert_eq!(pass(1, 4), Some("id4".into()));
    // At Stop the saved transcript is judged over the whole meeting: id2 is under 10 s and is
    // saved without a speaker, although it was shown live.
    assert_eq!(
        replay.final_display,
        vec![
            Some("id1".into()),
            None,
            Some("id1".into()),
            None,
            Some("id4".into())
        ]
    );
}

#[test]
fn the_floor_scoring_keeps_the_quiet_speakers_the_final_pass_reported() {
    // LUM-0326: id3 reported as a quiet speaker is kept at Stop, though not while the meeting
    // runs; id2, not reported, is still saved without a speaker.
    let (rows, mut replay, floor) = floor_meeting(&["id3"]);
    apply_show_floor(&mut replay, &rows, floor);
    assert_eq!(replay.snapshots[1].1[&3], None);
    assert_eq!(
        replay.final_display,
        vec![
            Some("id1".into()),
            None,
            Some("id1".into()),
            Some("id3".into()),
            Some("id4".into())
        ]
    );
}

#[test]
fn an_engine_captures_lines_are_cut_into_the_units_the_app_cut() {
    // LUM-0333. The app's units come from turn keys the capture does not hold: lines of one
    // turn share a unit until the turn passes the cap, two lines can reach the engine in one
    // tick with the later one first, and a line can have no length at all.
    use crate::live_transcript_buffer::RowCommit;
    let commit = |id: &str, start_ms: i64, end_ms: i64, turn: &str| RowCommit {
        id: id.into(),
        start_ms,
        end_ms,
        turn_key: Some(turn.into()),
        speaker_id: None,
    };
    let mut session = super::runtime::Session::default();
    // One turn of three lines that outgrows the 8 s cap at its third line.
    session.commit(&commit("a", 0, 3_000, "t1"), 3_200);
    session.commit(&commit("b", 3_000, 6_000, "t1"), 6_200);
    session.commit(&commit("c", 6_000, 9_500, "t1"), 9_600);
    // Two turns that reached the engine in one tick, the later one committed first.
    session.commit(&commit("e", 14_000, 15_000, "t3"), 15_400);
    session.commit(&commit("d", 10_000, 13_000, "t2"), 15_400);
    // A line of no length, then one more of its turn.
    session.commit(&commit("f", 16_000, 16_000, "t4"), 16_200);
    session.commit(&commit("g", 16_000, 18_000, "t4"), 18_200);
    let a = &mut session.attributor;
    let nobody = LibraryEvidence {
        profiles: &[],
        negatives: &[],
    };
    let before = super::stop_capture::Before::take(
        a,
        18_200,
        super::MAX_WINDOW_UNITS,
        &HashMap::new(),
        nobody,
        &row_attribution::LocalEvidence::default(),
    );
    let outcome = a
        .finish(nobody, &[], &[], &[], &|| false, String::new)
        .expect("the pass at Stop");
    let capture = before.capture(a, &outcome, std::time::Duration::ZERO);
    let app: Vec<(i64, i64)> = capture
        .units
        .iter()
        .map(|unit| (unit.start_ms, unit.end_ms))
        .collect();
    assert_eq!(
        app,
        [
            (0, 6_000),
            (6_000, 9_500),
            (14_000, 15_000),
            (10_000, 13_000),
            (16_000, 18_000)
        ]
    );

    let rows = engine_capture_rows(&capture);
    assert_eq!(rows.len(), 7);
    let mut again = LiveRowAttributor::new(Opts::default());
    let mut builder = UnitBuilder::new(Policy::TurnKey);
    for row in &rows {
        builder.place(&mut again, row);
    }
    let replayed: Vec<(i64, i64)> = again
        .units()
        .iter()
        .map(|unit| (unit.start_ms, unit.end_ms))
        .collect();
    assert_eq!(replayed, app);
}

#[test]
fn jittered_rows_are_repeatable_and_bounded() {
    let rows = || {
        (0..50)
            .map(|i| ReplayRow {
                start_ms: i * 2_000,
                end_ms: i * 2_000 + 1_500,
                arrival_ms: i * 2_000 + 2_500,
                turn: Some(format!("t{i}")),
            })
            .collect::<Vec<_>>()
    };
    let a = jitter_rows(rows(), 250, 7);
    let b = jitter_rows(rows(), 250, 7);
    let c = jitter_rows(rows(), 250, 8);
    assert!(a
        .iter()
        .zip(&b)
        .all(|(x, y)| (x.start_ms, x.end_ms) == (y.start_ms, y.end_ms)));
    assert!(a
        .iter()
        .zip(&c)
        .any(|(x, y)| (x.start_ms, x.end_ms) != (y.start_ms, y.end_ms)));
    for (moved, (i, original)) in a.iter().zip(rows().iter().enumerate()) {
        assert!(
            (moved.start_ms - original.start_ms).abs() <= 250 || moved.start_ms == 0,
            "{i}"
        );
        assert!(moved.end_ms - moved.start_ms >= 60);
        assert!(moved.arrival_ms >= moved.end_ms);
        assert_eq!(moved.turn, original.turn);
    }
    let unchanged = jitter_rows(rows(), 0, 7);
    assert!(unchanged
        .iter()
        .zip(rows().iter())
        .all(|(x, y)| x.start_ms == y.start_ms));
}

#[test]
fn score_counts_returns_and_wrong_first_names() {
    let rows = [
        ReplayRow {
            start_ms: 0,
            end_ms: 1_000,
            arrival_ms: 1_000,
            turn: None,
        },
        ReplayRow {
            start_ms: 1_000,
            end_ms: 2_000,
            arrival_ms: 2_000,
            turn: None,
        },
    ];
    let truth = [
        TruthSegment {
            start: 0.0,
            end: 1.0,
            speaker: "A".into(),
        },
        TruthSegment {
            start: 1.0,
            end: 2.0,
            speaker: "B".into(),
        },
    ];
    let shown =
        |a: &str, b: &str| HashMap::from([(0, Some(a.to_owned())), (1, Some(b.to_owned()))]);
    let replay = Replay {
        // Row 0 goes id1 -> id2 -> back to id1; row 1 first shows id1, which
        // turns out to be the other person.
        snapshots: vec![
            (2_000, shown("id1", "id1")),
            (3_000, shown("id2", "id2")),
            (4_000, shown("id1", "id2")),
        ],
        verdicts: Vec::new(),
        names: vec![HashMap::new(); 3],
        arrival: vec![1_000, 2_000],
        final_display: vec![Some("id1".into()), Some("id2".into())],
        final_names: HashMap::new(),
        flips: 3,
        passes: 3,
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
    let s = score(&rows, &truth, &replay, &[]);
    assert_eq!(s.returns, 1);
    assert_eq!(s.wrong_first_rows, 1);
    // B's row first borrowed A's label, then showed B's own from the second pass.
    let b = s.voices.iter().find(|v| v.speaker == "B").expect("B");
    assert_eq!(b.first_row_ms, 2_000);
    assert_eq!(b.own_label_after_ms, Some(1_000));
    assert_eq!(b.borrowed_row_passes, 1);
    assert_eq!(b.own_row_passes, 2);
    assert_eq!(s.false_name_row_passes, 0);
    assert!((s.final_correct_pct - 100.0).abs() < 1e-9);
}

#[test]
#[ignore = "needs installed speaker models and a meeting fixture; see module docs"]
fn live_row_attribution_replay() {
    let wav = env("LUMEN_LRA_WAV").expect("LUMEN_LRA_WAV");
    let pcm = crate::speaker_engine::der_eval::load_16k(Path::new(&wav)).expect("meeting wav");
    let lag: i64 = env("LUMEN_LRA_LAG_MS").map_or(1_000, |v| v.parse().expect("lag"));
    let rows = match (env("LUMEN_LRA_CAPTURE"), env("LUMEN_LRA_ROWS")) {
        (Some(capture), _) => load_capture_rows(Path::new(&capture)),
        (None, Some(plain)) => load_plain_rows(Path::new(&plain), lag),
        _ => panic!("LUMEN_LRA_CAPTURE or LUMEN_LRA_ROWS"),
    };
    let rows = jitter_rows(
        rows,
        env("LUMEN_LRA_JITTER_MS").map_or(0, |v| v.parse().expect("LUMEN_LRA_JITTER_MS")),
        env("LUMEN_LRA_JITTER_SEED").map_or(1, |v| v.parse().expect("LUMEN_LRA_JITTER_SEED")),
    );
    let truth: Vec<TruthSegment> = serde_json::from_slice(
        &std::fs::read(env("LUMEN_LRA_TRUTH").expect("LUMEN_LRA_TRUTH")).expect("truth"),
    )
    .expect("truth segments");
    let policy = Policy::parse(&env("LUMEN_LRA_POLICY").unwrap_or_default());
    // The app's own lines are only cut into the app's units by their turn keys.
    let app_capture = env("LUMEN_LRA_CAPTURE").and_then(|path| engine_capture(Path::new(&path)));
    assert!(
        app_capture.is_none() || policy == Policy::TurnKey,
        "an engine capture is replayed with LUMEN_LRA_POLICY=turnkey"
    );
    // The app always moves a merged speaker's lines. Without that here, a speaker merged away
    // in a live pass keeps its id free for a later group, and the comparison with the app at
    // the end would count the two as one.
    assert!(
        app_capture.is_none() || env("LUMEN_LRA_APPLY_ABSORB").as_deref() == Some("1"),
        "an engine capture is replayed with LUMEN_LRA_APPLY_ABSORB=1"
    );
    let cadence: i64 = env("LUMEN_LRA_CADENCE_MS").map_or(1_000, |v| v.parse().expect("cadence"));
    let emb = match env("LUMEN_LRA_EMBEDDER_MODEL") {
        // A candidate embedding model (LUM-0303): its voices live in another space,
        // so the reference cohort is rebuilt from the same fixtures in that space.
        Some(path) => {
            let emb = SpeakerEmbedder::load(Path::new(&path)).expect("load candidate embedder");
            let dir =
                env("LUMEN_LRA_COHORT_DIR").expect("LUMEN_LRA_COHORT_DIR with a candidate model");
            super::super::reference_cohort::use_evaluation_cohort(cohort_from_fixtures(
                &emb,
                Path::new(&dir),
            ));
            emb
        }
        None => SpeakerEmbedder::load(&embedder::embedding_model_path().expect("embedding model"))
            .expect("load embedder"),
    };
    let library = match env("LUMEN_LRA_PROFILES") {
        Some(p) => {
            let map: BTreeMap<String, String> =
                serde_json::from_slice(&std::fs::read(p).expect("profiles")).expect("profiles");
            enrol(&map, &emb)
        }
        None => Vec::new(),
    };
    let segmenter = (env("LUMEN_LRA_SEPARATIONS").as_deref() == Some("1")).then(|| {
        let path = crate::speaker_engine::segmentation::segmentation_model_path()
            .expect("segmentation model");
        crate::speaker_engine::segmentation::PyannoteSegmenter::load(&path).expect("load segmenter")
    });
    let opts = Opts {
        library_separates: env("LUMEN_LRA_LIBRARY_SEPARATES")
            .map_or(Opts::default().library_separates, |v| v == "1"),
        join_leftover_groups: env("LUMEN_LRA_JOIN_LEFTOVERS")
            .map_or(Opts::default().join_leftover_groups, |v| v == "1"),
        library_similarity: env("LUMEN_LRA_LIBRARY_SIM")
            .map_or(Opts::default().library_similarity, |v| {
                v.parse().expect("LUMEN_LRA_LIBRARY_SIM")
            }),
        library_share_of_best: env("LUMEN_LRA_LIBRARY_SHARE")
            .map_or(Opts::default().library_share_of_best, |v| {
                v.parse().expect("LUMEN_LRA_LIBRARY_SHARE")
            }),
        library_share_of_best_brief: env("LUMEN_LRA_LIBRARY_SHARE_BRIEF")
            .map_or(Opts::default().library_share_of_best_brief, |v| {
                v.parse().expect("LUMEN_LRA_LIBRARY_SHARE_BRIEF")
            }),
        library_cohort_z: env("LUMEN_LRA_LIBRARY_Z")
            .map_or(Opts::default().library_cohort_z, |v| {
                v.parse().expect("LUMEN_LRA_LIBRARY_Z")
            }),
        library_cohort_z_settled: env("LUMEN_LRA_LIBRARY_Z_SETTLED")
            .map_or(Opts::default().library_cohort_z_settled, |v| {
                v.parse().expect("LUMEN_LRA_LIBRARY_Z_SETTLED")
            }),
        library_cohort_floor: env("LUMEN_LRA_LIBRARY_Z_FLOOR")
            .map_or(Opts::default().library_cohort_floor, |v| {
                v.parse().expect("LUMEN_LRA_LIBRARY_Z_FLOOR")
            }),
        heard_fill: env("LUMEN_LRA_HEARD_FILL").map_or(Opts::default().heard_fill, |v| {
            match v.as_str() {
                "any" => HeardFill::Any,
                "margin" => HeardFill::MarginOnly,
                "never" => HeardFill::Never,
                other => panic!("LUMEN_LRA_HEARD_FILL: any, margin or never, not {other:?}"),
            }
        }),
        found_z: env("LUMEN_LRA_FOUND_Z").map_or(Opts::default().found_z, |v| {
            v.parse().expect("LUMEN_LRA_FOUND_Z")
        }),
        found_raw_floor: env("LUMEN_LRA_FOUND_RAW_FLOOR")
            .map_or(Opts::default().found_raw_floor, |v| {
                v.parse().expect("LUMEN_LRA_FOUND_RAW_FLOOR")
            }),
        found_group_raw_floor: env("LUMEN_LRA_FOUND_GROUP_RAW")
            .map_or(Opts::default().found_group_raw_floor, |v| {
                (v != "off").then(|| v.parse().expect("LUMEN_LRA_FOUND_GROUP_RAW"))
            }),
        assign_z: env("LUMEN_LRA_ASSIGN_Z").map_or(Opts::default().assign_z, |v| {
            v.parse().expect("LUMEN_LRA_ASSIGN_Z")
        }),
        assign_z_margin: env("LUMEN_LRA_ASSIGN_MARGIN")
            .map_or(Opts::default().assign_z_margin, |v| {
                v.parse().expect("LUMEN_LRA_ASSIGN_MARGIN")
            }),
        corroborate_z: env("LUMEN_LRA_CORROBORATE_Z").map_or(Opts::default().corroborate_z, |v| {
            v.parse().expect("LUMEN_LRA_CORROBORATE_Z")
        }),
        min_rows_to_corroborate: env("LUMEN_LRA_CORROBORATE_ROWS")
            .map_or(Opts::default().min_rows_to_corroborate, |v| {
                v.parse().expect("LUMEN_LRA_CORROBORATE_ROWS")
            }),
        two_voice_bar: match env("LUMEN_LRA_TWO_VOICE_BAR").as_deref() {
            Some("off") => None,
            Some(v) => Some(v.parse().expect("LUMEN_LRA_TWO_VOICE_BAR")),
            None => Opts::default().two_voice_bar,
        },
        overlap_dominance: match env("LUMEN_LRA_OVERLAP_DOMINANCE").as_deref() {
            Some("off") => None,
            Some(v) => {
                let ratio: f32 = v.parse().expect("LUMEN_LRA_OVERLAP_DOMINANCE");
                assert!(
                    ratio >= 1.0,
                    "LUMEN_LRA_OVERLAP_DOMINANCE must be at least 1"
                );
                Some(ratio)
            }
            None => Opts::default().overlap_dominance,
        },
        turn_agreements: env("LUMEN_LRA_TURN_AGREEMENTS").as_deref() != Some("off"),
        join_small_groups: env("LUMEN_LRA_SMALL_GROUPS").as_deref() != Some("off"),
        show_quiet_speakers: env("LUMEN_LRA_QUIET_SPEAKERS").as_deref() != Some("off"),
        window_rows: env("LUMEN_LRA_WINDOW_ROWS").map_or(Opts::default().window_rows, |v| {
            v.parse().expect("LUMEN_LRA_WINDOW_ROWS")
        }),
        live_min_turn_agreements: match env("LUMEN_LRA_LIVE_TURN_AGREEMENTS").as_deref() {
            Some("off") => None,
            Some(v) => Some(v.parse().expect("LUMEN_LRA_LIVE_TURN_AGREEMENTS")),
            None => Opts::default().live_min_turn_agreements,
        },
        earlier_lines: match env("LUMEN_LRA_EARLIER_LINES").as_deref() {
            Some("off") => 0,
            Some(v) => v.parse().expect("LUMEN_LRA_EARLIER_LINES"),
            None => Opts::default().earlier_lines,
        },
        recent_units: env("LUMEN_LRA_RECENT_UNITS").map_or(Opts::default().recent_units, |v| {
            v.parse().expect("LUMEN_LRA_RECENT_UNITS")
        }),
        ..Opts::default()
    };
    let started = std::time::Instant::now();
    let result = replay(
        &pcm,
        &rows,
        &library,
        &emb,
        segmenter.as_ref(),
        policy,
        cadence,
        opts,
    );
    let elapsed = started.elapsed();
    // An engine capture replayed as it stands (no edge moved) must be cut into the app's units:
    // every other figure of the run rests on that.
    if let Some(capture) = app_capture
        .as_ref()
        .filter(|_| env("LUMEN_LRA_JITTER_MS").is_none_or(|v| v == "0"))
    {
        let spans = |units: &mut dyn Iterator<Item = (i64, i64)>| units.collect::<Vec<_>>();
        let app = spans(&mut capture.units.iter().map(|u| (u.start_ms, u.end_ms)));
        let replayed = spans(&mut result.units.iter().map(|u| (u.start_ms, u.end_ms)));
        let differ = app
            .iter()
            .zip(&replayed)
            .filter(|(app, replayed)| app != replayed)
            .count()
            + app.len().abs_diff(replayed.len());
        assert!(
            differ == 0,
            "the replay cut {} units and the app {}; {differ} differ",
            replayed.len(),
            app.len()
        );
        // Then how far the speakers it ends with are the app's own, line by line, with every
        // speaker counted (the floor comes later, here and in the app).
        let mut lines: Vec<&super::stop_capture::CapturedRow> = capture.rows.iter().collect();
        lines.sort_by_key(|line| line.committed_ms);
        let mut app: Vec<Option<String>> =
            lines.iter().map(|line| line.shown_after.clone()).collect();
        super::stop_capture_eval::fold(&mut app, &capture.result.absorbed);
        let mut replayed = result.final_display.clone();
        super::stop_capture_eval::fold(&mut replayed, &result.absorbed);
        let line_ms: Vec<i64> = lines
            .iter()
            .map(|line| (line.end_ms - line.start_ms).max(0))
            .collect();
        let (same, total) = super::stop_capture_eval::agreement(&line_ms, &app, &replayed);
        println!(
            "LRA {} against the app: {:.1}% of line time ends under the same speaker ({:.0} s of {:.0} s differ)",
            env("LUMEN_LRA_LABEL").unwrap_or_default(),
            100.0 * same as f64 / total.max(1) as f64,
            (total - same) as f64 / 1000.0,
            total as f64 / 1000.0
        );
    }
    let enrolled: Vec<String> = library.iter().map(|(id, _)| id.clone()).collect();
    let mut result = result;
    let floor = env("LUMEN_LRA_SHOW_FLOOR_MS")
        .map(|v| ShowFloor::Fixed(v.parse().expect("LUMEN_LRA_SHOW_FLOOR_MS")))
        .or_else(|| {
            env("LUMEN_LRA_SHOW_FLOOR_SHARE").map(|v| {
                let part = |i: usize| v.split(':').nth(i).expect("LUMEN_LRA_SHOW_FLOOR_SHARE");
                ShowFloor::Growing {
                    pct: part(0).parse().expect("LUMEN_LRA_SHOW_FLOOR_SHARE pct"),
                    min_ms: part(1).parse().expect("LUMEN_LRA_SHOW_FLOOR_SHARE min_ms"),
                    max_ms: part(2).parse().expect("LUMEN_LRA_SHOW_FLOOR_SHARE max_ms"),
                }
            })
        });
    if let Some(floor) = floor {
        apply_show_floor(&mut result, &rows, floor);
    }
    let s = score(&rows, &truth, &result, &enrolled);
    let label = env("LUMEN_LRA_LABEL").unwrap_or_default();
    println!(
        "LRA {label} policy={policy:?} cadence={cadence}ms library={} separations={} audio={:.1}s wall={:.1}s",
        library.len(),
        segmenter.is_some(),
        pcm.len() as f64 / SAMPLE_RATE as f64,
        elapsed.as_secs_f64()
    );
    println!(
        "LRA {label} final: correct={:.1}% wrong={:.1}% unnamed={:.1}% clusters={}/{} | live: correct={:.1}% wrong={:.1}% unnamed={:.1}% | first-shown correct={:.1}% wrong-first rows={} | flips={} returns={} | name latency median={:?}ms p90={:?}ms never={} | rows={} passes={} refused={}",
        s.final_correct_pct,
        s.final_wrong_pct,
        s.final_unnamed_pct,
        s.final_clusters,
        s.truth_speakers,
        s.live_correct_pct,
        s.live_wrong_pct,
        s.live_unnamed_pct,
        s.first_shown_correct_pct,
        s.wrong_first_rows,
        s.flips,
        s.returns,
        s.median_name_latency_ms,
        s.p90_name_latency_ms,
        s.never_named_rows,
        s.rows,
        s.passes,
        s.refused_passes
    );
    let voices: Vec<String> = s
        .voices
        .iter()
        .map(|v| {
            format!(
                "{}{} own-label-after={:?}ms own={} borrowed={} unknown={} false-name={}",
                v.speaker,
                if v.enrolled { "(enrolled)" } else { "" },
                v.own_label_after_ms,
                v.own_row_passes,
                v.borrowed_row_passes,
                v.unknown_row_passes,
                v.false_name_row_passes
            )
        })
        .collect();
    println!(
        "LRA {label} voices: new-voice own-label median={:?}ms false-name row-passes={} | {}",
        s.new_voice_own_label_median_ms,
        s.false_name_row_passes,
        voices.join(" | ")
    );
    println!(
        "LRA {label} stop: units={} covered-all={} final-pass={:.0}ms",
        result.units.len(),
        result.final_covered_all,
        result.final_pass.as_secs_f64() * 1000.0
    );
    // What a live pass costs: the runtime shrinks its window when one takes over 120 ms.
    let mut live_ms: Vec<f64> = result
        .live_passes
        .iter()
        .map(|took| took.as_secs_f64() * 1000.0)
        .collect();
    live_ms.sort_by(f64::total_cmp);
    let at = |share: f64| {
        live_ms
            .get(((live_ms.len() as f64 - 1.0) * share).round() as usize)
            .copied()
            .unwrap_or(0.0)
    };
    println!(
        "LRA {label} live passes: {} | median {:.1} ms, nine in ten under {:.1} ms, longest {:.1} ms | over 120 ms: {}",
        live_ms.len(),
        at(0.5),
        at(0.9),
        at(1.0),
        live_ms.iter().filter(|ms| **ms > 120.0).count()
    );
    println!(
        "LRA {label} folds: {} while recording, moving {} lines no pass decided (flips counts a line only when a pass decides it)",
        result.folds, result.fold_moves
    );
    let [no_home, shared_home, outranked, named] = result.left_to_window.1;
    println!(
        "LRA {label} left to the window: {} live passes with an earlier line that said nothing | lines: {} no home, {} shared home, {} outranked, {} under a name",
        result.left_to_window.0, no_home, shared_home, outranked, named
    );
    println!(
        "LRA-JSON {}",
        serde_json::to_string(&s).expect("score json")
    );
    if let Some(path) = env("LUMEN_LRA_EMBED_DUMP") {
        // Each unit's voice and the reference cohort, so the founding step can be studied offline.
        let units: Vec<_> = result
            .units
            .iter()
            .map(|u| {
                serde_json::json!({"start_ms": u.start_ms, "end_ms": u.end_ms,
                    "voiced": u.observation.as_ref().map(|o| o.voiced),
                    "embedding": u.observation.as_ref().map(|o| &o.embedding)})
            })
            .collect();
        let cohort: Vec<&[f32]> =
            super::super::reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG)
                .to_vec();
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"units": units, "cohort": cohort}))
                .expect("embed dump json"),
        )
        .expect("write embed dump");
    }
    if let Some(dump) = env("LUMEN_LRA_DUMP") {
        let with_trace = env("LUMEN_LRA_DUMP_TRACE").as_deref() != Some("off");
        let rows_json: Vec<_> = rows
            .iter()
            .zip(&result.final_display)
            .enumerate()
            .map(|(i, (r, shown))| {
                // Display history: (pass time, id) at every change.
                let mut history: Vec<(i64, Option<String>)> = Vec::new();
                for (t, snap) in &result.snapshots {
                    if let Some(now) = snap.get(&i) {
                        if history.last().map(|(_, id)| id) != Some(now) {
                            history.push((*t, now.clone()));
                        }
                    }
                }
                let trace: Vec<_> = result
                    .snapshots
                    .iter()
                    .zip(&result.verdicts)
                    .filter(|_| with_trace)
                    .filter_map(|((t, snap), verdicts)| {
                        let now = snap.get(&i)?;
                        let (reason, score) = verdicts.get(i).copied().flatten().unwrap_or(("none", 0.0));
                        Some(serde_json::json!([t, now, reason, score]))
                    })
                    .collect();
                serde_json::json!({"start_ms": r.start_ms, "end_ms": r.end_ms, "arrival_ms": r.arrival_ms,
                    "turn": r.turn, "speaker_id": shown, "history": history, "trace": trace})
            })
            .collect();
        let speakers: Vec<_> = result
            .final_display
            .iter()
            .flatten()
            .collect::<HashSet<_>>()
            .into_iter()
            .map(|id| {
                serde_json::json!({"id": id, "profile": result.final_names.get(id),
                "match_source": "row_attribution"})
            })
            .collect();
        std::fs::write(
            &dump,
            serde_json::to_vec(&serde_json::json!({"rows": rows_json, "speakers": speakers,
                "quiet_speakers": result.quiet_speakers, "absorbed": result.absorbed}))
            .expect("dump json"),
        )
        .expect("write dump");
    }
}

/// LUM-0330, the seventh review's fifth test, kept to record how the live score reads a person
/// shown under a second speaker: through the final display and the folds, so the same screen
/// counts as right when the second speaker was folded into the first and as wrong when its
/// lines were moved back one by one. Acceptance criterion 2 (a person shown as two speakers
/// holding a minute or more each) is therefore measured from the saved bench dumps, not from
/// this score (the LUM-0330 ticket).
#[test]
fn a_second_speaker_for_one_person_scores_by_how_it_was_joined() {
    let rows = [
        ReplayRow {
            start_ms: 0,
            end_ms: 1_000,
            arrival_ms: 1_000,
            turn: None,
        },
        ReplayRow {
            start_ms: 1_000,
            end_ms: 2_000,
            arrival_ms: 2_000,
            turn: None,
        },
    ];
    let truth = [TruthSegment {
        start: 0.0,
        end: 2.0,
        speaker: "A".into(),
    }];
    let replay = |absorbed: Vec<(String, String)>| Replay {
        snapshots: vec![(
            2_000,
            HashMap::from([(0, Some("id1".to_owned())), (1, Some("id2".to_owned()))]),
        )],
        verdicts: Vec::new(),
        names: vec![HashMap::new()],
        arrival: vec![1_000, 2_000],
        final_display: vec![Some("id1".into()), Some("id1".into())],
        final_names: HashMap::new(),
        flips: 1,
        passes: 1,
        refused: 0,
        absorbed,
        units: Vec::new(),
        quiet_speakers: Vec::new(),
        final_covered_all: true,
        final_pass: std::time::Duration::ZERO,
        live_passes: Vec::new(),
        folds: 0,
        fold_moves: 0,
        left_to_window: (0, [0; 4]),
    };
    let folded = score(
        &rows,
        &truth,
        &replay(vec![("id2".into(), "id1".into())]),
        &[],
    );
    let moved = score(&rows, &truth, &replay(Vec::new()), &[]);
    assert_eq!(folded.live_wrong_pct, 0.0);
    assert_eq!(moved.live_wrong_pct, 50.0);
}
