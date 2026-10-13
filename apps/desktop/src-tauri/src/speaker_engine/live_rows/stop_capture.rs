//! What the speaker engine held at Stop, written out for the replay bench (LUM-0333).
//!
//! Speaker fixes are chosen on a bench that replays a meeting outside the app. A replay of the
//! lines a meeting saved is not given what the engine was given: the saved lines carry their
//! final bounds and no arrival time, and the bench hears every unit from an audio file, where
//! the engine heard what the capture tap still held when it listened. This file holds what the
//! pass at Stop was given and what it put on the lines, so the bench can repeat that pass and
//! swap one input at a time for its own.
//!
//! It is written only by a development build, only for a meeting on the disposable data root of
//! a live replay, and only when `LUMEN_TEST_SPEAKER_CAPTURE=1` (see [`for_new_recording`]). It
//! holds spans, ids, voices and counts, and no transcript text. The voices include the voice
//! library the pass was given, so the switch is for registered public fixtures on a root with
//! no real person's voice in it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{LiveRowAttributor, PassOutcome};
use crate::speaker_engine::row_attribution::{LibraryEvidence, LibraryProfile, LocalEvidence};

/// Set to `1` to write the capture. Read once, when a recording's attributor starts.
pub(crate) const SWITCH: &str = "LUMEN_TEST_SPEAKER_CAPTURE";
/// The capture's name inside the replay's data root.
pub(crate) const FILE_NAME: &str = "speaker-engine-at-stop.json";
const VERSION: u32 = 1;

/// Where this process writes the capture, or `None`, which is every release build, every
/// recording outside a live replay's disposable root, and every replay without the switch.
fn path() -> Option<PathBuf> {
    path_from(
        crate::runtime_paths::debug_replay_data_root(),
        std::env::var(SWITCH).ok().as_deref(),
    )
}

fn path_from(replay_root: Option<PathBuf>, switch: Option<&str>) -> Option<PathBuf> {
    if switch.map(str::trim) != Some("1") {
        return None;
    }
    Some(replay_root?.join(FILE_NAME))
}

/// [`path`] for a recording that is starting, with whatever an earlier recording on the same
/// root left there removed. The file carries no time and no meeting, so a file from an earlier
/// meeting could otherwise be read as this one's when this one writes nothing (no lines, a pass
/// that was refused, a Stop that gave up waiting).
pub(crate) fn for_new_recording() -> Option<PathBuf> {
    let path = path()?;
    forget_earlier(&path);
    Some(path)
}

fn forget_earlier(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(part_of(path));
}

/// Where the capture is written before it is moved into place whole.
fn part_of(path: &Path) -> PathBuf {
    path.with_extension("json.part")
}

/// Everything the pass at Stop grouped the meeting from, and what it then put on the lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct StopCapture {
    pub version: u32,
    /// The voice model the units' voices came from, so they are never compared with another
    /// model's. `None` in a file written before this was recorded.
    #[serde(default)]
    pub voice_model: Option<String>,
    /// Audio the tap had streamed when the pass ran, on the tap's clock.
    pub stream_end_ms: i64,
    /// The most units the next live pass could have re-clustered: [`super::MAX_WINDOW_UNITS`]
    /// unless slow passes had shrunk the cap. A pass of a meeting that has outgrown one takes
    /// fewer (see `LiveSample::pass_units`).
    pub live_window_units: usize,
    pub units: Vec<CapturedUnit>,
    pub rows: Vec<CapturedRow>,
    /// Unit pairs the speaker-change model heard as two people inside one window of audio.
    pub separations: Vec<(usize, usize)>,
    /// Unit pairs it heard as one person there.
    pub agreements: Vec<(usize, usize)>,
    /// Per unit, the samples it heard as one voice and as two at once.
    pub voices: Vec<(usize, usize)>,
    /// Speakers a reader named, with the library profile each was linked to.
    pub named_by_reader: BTreeMap<String, Option<String>>,
    /// Speakers the library had named before the pass.
    pub named_by_library: BTreeMap<String, String>,
    pub library: Vec<LibraryProfile>,
    pub library_negatives: Vec<LibraryProfile>,
    pub result: CapturedResult,
    /// What the lines showed while the meeting ran, about once a minute. Empty in a file
    /// written before this was recorded.
    #[serde(default)]
    pub live: Vec<LiveSample>,
}

/// The lines as the engine held them after one live pass, before the transcript takes the
/// result: how much line time each speaker showed, the window the pass was allowed and how
/// long its clustering took.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct LiveSample {
    /// The tap's clock when the pass ran.
    pub at_ms: i64,
    /// The most units a pass could re-cluster at that moment: the cap the runtime shrinks when
    /// passes run slow and grows back when they do not.
    pub window_units: usize,
    /// Units the pass took in all: its window and the earlier lines beside it. Once a meeting
    /// has outgrown a pass this is the smaller number, whatever the cap. `0` in a file written
    /// before this was recorded.
    #[serde(default)]
    pub pass_units: usize,
    pub pass_ms: u64,
    /// Line time under each speaker shown, by speaker id.
    pub shown: Vec<(String, i64)>,
    /// Line time under no speaker.
    pub nobody_ms: i64,
}

impl LiveSample {
    pub(crate) fn take(
        attributor: &LiveRowAttributor,
        at_ms: i64,
        window_units: usize,
        took: Duration,
    ) -> Self {
        let mut shown: BTreeMap<&str, i64> = BTreeMap::new();
        let mut nobody_ms = 0;
        for row in &attributor.rows {
            let line_ms = (row.end_ms - row.start_ms).max(0);
            match row.display.displayed.as_deref() {
                Some(id) => *shown.entry(id).or_default() += line_ms,
                None => nobody_ms += line_ms,
            }
        }
        Self {
            at_ms,
            window_units,
            pass_units: attributor.last_pass_units(),
            pass_ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
            shown: shown
                .into_iter()
                .map(|(id, ms)| (id.to_owned(), ms))
                .collect(),
            nobody_ms,
        }
    }
}

/// One span of audio the pass listened to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CapturedUnit {
    pub start_ms: i64,
    pub end_ms: i64,
    /// No further row could join it, before Stop closed every unit.
    pub closed: bool,
    /// The unit end its voice was last listened for; `None` when it never was.
    pub heard_to_ms: Option<i64>,
    /// Samples the voice was computed from. `None` with no voice: the unit was too short, the
    /// model refused it, or its audio had left the tap before the engine listened.
    pub voiced: Option<usize>,
    pub voice: Option<Vec<f32>>,
}

/// One transcript line as the engine held it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CapturedRow {
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    /// Units under the line and how many ms of it each covers.
    pub units: Vec<(usize, i64)>,
    /// When the engine was given the line, on the tap's clock.
    pub committed_ms: i64,
    pub shown_before: Option<String>,
    /// A reader corrected the line, to `corrected_to` (`None`: to nobody).
    pub corrected: bool,
    pub corrected_to: Option<String>,
    /// The correction says whose voice the line is (see `Row::lock_votes`).
    pub correction_votes: bool,
    pub shown_after: Option<String>,
}

/// What the pass reported besides the speakers on the lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CapturedResult {
    pub minted: Vec<String>,
    pub absorbed: Vec<(String, String)>,
    pub names: Vec<(String, Option<String>)>,
    pub quiet_speakers: Vec<String>,
    /// How long the pass's clustering took.
    pub pass_ms: u64,
}

/// What must be read before the pass at Stop runs, because the pass changes it: what each line
/// shows, which units are closed, the names the library gave. The units' voices and the lines'
/// spans are still in the attributor afterwards and are read then (see [`Before::capture`]).
#[derive(Debug, Clone)]
pub(crate) struct Before {
    stream_end_ms: i64,
    live_window_units: usize,
    shown: Vec<Option<String>>,
    closed: Vec<bool>,
    heard_to: Vec<Option<i64>>,
    evidence: LocalEvidence,
    named_by_library: BTreeMap<String, String>,
    library: Vec<LibraryProfile>,
    library_negatives: Vec<LibraryProfile>,
}

impl Before {
    pub(crate) fn take(
        attributor: &LiveRowAttributor,
        stream_end_ms: i64,
        live_window_units: usize,
        observed_end: &HashMap<usize, i64>,
        library: LibraryEvidence<'_>,
        evidence: &LocalEvidence,
    ) -> Self {
        Self {
            stream_end_ms,
            live_window_units,
            shown: attributor
                .rows
                .iter()
                .map(|row| row.display.displayed.clone())
                .collect(),
            closed: attributor.units.iter().map(|unit| unit.closed).collect(),
            heard_to: (0..attributor.units.len())
                .map(|unit| observed_end.get(&unit).copied())
                .collect(),
            evidence: evidence.clone(),
            named_by_library: attributor
                .id_profiles
                .iter()
                .map(|(id, profile)| (id.clone(), profile.clone()))
                .collect(),
            library: library.profiles.to_vec(),
            library_negatives: library.negatives.to_vec(),
        }
    }

    /// The capture, once the pass has run on `attributor` and returned `outcome`.
    pub(crate) fn capture(
        self,
        attributor: &LiveRowAttributor,
        outcome: &PassOutcome,
        took: Duration,
    ) -> StopCapture {
        let units = attributor
            .units
            .iter()
            .enumerate()
            .map(|(index, unit)| CapturedUnit {
                start_ms: unit.start_ms,
                end_ms: unit.end_ms,
                closed: self.closed.get(index).copied().unwrap_or(unit.closed),
                heard_to_ms: self.heard_to.get(index).copied().flatten(),
                voiced: unit.observation.as_ref().map(|heard| heard.voiced),
                voice: unit
                    .observation
                    .as_ref()
                    .map(|heard| heard.embedding.clone()),
            })
            .collect();
        let rows = attributor
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| CapturedRow {
                id: row.id.clone(),
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                units: row.units.clone(),
                committed_ms: row.committed_ms,
                shown_before: self.shown.get(index).cloned().flatten(),
                corrected: row.locked.is_some(),
                corrected_to: row.locked.clone().flatten(),
                correction_votes: row.lock_votes,
                shown_after: row.display.displayed.clone(),
            })
            .collect();
        StopCapture {
            version: VERSION,
            voice_model: Some(crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG.to_owned()),
            stream_end_ms: self.stream_end_ms,
            live_window_units: self.live_window_units,
            units,
            rows,
            separations: self.evidence.separations,
            agreements: self.evidence.agreements,
            voices: self
                .evidence
                .voices
                .iter()
                .map(|heard| (heard.one, heard.two))
                .collect(),
            named_by_reader: attributor
                .manual_ids
                .iter()
                .map(|(id, profile)| (id.clone(), profile.clone()))
                .collect(),
            named_by_library: self.named_by_library,
            library: self.library,
            library_negatives: self.library_negatives,
            result: CapturedResult {
                minted: outcome.minted.clone(),
                absorbed: outcome.absorbed.clone(),
                names: outcome.names.clone(),
                quiet_speakers: outcome.quiet_speakers.clone(),
                pass_ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
            },
            live: Vec::new(),
        }
    }
}

/// Write the capture, whole or not at all. A failure is logged and costs the meeting nothing.
pub(crate) fn write(path: &Path, capture: &StopCapture) {
    let written = serde_json::to_vec(capture)
        .map_err(|error| error.to_string())
        .and_then(|bytes| {
            let part = part_of(path);
            std::fs::write(&part, bytes)
                .and_then(|()| std::fs::rename(&part, path))
                .map_err(|error| error.to_string())
        });
    match written {
        Ok(()) => log::info!(
            "[live-rows] wrote what the engine held at Stop: {} units, {} lines ({FILE_NAME})",
            capture.units.len(),
            capture.rows.len()
        ),
        Err(error) => {
            log::warn!("[live-rows] could not write what the engine held at Stop: {error}")
        }
    }
}

/// How far the app's clock ran ahead of the audio file a driven run played, from each of the
/// app's times on. A driven run is already streaming while it loads the file, so every line
/// sits later than its audio by the loading time (a few seconds for a long file). And the
/// stream loses whatever the app sheds while it waits to reconnect after the vendor ends a
/// session, so later lines sit that much earlier again. The bench and the reference keep the
/// file's time.
#[cfg(test)]
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FileClock(Vec<(i64, i64)>);

#[cfg(test)]
impl FileClock {
    /// `<lead_ms>` for one lead through the whole run, or `<from_ms>:<lead_ms>,…` with each
    /// lead holding from that time of the app's clock until the next. Nothing: one clock.
    pub(crate) fn parse(text: &str) -> Self {
        let mut steps: Vec<(i64, i64)> = text
            .split(',')
            .map(str::trim)
            .filter(|step| !step.is_empty())
            .map(|step| {
                let number = |text: &str| -> i64 { text.trim().parse().expect("clock ms") };
                match step.split_once(':') {
                    Some((from, lead)) => (number(from), number(lead)),
                    None => (0, number(step)),
                }
            })
            .collect();
        steps.sort_unstable();
        Self(steps)
    }

    /// Each step as `(from_ms, lead_ms)`, in order of time.
    pub(crate) fn steps(&self) -> &[(i64, i64)] {
        &self.0
    }

    /// The lead at `app_ms` of the app's clock.
    pub(crate) fn lead_at(&self, app_ms: i64) -> i64 {
        self.0
            .iter()
            .take_while(|(from, _)| *from <= app_ms)
            .last()
            .map_or(0, |(_, lead)| *lead)
    }
}

#[cfg(test)]
impl StopCapture {
    /// The same capture with every time on the audio file's clock. A unit and a line each move
    /// whole, by the lead at their own start, so each keeps its length, and its place in the
    /// order while leads only fall; what the app heard before the file began ends at the file's
    /// start. With one lead nothing the pass reads changes. At a step the gap between the units
    /// either side of it changes by the step, and a line can be moved by another lead than its
    /// unit, so the pass can see such a pair differently: the swap test repeats the pass on the
    /// moved capture and fails when it does.
    pub(crate) fn onto(mut self, clock: &FileClock) -> Self {
        let moved = |ms: i64, anchor_ms: i64| (ms - clock.lead_at(anchor_ms)).max(0);
        for unit in &mut self.units {
            let anchor = unit.start_ms;
            unit.start_ms = moved(unit.start_ms, anchor);
            unit.end_ms = moved(unit.end_ms, anchor);
            unit.heard_to_ms = unit.heard_to_ms.map(|ms| moved(ms, anchor));
        }
        for row in &mut self.rows {
            let anchor = row.start_ms;
            row.start_ms = moved(row.start_ms, anchor);
            row.end_ms = moved(row.end_ms, anchor);
            row.committed_ms = moved(row.committed_ms, anchor);
        }
        self.stream_end_ms = moved(self.stream_end_ms, self.stream_end_ms);
        for sample in &mut self.live {
            sample.at_ms = moved(sample.at_ms, sample.at_ms);
        }
        self
    }

    pub(crate) fn read(path: &Path) -> Self {
        Self::from_json(
            serde_json::from_slice(&std::fs::read(path).expect("engine capture")).expect("json"),
        )
    }

    pub(crate) fn from_json(value: serde_json::Value) -> Self {
        let capture: Self = serde_json::from_value(value).expect("engine capture");
        assert_eq!(capture.version, VERSION, "engine capture version");
        capture
    }

    pub(crate) fn local_evidence(&self) -> LocalEvidence {
        LocalEvidence {
            separations: self.separations.clone(),
            agreements: self.agreements.clone(),
            voices: self
                .voices
                .iter()
                .map(|&(one, two)| crate::speaker_engine::row_attribution::VoiceCounts { one, two })
                .collect(),
        }
    }

    /// The attributor as it stood when Stop asked for the pass.
    pub(crate) fn attributor(
        &self,
        opts: crate::speaker_engine::row_attribution::Opts,
    ) -> LiveRowAttributor {
        use crate::speaker_engine::row_attribution::RowObservation;
        let mut a = LiveRowAttributor::new(opts);
        for unit in &self.units {
            let index = a.push_unit(unit.start_ms, unit.end_ms);
            if let (Some(voice), Some(voiced)) = (&unit.voice, unit.voiced) {
                a.observe_unit(
                    index,
                    Some(RowObservation {
                        embedding: voice.clone(),
                        voiced,
                    }),
                );
            }
            if unit.closed {
                a.close_unit(index);
            }
        }
        for row in &self.rows {
            a.commit_row(
                &row.id,
                row.start_ms,
                row.end_ms,
                row.units.clone(),
                row.committed_ms,
                row.shown_before.clone(),
            );
            if row.corrected {
                a.lock_row(&row.id, row.corrected_to.clone(), row.correction_votes);
            }
        }
        a.set_manual_ids(self.named_by_reader.clone().into_iter().collect());
        a.id_profiles = self.named_by_library.clone().into_iter().collect();
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_written_without_the_switch_and_a_replay_root() {
        let root = || Some(PathBuf::from("/replay/root"));
        assert_eq!(path_from(root(), None), None);
        assert_eq!(path_from(root(), Some("0")), None);
        assert_eq!(path_from(root(), Some("true")), None);
        assert_eq!(path_from(None, Some("1")), None);
        assert_eq!(
            path_from(root(), Some(" 1 ")),
            Some(PathBuf::from("/replay/root").join(FILE_NAME))
        );
    }

    fn keys(value: &serde_json::Value, into: &mut std::collections::BTreeSet<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, inner) in map {
                    into.insert(key.clone());
                    keys(inner, into);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| keys(item, into)),
            _ => {}
        }
    }

    /// The format, pinned field by field: spans, ids, voices and counts, and nothing a line
    /// says. A new field has to be added here on purpose.
    #[test]
    fn the_capture_holds_these_fields_and_no_transcript_text() {
        let capture = StopCapture {
            version: VERSION,
            voice_model: Some("a-voice-model".into()),
            stream_end_ms: 9_000,
            live_window_units: 700,
            units: vec![CapturedUnit {
                start_ms: 0,
                end_ms: 4_000,
                closed: true,
                heard_to_ms: Some(4_000),
                voiced: Some(64_000),
                voice: Some(vec![0.6, 0.8]),
            }],
            rows: vec![CapturedRow {
                id: "row-1".into(),
                start_ms: 0,
                end_ms: 4_000,
                units: vec![(0, 4_000)],
                committed_ms: 4_300,
                shown_before: None,
                corrected: true,
                corrected_to: None,
                correction_votes: false,
                shown_after: Some("speaker-1".into()),
            }],
            separations: vec![(0, 1)],
            agreements: vec![(1, 2)],
            voices: vec![(48_000, 0)],
            named_by_reader: BTreeMap::from([("speaker-1".into(), None)]),
            named_by_library: BTreeMap::from([("speaker-2".into(), "profile-1".into())]),
            library: vec![("profile-1".into(), vec![1.0, 0.0])],
            library_negatives: Vec::new(),
            result: CapturedResult {
                minted: vec!["speaker-1".into()],
                absorbed: Vec::new(),
                names: Vec::new(),
                quiet_speakers: Vec::new(),
                pass_ms: 12,
            },
            live: vec![LiveSample {
                at_ms: 5_000,
                window_units: 700,
                pass_units: 120,
                pass_ms: 3,
                shown: vec![("speaker-1".into(), 4_000)],
                nobody_ms: 0,
            }],
        };
        let json = serde_json::to_value(&capture).expect("json");
        let mut found = std::collections::BTreeSet::new();
        keys(&json, &mut found);
        // Ids used as map keys above are data, not fields.
        found.remove("speaker-1");
        found.remove("speaker-2");
        let expected = [
            "absorbed",
            "agreements",
            "at_ms",
            "closed",
            "committed_ms",
            "corrected",
            "corrected_to",
            "correction_votes",
            "end_ms",
            "heard_to_ms",
            "id",
            "library",
            "library_negatives",
            "live",
            "live_window_units",
            "minted",
            "named_by_library",
            "named_by_reader",
            "names",
            "nobody_ms",
            "pass_ms",
            "pass_units",
            "quiet_speakers",
            "result",
            "rows",
            "separations",
            "shown",
            "shown_after",
            "shown_before",
            "start_ms",
            "stream_end_ms",
            "units",
            "version",
            "voice",
            "voice_model",
            "voiced",
            "voices",
            "window_units",
        ];
        assert_eq!(
            found.iter().map(String::as_str).collect::<Vec<_>>(),
            expected
        );
        // A correction to nobody and a line that shows nobody both survive the round trip.
        let back = StopCapture::from_json(json.clone());
        assert_eq!(back, capture);
        // A file written before the voice model and the live samples were recorded still reads.
        let mut older = json;
        let fields = older.as_object_mut().expect("object");
        fields.remove("voice_model");
        fields.remove("live");
        let older = StopCapture::from_json(older);
        assert_eq!(older.voice_model, None);
        assert!(older.live.is_empty());
    }

    #[test]
    fn a_capture_left_by_an_earlier_recording_is_removed_when_one_starts() {
        let dir =
            std::env::temp_dir().join(format!("lumen-stop-capture-{}-earlier", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, b"{}").expect("earlier capture");
        std::fs::write(part_of(&path), b"{").expect("earlier part");
        forget_earlier(&path);
        assert!(!path.exists() && !part_of(&path).exists());
        // Nothing there is not an error.
        forget_earlier(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clock_holds_each_lead_from_its_time_until_the_next() {
        assert_eq!(FileClock::parse("").lead_at(5_000), 0);
        let one = FileClock::parse(" 6310 ");
        assert_eq!((one.lead_at(0), one.lead_at(7_000_000)), (6_310, 6_310));
        // Given out of order, and a lead may be negative: the app can fall behind the file.
        let steps = FileClock::parse("7220000:-1720, 0:6310,3610000:2510");
        assert_eq!(steps.lead_at(0), 6_310);
        assert_eq!(steps.lead_at(3_609_999), 6_310);
        assert_eq!(steps.lead_at(3_610_000), 2_510);
        assert_eq!(steps.lead_at(7_220_000), -1_720);
        // Before the first step nothing is known, so nothing moves.
        assert_eq!(FileClock::parse("1000:500").lead_at(999), 0);
    }

    /// Moved onto the file's clock, a unit and a line keep their length even when the lead
    /// changes under them, a line still arrives as long after it began, and what was heard
    /// before the file began ends at the file's start.
    #[test]
    fn a_capture_moved_onto_the_files_clock_keeps_every_length() {
        let unit = |start_ms: i64, end_ms: i64| CapturedUnit {
            start_ms,
            end_ms,
            closed: true,
            heard_to_ms: Some(end_ms),
            voiced: None,
            voice: None,
        };
        let row = |id: &str, start_ms: i64, end_ms: i64, unit: usize| CapturedRow {
            id: id.into(),
            start_ms,
            end_ms,
            units: vec![(unit, end_ms - start_ms)],
            committed_ms: end_ms + 400,
            shown_before: None,
            corrected: false,
            corrected_to: None,
            correction_votes: false,
            shown_after: None,
        };
        let capture = StopCapture {
            version: VERSION,
            voice_model: None,
            stream_end_ms: 40_000,
            live_window_units: 700,
            // The lead falls from 6 s to 2 s at 20 s: the second unit begins before that and
            // ends after it.
            units: vec![
                unit(2_000, 5_000),
                unit(18_000, 23_000),
                unit(30_000, 33_000),
            ],
            rows: vec![
                row("early", 2_000, 5_000, 0),
                row("across", 18_000, 23_000, 1),
                row("late", 30_000, 33_000, 2),
            ],
            separations: vec![(1, 2)],
            agreements: Vec::new(),
            voices: Vec::new(),
            named_by_reader: BTreeMap::new(),
            named_by_library: BTreeMap::new(),
            library: Vec::new(),
            library_negatives: Vec::new(),
            result: CapturedResult {
                minted: Vec::new(),
                absorbed: Vec::new(),
                names: Vec::new(),
                quiet_speakers: Vec::new(),
                pass_ms: 0,
            },
            live: vec![LiveSample {
                at_ms: 30_000,
                window_units: 700,
                pass_units: 120,
                pass_ms: 1,
                shown: Vec::new(),
                nobody_ms: 0,
            }],
        };
        let moved = capture.clone().onto(&FileClock::parse("0:6000,20000:2000"));
        let spans = |c: &StopCapture| -> Vec<(i64, i64, Option<i64>)> {
            c.units
                .iter()
                .map(|u| (u.start_ms, u.end_ms, u.heard_to_ms))
                .collect()
        };
        assert_eq!(
            spans(&moved),
            vec![
                // Began before the file did: what is left of it starts at the file's start.
                (0, 0, Some(0)),
                (12_000, 17_000, Some(17_000)),
                (28_000, 31_000, Some(31_000)),
            ]
        );
        let lines: Vec<(i64, i64, i64)> = moved
            .rows
            .iter()
            .map(|r| (r.start_ms, r.end_ms, r.committed_ms))
            .collect();
        assert_eq!(
            lines,
            vec![
                (0, 0, 0),
                (12_000, 17_000, 17_400),
                (28_000, 31_000, 31_400)
            ]
        );
        assert_eq!((moved.stream_end_ms, moved.live[0].at_ms), (38_000, 28_000));
        // Nothing but the times moves, and one clock moves nothing.
        assert_eq!(moved.separations, capture.separations);
        assert_eq!(moved.rows[1].units, capture.rows[1].units);
        assert_eq!(capture.clone().onto(&FileClock::default()), capture);
    }

    /// What the reader did and what the library named are put back as they were: a correction
    /// to nobody, a rename that says whose voice a line is, a moved line that does not, the
    /// reader's speakers and the library's.
    #[test]
    fn the_attributor_rebuilt_from_a_capture_holds_its_corrections_and_names() {
        let row = |id: &str, start_ms: i64, unit: usize| CapturedRow {
            id: id.into(),
            start_ms,
            end_ms: start_ms + 3_000,
            units: vec![(unit, 3_000)],
            committed_ms: start_ms + 3_100,
            shown_before: Some("S1".into()),
            corrected: false,
            corrected_to: None,
            correction_votes: false,
            shown_after: None,
        };
        let unit = |start_ms: i64, closed: bool| CapturedUnit {
            start_ms,
            end_ms: start_ms + 3_000,
            closed,
            heard_to_ms: Some(start_ms + 3_000),
            voiced: Some(48_000),
            voice: Some(vec![1.0, 0.0]),
        };
        let capture = StopCapture {
            version: VERSION,
            voice_model: None,
            stream_end_ms: 16_000,
            live_window_units: 700,
            units: vec![
                unit(0, true),
                unit(4_000, true),
                unit(8_000, true),
                CapturedUnit {
                    voiced: None,
                    voice: None,
                    ..unit(12_000, false)
                },
            ],
            rows: vec![
                row("plain", 0, 0),
                CapturedRow {
                    corrected: true,
                    corrected_to: None,
                    shown_before: None,
                    ..row("to-nobody", 4_000, 1)
                },
                CapturedRow {
                    corrected: true,
                    corrected_to: Some("S1".into()),
                    correction_votes: true,
                    ..row("renamed", 8_000, 2)
                },
                CapturedRow {
                    corrected: true,
                    corrected_to: Some("S2".into()),
                    shown_before: Some("S2".into()),
                    ..row("moved", 12_000, 3)
                },
            ],
            separations: Vec::new(),
            agreements: Vec::new(),
            voices: Vec::new(),
            named_by_reader: BTreeMap::from([("S1".into(), Some("profile-1".into()))]),
            named_by_library: BTreeMap::from([("S2".into(), "profile-2".into())]),
            library: Vec::new(),
            library_negatives: Vec::new(),
            result: CapturedResult {
                minted: Vec::new(),
                absorbed: Vec::new(),
                names: Vec::new(),
                quiet_speakers: Vec::new(),
                pass_ms: 0,
            },
            live: Vec::new(),
        };
        let a = capture.attributor(crate::speaker_engine::row_attribution::Opts::default());
        let rows = a.rows();
        assert_eq!(
            rows.iter()
                .map(|row| row.locked.clone())
                .collect::<Vec<_>>(),
            vec![
                None,
                Some(None),
                Some(Some("S1".to_string())),
                Some(Some("S2".to_string()))
            ]
        );
        assert_eq!(
            rows.iter().map(|row| row.lock_votes).collect::<Vec<_>>(),
            [false, false, true, false]
        );
        assert_eq!(
            rows.iter()
                .map(|row| row.display.displayed.as_deref())
                .collect::<Vec<_>>(),
            [Some("S1"), None, Some("S1"), Some("S2")]
        );
        assert_eq!(rows[0].committed_ms, 3_100);
        assert_eq!(
            a.units().iter().map(|unit| unit.closed).collect::<Vec<_>>(),
            [true, true, true, false]
        );
        assert!(a.units()[3].observation.is_none());
        assert_eq!(a.manual_ids.get("S1"), Some(&Some("profile-1".to_string())));
        assert_eq!(
            a.id_profiles.get("S2").map(String::as_str),
            Some("profile-2")
        );
    }
}
