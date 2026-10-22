//! Live row attribution: decide who spoke each transcript row, during the
//! meeting, by listening to the audio under that row — the way the saved pass
//! does, instead of through a grid.
//!
//! The live path used to cut audio on a rolling 4 000 ms grid, cluster those
//! windows online and name a row by whichever window spans overlapped it. On
//! identical audio and an identical enrolled library that got 63–77% of rows
//! right across the harness's meeting shapes, where the row-anchored pass
//! ([`super::row_attribution`]) got every row right. The difference is not a
//! threshold: a window that straddles a hand-off can only carry one label, a
//! refused window leaves the rows under it with nobody, and an online decision
//! can never be revisited when a clearer row arrives later.
//!
//! This module keeps two things apart:
//!
//! - **Units** are the audio spans the pass listens to. Each is observed once
//!   ([`RowObservation`]) when its audio is available, and re-observed only if
//!   it grows. How rows become units is the caller's policy — one unit per row
//!   is the saved pass's shape; very short vendor rows may need grouping.
//! - **Rows** are what the reader sees. A row takes the speaker of the unit that
//!   covers most of it.
//!
//! Every [`LiveRowAttributor::pass`] re-clusters ALL units heard so far, so a
//! late, clearer row can correct an early guess, and [`stable_ids`] keeps the
//! displayed speaker steady across passes: cluster indices are matched to the
//! session ids already on screen (or that waiting rows are counting toward),
//! a row shows its first speaker once several passes agree, and a shown
//! speaker changes only after several more agree ([`stable_ids::DisplayRules`]).

pub(crate) mod engine_ops;
pub(crate) mod quiet_speakers;
pub(crate) mod runtime;
pub(crate) mod stable_ids;
pub(crate) mod stop_capture;

#[cfg(test)]
mod eval;
#[cfg(test)]
mod stop_capture_eval;

use std::collections::{BTreeMap, HashMap};

use super::row_attribution::{
    self, AttributionRow, LibraryEvidence, Opts, Reason, RowObservation, RowVerdict, VoiceCounts,
};
use stable_ids::{map_clusters, settle_row, PassRow, RowDisplay, Settle, MATURE_UNIT_MS};

/// Most units one live pass re-clusters. While the meeting runs, older rows
/// keep what they show; newer speech is still recognised against the window's
/// speakers and the library. The pass at Stop decides every unit, a long
/// meeting in windows of this size (LUM-0328).
///
/// Set by [`row_attribution::admit_attribution`], which caps row-pair and
/// library scoring: at the model's 256 dimensions it admits 724 units with no
/// library and 700 with up to 24 library vectors (enrolled voices plus
/// rejected examples). A larger library shrinks the window through
/// [`LiveRowAttributor::window_start`] rather than refusing the pass — a
/// refused pass would freeze every name on screen. Linkage no longer binds
/// first: it used to refuse a pass above roughly 255 founding units.
pub(crate) const MAX_WINDOW_UNITS: usize = row_attribution::MEETING_WINDOW_ROWS;

/// At Stop, how much more a line counts toward which speaker a group is when it
/// shows a speaker the reader named, sits in the group that holds most of the
/// lines the reader's rename fixed, and an unnamed speaker was about to take
/// the group (see `settle`). Large enough that the reader's speaker keeps the
/// group whatever the unnamed one holds there.
const READER_NAMED_WEIGHT: f64 = 1.0e6;

/// A speaker must hold this much line time before a live pass's window for their earlier lines
/// to be taken into the pass (LUM-0330). Under it, the lines are as likely a fragment as a
/// person, and a fragment standing in every pass would be kept alive by its own lines. The
/// figure is a judgement (three or four lines of ordinary length), not a measured one.
const EARLIER_SPEAKER_MS: i64 = 10_000;

/// The earlier lines a live pass takes come out of its window, and never more than one unit
/// in this many (LUM-0330): the newest speech is what a live pass is for. A third of a pass of
/// [`row_attribution::RECENT_UNITS`] is 40 units: six lines each for six speakers, and fewer
/// each with more than six speakers. Not measured against other shares.
const EARLIER_SHARE: usize = 3;

/// One audio span the pass listens to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Unit {
    pub start_ms: i64,
    pub end_ms: i64,
    /// `None` until observed, or when too short / refused by the embedder.
    pub observation: Option<RowObservation>,
    /// No further rows will join this unit.
    pub closed: bool,
}

impl Unit {
    /// Heard enough to be recognised, or its turn is over.
    fn mature(&self) -> bool {
        self.closed || self.end_ms - self.start_ms >= MATURE_UNIT_MS
    }
}

/// One transcript row as the reader sees it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    /// Units under this row and how many ms of the row each covers.
    pub units: Vec<(usize, i64)>,
    pub display: RowDisplay,
    /// Audio-clock time the row was committed.
    pub committed_ms: i64,
    /// The reader's own correction: a session speaker id, or `Some(None)` for
    /// "nobody I can name". Never changed by a pass.
    pub locked: Option<Option<String>>,
    /// The correction says whose voice this is (a rename, or a merge into a
    /// surviving speaker), so it votes for the id the row's cluster carries. A
    /// correction that moved the row away from a speaker who still exists (a
    /// reader splitting two people) does not: a few moved lines must not
    /// carry the rest of that voice's lines with them.
    pub lock_votes: bool,
}

/// What one pass changed, for the caller to publish.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PassOutcome {
    /// `(row id, speaker now shown)` for every row whose display changed.
    pub changed_rows: Vec<(String, Option<String>)>,
    /// Session ids created this pass.
    pub minted: Vec<String>,
    /// `(absorbed, into)` — ids that turned out to be the same person.
    pub absorbed: Vec<(String, String)>,
    /// `(session id, library profile)` for ids whose automatic name was
    /// decided or changed this pass. `None` withdraws a name.
    pub names: Vec<(String, Option<String>)>,
    /// `(session id, centroid, observed units)` for every speaker this pass
    /// heard: the voice its rows were judged by.
    pub evidence: Vec<(String, Vec<f32>, u32)>,
    /// Anonymous ids under the speaker floor whose voice is clearly their own, which the buffer
    /// keeps at Stop (LUM-0326). Only the final pass fills it.
    pub quiet_speakers: Vec<String>,
}

/// Why a pass could not run. No line, speaker or name changes when it fails. What the engine
/// was told it heard is remembered all the same, and so is that the meeting outgrew one pass.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PassRefused(pub String);

#[derive(Debug, Default)]
pub(crate) struct LiveRowAttributor {
    units: Vec<Unit>,
    rows: Vec<Row>,
    row_index: HashMap<String, usize>,
    /// Library profile each session id is currently named after. Manual names
    /// are the caller's business; this map only ever holds automatic ones.
    id_profiles: HashMap<String, String>,
    /// A name change each id is waiting to confirm: the proposed profile
    /// (`None` withdraws) and how many consecutive passes proposed it.
    name_pending: HashMap<String, (Option<String>, u8)>,
    /// The voice each id's rows were last judged by, kept after the id leaves
    /// the pass's window so a returning speaker can be recognised.
    id_voices: HashMap<String, Vec<f32>>,
    /// Ids a reader named, with the library profile they linked if any. Their
    /// names are the reader's; a linked profile still lets the pass bring the
    /// person back to the id.
    manual_ids: HashMap<String, Option<String>>,
    /// Every id this attributor created, so ids nobody was ever shown can be
    /// reused instead of creating another.
    minted_ids: std::collections::BTreeSet<String>,
    /// First unit the last pass re-clustered; 0 when it covered the meeting.
    last_window_first: usize,
    /// Units the last pass took in all: its window and the earlier lines beside it.
    last_pass_units: usize,
    /// A smaller window for live passes, set by the caller when passes run
    /// slow. `None` is [`MAX_WINDOW_UNITS`]. The final pass ignores it.
    window_cap: Option<usize>,
    /// A live pass could not take the whole meeting once. From then on the live window is
    /// [`Opts::recent_units`] at most (LUM-0330), whatever the cap grows back to: a window that
    /// went back to the whole meeting and out again would re-decide every line and then leave
    /// most of them, pass after pass.
    outgrown: bool,
    /// The library could not be admitted at all, so passes ran without it.
    library_refused: bool,
    /// Every pair of units a pass was told the speaker-change model heard as two people, and
    /// every pair it heard as one, kept for the whole meeting (LUM-0330). A live pass is handed
    /// only what was heard under its newest units, and what keeps two look-alike voices apart
    /// is a change of voice heard where they met, which may be long ago
    /// (see `speakers_heard_apart`).
    heard_apart: std::collections::BTreeSet<(usize, usize)>,
    heard_as_one: std::collections::BTreeSet<(usize, usize)>,
    opts: Opts,
    display_rules: stable_ids::DisplayRules,
    /// Per row, the reason and score the last pass placed its first unit by.
    #[cfg(test)]
    pub(crate) debug_verdicts: HashMap<String, (&'static str, f32)>,
    /// For the bench: the live passes so far in which an earlier line said nothing, and how
    /// many such lines by reason, in the order of [`Silent`] (`silent_earlier_lines`).
    #[cfg(test)]
    pub(crate) left_to_window: (usize, [usize; 3]),
}

/// Why an earlier line says nothing in a pass (`LiveRowAttributor::silent_earlier_lines`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Silent {
    /// Its group is not its speaker's home.
    NoHome,
    /// Its speaker's home is also home to a speaker heard apart from them.
    SharedHome,
    /// The window's lines in the group mostly show a speaker heard apart from its own.
    Outranked,
}

/// Passes that must agree before a shown name becomes a different name.
pub(crate) const NAME_PASSES_TO_CHANGE: u8 = 2;
/// Passes that must fail to name a speaker before a shown name is withdrawn.
///
/// Higher than a change on purpose. Every pass re-decides names from scratch,
/// and a centroid sitting near the library margin passes and fails it from one
/// pass to the next: measured on a real Soniox session, a correctly named
/// speaker lost and regained its name twice, 5 s and 18 s at a time. Failing to
/// be decisive is weak evidence; being decisively somebody else is stronger.
pub(crate) const NAME_PASSES_TO_WITHDRAW: u8 = 5;

impl LiveRowAttributor {
    pub(crate) fn new(opts: Opts) -> Self {
        Self {
            opts,
            ..Self::default()
        }
    }

    pub(crate) fn opts(&self) -> Opts {
        self.opts
    }

    pub(crate) fn units(&self) -> &[Unit] {
        &self.units
    }

    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub(crate) fn row(&self, id: &str) -> Option<&Row> {
        self.row_index.get(id).map(|&i| &self.rows[i])
    }

    /// Add a unit and return its index.
    pub(crate) fn push_unit(&mut self, start_ms: i64, end_ms: i64) -> usize {
        self.units.push(Unit {
            start_ms,
            end_ms: end_ms.max(start_ms),
            observation: None,
            closed: false,
        });
        self.units.len() - 1
    }

    /// Grow a unit's span. The caller re-observes it; until then the
    /// observation of its earlier span stands in, so a growing turn never
    /// loses its voice between passes.
    pub(crate) fn extend_unit(&mut self, unit: usize, end_ms: i64) {
        if let Some(u) = self.units.get_mut(unit) {
            u.end_ms = u.end_ms.max(end_ms);
        }
    }

    /// No more rows will join this unit, so its rows may show its verdict.
    pub(crate) fn close_unit(&mut self, unit: usize) {
        if let Some(u) = self.units.get_mut(unit) {
            u.closed = true;
        }
    }

    /// Record what a unit sounds like. A failed or unusable observation never
    /// replaces a good one: the audio of a span that grew is still that
    /// span's audio, and a vector that is not a voice (LUM-0199) must not
    /// spoil the speaker it would join.
    pub(crate) fn observe_unit(&mut self, unit: usize, observation: Option<RowObservation>) {
        let observation = observation.filter(|o| super::is_usable_embedding(&o.embedding));
        if let Some(u) = self.units.get_mut(unit) {
            if observation.is_some() {
                u.observation = observation;
            }
        }
    }

    /// Record a committed row and the units under it. `shown` is the speaker
    /// the row already shows (a row continuing a named turn shows that turn's
    /// speaker from its first moment), so later passes change it under the
    /// same rules as any shown speaker. Re-committing an id updates its bounds
    /// and coverage but keeps what it shows.
    pub(crate) fn commit_row(
        &mut self,
        id: &str,
        start_ms: i64,
        end_ms: i64,
        units: Vec<(usize, i64)>,
        committed_ms: i64,
        shown: Option<String>,
    ) {
        let units = units
            .into_iter()
            .filter(|(u, ms)| *u < self.units.len() && *ms > 0)
            .collect();
        match self.row_index.get(id) {
            Some(&i) => {
                let row = &mut self.rows[i];
                row.start_ms = start_ms;
                row.end_ms = end_ms.max(start_ms);
                row.units = units;
            }
            None => {
                self.row_index.insert(id.to_owned(), self.rows.len());
                self.rows.push(Row {
                    id: id.to_owned(),
                    start_ms,
                    end_ms: end_ms.max(start_ms),
                    units,
                    display: RowDisplay {
                        displayed: shown,
                        ..RowDisplay::default()
                    },
                    committed_ms,
                    locked: None,
                    lock_votes: false,
                });
            }
        }
    }

    /// The reader corrected a row. `speaker` is a session id, or `None` for an
    /// explicit "unknown". The row shows it at once and no pass changes it.
    pub(crate) fn lock_row(&mut self, id: &str, speaker: Option<String>, votes: bool) -> bool {
        let Some(&i) = self.row_index.get(id) else {
            return false;
        };
        let row = &mut self.rows[i];
        row.display.displayed = speaker.clone();
        row.display.pending = None;
        row.lock_votes = votes && speaker.is_some();
        row.locked = Some(speaker);
        true
    }

    /// A row is no longer a reader's correction: it shows `speaker` and is
    /// the pass's to decide again.
    pub(crate) fn unlock_row(&mut self, id: &str, speaker: Option<String>) -> bool {
        let Some(&i) = self.row_index.get(id) else {
            return false;
        };
        let row = &mut self.rows[i];
        row.locked = None;
        row.lock_votes = false;
        row.display.displayed = speaker;
        row.display.pending = None;
        true
    }

    /// A reader's rename or merge replaced one session id with another.
    pub(crate) fn rename_id(&mut self, from: &str, to: &str) {
        for row in &mut self.rows {
            if row.display.displayed.as_deref() == Some(from) {
                row.display.displayed = Some(to.to_owned());
            }
            if let Some((Some(pending), _)) = &mut row.display.pending {
                if pending == from {
                    *pending = to.to_owned();
                }
            }
            if let Some(Some(locked)) = &mut row.locked {
                if locked == from {
                    *locked = to.to_owned();
                }
            }
        }
        if let Some(profile) = self.id_profiles.remove(from) {
            self.id_profiles.entry(to.to_owned()).or_insert(profile);
        }
        if let Some(voice) = self.id_voices.remove(from) {
            self.id_voices.entry(to.to_owned()).or_insert(voice);
        }
        self.name_pending.remove(from);
        self.minted_ids.remove(from);
    }

    /// Forget ids the engine no longer holds (merged away, or removed by a
    /// reader), and let any row the attributor still thinks shows one be
    /// decided again. Without this a dead id could be handed to a new voice
    /// as a spare, the buffer would refuse it, and that person's rows would
    /// stay unnamed for good.
    pub(crate) fn forget_missing_ids(&mut self, exists: impl Fn(&str) -> bool) {
        self.minted_ids.retain(|id| exists(id));
        self.id_voices.retain(|id, _| exists(id));
        self.id_profiles.retain(|id, _| exists(id));
        self.name_pending.retain(|id, _| exists(id));
        for row in &mut self.rows {
            if row.locked.is_some() {
                continue;
            }
            if row
                .display
                .displayed
                .as_deref()
                .is_some_and(|id| !exists(id))
            {
                row.display.displayed = None;
                row.display.pending = None;
            }
            if let Some((Some(pending), _)) = &row.display.pending {
                if !exists(pending) {
                    row.display.pending = None;
                }
            }
        }
    }

    /// The ids a reader has named, and the profile each was linked to. Their
    /// names are never changed by a pass.
    pub(crate) fn set_manual_ids(&mut self, ids: HashMap<String, Option<String>>) {
        for id in ids.keys() {
            self.id_profiles.remove(id);
            self.name_pending.remove(id);
        }
        self.manual_ids = ids;
    }

    /// Re-cluster everything heard so far and settle what every row shows.
    ///
    /// `separations` are unit index pairs known to be different people (for
    /// example two local speakers inside one segmentation window), `agreements`
    /// pairs heard as the same speaker there, and `voices` each unit's speech heard
    /// as one voice and as two, by unit index; a unit past its end has not been
    /// heard yet. `mint` creates a new session id when a new person appears.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pass(
        &mut self,
        now_ms: i64,
        library: LibraryEvidence<'_>,
        separations: &[(usize, usize)],
        agreements: &[(usize, usize)],
        voices: &[VoiceCounts],
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        self.run(
            now_ms,
            false,
            library,
            separations,
            agreements,
            voices,
            cancelled,
            mint,
        )
    }

    /// The pass at Stop: every unit is complete and nobody is watching lines
    /// change, so the best answer applies at once. Corrections still hold.
    pub(crate) fn finish(
        &mut self,
        library: LibraryEvidence<'_>,
        separations: &[(usize, usize)],
        agreements: &[(usize, usize)],
        voices: &[VoiceCounts],
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        for unit in &mut self.units {
            unit.closed = true;
        }
        self.run(
            i64::MAX / 4,
            true,
            library,
            separations,
            agreements,
            voices,
            cancelled,
            mint,
        )
    }

    /// When rows first show a speaker and when a shown speaker may change. The
    /// shipped rules are [`stable_ids::DisplayRules::default`]; tests and the
    /// offline evaluator set others to isolate or measure them.
    #[cfg(test)]
    pub(crate) fn set_display_rules(&mut self, rules: stable_ids::DisplayRules) {
        self.display_rules = rules;
    }

    /// Re-cluster at most `units` per live pass (at least one). The pass at
    /// Stop still takes every unit.
    pub(crate) fn set_window_cap(&mut self, units: usize) {
        self.window_cap = Some(units.clamp(1, MAX_WINDOW_UNITS));
    }

    /// Whether the last pass re-clustered every unit of the meeting. A live
    /// pass on a long meeting does not: rows before its window keep what they
    /// showed. The pass at Stop always does.
    #[cfg(test)]
    pub(crate) fn last_pass_covered_all(&self) -> bool {
        self.last_window_first == 0
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        now_ms: i64,
        final_pass: bool,
        library: LibraryEvidence<'_>,
        separations: &[(usize, usize)],
        agreements: &[(usize, usize)],
        voices: &[VoiceCounts],
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        // A library the pass cannot take at any window size (too many vectors,
        // or vectors from another model) would otherwise shrink the window to
        // nothing and silence every pass. Attribute without it instead.
        let library = if row_attribution::admit_attribution(1, library).is_ok() {
            library
        } else {
            if !self.library_refused {
                log::warn!("[live-rows] voice library refused; attributing without names");
                self.library_refused = true;
            }
            LibraryEvidence {
                profiles: &[],
                negatives: &[],
            }
        };
        // What the engine is told now replaces what it was told before about the units the
        // runtime still reads (its newest `MAX_WINDOW_UNITS`): the newest audio is first read
        // at half length, and the full reading can take a change of voice back. Readings that
        // reach back past those units are kept for the rest of the meeting.
        let reread_from = if final_pass {
            0
        } else {
            self.units.len().saturating_sub(MAX_WINDOW_UNITS)
        };
        let ordered = |&(a, b): &(usize, usize)| (a.min(b), a.max(b));
        self.heard_apart
            .retain(|&(earlier, _)| earlier < reread_from);
        self.heard_as_one
            .retain(|&(earlier, _)| earlier < reread_from);
        self.heard_apart.extend(separations.iter().map(ordered));
        self.heard_as_one.extend(agreements.iter().map(ordered));
        // A live pass re-clusters its newest units. The pass at Stop takes every unit: the
        // meeting is over, and a long one is decided in windows that together cover it
        // (LUM-0328; see `row_attribution::long_meeting`).
        let total = self.units.len();
        // While a pass can take the whole meeting it does. Once it cannot, it decides only the
        // newest lines, [`Opts::recent_units`] of them at most, with each speaker's earlier
        // lines beside them (LUM-0330). Sliding the largest window a pass admits over a long
        // meeting re-decided some 24 minutes of lines every second: measured on long public
        // meetings, lines changed speaker three to five times as often as with a small window
        // and less of the speech showed the right speaker.
        let cap = self.window_cap.unwrap_or(MAX_WINDOW_UNITS);
        let recent = match self.opts.recent_units {
            0 => cap,
            units => cap.min(units),
        };
        let first = if final_pass {
            0
        } else if self.outgrown {
            self.window_start(library, recent)
        } else {
            let first = self.window_start(library, cap);
            if first > 0 {
                self.outgrown = true;
                self.window_start(library, recent)
            } else {
                first
            }
        };
        // Once its window no longer starts the meeting, a live pass also takes a few earlier
        // lines of every speaker shown before it (LUM-0330; see `earlier_units`). They come
        // out of the window's own share, so the pass is no larger than the window allows.
        let (first, earlier) = if final_pass || first == 0 {
            (first, Vec::new())
        } else {
            let reserved = self
                .earlier_units(first, (total - first) / EARLIER_SHARE)
                .len();
            let first = first + reserved;
            (first, self.earlier_units(first, reserved))
        };
        self.last_window_first = first;
        // The units this pass takes, in time order: the earlier lines, then the window.
        let taken: Vec<usize> = earlier.iter().copied().chain(first..total).collect();
        self.last_pass_units = taken.len();
        let slot_of: HashMap<usize, usize> = taken
            .iter()
            .enumerate()
            .map(|(slot, &unit)| (unit, slot))
            .collect();
        // A corrected row's audio still says whose voice it is, so it takes
        // part like any other; only the display of a corrected row is fixed.
        // Handing the pass the correction as a lock instead would keep the
        // reader's own speaker from ever founding a cluster, and that
        // speaker's next lines would come back as a stranger.
        let nobody = self.units_marked_nobody();
        let attribution_rows: Vec<AttributionRow> = taken
            .iter()
            .map(|&unit| AttributionRow {
                id: unit.to_string(),
                start_ms: self.units[unit].start_ms,
                end_ms: self.units[unit].end_ms,
                locked_speaker: None,
            })
            .collect();
        let observations: Vec<Option<RowObservation>> = taken
            .iter()
            .map(|&unit| {
                if nobody[unit] {
                    None
                } else {
                    self.units[unit].observation.clone()
                }
            })
            .collect();
        let in_pass = |pairs: &[(usize, usize)]| -> Vec<(usize, usize)> {
            pairs
                .iter()
                .filter_map(|(a, b)| Some((*slot_of.get(a)?, *slot_of.get(b)?)))
                .collect()
        };
        // The runtime hands a pass what was heard between its newest units, so a change of
        // voice between two earlier lines older than those does not reach the grouping. What
        // was heard there is remembered instead, speaker by speaker (`speakers_heard_apart`),
        // and `settle_pass` goes by it: where earlier lines would decide between two speakers
        // heard apart they say nothing (`silent_earlier_lines`), and neither of two such
        // speakers is folded into the other.
        let local_separations = in_pass(separations);
        let local_agreements = in_pass(agreements);
        let earlier_voices: Vec<VoiceCounts>;
        let local_voices: &[VoiceCounts] = if earlier.is_empty() || voices.is_empty() {
            voices.get(first..).unwrap_or(&[])
        } else {
            earlier_voices = taken
                .iter()
                .map(|&unit| voices.get(unit).copied().unwrap_or_default())
                .collect();
            &earlier_voices
        };
        // A leftover row joins a corroborated group only in the final pass. Run in every pass on
        // the whole public meetings, the join showed a short line under the wrong group for a
        // while (about a minute on two runs) before the final pass named it as it would have
        // anyway; in the final pass alone it changed nothing on any replay leg (LUM-0313).
        //
        // The two-voice rule (LUM-0311) also judges only the final pass. In every live pass it
        // made a new voice wait longer for its own label on the noisy look-alike legs (3.2 s to
        // 4.7 s on average at a bar of 0.3): a live pass reads the newest lines from a window
        // cut at the last hop, and in noisy audio that flags more of them as two voices. Lines
        // also changed speaker more often while the meeting ran. At Stop alone none of that
        // happened, and the whole meetings kept their gain.
        //
        // The turn model's same-speaker readings (LUM-0320) count in every pass, but before Stop
        // they outvote the separations between two neighbourhoods only when there are at least
        // `live_min_turn_agreements` of them (LUM-0322). With any majority in every pass, one
        // long talker also showed as one speaker while the meeting ran, but on the replay legs
        // 7 of 72 runs got slightly worse (live wrong names up by at most 0.23 points, name
        // changes up), probably because a live pass sees fewer readings: a minimum number of
        // them removed every change, a ratio of two or three did not. With the minimum, no
        // replay run changed, and the live view kept that gain on the app's own recording of a
        // whole public meeting. At Stop any majority counts, as in the saved speakers.
        //
        // The small-group join (LUM-0324) waits for Stop too. While the meeting runs every new
        // voice starts under the speaker floor, and joining then could show a newcomer's first
        // lines under someone else's name until they had said enough to be shown.
        let live_min_turn_agreements = self.opts.live_min_turn_agreements.filter(|_| !final_pass);
        let opts = Opts {
            join_leftover_groups: self.opts.join_leftover_groups && final_pass,
            join_small_groups: self.opts.join_small_groups && final_pass,
            two_voice_bar: self.opts.two_voice_bar.filter(|_| final_pass),
            turn_agreements: self.opts.turn_agreements
                && (final_pass || live_min_turn_agreements.is_some()),
            min_turn_agreements: self
                .opts
                .min_turn_agreements
                .max(live_min_turn_agreements.unwrap_or(0)),
            ..self.opts
        };
        let decisions = self.reader_decisions();
        let reader_rows: Vec<row_attribution::ReaderRow> =
            taken.iter().map(|&unit| decisions[unit].clone()).collect();
        let mut windowed = row_attribution::attribute_observations(
            &attribution_rows,
            &observations,
            library,
            &local_separations,
            &local_agreements,
            local_voices,
            &reader_rows,
            opts,
            cancelled,
        )
        .map_err(PassRefused)?;
        unify_clusters_named_alike(&mut windowed);
        // Units outside the pass keep no verdict; rows entirely outside it are
        // left exactly as they are shown.
        let mut verdicts: Vec<RowVerdict> = (0..total)
            .map(|i| RowVerdict {
                id: i.to_string(),
                cluster: None,
                speaker: None,
                score: 0.0,
                reason: Reason::NoVoicedAudio,
                rejected_profile_ids: Vec::new(),
                refused_clusters: Vec::new(),
            })
            .collect();
        for (verdict, &unit) in windowed.into_iter().zip(&taken) {
            verdicts[unit] = verdict;
        }
        Ok(self.settle_pass(now_ms, final_pass, first, &earlier, &verdicts, mint))
    }

    /// The units from before a live pass's window that the pass also takes (LUM-0330): the
    /// units under the earlier lines of every speaker shown by lines wholly before unit `first`
    /// and holding at least [`EARLIER_SPEAKER_MS`] of line time there. Up to
    /// [`Opts::earlier_lines`] heard units of each, the ones heard longest first, and at most
    /// `most` units in all, in time order.
    ///
    /// A speaker heard on one unit before the window is taken too, though earlier lines speak
    /// only from a home of two units or more (`silent_earlier_lines`): the one unit makes them a
    /// speaker the pass has, so no remembered voice is tried for them on a return (`recall`).
    /// Leaving such speakers out, and dealing the units to at most `most / 2` speakers, put up
    /// to 9 points more of the speech under a wrong speaker on a long reference meeting at 60
    /// lines and up to 3.5 at 120 (LUM-0330, the note on the seventh review), so the case is
    /// left as it is, recorded
    /// (`a_speaker_whose_one_earlier_line_can_never_be_a_home_is_not_looked_for_by_voice`),
    /// and followed up in LUM-0341.
    ///
    /// Without them, a person whose every line has left the window is known to the pass only
    /// by one remembered average of their voice, tried once against their first new line, when
    /// the engine has heard the least of it (`recall`). If that misses they get a new speaker
    /// and nothing compares the two again before Stop. With their own earlier lines in the
    /// pass, the pass's grouping decides: the new lines join the group those lines are in, and
    /// a second speaker given too early is folded back once the two meet in one group.
    ///
    /// When `most` cannot hold every speaker's lines, the speakers the window shows least of
    /// come first, since they are the ones it has lost, and the lines are dealt one to each
    /// speaker in turn, so no speaker is left out while another has six.
    ///
    /// A line a reader moved to somebody else does not stand in for that speaker: its audio is
    /// another person's (see `Row::lock_votes`).
    fn earlier_units(&self, first: usize, most: usize) -> Vec<usize> {
        let each = self.opts.earlier_lines;
        if each == 0 || most == 0 {
            return Vec::new();
        }
        // Per speaker: line time before the window, line time in it, and the heard units under
        // the lines before it as (samples heard, unit).
        #[derive(Default)]
        struct Lines {
            before_ms: i64,
            inside_ms: i64,
            heard: Vec<(usize, usize)>,
        }
        let mut by_id: BTreeMap<&str, Lines> = BTreeMap::new();
        for row in &self.rows {
            let Some(id) = row.display.displayed.as_deref() else {
                continue;
            };
            if row.units.is_empty() {
                continue;
            }
            let line_ms = (row.end_ms - row.start_ms).max(0);
            let lines = by_id.entry(id).or_default();
            if row.units.iter().any(|&(unit, _)| unit >= first) {
                lines.inside_ms += line_ms;
                continue;
            }
            if row.locked.is_some() && !row.lock_votes {
                continue;
            }
            lines.before_ms += line_ms;
            for &(unit, _) in &row.units {
                if let Some(observation) = self.units[unit].observation.as_ref() {
                    lines.heard.push((observation.voiced, unit));
                }
            }
        }
        let mut speakers: Vec<(&str, Lines)> = by_id
            .into_iter()
            .filter(|(_, lines)| lines.before_ms >= EARLIER_SPEAKER_MS && !lines.heard.is_empty())
            .map(|(id, mut lines)| {
                lines
                    .heard
                    .sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                lines.heard.dedup_by_key(|(_, unit)| *unit);
                lines.heard.truncate(each);
                (id, lines)
            })
            .collect();
        speakers.sort_by(|a, b| {
            a.1.inside_ms
                .cmp(&b.1.inside_ms)
                .then(b.1.before_ms.cmp(&a.1.before_ms))
                .then(a.0.cmp(b.0))
        });
        let mut taken: Vec<usize> = Vec::new();
        for turn in 0..each {
            for (_, lines) in &speakers {
                if let Some(&(_, unit)) = lines.heard.get(turn) {
                    if taken.len() < most && !taken.contains(&unit) {
                        taken.push(unit);
                    }
                }
            }
        }
        taken.sort_unstable();
        taken
    }

    /// Pairs of speakers the engine has heard change from one to the other (LUM-0330): the
    /// speaker-change model heard a line of each as two people inside one stretch of audio at
    /// least once in the meeting so far, and did not hear lines of the two as one person both
    /// more often than that and often enough to count while a meeting runs
    /// ([`Opts::live_min_turn_agreements`]). It is the rule a live pass itself keeps two
    /// groups apart by (LUM-0322), applied to the two speakers' whole history. Each pair is
    /// ordered.
    ///
    /// Two people whose voices the speaker model takes for one person are kept apart only by
    /// such a change of voice, heard where they met. A pass that takes the earlier lines of a
    /// speaker gets those lines without that moment, so by itself it would see one person.
    fn speakers_heard_apart(&self) -> std::collections::BTreeSet<(String, String)> {
        let mut shows: Vec<Option<&str>> = vec![None; self.units.len()];
        for row in &self.rows {
            if let Some(id) = row.display.displayed.as_deref() {
                for &(unit, _) in &row.units {
                    if let Some(slot) = shows.get_mut(unit) {
                        slot.get_or_insert(id);
                    }
                }
            }
        }
        let between = |pairs: &std::collections::BTreeSet<(usize, usize)>| {
            let mut count: BTreeMap<(&str, &str), usize> = BTreeMap::new();
            for &(a, b) in pairs {
                let (Some(Some(left)), Some(Some(right))) = (shows.get(a), shows.get(b)) else {
                    continue;
                };
                if left != right {
                    *count
                        .entry(((*left).min(*right), (*left).max(*right)))
                        .or_default() += 1;
                }
            }
            count
        };
        // Readings of two lines as one person count here only where a live pass counts them
        // itself (`Opts::turn_agreements` on and `Opts::live_min_turn_agreements` set), and
        // from as many as the pass asks for: the larger of `Opts::min_turn_agreements` and
        // `Opts::live_min_turn_agreements`.
        let as_one = if self.opts.turn_agreements && self.opts.live_min_turn_agreements.is_some() {
            between(&self.heard_as_one)
        } else {
            BTreeMap::new()
        };
        let enough = self
            .opts
            .min_turn_agreements
            .max(self.opts.live_min_turn_agreements.unwrap_or(0));
        between(&self.heard_apart)
            .into_iter()
            .filter(|(pair, apart)| {
                let as_one = as_one.get(pair).copied().unwrap_or(0);
                !(as_one > *apart && as_one >= enough)
            })
            .map(|((left, right), _)| (left.to_owned(), right.to_owned()))
            .collect()
    }

    /// Units the last pass took in all: its window and the earlier lines beside it.
    pub(crate) fn last_pass_units(&self) -> usize {
        self.last_pass_units
    }

    /// First unit of the window this pass may re-cluster: the most recent
    /// units the pass admits, never more than [`MAX_WINDOW_UNITS`].
    fn window_start(&self, library: LibraryEvidence<'_>, cap: usize) -> usize {
        let total = self.units.len();
        let mut size = total.min(cap.min(MAX_WINDOW_UNITS));
        while size > 0 && row_attribution::admit_attribution(size, library).is_err() {
            size = size * 3 / 4;
        }
        total - size
    }

    /// Units a reader said belong to nobody (every row over them corrected
    /// to "unknown"): not a voice the pass should learn from.
    fn units_marked_nobody(&self) -> Vec<bool> {
        let mut nobody = vec![false; self.units.len()];
        let mut other = vec![false; self.units.len()];
        for row in &self.rows {
            for &(u, _) in &row.units {
                if row.locked == Some(None) {
                    nobody[u] = true;
                } else {
                    other[u] = true;
                }
            }
        }
        nobody.iter().zip(other).map(|(n, o)| *n && !o).collect()
    }

    /// For every unit, whose decision it sits under when a reader made one: the speaker a
    /// correction gave its row (empty for "nobody"), or the speaker the reader named that its
    /// row shows. The pass takes such rows as ordinary rows; the small-group join at Stop
    /// leaves their groups where they are (LUM-0324), and a long meeting never joins two
    /// speakers under different decisions (LUM-0328). A unit two rows share keeps a decision
    /// that names a speaker over one that names nobody, and the earlier row's over the later.
    fn reader_decisions(&self) -> Vec<row_attribution::ReaderRow> {
        let mut marked: Vec<row_attribution::ReaderRow> = vec![None; self.units.len()];
        for row in &self.rows {
            let decision = match &row.locked {
                Some(speaker) => Some(speaker.clone().unwrap_or_default()),
                None => row
                    .display
                    .displayed
                    .as_ref()
                    .filter(|id| self.manual_ids.contains_key(*id))
                    .cloned(),
            };
            let Some(decision) = decision else {
                continue;
            };
            for &(unit, _) in &row.units {
                if let Some(slot) = marked.get_mut(unit) {
                    if slot.as_deref().is_none_or(str::is_empty) {
                        *slot = Some(decision.clone());
                    }
                }
            }
        }
        marked
    }

    #[cfg(test)]
    fn settle(
        &mut self,
        now_ms: i64,
        final_pass: bool,
        first_unit: usize,
        verdicts: &[RowVerdict],
        mint: impl FnMut() -> String,
    ) -> PassOutcome {
        self.settle_pass(now_ms, final_pass, first_unit, &[], verdicts, mint)
    }

    /// Put a pass's groups on the lines. `first_unit` starts the pass's window, and `earlier`
    /// are the units from before it that the pass also took, in order (LUM-0330): the lines
    /// over them say which speaker a group is, and keep what they show.
    fn settle_pass(
        &mut self,
        now_ms: i64,
        final_pass: bool,
        first_unit: usize,
        earlier: &[usize],
        verdicts: &[RowVerdict],
        mint: impl FnMut() -> String,
    ) -> PassOutcome {
        // Speakers the engine has heard change from one to the other are two people, however
        // alike they sound. A pass that took earlier lines reads that once and keeps to it in
        // two places: which earlier lines say anything (`silent_earlier_lines`) and the folds
        // (LUM-0330).
        let apart = if final_pass || earlier.is_empty() {
            std::collections::BTreeSet::new()
        } else {
            self.speakers_heard_apart()
        };
        let apart: std::collections::HashSet<(&str, &str)> = apart
            .iter()
            .map(|(left, right)| (left.as_str(), right.as_str()))
            .collect();
        let heard_apart = |a: &str, b: &str| apart.contains(&(a.min(b), a.max(b)));
        let clusters = verdicts
            .iter()
            .filter_map(|v| v.cluster)
            .max()
            .map_or(0, |m| m + 1);
        // A cluster's library name: the profile its unnamed-by-hand units were
        // given. The saved pass names a whole cluster at once, so any one of
        // its verdicts carries it.
        let mut cluster_profiles: Vec<Option<String>> = vec![None; clusters];
        for v in verdicts {
            if let (Some(c), Some(p), false) = (v.cluster, &v.speaker, v.reason == Reason::Locked) {
                cluster_profiles[c].get_or_insert_with(|| p.clone());
            }
        }
        // Lines the pass decides: those with a unit in its window.
        let decided: Vec<bool> = self
            .rows
            .iter()
            .map(|row| row.units.iter().any(|&(u, _)| u >= first_unit))
            .collect();
        // Lines that say which speaker a group is: those, and the lines over the earlier units
        // the pass took.
        let in_pass: Vec<bool> = self
            .rows
            .iter()
            .zip(&decided)
            .map(|(row, decided)| {
                *decided
                    || row
                        .units
                        .iter()
                        .any(|&(u, _)| earlier.binary_search(&u).is_ok())
            })
            .collect();
        let row_cluster: Vec<Option<usize>> = self
            .rows
            .iter()
            .zip(&in_pass)
            .map(|(row, inside)| inside.then(|| dominant_cluster(row, verdicts)).flatten())
            .collect();
        let line_ms = |row: &Row| (row.end_ms - row.start_ms).max(1) as f64;
        // What the lines the pass decides show, group by group.
        let mut shown_ms_in: Vec<HashMap<&str, f64>> = vec![HashMap::new(); clusters];
        for ((row, cluster), decided) in self.rows.iter().zip(&row_cluster).zip(&decided) {
            if let (Some(c), true, Some(id)) = (cluster, *decided, row.display.displayed.as_deref())
            {
                *shown_ms_in[*c].entry(id).or_default() += line_ms(row);
            }
        }
        // Earlier lines that say nothing in this pass: a line outside its speaker's home, and
        // any that would decide between two speakers heard apart. There the lines of the
        // window decide alone.
        let silent =
            self.silent_earlier_lines(&decided, &in_pass, &row_cluster, &shown_ms_in, &heard_apart);
        #[cfg(test)]
        let silenced = [Silent::NoHome, Silent::SharedHome, Silent::Outranked]
            .map(|why| silent.iter().filter(|silent| **silent == Some(why)).count());
        // A speaker's earlier lines stand in for everything they said before the pass, so in
        // the vote for which speaker a group is they weigh as much as all of it. Weighed only
        // as themselves, a speaker with an hour of lines would lose their group to a second
        // speaker given on their return as soon as that one held more than the few lines
        // taken, and every earlier line of theirs would change speaker at once. A silent
        // earlier line, and one the pass placed in no group, is part of what the others stand
        // for.
        let mut outside_ms: HashMap<&str, f64> = HashMap::new();
        let mut standing_ms: HashMap<&str, f64> = HashMap::new();
        for ((((row, cluster), inside), decided), silent) in self
            .rows
            .iter()
            .zip(&row_cluster)
            .zip(&in_pass)
            .zip(&decided)
            .zip(&silent)
        {
            let Some(id) = row.display.displayed.as_deref() else {
                continue;
            };
            if !*inside || silent.is_some() || (!*decided && cluster.is_none()) {
                *outside_ms.entry(id).or_default() += line_ms(row);
            } else if !*decided && cluster.is_some() {
                *standing_ms.entry(id).or_default() += line_ms(row);
            }
        }
        // Not against a speaker the reader named, though: in a group where the names the reader
        // gave hold at least as much of the line time the decided lines show as any one unnamed
        // speaker does (lines that show nobody yet do not count against a name), an unnamed
        // speaker's earlier lines weigh only as themselves, and the group goes to the speaker
        // with the most line time in it, earlier lines and window lines together (a named
        // speaker's own earlier lines still stand for everything). When that is the name, the
        // group is the named speaker's and the unnamed one is folded into the name, not the
        // name's lines moved off it one by one. Asking for more than the largest share left a
        // name the reader gave on a return losing the person's next lines to an older unnamed
        // speaker (LUM-0330, review 7). When the old speaker holds more, its earlier lines and
        // any lines of the return it shows together, the group is the old speaker's: the
        // person's next lines show it while recording, and lines that only show the name, not
        // fixed by a rename, move to it once passes agree. Stop saves the person's lines under
        // the name after a rename (reviews 8 and 9,
        // `a_name_the_reader_gave_early_on_the_return_shows_the_old_speaker_until_stop`,
        // `a_name_holding_more_than_the_earlier_lines_loses_to_the_old_speakers_own_return_lines`,
        // `a_name_only_shown_on_the_return_loses_its_own_lines_while_recording`). And when the
        // name leads without the most line time (at a tie, or with a line the reader moved to
        // it, which shows but does not vote), a third speaker can take the group, and the old
        // one is folded into that speaker
        // (`a_tie_between_the_names_and_an_unnamed_speaker_counts_as_led_by_the_name`). The two
        // ways offered to keep the name on those lines while recording (an unnamed speaker's
        // earlier lines saying nothing in such a group, or voting with a token weight) were
        // measured where the bench renames the most-shown speaker, and each put a long run more
        // than a point further under a wrong speaker while recording; the case itself, a
        // return's speaker renamed, is measured in LUM-0343.
        let named_in = |cluster: usize| -> bool {
            let (mut named, mut unnamed_most) = (0.0_f64, 0.0_f64);
            for (id, ms) in &shown_ms_in[cluster] {
                if self.manual_ids.contains_key(*id) {
                    named += ms;
                } else {
                    unnamed_most = unnamed_most.max(*ms);
                }
            }
            named > 0.0 && named >= unnamed_most
        };
        let stands_for = |row: &Row, cluster: Option<usize>, decided: bool| -> f64 {
            let id = match row.display.displayed.as_deref() {
                Some(id) if !decided => id,
                _ => return 1.0,
            };
            if !self.manual_ids.contains_key(id) && cluster.is_some_and(named_in) {
                return 1.0;
            }
            match (outside_ms.get(id), standing_ms.get(id)) {
                (Some(outside), Some(standing)) if *standing > 0.0 => 1.0 + outside / standing,
                _ => 1.0,
            }
        };
        let mut pass_rows: Vec<PassRow> = self
            .rows
            .iter()
            .zip(&row_cluster)
            .zip(&in_pass)
            .zip(&decided)
            .zip(&silent)
            .filter(|(((_, inside), _), _)| **inside)
            .map(|((((row, cluster), _), decided), silent)| PassRow {
                weight: line_ms(row) * stands_for(row, *cluster, *decided),
                // A silent earlier line is in no group as far as the vote goes: it gives the
                // group no speaker, and a group that holds nothing else is nobody's. It is
                // still a line of the pass, so its speaker is one the pass has: nobody looks
                // for that speaker among the remembered voices (`recall`), and a group the
                // lines leave undecided gets a new speaker.
                cluster: if silent.is_some() || (row.locked.is_some() && !row.lock_votes) {
                    None
                } else {
                    *cluster
                },
                displayed: row.display.displayed.clone(),
                pending: match &row.display.pending {
                    Some((Some(id), _)) => Some(id.clone()),
                    _ => None,
                },
                locked: row.locked.is_some(),
            })
            .collect();
        // A speaker with lines outside the pass and none of them placed in a group of it is
        // never folded into another on the lines the pass happens to see (LUM-0330): every line
        // of a folded speaker moves, and the pass has not heard those. Their lines in the
        // window still move one by one. A speaker whose earlier lines the pass grouped can be
        // folded: the pass has heard the best of what they said. Earlier lines too short to
        // be placed say nothing, so they do not count, and neither do silent ones.
        if !final_pass && self.opts.earlier_lines > 0 {
            let standing: std::collections::HashSet<&str> = standing_ms.keys().copied().collect();
            let inside: std::collections::HashSet<&str> = pass_rows
                .iter()
                .filter_map(|row| row.displayed.as_deref())
                .collect();
            let mut unheard: Vec<&str> = outside_ms
                .keys()
                .copied()
                .filter(|id| inside.contains(id) && !standing.contains(id))
                .collect();
            unheard.sort_unstable();
            let pins: Vec<PassRow> = unheard
                .into_iter()
                .map(|id| PassRow {
                    weight: 0.0,
                    cluster: None,
                    displayed: Some(id.to_owned()),
                    pending: None,
                    locked: true,
                })
                .collect();
            pass_rows.extend(pins);
        }
        // A group's voice is made of every unit the pass placed in it, earlier lines that say
        // nothing included. Leaving those out keeps a quiet speaker's audio out of a talker's
        // remembered voice, but it was measured and made the long reference meetings worse at
        // the bench's smallest window, by up to 26 points of the speech (LUM-0330, the 60-line
        // table of 2026-10-14).
        let centroids = self.cluster_centroids(clusters, verdicts);
        let recall = self.recall(&centroids, &cluster_profiles, first_unit);
        let shown_anywhere: std::collections::HashSet<&str> = self
            .rows
            .iter()
            .filter_map(|row| row.display.displayed.as_deref())
            .collect();
        let spare: Vec<String> = self
            .minted_ids
            .iter()
            .filter(|id| !shown_anywhere.contains(id.as_str()))
            .filter(|id| !self.manual_ids.contains_key(id.as_str()))
            .cloned()
            .collect();
        let mut known_profiles = self.id_profiles.clone();
        for (id, profile) in &self.manual_ids {
            if let Some(profile) = profile {
                known_profiles.insert(id.clone(), profile.clone());
            }
        }
        // At Stop a speaker the reader named is not folded into an unnamed one. The pass at
        // Stop is what brings the two halves of a split person together, and a reader has
        // often named one of them by then: by line time alone the unnamed half can take the
        // group, and the named speaker's later lines with it.
        //
        // Who the reader named is read from what the reader did. A rename or a merge fixes the
        // lines the speaker has at that moment, and those lines say whose voice the name is
        // (they are the ones that vote, see `Row::lock_votes`). The group that holds most of
        // their time ([`row_attribution::TIE_SHARE`] of it) is the named speaker's own. The
        // mapping is tried first without creating anything, and where it hands that group to
        // an unnamed speaker, the named speaker's lines in it keep it.
        //
        // That help is only for a name the mapping would otherwise leave with nothing better.
        // The fixed lines can be few, and Stop can hear one of them as somebody else's: when
        // the mapping already leaves the name another group, one that holds some of the fixed
        // lines, or that shows more of the name, in line time, than the name's own group does
        // outside its fixed lines, the name is where it belongs and nothing is weighted. The
        // fixed lines are left out of that comparison because they are what made the group the
        // name's: counted again, a line fixed by mistake would outweigh what a quiet person
        // says themselves.
        //
        // Nothing else is touched. Lines that only show the name weigh as any others, and so
        // do lines the reader moved to the name one by one (a split). A named speaker with no
        // line fixed by a rename or a merge goes by line time, as before (LUM-0328).
        if final_pass && !self.manual_ids.is_empty() {
            let mut fixed: HashMap<&str, (f64, HashMap<usize, f64>)> = HashMap::new();
            for ((row, cluster), _) in self
                .rows
                .iter()
                .zip(&row_cluster)
                .zip(&in_pass)
                .filter(|(_, inside)| **inside)
            {
                let Some((id, _)) = row
                    .locked
                    .as_ref()
                    .filter(|_| row.lock_votes)
                    .and_then(|speaker| speaker.as_ref())
                    .and_then(|id| self.manual_ids.get_key_value(id))
                else {
                    continue;
                };
                let line_ms = (row.end_ms - row.start_ms).max(1) as f64;
                let (all, by_group) = fixed.entry(id.as_str()).or_default();
                *all += line_ms;
                if let Some(group) = cluster {
                    *by_group.entry(*group).or_default() += line_ms;
                }
            }
            let mut dry = 0usize;
            let trial = map_clusters(
                &pass_rows,
                &cluster_profiles,
                &known_profiles,
                &recall,
                &spare,
                || {
                    dry += 1;
                    format!("untaken-{dry}")
                },
            );
            let kept: std::collections::HashSet<(&str, usize)> = fixed
                .iter()
                .filter_map(|(&id, (all, by_group))| {
                    let (&home, _) = by_group
                        .iter()
                        .find(|(_, held)| **held >= row_attribution::TIE_SHARE * all)?;
                    let taker = trial.ids.get(home)?;
                    if taker == id || self.manual_ids.contains_key(taker) {
                        return None;
                    }
                    let shows = |group: usize| -> f64 {
                        pass_rows
                            .iter()
                            .filter(|row| {
                                row.displayed.as_deref() == Some(id) && row.cluster == Some(group)
                            })
                            .filter(|row| group != home || !row.locked)
                            .map(|row| row.weight)
                            .sum()
                    };
                    // The mapping gave the home to somebody else, so a group it gives the name
                    // is never the home.
                    let keeps_better = trial.ids.iter().enumerate().any(|(group, taken)| {
                        taken == id && (by_group.contains_key(&group) || shows(group) > shows(home))
                    });
                    (!keeps_better).then_some((id, home))
                })
                .collect();
            for row in &mut pass_rows {
                let at = row.displayed.as_deref().zip(row.cluster);
                if at.is_some_and(|at| kept.contains(&at)) {
                    row.weight *= READER_NAMED_WEIGHT;
                }
            }
        }
        let mut mapping = map_clusters(
            &pass_rows,
            &cluster_profiles,
            &known_profiles,
            &recall,
            &spare,
            mint,
        );
        // With earlier lines in the pass, a speaker can be folded into another on those lines
        // alone. Two kinds of speaker are not (LUM-0330). One the engine has heard change to or
        // from the other: the two are look-alikes the pass cannot tell apart without that
        // moment, and a fold moves every line of theirs for the rest of the meeting. And one
        // the reader named: a few earlier lines are not enough to take a name the reader gave
        // off the lines it is on. Either's lines in the window still move one by one. (Where
        // the earlier lines of two speakers heard apart would decide between them they say
        // nothing; this is for a fold the rest of the vote brings about.)
        if !final_pass && !earlier.is_empty() {
            mapping.absorbed.retain(|(from, into)| {
                !heard_apart(from, into) && !self.manual_ids.contains_key(from)
            });
        }
        #[cfg(test)]
        if silenced.iter().any(|lines| *lines > 0) {
            self.left_to_window.0 += 1;
            for (all, lines) in self.left_to_window.1.iter_mut().zip(silenced) {
                *all += lines;
            }
        }
        self.minted_ids.extend(mapping.minted.iter().cloned());
        let absorbed_into: HashMap<&str, &str> = mapping
            .absorbed
            .iter()
            .map(|(from, into)| (from.as_str(), into.as_str()))
            .collect();

        let mut outcome = PassOutcome {
            minted: mapping.minted.clone(),
            absorbed: mapping.absorbed.clone(),
            ..PassOutcome::default()
        };
        #[cfg(test)]
        {
            let seen: Vec<(String, &'static str, f32)> = self
                .rows
                .iter()
                .filter_map(|row| {
                    let &(u, _) = row.units.first()?;
                    let v = verdicts.get(u)?;
                    Some((row.id.clone(), v.reason.as_str(), v.score))
                })
                .collect();
            for (id, reason, score) in seen {
                self.debug_verdicts.insert(id, (reason, score));
            }
        }
        let units = &self.units;
        let rules = self.display_rules;
        for ((row, cluster), decided) in self.rows.iter_mut().zip(&row_cluster).zip(&decided) {
            if !decided {
                continue;
            }
            // An empty id is the speaker cap refusing a new person: the row
            // stays unattributed rather than showing a speaker nobody has.
            let candidate = cluster
                .map(|c| mapping.ids[c].as_str())
                .filter(|id| !id.is_empty());
            let absorbed = row
                .display
                .displayed
                .as_deref()
                .and_then(|shown| absorbed_into.get(shown).copied());
            let mature = row.units.iter().all(|&(u, _)| units[u].mature());
            let heard = row
                .units
                .iter()
                .all(|&(u, _)| units[u].observation.is_some());
            let settle = Settle {
                candidate,
                absorbed_into: absorbed,
                locked: row.locked.is_some(),
                mature,
                age_ms: now_ms.saturating_sub(row.committed_ms),
                final_pass,
                heard,
                rules,
            };
            if settle_row(&mut row.display, settle) {
                outcome
                    .changed_rows
                    .push((row.id.clone(), row.display.displayed.clone()));
            }
        }

        // Groups the pass decides a line of. A group made only of earlier lines is there to say
        // which speaker a group is: it holds at most six units of each speaker in it, and their
        // remembered voice and library name were settled on everything they said. Neither is
        // decided again from the handful (LUM-0330). A pass with no earlier lines decides every
        // group, as it did before them, also one whose units lie under no line.
        let mut decides = vec![earlier.is_empty(); clusters];
        for (cluster, decided) in row_cluster.iter().zip(&decided) {
            if let (Some(c), true) = (cluster, *decided) {
                decides[*c] = true;
            }
        }
        for (c, centroid) in centroids.into_iter().enumerate() {
            let (Some((centroid, count)), id) = (centroid, &mapping.ids[c]) else {
                continue;
            };
            if id.is_empty() || !decides[c] {
                continue;
            }
            self.id_voices.insert(id.clone(), centroid.clone());
            outcome.evidence.push((id.clone(), centroid, count));
        }

        // Names. Only a speaker somebody can see is named: a cluster whose
        // rows are still waiting to show must not put a name in the roster.
        let shown: std::collections::HashSet<&str> = self
            .rows
            .iter()
            .filter_map(|row| row.display.displayed.as_deref())
            .collect();
        let mut proposals: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (c, id) in mapping.ids.iter().enumerate() {
            if !id.is_empty() && decides[c] {
                proposals.insert(id.clone(), cluster_profiles[c].clone());
            }
        }
        // A named id no row shows any more (its rows moved on) gives its name
        // up at once, so the roster never keeps a name nobody carries.
        for id in self.id_profiles.keys() {
            if !shown.contains(id.as_str()) {
                proposals.insert(id.clone(), None);
            }
        }
        for (id, proposal) in proposals {
            if self.manual_ids.contains_key(&id) {
                continue;
            }
            let visible = shown.contains(id.as_str());
            let proposal = proposal.filter(|_| visible);
            let current = self.id_profiles.get(&id).cloned();
            if proposal == current {
                self.name_pending.remove(&id);
                continue;
            }
            // A first name shows at once; changing or withdrawing a shown one
            // waits for agreement. At Stop a decisive different name applies
            // at once, but a withdrawal still needs its passes — unless no row
            // shows the id at all.
            let needed = match (&current, &proposal) {
                (None, _) => 1,
                (Some(_), _) if !visible => 1,
                (Some(_), Some(_)) if final_pass => 1,
                (Some(_), Some(_)) => NAME_PASSES_TO_CHANGE,
                (Some(_), None) => NAME_PASSES_TO_WITHDRAW,
            };
            let count = match self.name_pending.get(&id) {
                Some((pending, count)) if *pending == proposal => count.saturating_add(1),
                _ => 1,
            };
            if count < needed {
                self.name_pending.insert(id.clone(), (proposal, count));
                continue;
            }
            self.name_pending.remove(&id);
            match &proposal {
                Some(p) => {
                    self.id_profiles.insert(id.clone(), p.clone());
                }
                None => {
                    self.id_profiles.remove(&id);
                }
            }
            outcome.names.push((id, proposal));
        }
        for (from, _) in &mapping.absorbed {
            self.id_profiles.remove(from);
            self.name_pending.remove(from);
            self.id_voices.remove(from);
            self.minted_ids.remove(from);
        }
        // A quiet person is judged on the whole meeting's display, like the speaker floor it is
        // an exception to, so only at Stop (LUM-0326). A speaker with a name, or one a reader
        // moved a line onto, is shown whatever it holds.
        if final_pass && self.opts.show_quiet_speakers {
            let named: std::collections::HashSet<&str> = self
                .id_profiles
                .keys()
                .chain(self.manual_ids.keys())
                .map(String::as_str)
                .chain(
                    self.rows
                        .iter()
                        .filter_map(|row| row.locked.as_ref()?.as_deref()),
                )
                .collect();
            outcome.quiet_speakers =
                quiet_speakers::quiet_speakers(&self.rows, &self.units, &named);
        }
        outcome
    }

    /// The earlier lines of a pass that say nothing in it, and why (LUM-0330): one entry for
    /// every line, set for the lines the pass decides nothing by.
    ///
    /// A speaker's earlier lines stand for all that speaker said before the pass, so the
    /// group they are in is that speaker's against almost anything. That is only safe where
    /// the lines are sure to be the speaker's own and no other speaker has as good a claim.
    /// An earlier line says something only when all three hold:
    ///
    /// - Its group is its speaker's home: the group holds earlier lines of theirs over at
    ///   least two units (the lines of one turn share a unit), with
    ///   [`row_attribution::TIE_SHARE`] of the line time of all the earlier lines the pass
    ///   took for them, placed in a group or not. A line that strays into another person's
    ///   group (a line shown under the wrong speaker long ago) would otherwise bring its
    ///   speaker's whole history with it.
    /// - That group is not also home to a speaker heard apart from its own. The two may be
    ///   people the speaker model takes for one, and then a pass cannot tell whose a new line
    ///   is, only who has said more.
    /// - The speaker that the window's lines in the group mostly show (the one with the most
    ///   line time there) was not heard apart from its own. A quiet speaker's earlier lines
    ///   do not take the lines somebody else is saying.
    ///
    /// No rule asks about remembered voices. One was built and measured: an earlier line
    /// said nothing when the window's lines in its group fitted the voice remembered for a
    /// speaker heard apart from its own better than its own. On the long reference meetings
    /// at the bench's smallest window it put up to 40 points more of the speech under a wrong
    /// speaker (LUM-0330, the 60-line table of 2026-10-14). So a look-alike who has no home in the
    /// pass (too little said before the window, or earlier lines scattered or placed in no
    /// group) can be shown under a quiet speaker's name, and no later live pass changes that:
    /// Stop does, or the reader.
    ///
    /// Where a line says nothing, the lines of the window decide its group by themselves: the
    /// line gives the group no speaker. It stays a line of the pass all the same, so its
    /// speaker is one the pass has, and a speaker the pass has is not looked for among the
    /// remembered voices (`recall`). A return the lines cannot decide therefore gets a new
    /// speaker and is not put under a remembered one, until a later pass or Stop joins the
    /// two. That is the measured choice (LUM-0330, the lab table of 2026-10-14): with such a
    /// speaker looked for among the remembered voices, the long reference meetings had more
    /// speech under a wrong speaker, not less.
    ///
    /// Nearly every two people in a meeting have been heard apart, so the rules on speakers
    /// heard apart act often. Where one acts, the pass is without what the earlier lines
    /// would have added and, as said above, without the remembered voice for their speaker.
    /// That gives up the mirror of each case, which a pass cannot tell from it: a return that
    /// came up under a wrong speaker heard apart from the right one, and one person shown as
    /// two speakers between whom a change of voice was heard by mistake, both stay as they
    /// are until Stop.
    ///
    /// A line the reader moved to another speaker is left out: its audio is not that
    /// speaker's (`Row::lock_votes`), and it does not vote in any case.
    fn silent_earlier_lines(
        &self,
        decided: &[bool],
        in_pass: &[bool],
        row_cluster: &[Option<usize>],
        shown_ms_in: &[HashMap<&str, f64>],
        heard_apart: &dyn Fn(&str, &str) -> bool,
    ) -> Vec<Option<Silent>> {
        let mut silent = vec![None; self.rows.len()];
        // The earlier lines whose audio is their speaker's: line, speaker, group.
        let earlier: Vec<(usize, &str, Option<usize>)> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(at, row)| {
                in_pass[*at] && !decided[*at] && !(row.locked.is_some() && !row.lock_votes)
            })
            .filter_map(|(at, row)| Some((at, row.display.displayed.as_deref()?, row_cluster[at])))
            .collect();
        if earlier.is_empty() {
            return silent;
        }
        let line_ms = |at: usize| (self.rows[at].end_ms - self.rows[at].start_ms).max(1) as f64;
        // The speaker the window's lines in each group mostly show.
        let most_shown: Vec<Option<&str>> = shown_ms_in
            .iter()
            .map(|shown| {
                shown
                    .iter()
                    .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
                    .map(|(id, _)| *id)
            })
            .collect();
        // Per speaker: the line time of all their earlier lines, and for each group the line
        // time and the units of those placed in it.
        #[derive(Default)]
        struct Taken {
            ms: f64,
            in_group: BTreeMap<usize, (f64, std::collections::BTreeSet<usize>)>,
        }
        let mut taken: BTreeMap<&str, Taken> = BTreeMap::new();
        for &(at, id, group) in &earlier {
            let theirs = taken.entry(id).or_default();
            theirs.ms += line_ms(at);
            if let Some(group) = group {
                let held = theirs.in_group.entry(group).or_default();
                held.0 += line_ms(at);
                held.1
                    .extend(self.rows[at].units.iter().map(|&(unit, _)| unit));
            }
        }
        let mut at_home: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for (&id, theirs) in &taken {
            for (&group, (ms, units)) in &theirs.in_group {
                if units.len() >= 2 && *ms >= row_attribution::TIE_SHARE * theirs.ms {
                    at_home.entry(group).or_default().push(id);
                }
            }
        }
        for &(at, id, group) in &earlier {
            let Some(group) = group else {
                continue;
            };
            let home = at_home.get(&group).filter(|ids| ids.contains(&id));
            let shared = home.is_some_and(|ids| ids.iter().any(|other| heard_apart(id, other)));
            let outranked = most_shown
                .get(group)
                .copied()
                .flatten()
                .is_some_and(|shown| heard_apart(id, shown));
            silent[at] = if home.is_none() {
                Some(Silent::NoHome)
            } else if shared {
                Some(Silent::SharedHome)
            } else if outranked {
                Some(Silent::Outranked)
            } else {
                None
            };
        }
        silent
    }

    /// Each cluster's voice this pass: the voiced-weighted mean of its units'
    /// embeddings, normalised, with how many units it came from.
    fn cluster_centroids(
        &self,
        clusters: usize,
        verdicts: &[RowVerdict],
    ) -> Vec<Option<(Vec<f32>, u32)>> {
        let mut sums: Vec<(Vec<f32>, f32, u32)> = vec![(Vec::new(), 0.0, 0); clusters];
        for (unit, verdict) in self.units.iter().zip(verdicts) {
            let (Some(c), Some(obs)) = (verdict.cluster, unit.observation.as_ref()) else {
                continue;
            };
            let (acc, weight, count) = &mut sums[c];
            let w = obs.voiced as f32;
            if acc.is_empty() {
                *acc = vec![0.0; obs.embedding.len()];
            }
            if acc.len() == obs.embedding.len() {
                for (a, x) in acc.iter_mut().zip(&obs.embedding) {
                    *a += x * w;
                }
                *weight += w;
                *count += 1;
            }
        }
        sums.into_iter()
            .map(|(mut centroid, weight, count)| {
                if count == 0 || weight <= 0.0 {
                    return None;
                }
                let norm = centroid.iter().map(|x| x * x).sum::<f32>().sqrt();
                if norm <= 0.0 {
                    return None;
                }
                for x in &mut centroid {
                    *x /= norm;
                }
                Some((centroid, count))
            })
            .collect()
    }

    /// For each cluster, the ids heard earlier (none of whose rows are in this
    /// pass) whose remembered voice is clearly this cluster's, best first. The
    /// bar is the pass's own founding bar — the same evidence it needs to say
    /// two long rows are one person — plus a clear margin over the next voice.
    /// A cluster the library names somebody cannot recall an id named after
    /// somebody else.
    fn recall(
        &self,
        centroids: &[Option<(Vec<f32>, u32)>],
        cluster_profiles: &[Option<String>],
        first_unit: usize,
    ) -> Vec<Vec<(String, f32)>> {
        // Only a speaker somebody saw, and whose every row has left the
        // window, is someone to bring back. An id whose rows moved to another
        // speaker, or that no row ever showed, is not a person: recalling one
        // on a short meeting pulled other people's lines onto it (measured on
        // a real Speechmatics session).
        let mut last_unit: HashMap<&str, usize> = HashMap::new();
        for row in &self.rows {
            if let Some(id) = row.display.displayed.as_deref() {
                let newest = row.units.iter().map(|&(u, _)| u).max().unwrap_or(0);
                let entry = last_unit.entry(id).or_insert(newest);
                *entry = (*entry).max(newest);
            }
        }
        let dormant: Vec<(&String, &Vec<f32>)> = self
            .id_voices
            .iter()
            .filter(|(id, _)| last_unit.get(id.as_str()).is_some_and(|&u| u < first_unit))
            .collect();
        if dormant.is_empty() {
            return vec![Vec::new(); centroids.len()];
        }
        let cohort =
            super::reference_cohort::reference_cohort_for(super::embedder::EMBEDDING_MODEL_TAG);
        let stats =
            |v: &[f32]| row_attribution::cohort_stats(v, cohort, row_attribution::COHORT_TOP_N);
        let dormant_stats: Vec<(f32, f32)> = dormant.iter().map(|(_, v)| stats(v)).collect();
        centroids
            .iter()
            .enumerate()
            .map(|(c, centroid)| {
                let Some((centroid, _)) = centroid else {
                    return Vec::new();
                };
                let own = stats(centroid);
                let mut scored: Vec<(String, f32, f32)> = dormant
                    .iter()
                    .zip(&dormant_stats)
                    .filter(|((id, voice), _)| voice.len() == centroid.len() && !id.is_empty())
                    .map(|((id, voice), their)| {
                        let cos = super::gates::cosine_similarity(centroid, voice);
                        (
                            (*id).clone(),
                            row_attribution::asnorm(cos, own, *their),
                            cos,
                        )
                    })
                    .collect();
                scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                let runner_up = scored.get(1).map_or(f32::NEG_INFINITY, |r| r.1);
                let profile = cluster_profiles[c].as_deref();
                scored
                    .into_iter()
                    .take(1)
                    .filter(|(id, z, cos)| {
                        *z >= self.opts.found_z
                            && *cos >= self.opts.found_raw_floor
                            && *z - runner_up >= self.opts.assign_z_margin
                            && match (profile, self.id_profiles.get(id)) {
                                (Some(p), Some(q)) => p == q,
                                _ => true,
                            }
                    })
                    .map(|(id, z, _)| (id, z))
                    .collect()
            })
            .collect()
    }
}

/// Clusters the library named after one enrolled person are that person.
///
/// The pass lets one profile name several clusters, because splitting one
/// voice across two acoustic groups is a recoverable mistake and merging two
/// people is not (see the naming step in [`row_attribution`]). The saved view
/// recovers it by keying named clusters by profile; live ids are per cluster,
/// so without this the roster would list the same person twice, in two
/// colours. Measured on the harness's 8 kbit/s conference leg: one reader
/// split into two groups the library named alike.
fn unify_clusters_named_alike(verdicts: &mut [RowVerdict]) {
    let mut canonical: HashMap<&str, usize> = HashMap::new();
    let mut remap: HashMap<usize, usize> = HashMap::new();
    for v in verdicts.iter() {
        let (Some(c), Some(profile)) = (v.cluster, v.speaker.as_deref()) else {
            continue;
        };
        if v.reason == Reason::Locked {
            continue;
        }
        let first = *canonical.entry(profile).or_insert(c);
        let target = first.min(c);
        if target != c {
            remap.insert(c, target);
        }
        if target != first {
            remap.insert(first, target);
            canonical.insert(profile, target);
        }
    }
    if remap.is_empty() {
        return;
    }
    let resolve = |mut c: usize| {
        while let Some(&next) = remap.get(&c) {
            if next == c {
                break;
            }
            c = next;
        }
        c
    };
    let owned: Vec<Option<usize>> = verdicts.iter().map(|v| v.cluster.map(resolve)).collect();
    // Renumber without holes: a cluster index nothing points at would
    // otherwise be matched to nobody and given a new speaker on every pass.
    let mut used: Vec<usize> = owned.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let dense: HashMap<usize, usize> = used.iter().enumerate().map(|(i, &c)| (c, i)).collect();
    for (v, cluster) in verdicts.iter_mut().zip(owned) {
        v.cluster = cluster.map(|c| dense[&c]);
    }
}

/// The cluster of the unit covering most of this row, if that unit has one.
fn dominant_cluster(row: &Row, verdicts: &[RowVerdict]) -> Option<usize> {
    let mut by_cluster: HashMap<usize, i64> = HashMap::new();
    let mut unknown = 0i64;
    for &(u, ms) in &row.units {
        match verdicts.get(u).and_then(|v| v.cluster) {
            Some(c) => *by_cluster.entry(c).or_default() += ms,
            None => unknown += ms,
        }
    }
    let (best, best_ms) = by_cluster
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
        .map(|(c, ms)| (*c, *ms))?;
    let total = unknown + by_cluster.values().sum::<i64>();
    // A row whose audio is not mostly one person's stays unnamed: a name on
    // somebody else's words is the worse error.
    (best_ms * 2 > total).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(cluster: Option<usize>, speaker: Option<&str>) -> RowVerdict {
        RowVerdict {
            id: String::new(),
            cluster,
            speaker: speaker.map(str::to_owned),
            score: 0.0,
            reason: if cluster.is_some() {
                Reason::Founded
            } else {
                Reason::Ambiguous
            },
            rejected_profile_ids: Vec::new(),
            refused_clusters: Vec::new(),
        }
    }

    fn minter() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            format!("S{n}")
        }
    }

    /// The display rules most tests here were written against: a first
    /// answer shows at once and a change needs two passes. They exercise
    /// identity mapping, merges, corrections and names; when a line may show
    /// a speaker is tested with the shipped rules in `stable_ids` and in the
    /// tests below that say so.
    pub(super) fn immediate_rules() -> stable_ids::DisplayRules {
        stable_ids::DisplayRules {
            first_passes: 1,
            change_passes: 2,
            settled_change_passes: 4,
            return_passes: 2,
            ..stable_ids::DisplayRules::default()
        }
    }

    fn attributor(rows: &[(i64, i64)]) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(Opts::default());
        a.set_display_rules(immediate_rules());
        for (i, &(s, e)) in rows.iter().enumerate() {
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, None);
        }
        a
    }

    fn shown(a: &LiveRowAttributor) -> Vec<Option<String>> {
        a.rows()
            .iter()
            .map(|r| r.display.displayed.clone())
            .collect()
    }

    #[test]
    fn first_pass_names_rows_and_later_passes_keep_ids_when_clusters_renumber() {
        let mut a = attributor(&[(0, 3000), (3000, 6000), (6000, 9000)]);
        let mut mint = minter();
        let first = a.settle(
            12_000,
            false,
            0,
            &[
                verdict(Some(0), None),
                verdict(Some(1), None),
                verdict(Some(0), None),
            ],
            &mut mint,
        );
        assert_eq!(first.minted, vec!["S1".to_string(), "S2".to_string()]);
        let before = shown(&a);
        // Same grouping, indices swapped.
        let second = a.settle(
            12_000,
            false,
            0,
            &[
                verdict(Some(1), None),
                verdict(Some(0), None),
                verdict(Some(1), None),
            ],
            &mut mint,
        );
        assert!(second.changed_rows.is_empty());
        assert!(second.minted.is_empty());
        assert_eq!(shown(&a), before);
    }

    #[test]
    fn a_waiting_voice_shows_after_agreeing_passes_even_when_clusters_renumber() {
        // Under the shipped rules nothing shows until two passes agree. A pass
        // that only numbers the same groups the other way round must not make
        // every waiting row start counting again (LUM-0296 review, F1).
        let mut a = attributor(&[(0, 3000), (3000, 6000), (6000, 9000)]);
        a.set_display_rules(stable_ids::DisplayRules::default());
        let mut mint = minter();
        let even = [
            verdict(Some(0), None),
            verdict(Some(1), None),
            verdict(Some(0), None),
        ];
        let odd = [
            verdict(Some(1), None),
            verdict(Some(0), None),
            verdict(Some(1), None),
        ];
        a.settle(12_000, false, 0, &even, &mut mint);
        assert_eq!(shown(&a), vec![None, None, None]);
        let second = a.settle(12_000, false, 0, &odd, &mut mint);
        let rows = shown(&a);
        assert!(rows[0].is_some() && rows[1].is_some());
        assert_eq!(rows[0], rows[2]);
        assert_ne!(rows[0], rows[1]);
        assert!(second.minted.is_empty());
    }

    #[test]
    fn a_one_pass_split_of_a_shown_speaker_does_not_restart_a_waiting_voice() {
        // A shown speaker's rows split apart for one pass while a new voice
        // waits. The split-off group must not take the waiting voice's id and
        // send its rows back to the start of their count (LUM-0296 review, F1).
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        a.set_display_rules(stable_ids::DisplayRules::default());
        let mut mint = minter();
        let together = [verdict(Some(0), None), verdict(Some(0), None)];
        for _ in 0..3 {
            a.settle(12_000, false, 0, &together, &mut mint);
        }
        let host = shown(&a)[0].clone();
        assert!(host.is_some());
        let unit = a.push_unit(6000, 9000);
        a.commit_row("r2", 6000, 9000, vec![(unit, 3000)], 9000, None);
        let with_new = [
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(1), None),
        ];
        a.settle(12_000, false, 0, &with_new, &mut mint);
        let split = [
            verdict(Some(0), None),
            verdict(Some(1), None),
            verdict(Some(2), None),
        ];
        a.settle(12_000, false, 0, &split, &mut mint);
        a.settle(12_000, false, 0, &with_new, &mut mint);
        let rows = shown(&a);
        assert_eq!(rows[0], host);
        assert_eq!(rows[1], host);
        assert!(rows[2].is_some());
        assert_ne!(rows[2], host);
    }

    #[test]
    fn a_row_moves_to_another_speaker_only_after_agreeing_passes() {
        let mut a = attributor(&[(0, 3000), (3000, 6000), (6000, 7000)]);
        a.set_display_rules(stable_ids::DisplayRules::default());
        let mut mint = minter();
        let start = [
            verdict(Some(0), None),
            verdict(Some(1), None),
            verdict(Some(0), None),
        ];
        for _ in 1..stable_ids::PASSES_TO_FIRST_SHOW {
            assert!(a
                .settle(12_000, false, 0, &start, &mut mint)
                .changed_rows
                .is_empty());
        }
        assert_eq!(
            a.settle(12_000, false, 0, &start, &mut mint)
                .changed_rows
                .len(),
            3
        );
        let flip = [
            verdict(Some(0), None),
            verdict(Some(1), None),
            verdict(Some(1), None),
        ];
        for _ in 1..stable_ids::PASSES_TO_CHANGE {
            assert!(a
                .settle(12_000, false, 0, &flip, &mut mint)
                .changed_rows
                .is_empty());
        }
        let applied = a.settle(12_000, false, 0, &flip, &mut mint);
        assert_eq!(
            applied.changed_rows,
            vec![("r2".to_string(), Some("S2".to_string()))]
        );
    }

    #[test]
    fn a_new_line_waits_for_agreeing_passes_and_stop_names_it_at_once() {
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        a.set_display_rules(stable_ids::DisplayRules::default());
        let mut mint = minter();
        let pass = [verdict(Some(0), None), verdict(Some(1), None)];
        assert!(a
            .settle(12_000, false, 0, &pass, &mut mint)
            .changed_rows
            .is_empty());
        assert_eq!(shown(&a), vec![None, None]);
        let at_stop = a.settle(i64::MAX / 4, true, 0, &pass, &mut mint);
        assert_eq!(at_stop.changed_rows.len(), 2);
        assert!(shown(&a).iter().all(Option::is_some));
    }

    #[test]
    fn a_locked_row_keeps_the_readers_choice_and_its_audio_still_counts() {
        let mut a = attributor(&[(0, 3000), (3000, 6000), (6000, 9000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(0), None)],
            &mut mint,
        );
        assert!(a.lock_row("r1", Some("M1".into()), false));
        assert!(a.lock_row("r2", None, false));
        // A correction to a speaker still lends its audio to the pass; only
        // "nobody" takes a unit out of it.
        assert_eq!(a.units_marked_nobody(), vec![false, false, true]);
        let out = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(0), None)],
            &mut mint,
        );
        assert!(out.changed_rows.is_empty());
        assert_eq!(
            a.row("r1").unwrap().display.displayed.as_deref(),
            Some("M1")
        );
    }

    #[test]
    fn a_renamed_speakers_next_lines_keep_the_readers_speaker() {
        // S1's rows were all locked by a rename. Its voice is heard again in a
        // new row: that row shows S1, not a newly minted stranger.
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(0), None)],
            &mut mint,
        );
        assert!(a.lock_row("r0", Some("S1".into()), true));
        assert!(a.lock_row("r1", Some("S1".into()), true));
        let u = a.push_unit(6000, 9000);
        a.commit_row("r2", 6000, 9000, vec![(u, 3000)], 9000, None);
        let out = a.settle(
            20_000,
            false,
            0,
            &[
                verdict(Some(0), None),
                verdict(Some(0), None),
                verdict(Some(0), None),
            ],
            &mut mint,
        );
        assert!(out.minted.is_empty());
        assert_eq!(
            out.changed_rows,
            vec![("r2".to_string(), Some("S1".to_string()))]
        );
    }

    #[test]
    fn lines_a_reader_moved_to_someone_else_do_not_carry_the_voice_with_them() {
        // One voice shown as S1. The reader moves the two longest lines to M1
        // (splitting what they hear as two people), while the pass still puts
        // them in S1's cluster. S1's own lines stay S1.
        let mut a = attributor(&[(0, 5000), (5000, 10_000), (10_000, 12_000)]);
        let mut mint = minter();
        let all = [
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(0), None),
        ];
        a.settle(20_000, false, 0, &all, &mut mint);
        assert!(a.lock_row("r0", Some("M1".into()), false));
        assert!(a.lock_row("r1", Some("M1".into()), false));
        let out = a.settle(20_000, false, 0, &all, &mut mint);
        assert!(out.changed_rows.is_empty(), "{:?}", out.changed_rows);
        assert_eq!(
            a.row("r2").unwrap().display.displayed.as_deref(),
            Some("S1")
        );
    }

    #[test]
    fn clusters_the_library_names_alike_become_one_speaker() {
        let mut v = vec![
            verdict(Some(0), Some("prof-a")),
            verdict(Some(1), Some("prof-c")),
            verdict(Some(2), Some("prof-c")),
            verdict(Some(3), None),
            verdict(Some(4), Some("prof-c")),
        ];
        unify_clusters_named_alike(&mut v);
        let clusters: Vec<_> = v.iter().map(|v| v.cluster).collect();
        assert_eq!(
            clusters,
            vec![Some(0), Some(1), Some(1), Some(2), Some(1)],
            "merged, and renumbered without a hole"
        );
    }

    #[test]
    fn a_vector_that_is_not_a_voice_is_never_observed() {
        let mut a = LiveRowAttributor::new(Opts::default());
        let u = a.push_unit(0, 3000);
        let good = RowObservation {
            embedding: vec![0.6, 0.8],
            voiced: 48_000,
        };
        a.observe_unit(u, Some(good.clone()));
        for bad in [
            vec![f32::NAN, 1.0],
            vec![f32::INFINITY, 0.0],
            vec![0.0, 0.0],
            vec![],
        ] {
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: bad,
                    voiced: 48_000,
                }),
            );
            assert_eq!(a.units()[u].observation.as_ref(), Some(&good));
        }
    }

    #[test]
    fn a_speaker_merged_away_is_never_handed_to_a_new_voice() {
        // S1 and S2 are shown; the pass finds they were one person, so S2 is
        // absorbed. A new voice then needs an id: it must get a fresh one,
        // never the merged-away S2.
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(1), None)],
            &mut mint,
        );
        let merged = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(0), None)],
            &mut mint,
        );
        assert_eq!(merged.absorbed, vec![("S2".to_string(), "S1".to_string())]);
        let u = a.push_unit(6000, 9000);
        a.commit_row("r2", 6000, 9000, vec![(u, 3000)], 9000, None);
        let out = a.settle(
            20_000,
            false,
            0,
            &[
                verdict(Some(0), None),
                verdict(Some(0), None),
                verdict(Some(1), None),
            ],
            &mut mint,
        );
        assert_eq!(out.minted, vec!["S3".to_string()]);
        assert_eq!(
            a.row("r2").unwrap().display.displayed.as_deref(),
            Some("S3")
        );
    }

    #[test]
    fn an_id_the_engine_lost_is_forgotten_and_its_rows_decided_again() {
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(1), None)],
            &mut mint,
        );
        // The engine no longer holds S2 (a reader deleted it, say), and the
        // buffer refused the attributor's change: nothing shows it any more.
        a.forget_missing_ids(|id| id != "S2");
        assert_eq!(a.row("r1").unwrap().display.displayed, None);
        assert!(!a.minted_ids.contains("S2"));
        let out = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(1), None)],
            &mut mint,
        );
        assert_eq!(out.minted, vec!["S3".to_string()], "no dead id is reused");
        assert_eq!(
            out.changed_rows,
            vec![("r1".to_string(), Some("S3".to_string()))]
        );
    }

    #[test]
    fn a_speaker_a_reader_named_is_never_reused_for_a_stranger() {
        let mut a = LiveRowAttributor::new(Opts::default());
        let u = a.push_unit(0, 500);
        a.commit_row("r0", 0, 500, vec![(u, 500)], 500, None);
        let mut mint = minter();
        a.settle(600, false, 0, &[verdict(Some(0), None)], &mut mint);
        // S1 was created for the young row; a reader then named S1.
        a.set_manual_ids([("S1".to_string(), None)].into());
        let out = a.settle(5_000, false, 0, &[verdict(Some(0), None)], &mut mint);
        assert_eq!(out.minted, vec!["S2".to_string()]);
    }

    #[test]
    fn a_voice_whose_rows_are_not_shown_yet_does_not_mint_a_speaker_every_pass() {
        // The row is too young to show, pass after pass.
        let mut a = LiveRowAttributor::new(Opts::default());
        let u = a.push_unit(0, 500);
        a.commit_row("r0", 0, 500, vec![(u, 500)], 500, None);
        let mut mint = minter();
        let minted: Vec<usize> = (0..5)
            .map(|_| {
                a.settle(600, false, 0, &[verdict(Some(0), None)], &mut mint)
                    .minted
                    .len()
            })
            .collect();
        assert_eq!(minted, vec![1, 0, 0, 0, 0]);
        let shown = a.settle(5_000, false, 0, &[verdict(Some(0), None)], &mut mint);
        assert_eq!(
            shown.changed_rows,
            vec![("r0".to_string(), Some("S1".to_string()))]
        );
    }

    fn observed(a: &mut LiveRowAttributor, voice: &[f32]) {
        for u in 0..a.units().len() {
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: voice.to_vec(),
                    voiced: 48_000,
                }),
            );
        }
    }

    fn voice(axis: usize) -> Vec<f32> {
        let mut v = vec![0.0; 256];
        v[axis] = 1.0;
        v
    }

    /// Row 0 was shown as S9 and has left the window; row 1 is new.
    fn returning(voice_now: &[f32]) -> LiveRowAttributor {
        let mut a = attributor(&[(0, 3000), (60_000, 63_000)]);
        observed(&mut a, voice_now);
        a.rows[0].display.displayed = Some("S9".into());
        a.id_voices.insert("S9".into(), voice(7));
        a
    }

    #[test]
    fn a_voice_that_left_the_window_is_recognised_when_it_returns() {
        let mut a = returning(&voice(7));
        let v = [verdict(None, None), verdict(Some(0), None)];
        let out = a.settle(70_000, false, 1, &v, minter());
        assert!(out.minted.is_empty(), "no stranger is minted");
        assert_eq!(
            a.row("r1").unwrap().display.displayed.as_deref(),
            Some("S9")
        );
        // A different voice is not recalled as S9.
        let mut b = returning(&voice(8));
        let out = b.settle(70_000, false, 1, &v, minter());
        assert_eq!(out.minted, vec!["S1".to_string()]);
        // Nor is an id whose rows are still inside the window: those are
        // matched by the rows they share, never by a remembered voice.
        let mut c = returning(&voice(7));
        let out = c.settle(
            70_000,
            false,
            0,
            &[verdict(Some(1), None), verdict(Some(0), None)],
            minter(),
        );
        assert_eq!(out.minted, vec!["S1".to_string()]);
    }

    #[test]
    fn only_a_speaker_somebody_can_see_is_named() {
        // The row's unit is too young to show, so its speaker is not named yet.
        let mut a = LiveRowAttributor::new(Opts::default());
        a.set_display_rules(immediate_rules());
        let u = a.push_unit(0, 500);
        a.commit_row("r0", 0, 500, vec![(u, 500)], 500, None);
        let hidden = a.settle(600, false, 0, &[verdict(Some(0), Some("prof-a"))], minter());
        assert!(hidden.changed_rows.is_empty());
        assert!(hidden.names.is_empty());
        let shown = a.settle(
            5_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-a"))],
            minter(),
        );
        assert_eq!(shown.changed_rows.len(), 1);
        assert_eq!(shown.names.len(), 1);
    }

    #[test]
    fn a_speaker_cap_refusal_leaves_the_row_unattributed() {
        let mut a = attributor(&[(0, 3000)]);
        let out = a.settle(12_000, false, 0, &[verdict(Some(0), None)], String::new);
        assert!(out.changed_rows.is_empty());
        assert_eq!(a.row("r0").unwrap().display.displayed, None);
    }

    #[test]
    fn a_readers_named_speaker_keeps_its_name_and_is_found_by_its_profile() {
        let mut a = attributor(&[(0, 3000)]);
        a.set_manual_ids([("M1".to_string(), Some("prof-b".to_string()))].into());
        let out = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-b"))],
            minter(),
        );
        assert!(
            out.minted.is_empty(),
            "the library brings the person back to M1"
        );
        assert!(out.names.is_empty(), "a reader's name is theirs");
        assert_eq!(
            a.row("r0").unwrap().display.displayed.as_deref(),
            Some("M1")
        );
    }

    #[test]
    fn a_library_the_pass_cannot_take_does_not_silence_it() {
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        let oversized = vec![("prof-x".to_string(), vec![0.1; 300])];
        let evidence = LibraryEvidence {
            profiles: &oversized,
            negatives: &[],
        };
        assert!(a
            .pass(12_000, evidence, &[], &[], &[], &|| false, minter())
            .is_ok());
        assert!(
            a.last_pass_covered_all(),
            "the window still covers the meeting"
        );
    }

    #[test]
    fn library_names_are_reported_once_and_withdrawn_when_they_lapse() {
        let mut a = attributor(&[(0, 3000)]);
        let mut mint = minter();
        let named = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-a"))],
            &mut mint,
        );
        assert_eq!(
            named.names,
            vec![("S1".to_string(), Some("prof-a".to_string()))]
        );
        let again = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-a"))],
            &mut mint,
        );
        assert!(again.names.is_empty());
        // A pass that is merely not decisive does not withdraw the name at
        // once: it takes NAME_PASSES_TO_WITHDRAW such passes.
        for _ in 1..NAME_PASSES_TO_WITHDRAW {
            let held = a.settle(12_000, false, 0, &[verdict(Some(0), None)], &mut mint);
            assert!(held.names.is_empty());
        }
        let lapsed = a.settle(12_000, false, 0, &[verdict(Some(0), None)], &mut mint);
        assert_eq!(lapsed.names, vec![("S1".to_string(), None)]);
    }

    #[test]
    fn a_shown_name_changes_after_agreeing_passes_and_a_wobble_is_ignored() {
        let mut a = attributor(&[(0, 3000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-a"))],
            &mut mint,
        );
        // One undecided pass between two decisive ones changes nothing.
        let wobble = a.settle(12_000, false, 0, &[verdict(Some(0), None)], &mut mint);
        let back = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-a"))],
            &mut mint,
        );
        assert!(wobble.names.is_empty() && back.names.is_empty());
        // A decisive different name needs NAME_PASSES_TO_CHANGE passes.
        let first = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-b"))],
            &mut mint,
        );
        assert!(first.names.is_empty());
        let second = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), Some("prof-b"))],
            &mut mint,
        );
        assert_eq!(
            second.names,
            vec![("S1".to_string(), Some("prof-b".to_string()))]
        );
        // At Stop a decisive different name applies at once.
        let stop = a.settle(
            12_000,
            true,
            0,
            &[verdict(Some(0), Some("prof-a"))],
            &mut mint,
        );
        assert_eq!(
            stop.names,
            vec![("S1".to_string(), Some("prof-a".to_string()))]
        );
    }

    #[test]
    fn a_row_mostly_under_an_unnamed_unit_stays_unnamed() {
        let mut a = LiveRowAttributor::new(Opts::default());
        let u0 = a.push_unit(0, 1000);
        let u1 = a.push_unit(1000, 4000);
        a.commit_row("r0", 0, 4000, vec![(u0, 1000), (u1, 3000)], 4000, None);
        let v = [verdict(Some(0), None), verdict(None, None)];
        assert_eq!(dominant_cluster(&a.rows()[0], &v), None);
        let v = [verdict(None, None), verdict(Some(0), None)];
        assert_eq!(dominant_cluster(&a.rows()[0], &v), Some(0));
    }

    #[test]
    fn a_row_split_evenly_between_two_speakers_is_not_given_to_either() {
        let mut a = LiveRowAttributor::new(Opts::default());
        let u0 = a.push_unit(0, 2000);
        let u1 = a.push_unit(2000, 4000);
        a.commit_row("r0", 0, 4000, vec![(u0, 2000), (u1, 2000)], 4000, None);
        let v = [verdict(Some(0), None), verdict(Some(1), None)];
        assert_eq!(dominant_cluster(&a.rows()[0], &v), None);
    }

    const SOLO: VoiceCounts = VoiceCounts {
        one: 48_000,
        two: 0,
    };
    const MIXED: VoiceCounts = VoiceCounts {
        one: 0,
        two: 48_000,
    };

    /// Units of one voice, three seconds each, except the last on axis 2, with the two-voice
    /// rule on; every unit observed and committed as its own row. Each line's voice carries a
    /// little noise, as the full-window test's do: exactly equal scores are a shape no
    /// meeting has, and they run the grouping past its work budget.
    fn two_voice_meeting(units: usize) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(Opts {
            two_voice_bar: Some(0.5),
            ..Opts::default()
        });
        a.set_display_rules(immediate_rules());
        let mut state = 0x0311_u64;
        let person = embedding(&mut state, None);
        for i in 0..units {
            let (s, e) = (i as i64 * 4_000, i as i64 * 4_000 + 3_000);
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, None);
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: if i + 1 == units {
                        voice(2)
                    } else {
                        embedding(&mut state, Some(&person))
                    },
                    voiced: 48_000,
                }),
            );
        }
        a
    }

    fn nobody() -> LibraryEvidence<'static> {
        LibraryEvidence {
            profiles: &[],
            negatives: &[],
        }
    }

    #[test]
    fn the_two_voice_rule_judges_only_the_final_pass() {
        // LUM-0311: live passes leave a line heard as two voices free to found, so a new
        // voice is not held back while the meeting runs; the pass at Stop applies the rule.
        let mut a = two_voice_meeting(4);
        let voices = [SOLO, SOLO, SOLO, MIXED];
        a.pass(20_000, nobody(), &[], &[], &voices, &|| false, minter())
            .expect("live pass");
        assert!(shown(&a)[3].is_some());
        assert_ne!(shown(&a)[3], shown(&a)[0]);
        a.finish(nobody(), &[], &[], &voices, &|| false, minter())
            .expect("final pass");
        assert_eq!(shown(&a)[3], None);
        assert!(shown(&a)[0].is_some());
    }

    /// One person's `2 * half` lines, 3 s each and 4 s apart, in two tight neighbourhoods: the
    /// first `half` lines around one voice, the rest around a nearby one (LUM-0320). One
    /// separation keeps the two halves apart only in some of these synthetic voices: with this
    /// seed at three or four lines a side, not at five. Each test checks that they are apart
    /// before it lets the readings join them.
    fn long_talker(opts: Opts, half: usize) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(opts);
        a.set_display_rules(immediate_rules());
        let mut state = 0x0320_u64;
        let near = embedding(&mut state, None);
        let push = embedding(&mut state, None);
        let mut far: Vec<f32> = near.iter().zip(&push).map(|(n, p)| n + 0.48 * p).collect();
        let norm = far.iter().map(|x| x * x).sum::<f32>().sqrt();
        far.iter_mut().for_each(|x| *x /= norm);
        for i in 0..2 * half {
            let (s, e) = (i as i64 * 4_000, i as i64 * 4_000 + 3_000);
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, None);
            let person = if i < half { &near } else { &far };
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: embedding(&mut state, Some(person)),
                    voiced: 48_000,
                }),
            );
        }
        a
    }

    /// `count` same-speaker readings between distinct pairs of a long talker's two halves. The
    /// pair the tests separate is left out, so no pair counts on both sides.
    fn readings_across(half: usize, count: usize) -> Vec<(usize, usize)> {
        let pairs: Vec<_> = (0..half)
            .flat_map(|i| (half..2 * half).map(move |j| (i, j)))
            .filter(|&pair| pair != (half - 1, half))
            .take(count)
            .collect();
        assert_eq!(pairs.len(), count);
        pairs
    }

    #[test]
    fn a_few_same_speaker_readings_count_only_in_the_final_pass() {
        // LUM-0320, LUM-0322: one person's six lines fall in two tight neighbourhoods, with one
        // separation between them and three same-speaker readings. A live pass asks for more
        // readings than that, so the one call keeps them apart while the meeting runs; the pass
        // at Stop lets any majority outvote it.
        let mut a = long_talker(Opts::default(), 3);
        let (separations, agreements) = ([(2, 3)], [(0, 4), (1, 5), (2, 4)]);
        a.pass(
            30_000,
            nobody(),
            &separations,
            &agreements,
            &[],
            &|| false,
            minter(),
        )
        .expect("live pass");
        let live = shown(&a);
        assert!(live[0].is_some() && live[3].is_some());
        assert_eq!(live[0], live[2]);
        assert_eq!(live[3], live[5]);
        assert_ne!(
            live[0], live[3],
            "while the meeting runs, the one call keeps them apart"
        );
        a.finish(
            nobody(),
            &separations,
            &agreements,
            &[],
            &|| false,
            minter(),
        )
        .expect("final pass");
        let saved = shown(&a);
        assert!(saved[0].is_some());
        assert!(
            saved.iter().all(|s| *s == saved[0]),
            "at Stop they are one speaker"
        );
    }

    #[test]
    fn enough_same_speaker_readings_join_a_long_talker_while_the_meeting_runs() {
        // LUM-0322: four lines on each side and one separation between them. One reading short
        // of the live minimum, the call keeps the two sides apart while the meeting runs; at the
        // minimum, the live pass already shows one speaker.
        let live = |readings: usize| {
            let mut a = long_talker(Opts::default(), 4);
            a.pass(
                40_000,
                nobody(),
                &[(3, 4)],
                &readings_across(4, readings),
                &[],
                &|| false,
                minter(),
            )
            .expect("live pass");
            shown(&a)
        };
        let short = live(row_attribution::LIVE_MIN_TURN_AGREEMENTS - 1);
        assert!(short[0].is_some() && short[4].is_some());
        assert_eq!(short[0], short[3]);
        assert_eq!(short[4], short[7]);
        assert_ne!(
            short[0], short[4],
            "one reading short, the call keeps them apart"
        );
        let enough = live(row_attribution::LIVE_MIN_TURN_AGREEMENTS);
        assert!(enough[0].is_some());
        assert!(
            enough.iter().all(|s| *s == enough[0]),
            "at the minimum the live view shows one speaker"
        );
    }

    #[test]
    fn without_a_live_minimum_same_speaker_readings_wait_for_stop() {
        let opts = Opts {
            live_min_turn_agreements: None,
            ..Opts::default()
        };
        let mut a = long_talker(opts, 4);
        let agreements = readings_across(4, row_attribution::LIVE_MIN_TURN_AGREEMENTS);
        a.pass(
            40_000,
            nobody(),
            &[(3, 4)],
            &agreements,
            &[],
            &|| false,
            minter(),
        )
        .expect("live pass");
        let live = shown(&a);
        assert!(live[0].is_some() && live[4].is_some());
        assert_ne!(live[0], live[4]);
        a.finish(nobody(), &[(3, 4)], &agreements, &[], &|| false, minter())
            .expect("final pass");
        let saved = shown(&a);
        assert!(saved[0].is_some());
        assert!(saved.iter().all(|s| *s == saved[0]));
    }

    #[test]
    fn without_turn_agreements_no_pass_counts_the_readings() {
        let opts = Opts {
            turn_agreements: false,
            ..Opts::default()
        };
        let mut a = long_talker(opts, 4);
        let agreements = readings_across(4, 15);
        a.pass(
            40_000,
            nobody(),
            &[(3, 4)],
            &agreements,
            &[],
            &|| false,
            minter(),
        )
        .expect("live pass");
        let live = shown(&a);
        assert!(live[0].is_some() && live[4].is_some());
        assert_ne!(live[0], live[4]);
        a.finish(nobody(), &[(3, 4)], &agreements, &[], &|| false, minter())
            .expect("final pass");
        let saved = shown(&a);
        assert!(saved[0].is_some() && saved[4].is_some());
        assert_ne!(saved[0], saved[4]);
    }

    /// A unit voice from components on a few of the 256 axes.
    fn voice_of(parts: &[(usize, f32)]) -> Vec<f32> {
        let mut v = vec![0.0f32; 256];
        for &(axis, x) in parts {
            v[axis] = x;
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter_mut().for_each(|x| *x /= norm);
        v
    }

    /// A voice at plain cosine 0.52 to the first person's: under the 0.55 that founding asks of
    /// two groups, over the 0.50 of the small-group join (LUM-0324).
    fn near_the_first_person() -> Vec<f32> {
        voice_of(&[(0, 0.52), (5, (1.0f32 - 0.52 * 0.52).sqrt())])
    }

    /// Two people taking turns on `lines` lines of 3 s each, then one line `lone` from
    /// `start_ms` to `end_ms` in a third voice near the first person's. With `noise`, each of the
    /// people's lines carries a little: hundreds of exactly equal scores are a shape no meeting
    /// has, and they run the grouping past its work budget.
    fn two_people_then_a_lone_line(
        lines: usize,
        start_ms: i64,
        end_ms: i64,
        noise: Option<u64>,
    ) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(Opts::default());
        a.set_display_rules(immediate_rules());
        let mut state = noise.unwrap_or(0);
        for i in 0..lines {
            let (s, e) = (i as i64 * 3_500, i as i64 * 3_500 + 3_000);
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, None);
            let person = voice_of(&[(i % 2, 1.0)]);
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: if noise.is_some() {
                        embedding(&mut state, Some(&person))
                    } else {
                        person
                    },
                    voiced: 48_000,
                }),
            );
        }
        let u = a.push_unit(start_ms, end_ms);
        a.commit_row(
            "lone",
            start_ms,
            end_ms,
            vec![(u, end_ms - start_ms)],
            end_ms,
            None,
        );
        a.observe_unit(
            u,
            Some(RowObservation {
                embedding: near_the_first_person(),
                voiced: ((end_ms - start_ms) * 16) as usize,
            }),
        );
        a
    }

    #[test]
    fn a_small_group_joins_its_person_only_in_the_final_pass() {
        // LUM-0324: founding keeps the lone 2.2 s line apart, and its group holds less than the
        // speaker floor. While the meeting runs it keeps its own group; at Stop it joins.
        let mut a = two_people_then_a_lone_line(26, 100_000, 102_200, None);
        a.pass(110_000, nobody(), &[], &[], &[], &|| false, minter())
            .expect("live pass");
        let live = shown(&a);
        assert!(live[26].is_some() && live[0].is_some());
        assert_ne!(
            live[26], live[0],
            "while the meeting runs it keeps its own group"
        );
        a.finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        let saved = shown(&a);
        assert!(saved[0].is_some());
        assert_eq!(saved[26], saved[0], "at Stop it joins the first person");
    }

    #[test]
    fn a_small_speaker_the_reader_decided_keeps_its_lines_at_stop() {
        // LUM-0324: the pass takes a reader's corrections as ordinary rows, so the join must be
        // told which groups hold one. Two people on 40 lines put the floor near 3.7 s; the third
        // voice says 2.2 s, shows as its own speaker, and then says 0.8 s more.
        let at_stop = |decide: &dyn Fn(&mut LiveRowAttributor, &str)| {
            let mut a = two_people_then_a_lone_line(40, 145_000, 147_200, None);
            let mut mint = minter();
            a.pass(150_000, nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("live pass");
            let third = shown(&a)[40]
                .clone()
                .expect("the lone line shows a speaker");
            assert_ne!(shown(&a)[0].as_deref(), Some(third.as_str()));
            decide(&mut a, &third);
            let u = a.push_unit(152_000, 152_800);
            a.commit_row("later", 152_000, 152_800, vec![(u, 800)], 152_800, None);
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: near_the_first_person(),
                    voiced: 12_800,
                }),
            );
            a.pass(160_000, nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("live pass");
            assert_eq!(shown(&a)[41].as_deref(), Some(third.as_str()));
            a.finish(nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("final pass");
            let saved = shown(&a);
            (saved[41].clone(), Some(third), saved[0].clone())
        };
        let (later, third, first) = at_stop(&|_, _| {});
        assert_eq!(
            later, first,
            "undecided, the small speaker joins the first person"
        );
        assert_ne!(later, third);
        let (later, third, _) = at_stop(&|a, id| {
            a.set_manual_ids([(id.to_string(), None)].into());
        });
        assert_eq!(later, third, "a speaker the reader named keeps its lines");
        let (later, third, _) = at_stop(&|a, id| {
            assert!(a.lock_row("lone", Some(id.to_string()), true));
        });
        assert_eq!(
            later, third,
            "so does a speaker holding a reader's correction"
        );
    }

    #[test]
    fn a_long_meetings_final_pass_reads_the_readers_marks_by_unit() {
        // LUM-0324: a meeting longer than one pass is decided in windows at Stop (LUM-0328), so
        // the marks for a reader's decisions must reach each window at its own indices.
        let lines = MAX_WINDOW_UNITS + 20;
        let lone_start = lines as i64 * 3_500 + 5_000;
        let at_stop = |rename: bool| {
            let mut a =
                two_people_then_a_lone_line(lines, lone_start, lone_start + 2_200, Some(0x0324));
            let mut mint = minter();
            a.pass(
                lone_start + 3_000,
                nobody(),
                &[],
                &[],
                &[],
                &|| false,
                &mut mint,
            )
            .expect("live pass");
            let third = shown(&a)[lines]
                .clone()
                .expect("the lone line shows a speaker");
            if rename {
                a.set_manual_ids([(third.clone(), None)].into());
            }
            let later = lone_start + 4_000;
            let u = a.push_unit(later, later + 800);
            a.commit_row(
                "later",
                later,
                later + 800,
                vec![(u, 800)],
                later + 800,
                None,
            );
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: near_the_first_person(),
                    voiced: 12_800,
                }),
            );
            a.pass(later + 8_000, nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("live pass");
            assert_eq!(shown(&a)[lines + 1].as_deref(), Some(third.as_str()));
            a.finish(nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("final pass");
            (shown(&a)[lines + 1].clone(), third)
        };
        let (later, third) = at_stop(false);
        assert_ne!(
            later.as_deref(),
            Some(third.as_str()),
            "undecided, it joins"
        );
        let (later, third) = at_stop(true);
        assert_eq!(
            later.as_deref(),
            Some(third.as_str()),
            "named, it keeps its line"
        );
    }

    /// Two people on 200 lines of 3 s (a floor of about 18 s), then four 3 s lines in a voice
    /// unlike either (LUM-0326).
    fn two_people_and_a_quiet_one(opts: Opts) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(opts);
        a.set_display_rules(immediate_rules());
        let mut state = 0x0326_u64;
        let people = [voice_of(&[(0, 1.0)]), voice_of(&[(1, 1.0)])];
        let quiet_voice = voice_of(&[(5, 1.0)]);
        for i in 0..204usize {
            let (s, e) = (i as i64 * 3_500, i as i64 * 3_500 + 3_000);
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, None);
            let person = if i < 200 {
                &people[i % 2]
            } else {
                &quiet_voice
            };
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: embedding(&mut state, Some(person)),
                    voiced: 48_000,
                }),
            );
        }
        a
    }

    #[test]
    fn only_the_final_pass_reports_a_quiet_speaker_with_a_voice_of_its_own() {
        // The attributor groups the quiet lines; at 12 s they are under the floor, and the final
        // pass reports them for the buffer to keep. A live pass reports nobody.
        let mut a = two_people_and_a_quiet_one(Opts::default());
        let mut mint = minter();
        let live = a
            .pass(720_000, nobody(), &[], &[], &[], &|| false, &mut mint)
            .expect("live pass");
        assert!(live.quiet_speakers.is_empty(), "a live pass reports nobody");
        let quiet_id = shown(&a)[200]
            .clone()
            .expect("the quiet lines show a speaker");
        assert_ne!(shown(&a)[0].as_deref(), Some(quiet_id.as_str()));
        let last = a
            .finish(nobody(), &[], &[], &[], &|| false, &mut mint)
            .expect("final pass");
        assert_eq!(last.quiet_speakers, vec![quiet_id]);

        let mut off = two_people_and_a_quiet_one(Opts {
            show_quiet_speakers: false,
            ..Opts::default()
        });
        let last = off
            .finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert!(
            last.quiet_speakers.is_empty(),
            "the option off reports nobody"
        );
    }

    /// One more 3 s line, `r204`, after the quiet ones, in `voice` (LUM-0326).
    fn a_line_after_the_quiet_ones(a: &mut LiveRowAttributor, voice: &[f32]) {
        let (s, e) = (204 * 3_500, 204 * 3_500 + 3_000);
        let u = a.push_unit(s, e);
        a.commit_row("r204", s, e, vec![(u, e - s)], e, None);
        let mut state = 0x0204_u64;
        a.observe_unit(
            u,
            Some(RowObservation {
                embedding: embedding(&mut state, Some(voice)),
                voiced: 48_000,
            }),
        );
    }

    /// That line, moved by a reader onto `R9`, a speaker of their own that holds only it.
    fn a_line_the_reader_moved(a: &mut LiveRowAttributor, voice: &[f32]) {
        a_line_after_the_quiet_ones(a, voice);
        assert!(a.lock_row("r204", Some("R9".to_string()), false));
    }

    #[test]
    fn a_speaker_the_reader_named_or_moved_a_line_onto_counts_as_shown() {
        // A renamed quiet speaker is shown anyway, so it is never reported.
        let mut a = two_people_and_a_quiet_one(Opts::default());
        let mut mint = minter();
        a.pass(720_000, nobody(), &[], &[], &[], &|| false, &mut mint)
            .expect("live pass");
        let quiet_id = shown(&a)[200].clone().expect("a speaker");
        a.set_manual_ids(HashMap::from([(quiet_id, None)]));
        let last = a
            .finish(nobody(), &[], &[], &[], &|| false, &mut mint)
            .expect("final pass");
        assert!(last.quiet_speakers.is_empty(), "renamed");

        // A speaker holding one line a reader moved onto it is shown though it holds only 3 s,
        // so a quiet voice that sounds like it is not unlike everyone shown.
        let mut a = two_people_and_a_quiet_one(Opts::default());
        a_line_the_reader_moved(&mut a, &voice_of(&[(5, 1.0)]));
        let last = a
            .finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert!(
            last.quiet_speakers.is_empty(),
            "sounds like the reader's speaker"
        );

        // The same line in a voice unlike the quiet one leaves it reported.
        let mut a = two_people_and_a_quiet_one(Opts::default());
        a_line_the_reader_moved(&mut a, &voice_of(&[(9, 1.0)]));
        let last = a
            .finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert_eq!(last.quiet_speakers.len(), 1, "unlike the reader's speaker");
        assert_ne!(last.quiet_speakers[0], "R9");
    }

    #[test]
    fn a_speaker_the_library_named_counts_as_shown() {
        // That line in the quiet voice, named from the library, is shown though it holds only
        // 3 s, so the quiet voice is not unlike everyone shown. Unnamed, the line's speaker is
        // under the floor and the quiet speaker is reported.
        for (profile, reported) in [(Some("prof-n"), 0), (None, 1)] {
            let mut a = two_people_and_a_quiet_one(Opts::default());
            a_line_after_the_quiet_ones(&mut a, &voice_of(&[(5, 1.0)]));
            let mut verdicts: Vec<RowVerdict> = (0..204)
                .map(|i| verdict(Some(if i < 200 { i % 2 } else { 2 }), None))
                .collect();
            verdicts.push(verdict(Some(3), profile));
            let outcome = a.settle(720_000, true, 0, &verdicts, minter());
            assert_eq!(outcome.quiet_speakers.len(), reported, "{profile:?}");
        }
    }

    #[test]
    fn a_final_pass_over_a_long_meeting_reads_each_units_own_counts() {
        // Counts come by unit index. A meeting longer than one pass is decided in windows at
        // Stop (LUM-0328), and each window's units must be judged by their own counts.
        let units = MAX_WINDOW_UNITS + 3;
        let last_shown = |voices: &[VoiceCounts]| {
            let mut a = two_voice_meeting(units);
            a.finish(nobody(), &[], &[], voices, &|| false, minter())
                .expect("final pass");
            shown(&a)[units - 1].clone()
        };
        let mut voices = vec![SOLO; units];
        voices[units - 1] = MIXED;
        assert_eq!(last_shown(&voices), None);
        assert!(last_shown(&vec![SOLO; units]).is_some());
    }

    #[test]
    fn a_final_pass_over_a_long_meeting_shifts_the_same_speaker_readings() {
        // LUM-0320: readings come by unit index like separations. A meeting longer than one
        // pass is decided in windows at Stop (LUM-0328), so both must move to each window's own
        // indices. The talker's six lines are the newest units.
        let units = MAX_WINDOW_UNITS + 3;
        let mut a = LiveRowAttributor::new(Opts::default());
        a.set_display_rules(immediate_rules());
        let mut state = 0x0320_u64;
        let near = embedding(&mut state, None);
        let push = embedding(&mut state, None);
        let mut far: Vec<f32> = near.iter().zip(&push).map(|(n, p)| n + 0.48 * p).collect();
        let norm = far.iter().map(|x| x * x).sum::<f32>().sqrt();
        far.iter_mut().for_each(|x| *x /= norm);
        for i in 0..units {
            let (s, e) = (i as i64 * 4_000, i as i64 * 4_000 + 3_000);
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, None);
            if i + 6 >= units {
                let person = if i + 3 >= units { &far } else { &near };
                a.observe_unit(
                    u,
                    Some(RowObservation {
                        embedding: embedding(&mut state, Some(person)),
                        voiced: 48_000,
                    }),
                );
            }
        }
        let n = units;
        let separations = [(n - 4, n - 3)];
        let agreements = [(n - 6, n - 2), (n - 5, n - 1), (n - 4, n - 2)];
        a.finish(
            nobody(),
            &separations,
            &agreements,
            &[],
            &|| false,
            minter(),
        )
        .expect("final pass");
        let saved = shown(&a);
        assert!(saved[n - 6].is_some());
        assert!(saved[n - 6..].iter().all(|s| *s == saved[n - 6]));
    }

    /// Two people taking turns of four lines, `units` lines of three seconds in all, in an
    /// attributor whose passes take `window_rows` rows at a time. `shown(i)` is the speaker
    /// line `i` already shows, as if earlier live passes had decided it.
    fn long_two_person_meeting(
        units: usize,
        window_rows: usize,
        shown: impl Fn(usize) -> Option<String>,
    ) -> LiveRowAttributor {
        long_meeting_of(units, window_rows, 2, |i| i / 4 % 2, shown)
    }

    /// A meeting of `people` voices, one line every 3.5 s, line `i` spoken by `who(i)` and
    /// already showing `shown(i)`.
    fn long_meeting_of(
        units: usize,
        window_rows: usize,
        people: usize,
        who: impl Fn(usize) -> usize,
        shown: impl Fn(usize) -> Option<String>,
    ) -> LiveRowAttributor {
        long_meeting_with(units, window_rows, people, who, shown, |_| 3_000)
    }

    /// The same, with line `i` lasting `len(i)` ms.
    fn long_meeting_with(
        units: usize,
        window_rows: usize,
        people: usize,
        who: impl Fn(usize) -> usize,
        shown: impl Fn(usize) -> Option<String>,
        len: impl Fn(usize) -> i64,
    ) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(Opts {
            window_rows,
            ..Opts::default()
        });
        a.set_display_rules(immediate_rules());
        let mut state = 0x0328_u64;
        let people: Vec<Vec<f32>> = (0..people).map(|_| embedding(&mut state, None)).collect();
        for i in 0..units {
            let (s, e) = (i as i64 * 3_500, i as i64 * 3_500 + len(i));
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, shown(i));
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: embedding(&mut state, Some(&people[who(i)])),
                    voiced: 48_000,
                }),
            );
        }
        a
    }

    #[test]
    fn the_pass_at_stop_decides_every_line_of_a_meeting_longer_than_a_window() {
        // LUM-0328: the pass at Stop used to re-cluster only the newest window, leave older
        // lines as they were, and report that it had not covered the meeting, which sent the
        // meeting to a saved pass that refused it for its size. Here no line shows a speaker
        // yet, and the meeting is three windows long.
        let units = 120;
        let mut a = long_two_person_meeting(units, 40, |_| None);
        let outcome = a
            .finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert!(a.last_pass_covered_all());
        assert_eq!(outcome.changed_rows.len(), units);
        let saved = shown(&a);
        let (first, second) = (saved[0].clone(), saved[4].clone());
        assert!(first.is_some() && second.is_some() && first != second);
        for (i, speaker) in saved.iter().enumerate() {
            let expected = if i / 4 % 2 == 0 { &first } else { &second };
            assert_eq!(speaker, expected, "line {i}");
        }
    }

    #[test]
    fn a_person_shown_as_two_speakers_is_one_after_stop() {
        // While a long meeting runs, a person who comes back after the live window has moved
        // on can be given a second speaker, and no live pass sees both halves again. The pass
        // at Stop does: the first person's lines show "S-early" for the first sixty lines and
        // "S-late" after, the second person's show "S-other" throughout.
        let units = 120;
        let split = |i: usize| {
            Some(
                match (i / 4 % 2, i < 60) {
                    (0, true) => "S-early",
                    (0, false) => "S-late",
                    _ => "S-other",
                }
                .to_string(),
            )
        };
        let mut a = long_two_person_meeting(units, 40, split);
        let outcome = a
            .finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        let saved = shown(&a);
        let one = saved[0].clone().expect("the first person's speaker");
        assert!(one == "S-early" || one == "S-late");
        for (i, speaker) in saved.iter().enumerate() {
            let expected = if i / 4 % 2 == 0 {
                one.as_str()
            } else {
                "S-other"
            };
            assert_eq!(speaker.as_deref(), Some(expected), "line {i}");
        }
        // The buffer is told one speaker absorbed the other, so it moves the speaker's lines,
        // its name and its voice in one step.
        let gone = if one == "S-early" {
            "S-late"
        } else {
            "S-early"
        };
        assert_eq!(outcome.absorbed, vec![(gone.to_string(), one.clone())]);
        assert!(outcome.minted.is_empty());
    }

    #[test]
    fn two_people_shown_as_two_speakers_stay_two_after_stop() {
        // The other way round: two different people the live passes kept apart, never heard in
        // the same window, are not joined at Stop.
        let units = 120;
        let mut a = LiveRowAttributor::new(Opts {
            window_rows: 40,
            ..Opts::default()
        });
        a.set_display_rules(immediate_rules());
        let mut state = 0x0328_u64;
        let people = [
            embedding(&mut state, None),
            embedding(&mut state, None),
            embedding(&mut state, None),
        ];
        // The first person talks for forty lines, the second for the next forty, the third
        // for the last forty.
        for i in 0..units {
            let (s, e) = (i as i64 * 3_500, i as i64 * 3_500 + 3_000);
            let u = a.push_unit(s, e);
            let id = ["S1", "S2", "S3"][i / 40].to_string();
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, Some(id));
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: embedding(&mut state, Some(&people[i / 40])),
                    voiced: 48_000,
                }),
            );
        }
        let outcome = a
            .finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert!(outcome.absorbed.is_empty());
        assert!(outcome.changed_rows.is_empty());
        for (i, speaker) in shown(&a).iter().enumerate() {
            assert_eq!(
                speaker.as_deref(),
                Some(["S1", "S2", "S3"][i / 40]),
                "line {i}"
            );
        }
    }

    #[test]
    fn the_pass_at_stop_decides_a_meeting_too_long_for_one_pass() {
        // 760 lines at the shipped window: more than one pass admits, so the pass at Stop
        // decides them in two windows. Before LUM-0328 it re-clustered the newest 700 and left
        // the first sixty lines as they were.
        let units = 760;
        assert!(row_attribution::admit_attribution(units, nobody()).is_err());
        let mut a = long_two_person_meeting(units, MAX_WINDOW_UNITS, |_| None);
        a.finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert!(a.last_pass_covered_all());
        let saved = shown(&a);
        let (first, second) = (saved[0].clone(), saved[4].clone());
        assert!(first.is_some() && second.is_some() && first != second);
        for (i, speaker) in saved.iter().enumerate() {
            let expected = if i / 4 % 2 == 0 { &first } else { &second };
            assert_eq!(speaker, expected, "line {i}");
        }
    }

    /// The first person's lines show "S-early" before line `from` and "S-late" after it; the
    /// second person's show "S-other" throughout.
    fn shown_as_two(from: usize) -> impl Fn(usize) -> Option<String> {
        move |i| {
            Some(
                match (i / 4 % 2, i < from) {
                    (0, true) => "S-early",
                    (0, false) => "S-late",
                    _ => "S-other",
                }
                .to_string(),
            )
        }
    }

    /// The reader renamed `id` when it had `lines`: the app fixes those lines under the name,
    /// and they say whose voice the name is (`sync_corrections`). The caller still has to tell
    /// the attributor which speakers are named.
    fn renamed(a: &mut LiveRowAttributor, id: &str, lines: impl IntoIterator<Item = usize>) {
        for i in lines {
            assert!(a.lock_row(&format!("r{i}"), Some(id.to_string()), true));
        }
    }

    fn named(a: &mut LiveRowAttributor, ids: &[&str]) {
        a.set_manual_ids(ids.iter().map(|id| ((*id).to_string(), None)).collect());
    }

    fn stop(a: &mut LiveRowAttributor) -> PassOutcome {
        a.finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass")
    }

    #[test]
    fn a_speaker_the_reader_named_stays_when_stop_joins_a_person_shown_as_two() {
        // "S-early" holds two thirds of the first person's lines, and the reader renamed
        // "S-late" when it had its first four lines. At Stop the two are one person. By line
        // time alone "S-early" would take the group, and the named speaker's later lines with
        // it; the speaker the reader named stays.
        let mut a = long_two_person_meeting(120, 40, shown_as_two(80));
        renamed(&mut a, "S-late", 80..84);
        named(&mut a, &["S-late"]);
        let outcome = stop(&mut a);
        for (i, speaker) in shown(&a).iter().enumerate() {
            let expected = if i / 4 % 2 == 0 { "S-late" } else { "S-other" };
            assert_eq!(speaker.as_deref(), Some(expected), "line {i}");
        }
        assert_eq!(
            outcome.absorbed,
            vec![("S-early".to_string(), "S-late".to_string())]
        );

        // Unnamed, the speaker holding more of the lines stays. Line 112 is the first person's.
        let mut a = long_two_person_meeting(120, 40, shown_as_two(80));
        stop(&mut a);
        assert_eq!(shown(&a)[112].as_deref(), Some("S-early"));

        // Named with no line fixed under the name (the reader linked a voice to the speaker,
        // say): nothing says which lines the reader meant, so line time decides.
        let mut a = long_two_person_meeting(120, 40, shown_as_two(80));
        named(&mut a, &["S-late"]);
        stop(&mut a);
        assert_eq!(shown(&a)[112].as_deref(), Some("S-early"));

        // Both renamed: neither name outranks the other. Each keeps the lines the reader
        // fixed, and line time decides the rest.
        let mut a = long_two_person_meeting(120, 40, shown_as_two(80));
        renamed(&mut a, "S-early", 0..4);
        renamed(&mut a, "S-late", 80..84);
        named(&mut a, &["S-late", "S-early"]);
        stop(&mut a);
        let saved = shown(&a);
        assert_eq!(saved[0].as_deref(), Some("S-early"));
        assert_eq!(saved[80].as_deref(), Some("S-late"));
        assert_eq!(saved[112].as_deref(), Some("S-early"));
    }

    #[test]
    fn a_speaker_the_reader_renamed_keeps_its_later_lines_at_stop() {
        // A rename fixes the lines the speaker has at that moment, and no pass moves those.
        // The speaker's later lines are ordinary lines. At Stop they stay under the name too,
        // however many lines the name had when the reader gave it.
        for fixed in [1usize, 4, 8, 20] {
            let mut a = long_two_person_meeting(120, 40, shown_as_two(80));
            renamed(
                &mut a,
                "S-late",
                (80..120).filter(|i| i / 4 % 2 == 0).take(fixed),
            );
            named(&mut a, &["S-late"]);
            stop(&mut a);
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = if i / 4 % 2 == 0 { "S-late" } else { "S-other" };
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected),
                    "line {i}, {fixed} fixed"
                );
            }
        }
    }

    #[test]
    fn a_stray_line_under_the_named_speaker_does_not_cost_it_its_group() {
        // The same halves, and some lines of the other person also show "S-late" (the live
        // view got them wrong). `own` of the first person's lines were under the name when the
        // reader gave it. When the stray lines came later (not fixed), the fixed lines all sit
        // in the first person's group: the name keeps that group and the strays go with the
        // other person's. When a stray line was already there at the rename it is fixed too,
        // and what counts is where most of the fixed time sits. Four fifths is most: four
        // lines of five and five of six are, three of four and nineteen of twenty-four are
        // not, and then line time decides as if nobody were named.
        for (own, strays, strays_fixed, keeps) in [
            (4usize, 1usize, false, true),
            (4, 2, false, true),
            (4, 4, false, true),
            (20, 2, false, true),
            (5, 1, true, true),
            (4, 1, true, true),
            (3, 1, true, false),
            (19, 5, true, false),
        ] {
            let case = format!("{own} fixed, {strays} stray, strays fixed {strays_fixed}");
            let halves = shown_as_two(80);
            // The other person's first `strays` lines from line 100 on.
            let stray: Vec<usize> = (100..120).filter(|i| i / 4 % 2 == 1).take(strays).collect();
            let under_name = stray.clone();
            let mut a = long_two_person_meeting(120, 40, move |i| {
                if under_name.contains(&i) {
                    Some("S-late".to_string())
                } else {
                    halves(i)
                }
            });
            renamed(
                &mut a,
                "S-late",
                (80..120).filter(|i| i / 4 % 2 == 0).take(own),
            );
            if strays_fixed {
                renamed(&mut a, "S-late", stray.iter().copied());
            }
            named(&mut a, &["S-late"]);
            stop(&mut a);
            let saved = shown(&a);
            for (i, speaker) in saved.iter().enumerate() {
                let reader_fixed = strays_fixed && stray.contains(&i)
                    || i / 4 % 2 == 0
                        && (80..120)
                            .filter(|i| i / 4 % 2 == 0)
                            .take(own)
                            .any(|f| f == i);
                let expected = match (i / 4 % 2 == 0, reader_fixed, keeps) {
                    (_, true, _) | (true, _, true) => "S-late",
                    (true, _, false) => "S-early",
                    (false, ..) => "S-other",
                };
                assert_eq!(speaker.as_deref(), Some(expected), "line {i}, {case}");
            }
        }
    }

    #[test]
    fn the_named_speakers_group_is_judged_by_line_time_not_by_lines() {
        // The reader renamed "S-late" when it had one line of the first person's (3 s) and two
        // short stray lines of the other person's (0.3 s each). By time most of what the reader
        // fixed is the first person's, so the name keeps that person's group.
        let halves = shown_as_two(80);
        let mut a = long_meeting_with(
            120,
            40,
            2,
            |i| i / 4 % 2,
            move |i| {
                if i == 100 || i == 101 {
                    Some("S-late".to_string())
                } else {
                    halves(i)
                }
            },
            |i| if i == 100 || i == 101 { 300 } else { 3_000 },
        );
        renamed(&mut a, "S-late", [80, 100, 101]);
        named(&mut a, &["S-late"]);
        stop(&mut a);
        assert_eq!(shown(&a)[0].as_deref(), Some("S-late"));
        assert_eq!(shown(&a)[112].as_deref(), Some("S-late"));
    }

    #[test]
    fn a_fixed_line_stop_hears_as_somebody_elses_does_not_move_the_name() {
        // Alice says the even turns and shows "S-alice", Bob the odd turns and shows "S-bob",
        // which the reader named. The only line fixed under "S-bob" is one of Alice's (a merge
        // of a wrong fragment, or a rename made at the speaker's first line, which the live
        // view had given to the wrong person). The name already keeps Bob's group, which holds
        // far more of the lines showing it, so nothing is weighted: Alice's lines stay Alice's
        // and Bob's stay Bob's. The fixed line stays where the reader put it.
        let label = |i: usize| Some(if i / 4 % 2 == 1 { "S-bob" } else { "S-alice" }.to_string());
        for (window, fixed) in [
            (700usize, vec![40usize]),
            (40, vec![40]),
            (700, vec![40, 41]),
            (700, vec![40, 41, 42, 43]),
            // One of Bob's own lines and four of Alice's: Bob's group holds a fixed line.
            (700, vec![4, 40, 41, 42, 43]),
        ] {
            let mut a = long_two_person_meeting(120, window, label);
            renamed(&mut a, "S-bob", fixed.iter().copied());
            named(&mut a, &["S-bob"]);
            let outcome = stop(&mut a);
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = if i / 4 % 2 == 1 || fixed.contains(&i) {
                    "S-bob"
                } else {
                    "S-alice"
                };
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected),
                    "line {i}, window {window}, fixed {fixed:?}"
                );
            }
            assert!(outcome.absorbed.is_empty() && outcome.minted.is_empty());
        }
    }

    #[test]
    fn a_rename_made_over_stray_lines_does_not_take_the_other_persons_speech() {
        // Bob says four lines. When the reader renamed "S-bob" it already showed on sixteen
        // or twenty of Alice's lines too, so those are fixed with Bob's own. Most of what was
        // fixed is Alice's, but the name keeps Bob's group, which holds fixed lines of its own:
        // Alice's other lines stay Alice's.
        for strays in [16usize, 20] {
            let mut a = bob_and_alice(|i| (20..20 + strays).contains(&i));
            renamed(&mut a, "S-bob", (4..8).chain(20..20 + strays));
            named(&mut a, &["S-bob"]);
            let outcome = stop(&mut a);
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = if (4..8).contains(&i) || (20..20 + strays).contains(&i) {
                    "S-bob"
                } else {
                    "S-alice"
                };
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected),
                    "line {i}, {strays} stray"
                );
            }
            assert!(outcome.absorbed.is_empty() && outcome.minted.is_empty());
        }
    }

    #[test]
    fn a_small_group_the_name_would_win_anyway_does_not_cost_it_its_person() {
        // One person shown as "S-early" then "S-late", renamed on its first four lines, and a
        // third person whose four late lines also show "S-late". By line time the name would
        // win that third person's small group and lose its own. That group holds none of the
        // fixed lines and far less of the name than its own person's group, so it is not
        // "something better": the name keeps its person, and the third person gets a speaker
        // of their own.
        let third = |i: usize| (116..120).contains(&i);
        let halves = shown_as_two(80);
        let mut a = long_meeting_of(
            120,
            40,
            3,
            |i| if third(i) { 2 } else { i / 4 % 2 },
            |i| {
                if third(i) {
                    Some("S-late".to_string())
                } else {
                    halves(i)
                }
            },
        );
        renamed(&mut a, "S-late", 80..84);
        named(&mut a, &["S-late"]);
        let outcome = stop(&mut a);
        let saved = shown(&a);
        assert_eq!(outcome.minted.len(), 1);
        for (i, speaker) in saved.iter().enumerate() {
            let expected = match (third(i), i / 4 % 2) {
                (true, _) => outcome.minted[0].as_str(),
                (false, 0) => "S-late",
                _ => "S-other",
            };
            assert_eq!(speaker.as_deref(), Some(expected), "line {i}");
        }
    }

    #[test]
    fn fixed_lines_that_are_somebody_elses_do_not_outweigh_a_quiet_named_speaker() {
        // Alice says every line but Bob's and shows "S-alice". Bob's few lines came after the
        // rename, show "S-bob" and are not fixed. The lines fixed under "S-bob" are Alice's (a
        // rename made when the speaker held only those). However little Bob says beside them,
        // in lines or in time, the name keeps Bob's group and Alice's speech stays hers.
        for (bobs, bob_ms, strays) in [
            (1usize, 3_000i64, 1usize),
            (1, 3_000, 2),
            (3, 3_000, 4),
            (4, 3_000, 4),
            (4, 1_000, 2),
            (2, 1_000, 1),
        ] {
            let is_bob = |i: usize| (8..8 + bobs).contains(&i);
            let is_stray = |i: usize| (40..40 + strays).contains(&i);
            let mut a = long_meeting_with(
                120,
                700,
                2,
                |i| usize::from(is_bob(i)),
                |i| {
                    let label = if is_bob(i) || is_stray(i) {
                        "S-bob"
                    } else {
                        "S-alice"
                    };
                    Some(label.to_string())
                },
                |i| if is_bob(i) { bob_ms } else { 3_000 },
            );
            renamed(&mut a, "S-bob", 40..40 + strays);
            named(&mut a, &["S-bob"]);
            let outcome = stop(&mut a);
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = if is_bob(i) || is_stray(i) {
                    "S-bob"
                } else {
                    "S-alice"
                };
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected),
                    "line {i}: {bobs} of Bob's at {bob_ms} ms, {strays} fixed"
                );
            }
            assert!(outcome.absorbed.is_empty() && outcome.minted.is_empty());
        }
    }

    #[test]
    fn another_group_is_better_for_a_name_only_by_more_line_time_than_its_home_shows_unfixed() {
        // One person shown as "S-early" then "S-late", renamed on the first four lines that
        // showed it; four more of their lines show the name afterwards (12 s, not fixed). A
        // third person's last lines also show "S-late", and by line time the mapping would
        // hand the name to that small group and its person to "S-early". The small group is
        // something better for the name only when it shows more of it, in time, than the
        // name's own group does outside the fixed lines. Sixteen short lines (4.8 s) are not,
        // and neither is an exact tie (four lines, 12 s): the name keeps its person, and the
        // third person gets a speaker of their own.
        for (thirds, third_ms) in [(16usize, 300i64), (4, 3_000)] {
            let third = |i: usize| (92..92 + thirds).contains(&i);
            let halves = shown_as_two(80);
            let mut a = long_meeting_with(
                92 + thirds,
                40,
                3,
                |i| if third(i) { 2 } else { i / 4 % 2 },
                |i| {
                    if third(i) {
                        Some("S-late".to_string())
                    } else {
                        halves(i)
                    }
                },
                |i| if third(i) { third_ms } else { 3_000 },
            );
            renamed(&mut a, "S-late", 80..84);
            named(&mut a, &["S-late"]);
            let outcome = stop(&mut a);
            let saved = shown(&a);
            assert_eq!(outcome.minted.len(), 1, "{thirds} lines of {third_ms} ms");
            for (i, speaker) in saved.iter().enumerate() {
                let expected = match (third(i), i / 4 % 2) {
                    (true, _) => outcome.minted[0].as_str(),
                    (false, 0) => "S-late",
                    _ => "S-other",
                };
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected),
                    "line {i}: {thirds} lines of {third_ms} ms"
                );
            }
        }
    }

    #[test]
    fn a_group_holding_lines_the_reader_fixed_is_something_better_however_little_it_shows() {
        // Bob says four lines. The rename of "S-bob" fixed those and seventeen of Alice's that
        // showed it then, and six more of Alice's lines came to show it afterwards. Most of
        // what was fixed is Alice's, and outside the fixed lines her group shows more of the
        // name than Bob's group shows at all. Bob's group still holds lines the reader fixed,
        // so the name is left where the mapping puts it, with Bob: Alice's speech stays hers.
        let fixed_strays = 20..37;
        let later_strays = 44..50;
        let mut a = bob_and_alice(|i| fixed_strays.contains(&i) || later_strays.contains(&i));
        renamed(&mut a, "S-bob", (4..8).chain(fixed_strays.clone()));
        named(&mut a, &["S-bob"]);
        let outcome = stop(&mut a);
        for (i, speaker) in shown(&a).iter().enumerate() {
            let expected = if (4..8).contains(&i) || fixed_strays.contains(&i) {
                "S-bob"
            } else {
                "S-alice"
            };
            assert_eq!(speaker.as_deref(), Some(expected), "line {i}");
        }
        assert!(outcome.absorbed.is_empty() && outcome.minted.is_empty());
    }

    /// People 0 and 1 talk, then people 2 and 3 for longer than a window, then 0 and 1 again.
    fn away_and_back(i: usize) -> usize {
        match i {
            0..=39 | 120.. => i / 4 % 2,
            _ => 2 + i / 4 % 2,
        }
    }

    #[test]
    fn a_named_speaker_heard_in_two_stretches_is_one_speaker_at_stop() {
        // Every line already shows its own speaker. Person 0's two stretches are one speaker
        // at Stop whether nobody named them, the reader named them, or the reader confirmed
        // one line in each stretch: a name on a speaker is one decision however often the
        // speaker was heard, so it must not split them where an unnamed speaker is joined.
        let who = away_and_back;
        for case in ["unnamed", "named", "confirmed"] {
            let mut a = long_meeting_of(160, 40, 4, who, |i| Some(format!("S-{}", who(i))));
            match case {
                "named" => named(&mut a, &["S-0"]),
                "confirmed" => renamed(&mut a, "S-0", [0, 120]),
                _ => {}
            }
            let outcome = stop(&mut a);
            assert!(outcome.minted.is_empty(), "{case}");
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = format!("S-{}", who(i));
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected.as_str()),
                    "line {i}, {case}"
                );
            }
        }
    }

    #[test]
    fn one_line_under_another_name_does_not_split_a_named_speaker() {
        // The same meeting with two speakers named, and one line of person 0 showing the other
        // name, as the live view often has it. Person 0's stretch is still under their own
        // name, which holds nearly all of it, so the two stretches are joined and the stray
        // line comes back to them.
        let who = away_and_back;
        for stray in [0usize, 120] {
            let mut a = long_meeting_of(160, 40, 4, who, |i| {
                Some(if i == stray {
                    "S-1".to_string()
                } else {
                    format!("S-{}", who(i))
                })
            });
            named(&mut a, &["S-0", "S-1"]);
            let outcome = stop(&mut a);
            assert!(outcome.minted.is_empty(), "stray line {stray}");
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = format!("S-{}", who(i));
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected.as_str()),
                    "line {i}, stray line {stray}"
                );
            }
        }

        // The reader moved one line of person 0's second stretch to "S-1". That line stays
        // where the reader put it, and the rest of the stretch is still person 0's.
        let mut a = long_meeting_of(160, 40, 4, who, |i| Some(format!("S-{}", who(i))));
        named(&mut a, &["S-0"]);
        assert!(a.lock_row("r120", Some("S-1".to_string()), false));
        let outcome = stop(&mut a);
        assert!(outcome.minted.is_empty());
        for (i, speaker) in shown(&a).iter().enumerate() {
            let expected = if i == 120 {
                "S-1".to_string()
            } else {
                format!("S-{}", who(i))
            };
            assert_eq!(speaker.as_deref(), Some(expected.as_str()), "line {i}");
        }
    }

    #[test]
    fn two_speakers_the_reader_named_differently_are_not_joined_across_a_long_meeting() {
        // The same meeting, but person 0 shows "S-0" in the first stretch and "S-0b" in the
        // second. Unnamed, Stop makes them one speaker. When the reader has named both, they
        // are two decisions of the reader's, and Stop leaves them as the reader has them.
        let who = away_and_back;
        let own = |i: usize| match (who(i), i >= 120) {
            (0, true) => "S-0b".to_string(),
            (person, _) => format!("S-{person}"),
        };
        let mut a = long_meeting_of(160, 40, 4, who, |i| Some(own(i)));
        let outcome = stop(&mut a);
        assert_eq!(outcome.absorbed.len(), 1);
        assert_eq!(shown(&a)[0], shown(&a)[120]);

        let mut a = long_meeting_of(160, 40, 4, who, |i| Some(own(i)));
        named(&mut a, &["S-0", "S-0b"]);
        let outcome = stop(&mut a);
        assert!(outcome.absorbed.is_empty() && outcome.minted.is_empty());
        for (i, speaker) in shown(&a).iter().enumerate() {
            assert_eq!(speaker.as_deref(), Some(own(i).as_str()), "line {i}");
        }
    }

    /// A short meeting, one pass: Bob says lines 4 to 7 and Alice the other 56. Line `i` shows
    /// "S-bob" when it is Bob's or `under_bob(i)`, and "S-alice" otherwise.
    fn bob_and_alice(under_bob: impl Fn(usize) -> bool) -> LiveRowAttributor {
        let bob = |i: usize| (4..8).contains(&i);
        long_meeting_of(
            60,
            700,
            2,
            |i| usize::from(bob(i)),
            |i| {
                Some(
                    if bob(i) || under_bob(i) {
                        "S-bob"
                    } else {
                        "S-alice"
                    }
                    .to_string(),
                )
            },
        )
    }

    #[test]
    fn stray_lines_under_a_named_speaker_do_not_take_another_persons_speech() {
        // The reader named "S-bob". Some of Alice's lines also show "S-bob" (the live view got
        // them wrong): six, then sixteen, then twenty, which is more than Bob ever said. However
        // many they are, they are not lines the reader fixed under the name, so they weigh as
        // any others and Alice's lines stay Alice's. That holds whether Bob's own lines were
        // fixed by a rename or the name came with no line fixed.
        for strays in [6usize, 16, 20] {
            for fixed in [false, true] {
                let mut a = bob_and_alice(|i| (20..20 + strays).contains(&i));
                if fixed {
                    renamed(&mut a, "S-bob", 4..8);
                }
                named(&mut a, &["S-bob"]);
                let outcome = stop(&mut a);
                for (i, speaker) in shown(&a).iter().enumerate() {
                    let expected = if (4..8).contains(&i) {
                        "S-bob"
                    } else {
                        "S-alice"
                    };
                    assert_eq!(
                        speaker.as_deref(),
                        Some(expected),
                        "line {i}, {strays} stray, fixed {fixed}"
                    );
                }
                assert!(outcome.absorbed.is_empty() && outcome.minted.is_empty());
            }
        }
    }

    #[test]
    fn lines_the_reader_moved_to_a_name_do_not_carry_the_rest_of_that_voice() {
        // The reader moved sixteen of Alice's lines to "S-bob" one by one (a split: such lines
        // do not say whose voice the name is), and one more of her lines shows "S-bob". The
        // moved lines stay where the reader put them; Alice's other lines stay Alice's, and
        // Bob keeps his own.
        let mut a = bob_and_alice(|i| i == 36);
        for i in 20..36 {
            assert!(a.lock_row(&format!("r{i}"), Some("S-bob".to_string()), false));
        }
        named(&mut a, &["S-bob"]);
        let outcome = stop(&mut a);
        for (i, speaker) in shown(&a).iter().enumerate() {
            let expected = if (4..8).contains(&i) || (20..36).contains(&i) {
                "S-bob"
            } else {
                "S-alice"
            };
            assert_eq!(speaker.as_deref(), Some(expected), "line {i}");
        }
        assert!(outcome.minted.is_empty());

        // The same when the name has no lines of its own: the reader made a speaker "S-carol"
        // by moving sixteen of Alice's lines to it, and one more of her lines shows it. Lines
        // moved one by one are not lines a rename fixed, so "S-carol" has no group to keep and
        // Alice's other lines stay Alice's.
        let bob = |i: usize| (4..8).contains(&i);
        let mut a = long_meeting_of(
            60,
            700,
            2,
            |i| usize::from(bob(i)),
            |i| {
                Some(
                    match i {
                        _ if bob(i) => "S-bob",
                        36 => "S-carol",
                        _ => "S-alice",
                    }
                    .to_string(),
                )
            },
        );
        for i in 20..36 {
            assert!(a.lock_row(&format!("r{i}"), Some("S-carol".to_string()), false));
        }
        named(&mut a, &["S-carol"]);
        stop(&mut a);
        for (i, speaker) in shown(&a).iter().enumerate() {
            let expected = match i {
                _ if bob(i) => "S-bob",
                20..=35 => "S-carol",
                _ => "S-alice",
            };
            assert_eq!(speaker.as_deref(), Some(expected), "line {i}");
        }
    }

    #[test]
    fn a_renamed_speaker_takes_its_person_back_from_a_second_speaker() {
        // Turns of four lines. The reader renamed "S-bob" on Bob's first turn; Bob's later
        // lines came back as "S-bob2", and two to six of Alice's turns show "S-bob". The lines
        // the reader fixed are Bob's, so the name is Bob's: at Stop all of Bob's lines show it,
        // "S-bob2" is gone, and Alice's lines are Alice's, however many showed the name.
        for stray_turns in [2usize, 4, 6] {
            let stray = move |i: usize| (40..40 + 8 * stray_turns).contains(&i) && i / 4 % 2 == 0;
            let mut a = long_two_person_meeting(120, 700, move |i| {
                Some(
                    match (i / 4 % 2, i < 8) {
                        (1, true) => "S-bob",
                        (1, false) => "S-bob2",
                        _ if stray(i) => "S-bob",
                        _ => "S-alice",
                    }
                    .to_string(),
                )
            });
            renamed(&mut a, "S-bob", 4..8);
            named(&mut a, &["S-bob"]);
            let outcome = stop(&mut a);
            for (i, speaker) in shown(&a).iter().enumerate() {
                let expected = if i / 4 % 2 == 1 { "S-bob" } else { "S-alice" };
                assert_eq!(
                    speaker.as_deref(),
                    Some(expected),
                    "line {i}, {stray_turns} stray turns"
                );
            }
            assert_eq!(
                outcome.absorbed,
                vec![("S-bob2".to_string(), "S-bob".to_string())]
            );
        }
    }

    #[test]
    fn a_live_pass_gives_a_named_speaker_no_extra_weight() {
        // The halves of one person again, "S-late" renamed by the reader. Only the pass at
        // Stop lets the named speaker keep the group; while the meeting runs the mapping goes
        // by line time, as it always has, and the lines the reader fixed stay. A line on
        // screen changes speaker once enough passes in a row agree.
        let mut a = long_two_person_meeting(120, 40, shown_as_two(80));
        renamed(&mut a, "S-late", 80..84);
        named(&mut a, &["S-late"]);
        let mut mint = minter();
        for _ in 0..4 {
            a.pass(i64::MAX / 8, nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("live pass");
        }
        let live = shown(&a);
        assert_eq!(live[80].as_deref(), Some("S-late"));
        assert_eq!(live[112].as_deref(), Some("S-early"));
    }

    #[test]
    fn a_unit_two_rows_share_keeps_the_decision_that_names_a_speaker() {
        // Three units. The first row covers units 0 and 1 and the reader marked it as nobody;
        // the second covers units 1 and 2 and shows a speaker the reader named; the third
        // covers unit 2 and shows another named speaker.
        let mut a = LiveRowAttributor::new(Opts::default());
        let units: Vec<usize> = (0..3)
            .map(|i| a.push_unit(i * 3_000, i * 3_000 + 3_000))
            .collect();
        a.commit_row(
            "first",
            0,
            6_000,
            vec![(units[0], 3_000), (units[1], 3_000)],
            6_000,
            None,
        );
        a.commit_row(
            "second",
            3_000,
            9_000,
            vec![(units[1], 3_000), (units[2], 3_000)],
            9_000,
            Some("S-a".to_string()),
        );
        a.commit_row(
            "third",
            6_000,
            9_000,
            vec![(units[2], 3_000)],
            9_000,
            Some("S-b".to_string()),
        );
        assert!(a.lock_row("first", None, false));
        named(&mut a, &["S-a", "S-b"]);
        assert_eq!(
            a.reader_decisions(),
            vec![
                Some(String::new()),
                Some("S-a".to_string()),
                Some("S-a".to_string())
            ]
        );
        // Unnamed speakers and uncorrected rows are under no decision.
        named(&mut a, &[]);
        assert!(a.unlock_row("first", None));
        assert_eq!(a.reader_decisions(), vec![None, None, None]);
    }

    /// LUM-0330. Who speaks line `i` of [`a_person_back_after_the_window_moved_on`].
    fn back_after_a_silence(i: usize) -> usize {
        match i {
            0..=39 => i / 4 % 2,
            40..=119 => 1 + i / 4 % 2,
            _ => 0,
        }
    }

    /// LUM-0330. 130 lines of 3 s: the first forty are the first and second person by turns,
    /// the next eighty the second and third, and in the last ten the first person is back.
    /// Every line shows its own person's speaker ("S-0", "S-1", "S-2") except the ten of the
    /// return, which show `back(i)`. A live window of 40 lines lost the first person long ago.
    fn a_person_back_after_the_window_moved_on(
        earlier_lines: usize,
        back: impl Fn(usize) -> Option<String>,
    ) -> LiveRowAttributor {
        let mut a = long_meeting_of(130, 700, 3, back_after_a_silence, |i| {
            if i >= 120 {
                back(i)
            } else {
                Some(format!("S-{}", back_after_a_silence(i)))
            }
        });
        a.opts.earlier_lines = earlier_lines;
        a.set_window_cap(40);
        a
    }

    fn live_pass(a: &mut LiveRowAttributor, mint: impl FnMut() -> String) -> PassOutcome {
        a.pass(460_000, nobody(), &[], &[], &[], &|| false, mint)
            .expect("live pass")
    }

    #[test]
    fn a_person_back_after_a_long_silence_is_grouped_with_their_own_earlier_lines() {
        // LUM-0330. The remembered voice missed when the first person came back, so two lines
        // of the return already show a second speaker and the other eight show nobody yet.
        let back = |i: usize| (i < 122).then(|| "S-again".to_string());
        // Without their earlier lines no pass sees both halves: the second speaker stays, and
        // the rest of the return comes up under it.
        let mut today = a_person_back_after_the_window_moved_on(0, back);
        let outcome = live_pass(&mut today, minter());
        assert!(outcome.absorbed.is_empty());
        assert_eq!(shown(&today)[129].as_deref(), Some("S-again"));

        // With them, the pass groups the return with what the person said before: the second
        // speaker is folded into the first, the rest of the return comes up under the first,
        // and nobody new is made.
        let mut a = a_person_back_after_the_window_moved_on(row_attribution::EARLIER_LINES, back);
        let before = shown(&a);
        let outcome = live_pass(&mut a, minter());
        assert_eq!(
            outcome.absorbed,
            vec![("S-again".to_string(), "S-0".to_string())]
        );
        assert!(outcome.minted.is_empty());
        let after = shown(&a);
        assert_eq!(after[129].as_deref(), Some("S-0"));
        // The pass is no larger than the window, and the earlier lines keep what they show.
        assert_eq!(a.last_pass_units(), 40);
        assert_eq!(a.last_window_first, 90 + 40 / EARLIER_SHARE);
        assert_eq!(after[..a.last_window_first], before[..a.last_window_first]);
        // The other two people keep their speakers.
        assert_eq!(after[112].as_deref(), Some("S-1"));
        assert_eq!(after[116].as_deref(), Some("S-2"));
    }

    #[test]
    fn the_earlier_lines_go_first_to_the_speakers_the_window_has_lost() {
        // LUM-0330. Before a window that starts at line 103 the second person holds most line
        // time, then the third, then the first, who is the only one the window shows nothing
        // of. Thirteen units cannot hold six lines of each.
        let a = a_person_back_after_the_window_moved_on(6, |_| None);
        let speaker_of = |unit: usize| back_after_a_silence(unit);
        let count = |units: &[usize], who: usize| {
            units
                .iter()
                .filter(|&&unit| speaker_of(unit) == who)
                .count()
        };
        let taken = a.earlier_units(103, 13);
        assert_eq!(taken.len(), 13);
        assert!(taken.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(taken.iter().all(|&unit| unit < 103));
        // Dealt one to each in turn, the lost speaker first: five, four and four.
        assert_eq!(
            [count(&taken, 0), count(&taken, 1), count(&taken, 2)],
            [5, 4, 4]
        );
        // With room for only two, the lost speaker and the one the window shows less of: from
        // line 103 on the second person has eight lines and the third nine.
        let two = a.earlier_units(103, 2);
        assert_eq!([count(&two, 0), count(&two, 1), count(&two, 2)], [1, 1, 0]);
        // No more than six of anybody, however much room there is.
        let all = a.earlier_units(103, 100);
        assert_eq!([count(&all, 0), count(&all, 1), count(&all, 2)], [6, 6, 6]);
        // None when the setting is off.
        assert!(a_person_back_after_the_window_moved_on(0, |_| None)
            .earlier_units(103, 13)
            .is_empty());
    }

    #[test]
    fn the_lines_a_speaker_was_heard_longest_on_stand_in_first() {
        let mut a = a_person_back_after_the_window_moved_on(2, |_| None);
        // Two of the first person's lines were heard for longer than the rest.
        for unit in [9, 33] {
            let heard = a.units[unit].observation.as_mut().expect("heard");
            heard.voiced = 96_000;
        }
        let taken = a.earlier_units(103, 100);
        let first_persons: Vec<usize> = taken
            .into_iter()
            .filter(|&unit| back_after_a_silence(unit) == 0)
            .collect();
        assert_eq!(first_persons, vec![9, 33]);
    }

    #[test]
    fn a_speaker_who_held_little_before_the_window_has_no_lines_taken() {
        // Three lines of 3 s are under the ten seconds a speaker must hold: as likely a
        // fragment as a person. Four lines are over it.
        let fragment = |lines: usize| {
            let mut a = long_meeting_of(
                130,
                700,
                2,
                |i| usize::from(i >= lines),
                |i| Some(if i < lines { "S-few" } else { "S-many" }.to_string()),
            );
            a.set_window_cap(40);
            a.earlier_units(103, 100)
        };
        assert!(fragment(3).iter().all(|&unit| unit >= 3));
        assert_eq!(fragment(4).iter().filter(|&&unit| unit < 4).count(), 4);
        // Exactly ten seconds is enough: four lines of 2.5 s.
        let mut exactly = long_meeting_with(
            130,
            700,
            2,
            |i| usize::from(i >= 4),
            |i| Some(if i < 4 { "S-few" } else { "S-many" }.to_string()),
            |i| if i < 4 { 2_500 } else { 3_000 },
        );
        exactly.set_window_cap(40);
        assert_eq!(
            exactly
                .earlier_units(103, 100)
                .iter()
                .filter(|&&unit| unit < 4)
                .count(),
            4
        );
    }

    #[test]
    fn a_line_the_reader_moved_to_somebody_else_does_not_stand_in_for_them() {
        // The reader moved line 0, in the first person's voice, to the second person's
        // speaker, and renamed nothing: its audio is not the second person's.
        let mut a = a_person_back_after_the_window_moved_on(6, |_| None);
        for unit in 0..40 {
            let heard = a.units[unit].observation.as_mut().expect("heard");
            heard.voiced = if unit == 0 { 96_000 } else { 48_000 };
        }
        assert!(a.earlier_units(103, 100).contains(&0));
        a.lock_row("r0", Some("S-1".into()), false);
        assert!(!a.earlier_units(103, 100).contains(&0));
        // A rename keeps the line's speaker and says whose voice it is, so it still stands in.
        a.lock_row("r0", Some("S-0".into()), true);
        assert!(a.earlier_units(103, 100).contains(&0));
    }

    #[test]
    fn a_speaker_with_lines_the_pass_has_not_heard_is_not_folded_into_another() {
        // LUM-0330. "S-few" holds two early lines (6 s, too little to stand in) and one line
        // in the window, which is in the second person's voice. On that one line the pass
        // would fold S-few into the second person's speaker, and the buffer would then move
        // the two early lines as well, which the pass never heard.
        let meeting = |earlier_lines: usize| {
            let who = |i: usize| if i < 2 { 2 } else { i / 4 % 2 };
            let mut a = long_meeting_of(130, 700, 3, who, |i| {
                Some(match i {
                    0 | 1 | 125 => "S-few".to_string(),
                    _ => format!("S-{}", who(i)),
                })
            });
            a.opts.earlier_lines = earlier_lines;
            a.set_window_cap(40);
            a
        };
        let mut today = meeting(0);
        let folded = live_pass(&mut today, minter()).absorbed;
        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].0, "S-few");

        let mut a = meeting(row_attribution::EARLIER_LINES);
        let mut mint = minter();
        assert!(live_pass(&mut a, &mut mint).absorbed.is_empty());
        assert_eq!(shown(&a)[125].as_deref(), Some("S-few"));
        // The line in the window still moves, by itself, once enough passes agree.
        for _ in 0..4 {
            assert!(live_pass(&mut a, &mut mint).absorbed.is_empty());
        }
        let after = shown(&a);
        assert_eq!(after[125].as_deref(), Some("S-1"));
        assert_eq!(after[0].as_deref(), Some("S-few"));
        assert_eq!(after[1].as_deref(), Some("S-few"));
    }

    #[test]
    fn once_a_meeting_outgrows_a_pass_the_live_window_is_the_recent_lines() {
        // LUM-0330. A pass admits 40 units here. While the meeting fits, every pass takes all
        // of it; from the first pass that cannot, the window is the newest 12 units, however
        // far the cap grows back.
        let meeting = |units: usize, recent_units: usize| {
            let mut a = long_meeting_of(units, 700, 2, |i| i / 4 % 2, |_| None);
            a.opts.recent_units = recent_units;
            a.opts.earlier_lines = 0;
            a.set_window_cap(40);
            a
        };
        let pass = |a: &mut LiveRowAttributor| {
            a.pass(460_000, nobody(), &[], &[], &[], &|| false, minter())
                .expect("live pass");
            a.last_window_first
        };
        let mut a = meeting(40, 12);
        assert_eq!(pass(&mut a), 0);
        assert!(!a.outgrown);
        let u = a.push_unit(140_000, 143_000);
        a.commit_row("later", 140_000, 143_000, vec![(u, 3_000)], 143_000, None);
        assert_eq!(pass(&mut a), 41 - 12);
        assert!(a.outgrown);
        a.set_window_cap(MAX_WINDOW_UNITS);
        assert_eq!(pass(&mut a), 41 - 12);
        // The pass at Stop still takes every line, and no earlier lines beside them.
        a.finish(nobody(), &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert_eq!(a.last_window_first, 0);
        assert_eq!(a.last_pass_units(), a.units().len());

        // Without the setting the window slides at the size a pass admits, and goes back to
        // the whole meeting when it fits again, as before.
        let mut sliding = meeting(41, 0);
        assert_eq!(pass(&mut sliding), 1);
        sliding.set_window_cap(MAX_WINDOW_UNITS);
        assert_eq!(pass(&mut sliding), 0);
        // A cap under the setting is still the cap.
        let mut slow = meeting(41, 60);
        assert_eq!(pass(&mut slow), 1);

        // As shipped: a meeting one pass no longer admits is regrouped `RECENT_UNITS` at a
        // time, at the full cap too.
        let units = MAX_WINDOW_UNITS + 60;
        let mut shipped = long_meeting_of(units, 700, 2, |i| i / 4 % 2, |_| None);
        shipped.opts.earlier_lines = 0;
        shipped
            .pass(i64::MAX / 2, nobody(), &[], &[], &[], &|| false, minter())
            .expect("live pass");
        assert_eq!(
            shipped.last_window_first,
            units - row_attribution::RECENT_UNITS
        );
    }

    /// LUM-0330. Lines of 3 s, one every 3.5 s, of two people whose voices the speaker model
    /// takes for one person. `who(i)` says which of the two speaks line `i` and `shows(i)` what
    /// the line shows; `window` is the live window in lines.
    fn look_alikes(
        lines: usize,
        who: impl Fn(usize) -> usize,
        shows: impl Fn(usize) -> Option<String>,
        window: usize,
    ) -> LiveRowAttributor {
        let look_alike = |cosine: f32| {
            let mut v = vec![0.0f32; 256];
            v[200] = cosine;
            v[201] = (1.0 - cosine * cosine).sqrt();
            v
        };
        let mut a = LiveRowAttributor::new(Opts::default());
        a.set_display_rules(immediate_rules());
        for i in 0..lines {
            let (s, e) = (i as i64 * 3_500, i as i64 * 3_500 + 3_000);
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e, shows(i));
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: look_alike(if who(i) == 0 { 1.0 } else { 0.62 }),
                    voiced: 48_000,
                }),
            );
        }
        a.set_window_cap(window);
        a
    }

    /// LUM-0330. Sixty lines: the first eight are the two look-alikes by turns ("S-0" and
    /// "S-1"), the other fifty-two are the second of them alone. A live window of 20 lines has
    /// long lost the first.
    fn a_look_alike_gone_quiet() -> LiveRowAttributor {
        let who = |i: usize| if i < 8 { i % 2 } else { 1 };
        look_alikes(60, who, |i| Some(format!("S-{}", who(i))), 20)
    }

    #[test]
    fn a_quiet_look_alike_is_not_folded_into_the_one_still_talking() {
        // LUM-0330, LUM-0303. Nothing was heard where the two met: the pass takes the quiet
        // one's earlier lines, cannot tell them from the other's, and folds the two.
        let pass = |apart: &[(usize, usize)], as_one: &[(usize, usize)]| {
            let mut a = a_look_alike_gone_quiet();
            let folded = a
                .pass(215_000, nobody(), apart, as_one, &[], &|| false, minter())
                .expect("live pass")
                .absorbed;
            (folded, shown(&a))
        };
        let folded = vec![("S-0".to_string(), "S-1".to_string())];
        assert_eq!(pass(&[], &[]).0, folded);

        // A change of voice was heard between them while they talked. The runtime hands every
        // pass what it heard between the meeting's newest lines, these among them, although
        // the quiet one's lines left the pass's own window long ago: the two stay two.
        let (absorbed, after) = pass(&[(0, 1), (2, 3)], &[]);
        assert!(absorbed.is_empty());
        assert_eq!(after[0].as_deref(), Some("S-0"));
        assert_eq!(after[59].as_deref(), Some("S-1"));
        // Once is enough, as it is for two groups inside a live pass (LUM-0322).
        assert!(pass(&[(0, 1)], &[]).0.is_empty());

        // Heard as one person more often than as two is not enough either while there are
        // fewer such readings than a live pass asks for; with that many, the one change of
        // voice is taken for a wrong call and the two halves of a person come together.
        let same: Vec<(usize, usize)> = [0, 2, 4]
            .iter()
            .flat_map(|&quiet| [1, 3, 5, 7].map(|other| (quiet, other)))
            .collect();
        let enough = row_attribution::LIVE_MIN_TURN_AGREEMENTS;
        assert!(same.len() > enough);
        assert!(pass(&[(6, 7)], &same[..enough - 1]).0.is_empty());
        assert_eq!(pass(&[(6, 7)], &same[..enough]).0, folded);
    }

    #[test]
    fn a_talker_keeps_their_lines_while_a_look_alike_with_more_history_is_quiet() {
        // LUM-0330. The first of two look-alikes holds four lines in five of the first forty
        // and then goes quiet; the second talks alone for twenty more. A change of voice was
        // heard between lines 3 and 4, and line 3 is in no pass. A pass takes earlier lines of
        // both and cannot tell them apart by voice. The quiet one has the longer history, and
        // their earlier lines stand for all of it: in one group with the talker they would
        // take it, and every line the talker says would come up under the quiet one. The two
        // were heard apart, so the lines stay the talker's, as they do in a pass that takes
        // no earlier lines.
        let who = |i: usize| usize::from(i >= 40 || i % 5 == 4);
        for earlier_lines in [0, row_attribution::EARLIER_LINES] {
            let mut a = look_alikes(60, who, |i| Some(format!("S-{}", who(i))), 20);
            a.opts.earlier_lines = earlier_lines;
            let mut mint = minter();
            for _ in 0..6 {
                let outcome = a
                    .pass(215_000, nobody(), &[(3, 4)], &[], &[], &|| false, &mut mint)
                    .expect("live pass");
                assert!(
                    outcome.absorbed.is_empty(),
                    "earlier lines: {earlier_lines}"
                );
            }
            let after = shown(&a);
            assert_eq!(
                after[0].as_deref(),
                Some("S-0"),
                "earlier lines: {earlier_lines}"
            );
            for line in [46, 52, 59] {
                assert_eq!(
                    after[line].as_deref(),
                    Some("S-1"),
                    "line {line}, earlier lines: {earlier_lines}"
                );
            }
        }
    }

    #[test]
    fn a_return_between_two_look_alikes_heard_apart_is_decided_as_today() {
        // LUM-0330. The same first forty lines; then sixty lines nobody is heard in; then the
        // second look-alike is back for ten lines, two of which already show a new speaker. A
        // change of voice was heard between lines 8 and 9, and line 8 is in no pass. The pass
        // takes earlier lines of both, and by voice it makes one group of them and the
        // return. The first has four times the history: if history decided, the return would
        // be put under the first, a wrong speaker where a pass without earlier lines leaves a
        // second one. The group is home to two speakers heard apart, so the earlier lines say
        // nothing and the return is decided as it is today: nothing is folded, and its lines
        // come up under the new speaker.
        let who = |i: usize| usize::from(i >= 40 || i % 5 == 4);
        let after = |earlier_lines: usize, apart: &[(usize, usize)]| {
            let mut a = look_alikes(
                110,
                who,
                |i| match i {
                    0..=39 => Some(format!("S-{}", who(i))),
                    100 | 101 => Some("S-new".to_string()),
                    _ => None,
                },
                30,
            );
            a.opts.earlier_lines = earlier_lines;
            for unit in 40..100 {
                a.units[unit].observation = None;
            }
            let mut mint = minter();
            let mut folded = Vec::new();
            for _ in 0..3 {
                let outcome = a
                    .pass(390_000, nobody(), apart, &[], &[], &|| false, &mut mint)
                    .expect("live pass");
                assert!(outcome.minted.is_empty());
                folded.extend(outcome.absorbed);
            }
            (folded, shown(&a))
        };
        let (folded, with_earlier_lines) = after(row_attribution::EARLIER_LINES, &[(8, 9)]);
        assert!(folded.is_empty());
        assert_eq!(with_earlier_lines[0].as_deref(), Some("S-0"));
        assert_eq!(with_earlier_lines[4].as_deref(), Some("S-1"));
        assert_eq!(with_earlier_lines[109].as_deref(), Some("S-new"));
        // Line for line what a pass without earlier lines leaves.
        let (folded, today) = after(0, &[(8, 9)]);
        assert!(folded.is_empty());
        assert_eq!(with_earlier_lines, today);

        // Never heard apart, the three are one person as far as the engine can know: the
        // return, and the second speaker with it, are folded into the one with the most
        // history.
        let (folded, as_one) = after(row_attribution::EARLIER_LINES, &[]);
        assert!(folded.contains(&("S-new".to_string(), "S-0".to_string())));
        assert!(folded.iter().all(|(_, into)| into.as_str() == "S-0"));
        assert_eq!(as_one[109].as_deref(), Some("S-0"));
    }

    #[test]
    fn a_talker_with_no_earlier_lines_keeps_their_lines_from_a_look_alike_heard_apart() {
        // LUM-0330. The first of two look-alikes talks for forty-three lines and goes quiet,
        // the second for the seventeen after. A change of voice was heard between lines 42 and
        // 43, neither of them in the pass. The pass decides the lines from 46 on, and the
        // second has said nine seconds before those: too little to have earlier lines of
        // their own, so the pass holds nothing to part the two by, and makes one group of the
        // first one's earlier lines and the second one's lines. Every decided line of that
        // group shows a speaker heard apart from the first, so the first one's earlier lines
        // say nothing there and the talker keeps the lines.
        let who = |i: usize| usize::from(i >= 43);
        let meeting = || look_alikes(60, who, |i| Some(format!("S-{}", who(i))), 20);
        let mut a = meeting();
        let mut mint = minter();
        for _ in 0..6 {
            let outcome = a
                .pass(
                    215_000,
                    nobody(),
                    &[(42, 43)],
                    &[],
                    &[],
                    &|| false,
                    &mut mint,
                )
                .expect("live pass");
            assert!(outcome.absorbed.is_empty());
        }
        assert_eq!(a.last_window_first, 46);
        let after = shown(&a);
        assert_eq!(after[0].as_deref(), Some("S-0"));
        assert_eq!(after[46].as_deref(), Some("S-1"));
        assert_eq!(after[59].as_deref(), Some("S-1"));

        // Never heard apart, the two are one person as far as the engine can know, and the
        // speaker with the longer history takes the group: the talker's lines move to it. (One
        // by one and not by a fold, because the talker also has lines the pass did not hear.)
        let mut a = meeting();
        let mut mint = minter();
        for _ in 0..6 {
            a.pass(215_000, nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("live pass");
        }
        let after = shown(&a);
        assert_eq!(after[46].as_deref(), Some("S-0"));
        assert_eq!(after[59].as_deref(), Some("S-0"));
    }

    #[test]
    fn one_earlier_line_under_the_wrong_speaker_changes_nothing_for_the_talker() {
        // LUM-0330. Two people who do not sound alike. Lines 0 and 1 are the talker's earlier
        // lines ("S-a"). Lines 2 and 3 are the quiet person's own earlier lines ("S-b"), and
        // line 4 is the talker's voice shown under "S-b" by an old mistake: the pass took it
        // as an earlier line of S-b and grouped it, rightly, with the talker. Line 5 is S-b's
        // and outside the pass. Lines 6 to 11 are the talker's, in the window, and show S-a;
        // lines 7 and 10 sound a little more like line 4 than like lines 0 and 1. A change of
        // voice was heard between lines 1 and 2, as between any two people who take turns.
        // One stray line is no home for the quiet speaker in the talker's group: it says
        // nothing there, the talker's own earlier lines count as always, nobody new is made
        // and no line changes.
        let take = |axis: usize, lean: f32| {
            let mut v = vec![0.0f32; 256];
            v[axis] = (1.0 - lean * lean).sqrt();
            v[axis + 1] = lean;
            v
        };
        let (near, far, other) = (take(10, 0.0), take(10, 0.436), take(50, 0.0));
        let spans: Vec<(i64, i64)> = (0..12).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
        let mut a = attributor(&spans);
        let heard = [
            &near, &near, &other, &other, &far, &other, &near, &far, &near, &near, &far, &near,
        ];
        let shows = [
            "S-a", "S-a", "S-b", "S-b", "S-b", "S-b", "S-a", "S-a", "S-a", "S-a", "S-a", "S-a",
        ];
        for (unit, (voice, id)) in heard.into_iter().zip(shows).enumerate() {
            a.observe_unit(
                unit,
                Some(RowObservation {
                    embedding: voice.clone(),
                    voiced: 48_000,
                }),
            );
            a.rows[unit].display.displayed = Some(id.to_string());
        }
        a.heard_apart.insert((1, 2));
        let groups: Vec<RowVerdict> = (0..12)
            .map(|unit| match unit {
                2 | 3 => verdict(Some(1), None),
                5 => verdict(None, None),
                _ => verdict(Some(0), None),
            })
            .collect();
        let mut mint = minter();
        let first = a.settle_pass(37_000, false, 6, &[0, 1, 2, 3, 4], &groups, &mut mint);
        let second = a.settle_pass(38_000, false, 6, &[0, 1, 2, 3, 4], &groups, &mut mint);
        let after = shown(&a);
        for (line, shows) in after.iter().enumerate().skip(6) {
            assert_eq!(shows.as_deref(), Some("S-a"), "line {line}");
        }
        assert!(first.minted.is_empty() && second.minted.is_empty());
        assert!(first.absorbed.is_empty() && second.absorbed.is_empty());
        // With a third of their earlier lines in somebody else's group the quiet speaker has
        // no home: none of the three said anything, in either pass.
        assert_eq!(a.left_to_window, (2, [6, 0, 0]));
    }

    #[test]
    fn a_long_line_under_the_wrong_speaker_is_not_a_home_for_a_speaker_of_short_lines() {
        // LUM-0330. Two people who do not sound alike. Lines 0 and 1 are the talker's
        // earlier lines ("S-a"). The quiet person ("S-b") only ever says short things: lines 2,
        // 4 and 5, a second and a half each, too short to found a group, and the pass left
        // them without one. Line 3 (8 s) is the talker's voice shown under "S-b" by an old
        // mistake, and the pass grouped it, rightly, with the talker. All four are S-b's
        // earlier lines (12.5 s). Lines 6 to 11 are the talker's, in the window: 6 to 10 show
        // S-a, and 11 is new, shows nobody yet, and sounds a little more like line 3 than like
        // lines 0 and 1. A change of voice was heard between lines 1 and 2.
        let take = |axis: usize, lean: f32| {
            let mut v = vec![0.0f32; 256];
            v[axis] = (1.0 - lean * lean).sqrt();
            v[axis + 1] = lean;
            v
        };
        let (near, far, other) = (take(10, 0.0), take(10, 0.436), take(50, 0.0));
        let mut spans: Vec<(i64, i64)> = vec![
            (0, 3_000),
            (3_000, 6_000),
            (6_000, 7_500),
            (7_500, 15_500),
            (15_500, 17_000),
            (17_000, 18_500),
        ];
        spans.extend((0..6_i64).map(|i| (18_500 + i * 3_000, 21_500 + i * 3_000)));
        let mut a = attributor(&spans);
        let heard = [
            &near, &near, &other, &far, &other, &other, &near, &far, &near, &near, &near, &far,
        ];
        let shows = [
            Some("S-a"),
            Some("S-a"),
            Some("S-b"),
            Some("S-b"),
            Some("S-b"),
            Some("S-b"),
            Some("S-a"),
            Some("S-a"),
            Some("S-a"),
            Some("S-a"),
            Some("S-a"),
            None,
        ];
        for (unit, (voice, id)) in heard.into_iter().zip(shows).enumerate() {
            a.observe_unit(
                unit,
                Some(RowObservation {
                    embedding: voice.clone(),
                    voiced: 48_000,
                }),
            );
            a.rows[unit].display.displayed = id.map(|id| id.to_string());
        }
        a.heard_apart.insert((1, 2));
        let groups: Vec<RowVerdict> = (0..12)
            .map(|unit| match unit {
                2 | 4 | 5 => verdict(None, None),
                _ => verdict(Some(0), None),
            })
            .collect();
        let earlier: [usize; 6] = [0, 1, 2, 3, 4, 5];
        let mut mint = minter();
        let first = a.settle_pass(37_500, false, 6, &earlier, &groups, &mut mint);
        let second = a.settle_pass(38_500, false, 6, &earlier, &groups, &mut mint);
        let after = shown(&a);
        for (line, shows) in after.iter().enumerate().skip(6) {
            assert_eq!(shows.as_deref(), Some("S-a"), "line {line}");
        }
        assert!(first.minted.is_empty() && second.minted.is_empty());
        assert!(first.absorbed.is_empty() && second.absorbed.is_empty());
    }

    #[test]
    fn a_talkers_new_line_stays_theirs_beside_a_quiet_look_alikes_earlier_lines() {
        // LUM-0330. Two look-alikes heard apart between lines 5 and 6. Lines 0 to 5
        // show the quiet one, "S-0" (4 and 5 are the earlier lines the pass took); lines 6 to
        // 9 the talker, "S-1" (8 and 9 are their earlier lines). The talker has the window:
        // lines 10 to 14 show S-1, and line 15 is new and shows nobody yet. The pass made one
        // group of all it took. The new line sounds between the two, a little nearer the
        // quiet one's two earlier lines (0.97) than the talker's (0.92).
        let take = |lean: f32| {
            let mut v = vec![0.0f32; 256];
            v[10] = (1.0 - lean * lean).sqrt();
            v[11] = lean;
            v
        };
        let (quiet, talker, between) = (take(0.0), take(0.6), take(0.25));
        let spans: Vec<(i64, i64)> = (0..16).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
        let mut a = attributor(&spans);
        for unit in 0..16 {
            let (voice, id) = match unit {
                0..=5 => (&quiet, Some("S-0")),
                6..=14 => (&talker, Some("S-1")),
                _ => (&between, None),
            };
            a.observe_unit(
                unit,
                Some(RowObservation {
                    embedding: voice.clone(),
                    voiced: 48_000,
                }),
            );
            a.rows[unit].display.displayed = id.map(|id| id.to_string());
        }
        a.heard_apart.insert((5, 6));
        let one_group: Vec<RowVerdict> = (0..16)
            .map(|unit| match unit {
                4 | 5 | 8..=15 => verdict(Some(0), None),
                _ => verdict(None, None),
            })
            .collect();
        let mut mint = minter();
        for pass in 0..6_i64 {
            let outcome = a.settle_pass(
                49_000 + pass * 1_000,
                false,
                10,
                &[4, 5, 8, 9],
                &one_group,
                &mut mint,
            );
            assert!(
                outcome.minted.is_empty() && outcome.absorbed.is_empty(),
                "pass {pass}"
            );
        }
        let after = shown(&a);
        for (line, shows) in after.iter().enumerate().take(16).skip(10) {
            assert_eq!(shows.as_deref(), Some("S-1"), "line {line}");
        }
        assert_eq!(after[4].as_deref(), Some("S-0"));
        // The group is home to both, so in each of the six passes the four earlier lines
        // said nothing.
        assert_eq!(a.left_to_window, (6, [0, 24, 0]));
    }

    #[test]
    fn a_talkers_speaker_is_not_taken_off_their_lines_by_their_earlier_lines_in_another_group() {
        // LUM-0330. Two look-alikes heard apart between lines 11 and 12. Lines 0 to
        // 11 show "S-a" (10 and 11 are the earlier lines the pass took) and lines 12 to 17
        // "S-b" (16 and 17 are theirs). In the window, lines 18 to 21 show S-b and lines 22 to
        // 25, the newest, show S-a. A change of voice heard in the window kept the two apart
        // there: lines 22 to 25 are one group, and the pass put everything else it took, S-a's
        // two earlier lines among them, in the other. Every unit of that group shows one of
        // the two, so no voice is compared and none is observed here.
        let spans: Vec<(i64, i64)> = (0..26).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
        let mut a = attributor(&spans);
        for line in 0..26 {
            let id = if (12..22).contains(&line) {
                "S-b"
            } else {
                "S-a"
            };
            a.rows[line].display.displayed = Some(id.to_string());
        }
        a.heard_apart.insert((11, 12));
        let groups: Vec<RowVerdict> = (0..26)
            .map(|unit| match unit {
                10 | 11 | 16..=21 => verdict(Some(1), None),
                22..=25 => verdict(Some(0), None),
                _ => verdict(None, None),
            })
            .collect();
        let mut mint = minter();
        let first = a.settle_pass(79_000, false, 18, &[10, 11, 16, 17], &groups, &mut mint);
        let second = a.settle_pass(80_000, false, 18, &[10, 11, 16, 17], &groups, &mut mint);
        let after = shown(&a);
        for (line, shows) in after.iter().enumerate().take(26).skip(22) {
            assert_eq!(shows.as_deref(), Some("S-a"), "line {line}");
        }
        for (line, shows) in after.iter().enumerate().take(22).skip(18) {
            assert_eq!(shows.as_deref(), Some("S-b"), "line {line}");
        }
        assert!(first.minted.is_empty() && second.minted.is_empty());
        assert_eq!(a.left_to_window, (2, [0, 8, 0]));
    }

    #[test]
    fn a_look_alike_with_three_lines_shown_and_one_just_said_keeps_them() {
        // LUM-0330. The mirror of
        // `a_return_shown_under_a_speaker_heard_apart_is_as_today_and_put_right_at_stop` with
        // three lines shown. Lines 0
        // to 9 show the quiet look-alike, "S-0" (8 and 9 are the two earlier lines the pass
        // took). Lines 10 and 11 show the other look-alike, "S-1": six seconds, too little to
        // have earlier lines, and a change of voice was heard between lines 9 and 10. S-1 is
        // talking again: lines 12 to 14 show S-1 and line 15 is new and shows nobody yet. The
        // pass cannot tell the voices apart and made one group.
        let spans: Vec<(i64, i64)> = (0..16).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
        let mut a = attributor(&spans);
        for line in 0..15 {
            let id = if line < 10 { "S-0" } else { "S-1" };
            a.rows[line].display.displayed = Some(id.to_string());
        }
        a.heard_apart.insert((9, 10));
        let one_group: Vec<RowVerdict> = (0..16)
            .map(|unit| match unit {
                8 | 9 | 12..=15 => verdict(Some(0), None),
                _ => verdict(None, None),
            })
            .collect();
        let mut mint = minter();
        for pass in 0..2_i64 {
            let outcome = a.settle_pass(
                49_000 + pass * 1_000,
                false,
                12,
                &[8, 9],
                &one_group,
                &mut mint,
            );
            assert!(outcome.absorbed.is_empty(), "pass {pass}");
        }
        let after = shown(&a);
        for (line, shows) in after.iter().enumerate().take(16).skip(12) {
            assert_eq!(shows.as_deref(), Some("S-1"), "line {line}");
        }
    }

    #[test]
    fn an_earlier_line_says_something_only_at_home_and_unrivalled() {
        // LUM-0330. `silent_earlier_lines` by itself. Each line is (speaker shown, length in
        // ms, group, decided by the pass); the lines not decided are earlier lines.
        type Line = (&'static str, i64, Option<usize>, bool);
        let silent = |lines: &[Line], apart: &dyn Fn(&str, &str) -> bool, moved: Option<usize>| {
            let mut spans = Vec::new();
            let mut at = 0;
            for &(_, ms, _, _) in lines {
                spans.push((at, at + ms));
                at += ms;
            }
            let mut a = attributor(&spans);
            for (row, &(id, _, _, _)) in lines.iter().enumerate() {
                a.rows[row].display.displayed = Some(id.to_string());
            }
            if let Some(row) = moved {
                // The reader moved this line to the speaker it shows: its audio is not theirs.
                let id = lines[row].0.to_string();
                a.rows[row].display.displayed = Some("S-other".to_string());
                assert!(a.lock_row(&format!("r{row}"), Some(id), false));
            }
            let decided: Vec<bool> = lines.iter().map(|line| line.3).collect();
            let groups: Vec<Option<usize>> = lines.iter().map(|line| line.2).collect();
            let clusters = groups.iter().flatten().max().map_or(0, |most| most + 1);
            let mut shown_ms_in: Vec<HashMap<&str, f64>> = vec![HashMap::new(); clusters];
            for &(id, ms, group, decided) in lines {
                if let (Some(group), true) = (group, decided) {
                    *shown_ms_in[group].entry(id).or_default() += ms as f64;
                }
            }
            a.silent_earlier_lines(
                &decided,
                &vec![true; lines.len()],
                &groups,
                &shown_ms_in,
                apart,
            )
        };
        let apart = |a: &str, b: &str| a != b;
        let as_one = |_: &str, _: &str| false;
        let earlier = |id: &'static str, ms: i64, group: usize| (id, ms, Some(group), false);
        let window = |id: &'static str, ms: i64, group: usize| (id, ms, Some(group), true);
        let (no_home, shared, outranked) = (
            Some(Silent::NoHome),
            Some(Silent::SharedHome),
            Some(Silent::Outranked),
        );

        // A group that is home to two speakers heard apart: every earlier line in it is
        // silent. Not heard apart, they all count.
        let two_at_home = [
            earlier("S-a", 3_000, 0),
            earlier("S-a", 3_000, 0),
            earlier("S-b", 3_000, 0),
            earlier("S-b", 3_000, 0),
        ];
        assert_eq!(silent(&two_at_home, &apart, None), [shared; 4]);
        assert_eq!(silent(&two_at_home, &as_one, None), [None; 4]);
        // One line is not a home, however long: the stray line says nothing, heard apart or
        // not, and the speaker whose home it is in loses nothing by it.
        let one_stray = [
            earlier("S-a", 3_000, 0),
            earlier("S-a", 3_000, 0),
            earlier("S-b", 9_000, 0),
        ];
        assert_eq!(silent(&one_stray, &apart, None), [None, None, no_home]);
        assert_eq!(silent(&one_stray, &as_one, None), [None, None, no_home]);
        // A line the reader moved to a speaker is not one of that speaker's earlier lines:
        // the other line is then alone, and no home.
        assert_eq!(
            silent(&two_at_home, &apart, Some(3)),
            [None, None, no_home, None]
        );
        // Four fifths of a speaker's earlier line time is a home. The fifth line, in another
        // group, is outside it.
        let home = |fifth_ms: i64, fifth_group: Option<usize>| {
            let mut lines = vec![earlier("S-a", 2_000, 0); 4];
            lines.push(("S-a", fifth_ms, fifth_group, false));
            lines.extend([earlier("S-b", 3_000, 0), earlier("S-b", 3_000, 0)]);
            silent(&lines, &as_one, None)
        };
        assert_eq!(
            home(2_000, Some(1)),
            [None, None, None, None, no_home, None, None]
        );
        // Under four fifths by time, although four lines of five: the speaker has no home,
        // and none of their lines says anything. The other speaker's still do.
        assert_eq!(
            home(2_500, Some(1)),
            [no_home, no_home, no_home, no_home, no_home, None, None]
        );
        // A line the pass placed nowhere counts in what a home is a share of.
        assert_eq!(
            home(8_000, None),
            [no_home, no_home, no_home, no_home, None, None, None]
        );

        // The window's lines in the group mostly show a speaker heard apart: the first
        // speaker's earlier lines there are silent.
        let talker = [
            earlier("S-a", 3_000, 0),
            earlier("S-a", 3_000, 0),
            window("S-b", 3_000, 0),
            window("S-b", 3_000, 0),
            window("S-a", 3_000, 0),
        ];
        assert_eq!(
            silent(&talker, &apart, None),
            [outranked, outranked, None, None, None]
        );
        assert_eq!(silent(&talker, &as_one, None), [None; 5]);
        // Shown the same amount, the window shows neither "mostly": by name the first.
        let level = [
            earlier("S-a", 3_000, 0),
            earlier("S-a", 3_000, 0),
            window("S-b", 3_000, 0),
            window("S-a", 3_000, 0),
        ];
        assert_eq!(silent(&level, &apart, None), [None; 4]);
    }

    #[test]
    fn two_lines_of_one_turn_are_not_a_home() {
        // LUM-0330. "S-a" has two earlier lines. One 8 s turn shown as two lines of "S-b"
        // (they share a unit, as the runtime builds them) sits in the same group: one turn
        // is one piece of audio, and no home, so it does not make the group a shared one.
        let mut a = LiveRowAttributor::new(Opts::default());
        for (line, (start, end)) in [(0, 3_000), (3_000, 6_000)].into_iter().enumerate() {
            let unit = a.push_unit(start, end);
            a.commit_row(
                &format!("a{line}"),
                start,
                end,
                vec![(unit, end - start)],
                end,
                Some("S-a".to_string()),
            );
        }
        let turn = a.push_unit(6_000, 14_000);
        for (line, (start, end)) in [(6_000, 10_000), (10_000, 14_000)].into_iter().enumerate() {
            a.commit_row(
                &format!("b{line}"),
                start,
                end,
                vec![(turn, end - start)],
                end,
                Some("S-b".to_string()),
            );
        }
        let nothing_shown: Vec<HashMap<&str, f64>> = vec![HashMap::new()];
        let apart = |x: &str, y: &str| x != y;
        let silent = a.silent_earlier_lines(
            &[false; 4],
            &[true; 4],
            &[Some(0); 4],
            &nothing_shown,
            &apart,
        );
        let no_home = Some(Silent::NoHome);
        assert_eq!(silent, [None, None, no_home, no_home]);
    }

    #[test]
    fn a_return_whose_speaker_has_no_home_in_the_pass_gets_a_new_speaker() {
        // LUM-0330. The meeting of `a_person_back_after_the_window_moved_on`. No line
        // of the return shows anybody yet, and the engine remembers the first speaker's voice.
        // Line 0, the longest of the first speaker's lines (3.4 s), is somebody else's voice
        // shown under "S-0" by an old mistake. The pass takes five earlier lines for S-0: line
        // 0, which it groups apart, and four in the return's group (12 s of 15.4 s, under four
        // fifths). S-0 has no home, so all five say nothing.
        //
        // Without earlier lines the remembered voice brings S-0 back. With them S-0 is a
        // speaker the pass has, nobody looks for S-0 among the remembered voices, and the
        // return gets a new speaker. That is the measured choice and not an oversight: with
        // such lines left out of the pass altogether, so that the voice is asked, the long
        // reference meetings had more speech under a wrong speaker (LUM-0330, the lab table
        // of 2026-10-14). Every line from before the return keeps what it shows.
        let after = |earlier_lines: usize| {
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, |_| None);
            let remembered = a.units[1]
                .observation
                .as_ref()
                .expect("heard")
                .embedding
                .clone();
            a.id_voices.insert("S-0".to_string(), remembered);
            a.units[0].end_ms = 3_400;
            a.rows[0].end_ms = 3_400;
            a.units[0].observation = Some(RowObservation {
                embedding: voice(250),
                voiced: 48_000,
            });
            let before = shown(&a);
            let outcome = live_pass(&mut a, minter());
            (outcome.minted, before, shown(&a))
        };
        let (minted, _, lines) = after(0);
        assert!(minted.is_empty());
        assert!(lines[120..]
            .iter()
            .all(|line| line.as_deref() == Some("S-0")));
        let (minted, before, lines) = after(row_attribution::EARLIER_LINES);
        assert_eq!(minted.len(), 1);
        assert!(lines[120..]
            .iter()
            .all(|line| line.as_ref() == minted.first()));
        assert_eq!(lines[..120], before[..120]);
    }

    #[test]
    fn a_speaker_whose_earlier_lines_say_nothing_is_not_looked_for_by_voice() {
        // LUM-0330. `settle_pass` with the groups handed to it. Lines 0 to 2 show
        // "S-q", quiet since; lines 3 and 4 are new, in the same voice, and show nobody. With
        // earlier lines, two of S-q's three sit in the return's group (6 s of 9 s: no home) and
        // the pass placed the third nowhere. The three say nothing and stay lines of the pass:
        // S-q is a speaker the pass has, so the new lines get a new speaker where the
        // remembered voice alone would have brought S-q back. The measured choice, as in
        // `a_return_whose_speaker_has_no_home_in_the_pass_gets_a_new_speaker`.
        let after = |earlier: &[usize]| {
            let mut a = attributor(&[
                (0, 3_000),
                (3_000, 6_000),
                (6_000, 9_000),
                (600_000, 603_000),
                (603_000, 606_000),
            ]);
            observed(&mut a, &voice(7));
            a.opts.earlier_lines = if earlier.is_empty() {
                0
            } else {
                row_attribution::EARLIER_LINES
            };
            for line in 0..3 {
                a.rows[line].display.displayed = Some("S-q".to_string());
            }
            a.id_voices.insert("S-q".to_string(), voice(7));
            let groups: Vec<RowVerdict> = (0..5)
                .map(|unit| match unit {
                    0 | 1 if !earlier.is_empty() => verdict(Some(0), None),
                    3 | 4 => verdict(Some(0), None),
                    _ => verdict(None, None),
                })
                .collect();
            let outcome = a.settle_pass(610_000, false, 3, earlier, &groups, minter());
            (outcome.minted, shown(&a))
        };
        let (minted, lines) = after(&[]);
        assert!(minted.is_empty());
        assert!(lines.iter().all(|line| line.as_deref() == Some("S-q")));
        let (minted, lines) = after(&[0, 1, 2]);
        assert_eq!(minted.len(), 1);
        assert!(lines[..3].iter().all(|line| line.as_deref() == Some("S-q")));
        assert!(lines[3..]
            .iter()
            .all(|line| line.as_ref() == minted.first()));
    }

    #[test]
    fn a_return_whose_first_line_came_up_under_somebody_else_is_joined_on_the_next_pass() {
        // LUM-0330. The same meeting. The first line of the return shows "S-2", heard
        // apart from the first speaker between lines 3 and 44; the other nine show nobody. The
        // engine remembers the first speaker's voice.
        //
        // Without earlier lines the voice brings S-0 back in one pass. With them the first
        // pass leaves the group to the window (its lines show only S-2, heard apart from
        // S-0), and since S-0 is a speaker the pass has, the nine get a new speaker. The
        // second pass finds the window's lines mostly under that new speaker, who was never
        // heard apart from S-0: S-0's earlier lines say whose group it is and the new speaker
        // is folded into S-0. One pass later than without, and the same in the end.
        let run = |earlier_lines: usize| {
            let back = |i: usize| (i == 120).then(|| "S-2".to_string());
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
            let remembered = a.units[0]
                .observation
                .as_ref()
                .expect("heard")
                .embedding
                .clone();
            a.id_voices.insert("S-0".to_string(), remembered);
            let mut mint = minter();
            let mut pass = |engine: &mut LiveRowAttributor| {
                engine
                    .pass(
                        460_000,
                        nobody(),
                        &[(3, 44)],
                        &[],
                        &[],
                        &|| false,
                        &mut mint,
                    )
                    .expect("live pass")
            };
            let first = pass(&mut a);
            let after_one = shown(&a)[121..].to_vec();
            let second = pass(&mut a);
            let after_two = shown(&a)[121..].to_vec();
            (first.minted, second.absorbed, after_one, after_two)
        };
        let today = run(0);
        assert!(today.0.is_empty() && today.1.is_empty());
        assert!(today.2.iter().all(|line| line.as_deref() == Some("S-0")));
        assert_eq!(today.3, today.2);
        let (minted, absorbed, after_one, after_two) = run(row_attribution::EARLIER_LINES);
        assert_eq!(minted.len(), 1);
        assert!(after_one.iter().all(|line| line.as_ref() == minted.first()));
        assert_eq!(absorbed, [(minted[0].clone(), "S-0".to_string())]);
        assert_eq!(after_two, today.2);
    }

    #[test]
    fn a_look_alike_with_no_home_shows_under_the_quiet_one_until_stop() {
        // LUM-0330, kept to record what the measured form does. Two look-alikes. The second
        // speaks lines 5, 15 and 25 of the first forty (nine seconds: no earlier lines of
        // their own), and a change of voice was heard between lines 4 and 5. Sixty lines
        // nobody is heard in, then the second is back for ten lines that show nobody yet. The
        // engine remembers a voice for each of the two. The return groups with the first one's
        // earlier lines, whose home it is, and nothing in the pass speaks for the second, so
        // the return comes up under the first until Stop. A rule that kept the
        // first one's earlier lines out when the return fits the voice remembered for the
        // second was built and measured: it put up to 40 points more of the speech under a
        // wrong speaker on the long reference meetings (LUM-0330, the 60-line table of
        // 2026-10-14; LUM-0340 is the follow-up).
        let who = |i: usize| usize::from(i >= 100 || matches!(i, 5 | 15 | 25));
        let after = |earlier_lines: usize, window: usize| {
            let mut a = look_alikes(
                110,
                who,
                |i| (i < 40).then(|| format!("S-{}", who(i))),
                window,
            );
            a.opts.earlier_lines = earlier_lines;
            for (id, unit) in [("S-0", 0), ("S-1", 5)] {
                let remembered = a.units[unit]
                    .observation
                    .as_ref()
                    .expect("heard")
                    .embedding
                    .clone();
                a.id_voices.insert(id.to_string(), remembered);
            }
            for unit in 40..100 {
                a.units[unit].observation = None;
            }
            let mut mint = minter();
            for _ in 0..3 {
                a.pass(390_000, nobody(), &[(4, 5)], &[], &[], &|| false, &mut mint)
                    .expect("live pass");
            }
            (shown(&a)[100..].to_vec(), a.left_to_window)
        };
        let (one_pass, _) = after(row_attribution::EARLIER_LINES, MAX_WINDOW_UNITS);
        let (today, _) = after(0, 30);
        let (with_earlier_lines, left_out) = after(row_attribution::EARLIER_LINES, 30);
        assert!(one_pass.iter().all(|line| line.as_deref() == Some("S-1")));
        assert!(today.iter().all(|line| line.as_deref() != Some("S-0")));
        assert!(with_earlier_lines
            .iter()
            .all(|line| line.as_deref() == Some("S-0")));
        assert_eq!(left_out, (0, [0; 3]));
    }

    #[test]
    fn a_talkers_remembered_voice_takes_in_a_quiet_look_alikes_earlier_lines() {
        // LUM-0330, the fifth review's test, kept to record what the measured form does. The
        // meeting of
        // `a_talker_with_no_earlier_lines_keeps_their_lines_from_a_look_alike_heard_apart`.
        // With earlier lines, the quiet look-alike's lines that say nothing still lend their
        // audio to the talker's group, so the voice remembered for the talker is a blend.
        // Leaving that audio out was built and measured: it put up to 26 points more of the
        // speech under a wrong speaker on the long reference meetings (LUM-0330, the 60-line
        // table of 2026-10-14; LUM-0340 is the follow-up).
        let who = |i: usize| usize::from(i >= 43);
        let mut talker = vec![0.0f32; 256];
        talker[200] = 0.62;
        talker[201] = (1.0f32 - 0.62 * 0.62).sqrt();
        for earlier_lines in [0, row_attribution::EARLIER_LINES] {
            let mut a = look_alikes(60, who, |i| Some(format!("S-{}", who(i))), 20);
            a.opts.earlier_lines = earlier_lines;
            a.pass(
                215_000,
                nobody(),
                &[(42, 43)],
                &[],
                &[],
                &|| false,
                minter(),
            )
            .expect("live pass");
            let voice = a.id_voices.get("S-1").expect("the talker's voice");
            let alike: f32 = voice.iter().zip(&talker).map(|(x, y)| x * y).sum();
            if earlier_lines == 0 {
                assert!(alike > 0.999, "earlier lines: {earlier_lines}, {alike}");
            } else {
                assert!(
                    (0.95..0.99).contains(&alike),
                    "earlier lines: {earlier_lines}, {alike}"
                );
            }
        }
    }

    #[test]
    fn a_speaker_whose_earlier_lines_say_nothing_is_not_folded_on_their_lines_in_the_window() {
        // LUM-0330. Eleven lines of 3 s. "S-x" (lines 0 to 2) and "S-y" (lines 3 to 5) were
        // heard apart between lines 2 and 3, and the pass put the two earlier lines of each
        // (1, 2 and 3, 4) in one group: it is home to both, so those lines say nothing. In the
        // window, lines 6 and 7 show S-x and lines 8 to 10 a speaker never seen before the
        // window, "S-z"; all five are one group, which S-z takes. Every line of S-x that says
        // anything is then in S-z's group, but the pass has heard nothing of what S-x said
        // before: S-x is not folded into S-z on two lines.
        let spans: Vec<(i64, i64)> = (0..11).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
        let mut a = attributor(&spans);
        for line in 0..11 {
            let id = match line {
                0..=2 | 6 | 7 => "S-x",
                3..=5 => "S-y",
                _ => "S-z",
            };
            a.rows[line].display.displayed = Some(id.to_string());
        }
        a.heard_apart.insert((2, 3));
        let groups: Vec<RowVerdict> = (0..11)
            .map(|unit| match unit {
                1..=4 => verdict(Some(1), None),
                6..=10 => verdict(Some(0), None),
                _ => verdict(None, None),
            })
            .collect();
        let outcome = a.settle_pass(34_000, false, 6, &[1, 2, 3, 4], &groups, minter());
        assert!(outcome.absorbed.is_empty());
        assert!(outcome.minted.is_empty());
        assert_eq!(a.left_to_window, (1, [0, 4, 0]));
    }

    #[test]
    fn two_speakers_heard_apart_are_not_folded_when_one_takes_the_others_home() {
        // LUM-0330. "S-x" has said six seconds, both lines taken as earlier lines (0 and 1):
        // the first group is S-x's home. In the window that group also holds three lines of
        // "S-y", heard apart from S-x between lines 1 and 5, and four of "S-w", who shows the
        // most there, was not heard apart from S-x, and has a home of their own in the second
        // group (lines 2 and 3, with a minute outside the pass behind them). S-w takes the
        // second group, so the first goes to S-y, who holds more there than S-x has ever
        // said. All of S-x is then in S-y's group, and the two were heard apart: no fold.
        let mut spans: Vec<(i64, i64)> = (0..4).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
        spans.push((12_000, 72_000));
        spans.extend((0..7_i64).map(|i| (72_000 + i * 3_000, 75_000 + i * 3_000)));
        let mut a = attributor(&spans);
        for line in 0..12 {
            let id = match line {
                0 | 1 => "S-x",
                5..=7 => "S-y",
                _ => "S-w",
            };
            a.rows[line].display.displayed = Some(id.to_string());
        }
        a.heard_apart.insert((1, 5));
        let groups: Vec<RowVerdict> = (0..12)
            .map(|unit| match unit {
                2 | 3 => verdict(Some(1), None),
                4 => verdict(None, None),
                _ => verdict(Some(0), None),
            })
            .collect();
        let outcome = a.settle_pass(94_000, false, 5, &[0, 1, 2, 3], &groups, minter());
        assert!(outcome.absorbed.is_empty());
        // Nothing was silent: this is the vote itself, not the earlier lines' rules.
        assert_eq!(a.left_to_window, (0, [0; 3]));
    }

    #[test]
    fn a_line_shown_under_the_wrong_speaker_long_ago_makes_no_new_speaker() {
        // LUM-0330. Two people by turns of four lines, 130 lines, a live window of 40. Every
        // line shows its own person's speaker except line 0: the first person's voice under
        // the second person's speaker. The two were heard apart between lines 13 and 16,
        // neither of them in the pass. Nobody new speaks, and nothing changes.
        let who = |i: usize| i / 4 % 2;
        for earlier_lines in [0, row_attribution::EARLIER_LINES] {
            let mut a = long_meeting_of(130, 700, 2, who, |i| {
                Some(if i == 0 {
                    "S-1".to_string()
                } else {
                    format!("S-{}", who(i))
                })
            });
            a.opts.earlier_lines = earlier_lines;
            a.set_window_cap(40);
            let before = shown(&a);
            let mut mint = minter();
            for _ in 0..6 {
                let outcome = a
                    .pass(
                        460_000,
                        nobody(),
                        &[(13, 16)],
                        &[],
                        &[],
                        &|| false,
                        &mut mint,
                    )
                    .expect("live pass");
                assert!(outcome.minted.is_empty(), "earlier lines: {earlier_lines}");
                assert!(
                    outcome.absorbed.is_empty(),
                    "earlier lines: {earlier_lines}"
                );
            }
            assert_eq!(shown(&a), before, "earlier lines: {earlier_lines}");
        }
    }

    #[test]
    fn a_returning_person_keeps_the_speaker_they_had() {
        // LUM-0330. The second speaker given on the return already holds more line time than
        // the earlier lines the pass takes. Those lines stand for everything the first speaker
        // said before, so the group stays the first speaker's and the second is folded into
        // it: the lines of the return change, not the forty before them.
        let back = |i: usize| (i < 129).then(|| "S-again".to_string());
        let returned = vec![("S-again".to_string(), "S-0".to_string())];
        let mut unnamed = a_person_back_after_the_window_moved_on(2, back);
        assert_eq!(live_pass(&mut unnamed, minter()).absorbed, returned);
        assert_eq!(shown(&unnamed)[0].as_deref(), Some("S-0"));

        // The same when the reader named the first speaker: the return comes up under the name.
        let mut a = a_person_back_after_the_window_moved_on(2, back);
        named(&mut a, &["S-0"]);
        assert_eq!(live_pass(&mut a, minter()).absorbed, returned);
    }

    #[test]
    fn a_name_the_reader_gave_on_the_return_takes_the_earlier_lines_too() {
        // LUM-0330. The reader named the speaker given on the return. The first speaker has
        // far more line time, but in a group a name the reader gave leads their earlier lines
        // weigh only as themselves, and here the name's nine lines (27 s) hold more than the
        // first speaker's two earlier lines (6 s): the group is the named speaker's, and the
        // first speaker, who is the same person, is folded into the name. Against more earlier
        // lines than the name's line time the group stays the first speaker's until Stop
        // (`a_name_the_reader_gave_early_on_the_return_shows_the_old_speaker_until_stop`).
        let back = |i: usize| (i < 129).then(|| "S-again".to_string());
        let mut a = a_person_back_after_the_window_moved_on(2, back);
        named(&mut a, &["S-again"]);
        assert_eq!(
            live_pass(&mut a, minter()).absorbed,
            vec![("S-0".to_string(), "S-again".to_string())]
        );
    }

    #[test]
    fn a_speaker_the_reader_named_is_not_folded_away_on_its_earlier_lines() {
        // LUM-0330. The reader gave the first speaker one name and the speaker given on the
        // return another. The first has more line time and takes the group, but a speaker the
        // reader named is not folded into another on the strength of a few earlier lines: pass
        // after pass both stay, and the lines before the return keep the first name.
        let back = |i: usize| (i < 129).then(|| "S-again".to_string());
        let mut a = a_person_back_after_the_window_moved_on(2, back);
        named(&mut a, &["S-0", "S-again"]);
        let mut mint = minter();
        for _ in 0..6 {
            assert!(live_pass(&mut a, &mut mint).absorbed.is_empty());
        }
        assert_eq!(shown(&a)[0].as_deref(), Some("S-0"));
        assert_eq!(shown(&a)[1].as_deref(), Some("S-0"));
    }

    #[test]
    fn one_stray_line_does_not_cost_a_returning_person_their_speaker() {
        // LUM-0330. The return of `a_returning_person_keeps_the_speaker_they_had`, except that
        // its last line shows somebody the first speaker's earlier lines do not outvote: a
        // speaker the reader named, or the third speaker, heard apart from the first. One
        // line is not the group. Nine of its ten lines show the speaker given on the return,
        // so the earlier lines still stand for all the first speaker said: the group stays
        // theirs and the second speaker is folded into it, not the other way round.
        let returned = vec![("S-again".to_string(), "S-0".to_string())];
        let stray = |id: &'static str| {
            move |i: usize| Some(if i < 129 { "S-again" } else { id }.to_string())
        };

        let mut a = a_person_back_after_the_window_moved_on(2, stray("S-named"));
        named(&mut a, &["S-named"]);
        assert_eq!(live_pass(&mut a, minter()).absorbed, returned);
        assert_eq!(shown(&a)[0].as_deref(), Some("S-0"));

        // Lines 3 and 44 are the first and the third person's. Line 3 is in no pass, so what
        // was heard between the two reaches the pass only as something remembered.
        let mut a = a_person_back_after_the_window_moved_on(2, stray("S-2"));
        let outcome = a
            .pass(460_000, nobody(), &[(3, 44)], &[], &[], &|| false, minter())
            .expect("live pass");
        assert_eq!(outcome.absorbed, returned);
        assert_eq!(shown(&a)[0].as_deref(), Some("S-0"));
    }

    #[test]
    fn a_return_shown_under_a_speaker_heard_apart_is_as_today_and_put_right_at_stop() {
        // LUM-0330. What the look-alike rule costs, written down. The meeting of
        // `a_person_back_after_the_window_moved_on`. "S-few" has two old lines (60 and 61,
        // six seconds: too little to have earlier lines in the pass) and was heard apart
        // from the first speaker between lines 16 and 60, neither of them in the pass. By
        // voice the return sits with the first speaker's earlier lines, but the lines of the
        // return that show anybody show S-few: nine of the ten, or three with the rest still
        // showing nobody. A pass cannot tell this from a look-alike of the first speaker who
        // is talking, so the earlier lines say nothing: with them and without (today) the
        // return keeps S-few while the meeting records, and the pass at Stop gives all of it
        // back to the first speaker.
        for few_lines in [9, 3] {
            for earlier_lines in [0, row_attribution::EARLIER_LINES] {
                let back = |i: usize| (i < 120 + few_lines).then(|| "S-few".to_string());
                let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
                for line in [60, 61] {
                    a.rows[line].display.displayed = Some("S-few".to_string());
                }
                let mut mint = minter();
                for _ in 0..6 {
                    let outcome = a
                        .pass(
                            460_000,
                            nobody(),
                            &[(16, 60)],
                            &[],
                            &[],
                            &|| false,
                            &mut mint,
                        )
                        .expect("live pass");
                    assert!(outcome.absorbed.is_empty());
                }
                let live = shown(&a);
                for line in [120, 128, 129] {
                    assert_eq!(
                        live[line].as_deref(),
                        Some("S-few"),
                        "live, line {line}, {few_lines} shown, earlier lines: {earlier_lines}"
                    );
                }
                assert_eq!(live[0].as_deref(), Some("S-0"));
                a.finish(nobody(), &[(16, 60)], &[], &[], &|| false, &mut mint)
                    .expect("final pass");
                let saved = shown(&a);
                for line in (0..4).chain(120..130) {
                    assert_eq!(
                        saved[line].as_deref(),
                        Some("S-0"),
                        "saved, line {line}, {few_lines} shown, earlier lines: {earlier_lines}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_name_the_reader_gave_takes_a_group_where_it_shows_the_most() {
        // LUM-0330. The return of `a_returning_person_keeps_the_speaker_they_had`, ten lines
        // of 3 s: the first `named_lines` show a speaker the reader named, and the rest show
        // `rest`.
        let back = |named_lines: usize, rest: Option<&'static str>| {
            move |i: usize| {
                if i < 120 + named_lines {
                    Some("S-named".to_string())
                } else {
                    rest.map(str::to_string)
                }
            }
        };
        let folded = |named_lines: usize, rest: Option<&'static str>| {
            let mut a = a_person_back_after_the_window_moved_on(2, back(named_lines, rest));
            named(&mut a, &["S-named"]);
            live_pass(&mut a, minter()).absorbed
        };
        let into_the_name = |from: &str| (from.to_string(), "S-named".to_string());
        // Eight of ten and seven of ten: the name shows more than any unnamed speaker, so the
        // group is the name's, and both unnamed speakers are folded into it (four fifths was
        // asked before the seventh review, which left a name the reader gave on a return
        // losing the person's next lines).
        for named_lines in [8, 7] {
            assert_eq!(
                folded(named_lines, Some("S-again")),
                vec![into_the_name("S-0"), into_the_name("S-again")]
            );
        }
        // Three of ten under the name and seven under another new speaker: that speaker
        // shows the most, so the earlier lines stand for all the first speaker said.
        assert_eq!(
            folded(3, Some("S-again")),
            vec![("S-again".to_string(), "S-0".to_string())]
        );
        // Three lines under the name and seven that show nobody yet: the name is all the
        // group shows, so the name leads it, and its three lines (9 s) hold more than the
        // first speaker's two earlier lines (6 s): the group is the name's, and the first
        // speaker is folded into it. Lines that show nobody do not count against a name the
        // reader gave. With the shipped six earlier lines the first speaker's hold more, and
        // nothing is folded (`a_name_the_window_shows_alone_keeps_the_meeting_as_today_at_stop`).
        assert_eq!(folded(3, None), vec![into_the_name("S-0")]);
    }

    #[test]
    fn an_earlier_line_the_pass_took_but_placed_nowhere_does_not_stand_in_for_its_speaker() {
        // LUM-0330. Six lines of 3 s, one unit each, as the runtime builds them. Lines 0 to 2
        // and line 5 show "S-old", lines 3 and 4 "S-other". The window starts at line 3, the
        // pass also took lines 0 and 1 as S-old's earlier lines, and line 2 is outside it.
        let meeting = || {
            let mut a = attributor(&[
                (0, 3_000),
                (3_000, 6_000),
                (6_000, 9_000),
                (9_000, 12_000),
                (12_000, 15_000),
                (15_000, 18_000),
            ]);
            let ids = ["S-old", "S-old", "S-old", "S-other", "S-other", "S-old"];
            for (row, id) in ids.into_iter().enumerate() {
                a.rows[row].display.displayed = Some(id.to_string());
            }
            a
        };
        // The grouping left both earlier lines without a group. Nothing the pass heard speaks
        // for line 2, so S-old is not folded on line 5 alone.
        let unplaced = [
            verdict(None, None),
            verdict(None, None),
            verdict(None, None),
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(0), None),
        ];
        let mut a = meeting();
        let outcome = a.settle_pass(20_000, false, 3, &[0, 1], &unplaced, minter());
        assert!(outcome.absorbed.is_empty());

        // Placed in that group, they stand for all S-old said, and S-old keeps it.
        let placed = [
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(None, None),
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(0), None),
        ];
        let mut a = meeting();
        let outcome = a.settle_pass(20_000, false, 3, &[0, 1], &placed, minter());
        assert_eq!(
            outcome.absorbed,
            vec![("S-other".to_string(), "S-old".to_string())]
        );
    }

    #[test]
    fn the_new_settings_change_nothing_while_a_meeting_fits_one_pass() {
        // LUM-0330. The meeting of `a_person_back_after_the_window_moved_on` with a window
        // that still holds all of it: four passes with the earlier lines and the small window
        // switched off, and four with both as shipped, return the same, leave the same on
        // every line and the same remembered voices, and take passes of the same size.
        let run = |earlier_lines: usize, recent_units: usize| {
            let mut a = long_meeting_of(130, 700, 3, back_after_a_silence, |i| {
                (i < 122).then(|| {
                    if i >= 120 {
                        "S-again".to_string()
                    } else {
                        format!("S-{}", back_after_a_silence(i))
                    }
                })
            });
            a.opts.earlier_lines = earlier_lines;
            a.opts.recent_units = recent_units;
            let mut mint = minter();
            let outcomes: Vec<PassOutcome> = (0..4).map(|_| live_pass(&mut a, &mut mint)).collect();
            (
                outcomes,
                shown(&a),
                a.id_voices.clone(),
                a.last_pass_units(),
                a.outgrown,
            )
        };
        assert_eq!(
            run(0, 0),
            run(
                row_attribution::EARLIER_LINES,
                row_attribution::RECENT_UNITS
            )
        );
    }

    #[test]
    fn what_was_heard_between_old_lines_is_kept_and_a_newer_reading_replaces_an_older_one() {
        // LUM-0330. The runtime reads what was heard between the newest `MAX_WINDOW_UNITS`
        // units and hands a pass all of it every time, so the latest reading of those replaces
        // the one before: the newest audio is first read at half length, and the full reading
        // can take a change of voice back. A reading that reaches back past those units is no
        // longer handed to any pass, and is kept.
        let who = |i: usize| i / 4 % 2;
        let mut a = long_meeting_of(MAX_WINDOW_UNITS + 20, 700, 2, who, |i| {
            Some(format!("S-{}", who(i)))
        });
        let mut pass = |apart: &[(usize, usize)], as_one: &[(usize, usize)]| {
            a.pass(
                i64::MAX / 2,
                nobody(),
                apart,
                as_one,
                &[],
                &|| false,
                minter(),
            )
            .expect("live pass");
            (
                a.heard_apart.iter().copied().collect::<Vec<_>>(),
                a.heard_as_one.iter().copied().collect::<Vec<_>>(),
            )
        };
        // Units 3 and 7 are older than the newest 700, 10 is and 40 is not, the rest are among
        // them. Pairs are kept earlier unit first.
        assert_eq!(
            pass(&[(7, 3), (40, 10), (25, 21)], &[(30, 26)]),
            (vec![(3, 7), (10, 40), (21, 25)], vec![(26, 30)])
        );
        // The next pass is told nothing of 21 and 25 any more, and the same of 26 and 30.
        assert_eq!(
            pass(&[], &[(26, 30)]),
            (vec![(3, 7), (10, 40)], vec![(26, 30)])
        );
    }

    #[test]
    fn two_speakers_heard_apart_once_stay_apart_until_heard_as_one_often_enough() {
        // LUM-0330, LUM-0322. Lines 0 to 3 are the first speaker's, 4 to 7 the second's.
        let who = |i: usize| i / 4 % 2;
        let mut a = long_meeting_of(16, 700, 2, who, |i| Some(format!("S-{}", who(i))));
        let apart = |a: &LiveRowAttributor| !a.speakers_heard_apart().is_empty();
        assert!(!apart(&a));
        a.heard_apart.insert((3, 4));
        assert!(apart(&a));
        // Readings inside one speaker say nothing about the pair.
        a.heard_as_one.extend([(0, 1), (4, 5)]);
        assert!(apart(&a));
        let between: Vec<(usize, usize)> = (0..4)
            .flat_map(|first| (4..8).map(move |second| (first, second)))
            .collect();
        let enough = row_attribution::LIVE_MIN_TURN_AGREEMENTS;
        a.heard_as_one.extend(between[..enough - 1].iter().copied());
        assert!(apart(&a));
        a.heard_as_one.insert(between[enough - 1]);
        assert!(!apart(&a));
        // Often enough, but no more often than they were heard apart: apart again.
        a.heard_apart
            .extend((8..12).flat_map(|first| (12..15).map(move |second| (first, second))));
        assert!(apart(&a));
    }

    /// LUM-0330. 130 lines of 3 s: the first forty are the first and second person by turns,
    /// the other ninety the second and third. Every line shows its own person's speaker. A
    /// live window of 40 lines lost the first person long ago, and they do not come back.
    fn a_person_gone_quiet() -> LiveRowAttributor {
        let who = |i: usize| if i < 40 { i / 4 % 2 } else { 1 + i / 4 % 2 };
        let mut a = long_meeting_of(130, 700, 3, who, |i| Some(format!("S-{}", who(i))));
        a.set_window_cap(40);
        a
    }

    #[test]
    fn a_quiet_speaker_keeps_their_name_and_voice_while_only_their_earlier_lines_are_heard() {
        // LUM-0330. The library named both speakers earlier in the meeting, and no library is
        // given now, so every group a pass decides is proposed no name. The second speaker is
        // in the window: their name is withdrawn after the passes that takes. The first is in
        // the pass by a few earlier lines only, there to say which speaker a group is: their
        // name and their remembered voice are not decided again from that handful.
        let mut a = a_person_gone_quiet();
        a.id_profiles.extend(
            [("S-0", "p-0"), ("S-1", "p-1")].map(|(id, p)| (id.to_string(), p.to_string())),
        );
        let remembered = vec![0.25f32; 256];
        a.id_voices.insert("S-0".to_string(), remembered.clone());
        let mut mint = minter();
        let mut evidence_for = std::collections::BTreeSet::new();
        for _ in 0..=NAME_PASSES_TO_WITHDRAW {
            let outcome = live_pass(&mut a, &mut mint);
            evidence_for.extend(outcome.evidence.into_iter().map(|(id, _, _)| id));
        }
        assert_eq!(a.id_profiles.get("S-0").map(String::as_str), Some("p-0"));
        assert_eq!(a.id_profiles.get("S-1"), None);
        assert_eq!(a.id_voices.get("S-0"), Some(&remembered));
        assert!(evidence_for.contains("S-1") && !evidence_for.contains("S-0"));
    }

    #[test]
    fn a_heard_change_of_voice_in_the_window_still_counts_with_earlier_lines_in_the_pass() {
        // LUM-0330, LUM-0303. Units are handed to the pass by their place in it, and the
        // earlier lines shift every place in the window. The last two lines are look-alike
        // voices the speaker model takes for one person; only the change of voice heard
        // between them keeps them apart, and it is given by their place in the meeting.
        let meeting = || {
            let mut a = a_person_back_after_the_window_moved_on(6, |_| None);
            let look_alike = |cosine: f32| {
                let mut v = vec![0.0f32; 256];
                v[200] = cosine;
                v[201] = (1.0 - cosine * cosine).sqrt();
                v
            };
            for (unit, cosine) in [(126, 1.0), (127, 1.0), (128, 0.62), (129, 0.62)] {
                a.units[unit].observation = Some(RowObservation {
                    embedding: look_alike(cosine),
                    voiced: 48_000,
                });
            }
            a
        };
        let mut one = meeting();
        live_pass(&mut one, minter());
        assert!(shown(&one)[127].is_some());
        assert_eq!(shown(&one)[127], shown(&one)[128]);

        let mut apart = meeting();
        apart
            .pass(
                460_000,
                nobody(),
                &[(127, 128)],
                &[],
                &[],
                &|| false,
                minter(),
            )
            .expect("live pass");
        assert!(shown(&apart)[127].is_some() && shown(&apart)[128].is_some());
        assert_ne!(shown(&apart)[127], shown(&apart)[128]);
    }

    #[test]
    fn a_pass_at_stop_that_is_stopped_changes_no_line() {
        // On a long meeting the pass at Stop is several passes. Told to stop (Stop has given up
        // waiting for it), it stops between them with every line as it was.
        let mut a = long_two_person_meeting(120, 40, shown_as_two(60));
        let before = shown(&a);
        let refused = a
            .finish(nobody(), &[], &[], &[], &|| true, minter())
            .map(|_| ())
            .expect_err("a stopped pass is refused");
        assert_eq!(refused.0, "cancelled");
        assert_eq!(shown(&a), before);
    }

    #[test]
    fn rows_before_the_window_keep_what_they_show() {
        let mut a = attributor(&[(0, 3000), (3000, 6000), (6000, 9000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[
                verdict(Some(0), None),
                verdict(Some(1), None),
                verdict(Some(0), None),
            ],
            &mut mint,
        );
        let before = shown(&a);
        // A later pass that only re-clusters the last unit, and disagrees
        // about everything, can only move that unit's row.
        let v = [
            verdict(None, None),
            verdict(None, None),
            verdict(Some(0), None),
        ];
        for _ in 0..3 {
            a.settle(12_000, false, 2, &v, &mut mint);
        }
        assert_eq!(shown(&a)[..2], before[..2]);
    }

    #[test]
    fn a_pass_reports_each_speakers_voice() {
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        a.observe_unit(
            0,
            Some(RowObservation {
                embedding: vec![1.0, 0.0],
                voiced: 16_000,
            }),
        );
        a.observe_unit(
            1,
            Some(RowObservation {
                embedding: vec![0.0, 2.0],
                voiced: 16_000,
            }),
        );
        let mut mint = minter();
        let out = a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(0), None)],
            &mut mint,
        );
        assert_eq!(out.evidence.len(), 1);
        let (id, centroid, count) = &out.evidence[0];
        assert_eq!(id, "S1");
        assert_eq!(*count, 2);
        let norm = centroid.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    /// A unit vector at the model's width, so cohort scoring sees realistic
    /// input: a fresh direction, or `voice` plus a little noise.
    fn embedding(state: &mut u64, voice: Option<&[f32]>) -> Vec<f32> {
        let mut v: Vec<f32> = (0..256)
            .map(|d| {
                *state ^= *state << 13;
                *state ^= *state >> 7;
                *state ^= *state << 17;
                let noise = (*state >> 40) as f32 / 16_777_216.0 * 2.0 - 1.0;
                voice.map_or(noise, |voice| voice[d] + 0.02 * noise)
            })
            .collect();
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter_mut().for_each(|x| *x /= norm);
        v
    }

    #[test]
    fn a_full_window_of_one_voice_is_admitted_and_attributed() {
        let mut state = 0x0287_u64;
        let voice = embedding(&mut state, None);
        let profiles: Vec<row_attribution::LibraryProfile> = (0..5)
            .map(|p| {
                let v = if p == 0 {
                    voice.clone()
                } else {
                    embedding(&mut state, None)
                };
                (format!("p{p}"), v)
            })
            .collect();
        let negatives: Vec<row_attribution::LibraryProfile> = (0..20)
            .map(|k| (format!("p{}", 1 + k % 4), embedding(&mut state, None)))
            .collect();
        let typical = LibraryEvidence {
            profiles: &profiles,
            negatives: &negatives[..19],
        };
        let spans: Vec<(i64, i64)> = (0..MAX_WINDOW_UNITS as i64)
            .map(|i| (i * 4_000, i * 4_000 + 3_000))
            .collect();
        let mut a = attributor(&spans);
        for u in 0..MAX_WINDOW_UNITS {
            a.observe_unit(
                u,
                Some(RowObservation {
                    embedding: embedding(&mut state, Some(&voice)),
                    voiced: 48_000,
                }),
            );
            a.close_unit(u);
        }
        assert_eq!(a.window_start(typical, MAX_WINDOW_UNITS), 0);
        let larger = LibraryEvidence {
            profiles: &profiles,
            negatives: &negatives,
        };
        assert!(a.window_start(larger, MAX_WINDOW_UNITS) > 0);

        // Every step merges, which is the linkage's heaviest shape.
        let outcome = a
            .pass(i64::MAX / 4, typical, &[], &[], &[], &|| false, minter())
            .expect("a full window fits the pass's work budget");
        assert_eq!(outcome.minted, ["S1"]);
        assert_eq!(outcome.names, [("S1".to_owned(), Some("p0".to_owned()))]);
        assert!(shown(&a).iter().all(|s| s.as_deref() == Some("S1")));

        // A slow machine narrows live passes; the pass at Stop stays whole.
        a.set_window_cap(100);
        a.pass(i64::MAX / 4, typical, &[], &[], &[], &|| false, minter())
            .expect("narrowed pass");
        assert!(!a.last_pass_covered_all());
        a.finish(typical, &[], &[], &[], &|| false, minter())
            .expect("final pass");
        assert!(a.last_pass_covered_all());
    }

    #[test]
    fn a_growing_unit_keeps_its_voice_until_the_new_span_is_heard() {
        let mut a = LiveRowAttributor::new(Opts::default());
        let u = a.push_unit(0, 1000);
        let first = RowObservation {
            embedding: vec![1.0],
            voiced: 16_000,
        };
        a.observe_unit(u, Some(first.clone()));
        a.extend_unit(u, 900);
        assert_eq!(a.units()[u].end_ms, 1000, "a unit never shrinks");
        a.extend_unit(u, 2000);
        assert_eq!(a.units()[u].end_ms, 2000);
        assert_eq!(a.units()[u].observation.as_ref(), Some(&first));
        // Re-observing the grown span with no usable audio keeps the old voice
        // rather than leaving the unit with none (at Stop that emptied names
        // the reader could already see).
        a.observe_unit(u, None);
        assert_eq!(a.units()[u].observation.as_ref(), Some(&first));
        let grown = RowObservation {
            embedding: vec![0.5],
            voiced: 32_000,
        };
        a.observe_unit(u, Some(grown.clone()));
        assert_eq!(a.units()[u].observation.as_ref(), Some(&grown));
    }

    #[test]
    fn a_look_alike_shows_under_a_quiet_speaker_the_reader_named_until_stop() {
        // LUM-0330, the sixth review's first test, kept to record what the measured form
        // does. The meeting of
        // `a_look_alike_with_no_home_shows_under_the_quiet_one_until_stop`, except that
        // the reader named the first speaker while it talked: the app fixes every line the
        // speaker has under the name, and each says whose voice the name is
        // (`sync_corrections`). The return comes up under the name, as it does unnamed. The
        // rule that kept it out was measured on meetings nobody names and cost more than it
        // gave; the bench cannot name speakers yet, so a rule for named speakers alone is
        // LUM-0340.
        let who = |i: usize| usize::from(i >= 100 || matches!(i, 5 | 15 | 25));
        let after = |earlier_lines: usize| {
            let mut a = look_alikes(110, who, |i| (i < 40).then(|| format!("S-{}", who(i))), 30);
            a.opts.earlier_lines = earlier_lines;
            renamed(&mut a, "S-0", (0..40).filter(|&i| who(i) == 0));
            named(&mut a, &["S-0"]);
            for (id, unit) in [("S-0", 0), ("S-1", 5)] {
                let remembered = a.units[unit]
                    .observation
                    .as_ref()
                    .expect("heard")
                    .embedding
                    .clone();
                a.id_voices.insert(id.to_string(), remembered);
            }
            for unit in 40..100 {
                a.units[unit].observation = None;
            }
            let mut mint = minter();
            for _ in 0..3 {
                a.pass(390_000, nobody(), &[(4, 5)], &[], &[], &|| false, &mut mint)
                    .expect("live pass");
            }
            (shown(&a)[100..].to_vec(), a.left_to_window)
        };
        let (today, _) = after(0);
        let (with_earlier_lines, left_out) = after(row_attribution::EARLIER_LINES);
        assert!(today.iter().all(|line| line.as_deref() != Some("S-0")));
        assert!(with_earlier_lines
            .iter()
            .all(|line| line.as_deref() == Some("S-0")));
        assert_eq!(left_out, (0, [0; 3]));
    }

    #[test]
    fn a_line_the_reader_fixed_says_nothing_where_any_other_earlier_line_would() {
        // LUM-0330 review 6. `a_look_alike_with_three_lines_shown_and_one_just_said_keeps_them`
        // with the quiet look-alike named by the reader. Lines 0 to 9 show "S-0" and were fixed
        // under the name (8 and 9 are the earlier lines the pass took). Lines 10 to 12 show the
        // other look-alike, "S-1", heard apart from S-0 between lines 9 and 10; lines 13 to 15
        // are S-1's too, new, and show nobody yet. One group.
        let after = |earlier: &[usize]| {
            let spans: Vec<(i64, i64)> = (0..16).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
            let mut a = attributor(&spans);
            for line in 0..13 {
                let id = if line < 10 { "S-0" } else { "S-1" };
                a.rows[line].display.displayed = Some(id.to_string());
            }
            renamed(&mut a, "S-0", 0..10);
            named(&mut a, &["S-0"]);
            a.opts.earlier_lines = if earlier.is_empty() {
                0
            } else {
                row_attribution::EARLIER_LINES
            };
            a.heard_apart.insert((9, 10));
            let one_group: Vec<RowVerdict> = (0..16)
                .map(|unit| match unit {
                    8 | 9 if !earlier.is_empty() => verdict(Some(0), None),
                    12..=15 => verdict(Some(0), None),
                    _ => verdict(None, None),
                })
                .collect();
            let mut mint = minter();
            for pass in 0..2_i64 {
                a.settle_pass(
                    49_000 + pass * 1_000,
                    false,
                    12,
                    earlier,
                    &one_group,
                    &mut mint,
                );
            }
            (shown(&a)[12..].to_vec(), a.left_to_window)
        };
        let (today, _) = after(&[]);
        assert!(today.iter().all(|line| line.as_deref() == Some("S-1")));
        let (with_earlier_lines, left_out) = after(&[8, 9]);
        // The window's lines in the group show only S-1, heard apart from S-0: outranked.
        assert!(left_out.1[2] > 0);
        assert_eq!(with_earlier_lines, today);
    }

    #[test]
    fn a_talkers_remembered_voice_takes_in_a_quiet_speaker_the_reader_named() {
        // LUM-0330, the sixth review's fifth test, kept to record what the measured form
        // does. `a_talkers_remembered_voice_takes_in_a_quiet_look_alikes_earlier_lines` with
        // the quiet look-alike named by the reader, so its lines are fixed: the blend is the
        // same (LUM-0340 is the follow-up).
        let who = |i: usize| usize::from(i >= 43);
        let mut talker = vec![0.0f32; 256];
        talker[200] = 0.62;
        talker[201] = (1.0f32 - 0.62 * 0.62).sqrt();
        for earlier_lines in [0, row_attribution::EARLIER_LINES] {
            let mut a = look_alikes(60, who, |i| Some(format!("S-{}", who(i))), 20);
            a.opts.earlier_lines = earlier_lines;
            renamed(&mut a, "S-0", 0..43);
            named(&mut a, &["S-0"]);
            a.pass(
                215_000,
                nobody(),
                &[(42, 43)],
                &[],
                &[],
                &|| false,
                minter(),
            )
            .expect("live pass");
            let voice = a.id_voices.get("S-1").expect("the talker's voice");
            let alike: f32 = voice.iter().zip(&talker).map(|(x, y)| x * y).sum();
            if earlier_lines == 0 {
                assert!(alike > 0.999, "earlier lines: {earlier_lines}, {alike}");
            } else {
                assert!(
                    (0.95..0.99).contains(&alike),
                    "earlier lines: {earlier_lines}, {alike}"
                );
            }
        }
    }

    #[test]
    fn a_speaker_whose_every_earlier_line_was_placed_nowhere_is_not_folded_on_one_line() {
        // LUM-0330 review 6. `an_earlier_line_the_pass_took_but_placed_nowhere_does_not_stand_
        // in_for_its_speaker` without the line outside the pass: lines 0 and 1 show "S-old" and
        // are the earlier lines the pass took and placed nowhere, lines 2 and 3 show "S-other",
        // and line 4, in their group, shows S-old.
        let mut a = attributor(&[
            (0, 3_000),
            (3_000, 6_000),
            (6_000, 9_000),
            (9_000, 12_000),
            (12_000, 15_000),
        ]);
        let ids = ["S-old", "S-old", "S-other", "S-other", "S-old"];
        for (row, id) in ids.into_iter().enumerate() {
            a.rows[row].display.displayed = Some(id.to_string());
        }
        let unplaced = [
            verdict(None, None),
            verdict(None, None),
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(0), None),
        ];
        let outcome = a.settle_pass(17_000, false, 2, &[0, 1], &unplaced, minter());
        assert!(outcome.absorbed.is_empty());
    }

    #[test]
    fn a_return_whose_last_lines_sit_in_the_earlier_lines_share_gets_a_new_speaker() {
        // LUM-0330, the sixth review's fourth test, kept to record what the measured form
        // does. Two look-alikes, heard apart between lines 8 and 9 (line 8 is in no pass). The
        // second also spoke lines 82 and 83, and is back for the last ten lines, which show
        // nobody yet. Recall cannot tell look-alikes apart, which the two equal remembered
        // voices stand for. A window of 30 lines starts at line 80 and holds lines 82 and 83:
        // without earlier lines the return is grouped with those two and is the second
        // speaker's. With earlier lines the window starts at line 90, since ten of the thirty
        // went to earlier lines, and those say nothing between two speakers heard apart: the
        // return gets a new speaker.
        //
        // Taking the earlier lines beside the window, and not out of its share, gives the
        // answer of a pass without them here. It was measured on the long reference meetings
        // and put more speech under a wrong speaker (LUM-0330, the lab table of 2026-10-14),
        // with up to a third more lines in every pass. So the share stays, and this case is its
        // cost.
        let who =
            |i: usize| usize::from(i >= 100 || matches!(i, 82 | 83) || (i < 40 && i % 5 == 4));
        let after = |earlier_lines: usize| {
            let mut a = look_alikes(
                110,
                who,
                |i| match i {
                    0..=39 | 82 | 83 => Some(format!("S-{}", who(i))),
                    _ => None,
                },
                30,
            );
            a.opts.earlier_lines = earlier_lines;
            for unit in (40..100).filter(|&unit| !matches!(unit, 82 | 83)) {
                a.units[unit].observation = None;
            }
            let remembered = a.units[100]
                .observation
                .as_ref()
                .expect("heard")
                .embedding
                .clone();
            for id in ["S-0", "S-1"] {
                a.id_voices.insert(id.to_string(), remembered.clone());
            }
            let mut mint = minter();
            let mut minted = Vec::new();
            for _ in 0..3 {
                let outcome = a
                    .pass(390_000, nobody(), &[(8, 9)], &[], &[], &|| false, &mut mint)
                    .expect("live pass");
                minted.extend(outcome.minted);
            }
            (minted, shown(&a)[100..].to_vec())
        };
        let (minted, lines) = after(0);
        assert!(minted.is_empty());
        assert!(lines.iter().all(|line| line.as_deref() == Some("S-1")));
        let (minted, lines) = after(row_attribution::EARLIER_LINES);
        assert_eq!(minted.len(), 1);
        assert!(lines.iter().all(|line| line.as_ref() == minted.first()));
    }

    #[test]
    fn a_groups_voice_takes_every_unit_placed_in_it_from_a_line_placed_nowhere_too() {
        // LUM-0330, kept to record what the measured form does. Lines 1 and 2 are the window:
        // one voice, one group, shown under "S-w". Line 0 shows S-w too and is the earlier
        // line the pass took. It lies over two units: a third of it over unit 0, which the
        // pass put in the window's group, and the rest over unit 1, which it put in none. So
        // the line is in no group and says nothing, but the other voice heard on unit 0 is
        // part of the voice remembered for S-w: a group's voice is made of every unit placed
        // in it. Leaving such units out was measured and made the long reference meetings
        // worse at the bench's smallest window (LUM-0330, the 60-line table of 2026-10-14).
        let mut a = LiveRowAttributor::new(Opts::default());
        a.set_display_rules(immediate_rules());
        let early = [a.push_unit(0, 1_000), a.push_unit(1_000, 3_000)];
        a.commit_row(
            "r0",
            0,
            3_000,
            vec![(early[0], 1_000), (early[1], 2_000)],
            3_000,
            Some("S-w".to_string()),
        );
        for (line, start) in [60_000_i64, 63_000].into_iter().enumerate() {
            let unit = a.push_unit(start, start + 3_000);
            a.commit_row(
                &format!("r{}", line + 1),
                start,
                start + 3_000,
                vec![(unit, 3_000)],
                start + 3_000,
                Some("S-w".to_string()),
            );
        }
        for unit in 0..4 {
            a.observe_unit(
                unit,
                Some(RowObservation {
                    embedding: voice(if unit < 2 { 9 } else { 7 }),
                    voiced: 48_000,
                }),
            );
        }
        let groups = [
            verdict(Some(0), None),
            verdict(None, None),
            verdict(Some(0), None),
            verdict(Some(0), None),
        ];
        a.settle_pass(70_000, false, 2, &[0, 1], &groups, minter());
        let remembered = a.id_voices.get("S-w").expect("the window's speaker");
        let alike: f32 = remembered.iter().zip(&voice(7)).map(|(x, y)| x * y).sum();
        assert!((0.85..0.95).contains(&alike), "{alike}");
    }

    #[test]
    fn a_talker_whose_earlier_lines_are_a_group_apart_gets_a_second_speaker() {
        // LUM-0330, the sixth review's third test, kept to record what the measured form
        // does. One person, "S-a", who never stopped talking; nobody else is in the pass and
        // nobody was heard apart from anybody. Lines 0 to 5 are before the window (0 and 1
        // are the earlier lines the pass took), lines 6 to 9 are in it, and all ten show S-a.
        // The pass grouped the two earlier lines apart from the four in the window.
        //
        // The earlier lines stand for all S-a said before the pass, so their group is S-a's,
        // and the window's group gets a new speaker: the talker shows as two speakers until a
        // later pass or Stop joins them. A pass cannot tell this from its mirror, in which
        // the lines in the window are another person's, shown under S-a by a mistake that
        // spread, and S-a's earlier lines are the only thing that says so. The mirror is the
        // common case on the long reference meetings. Both rules that keep S-a on the
        // window's lines here were measured, and both put more speech under a wrong speaker
        // (LUM-0330, the lab table of 2026-10-14): an earlier line saying nothing when the window
        // shows its speaker mostly in another group, and an earlier line saying nothing in a
        // group that holds no line the pass decides.
        let after = |earlier: &[usize]| {
            let spans: Vec<(i64, i64)> = (0..10).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
            let mut a = attributor(&spans);
            for line in 0..10 {
                a.rows[line].display.displayed = Some("S-a".to_string());
            }
            a.opts.earlier_lines = if earlier.is_empty() {
                0
            } else {
                row_attribution::EARLIER_LINES
            };
            let groups: Vec<RowVerdict> = (0..10)
                .map(|unit| match unit {
                    0 | 1 if !earlier.is_empty() => verdict(Some(1), None),
                    6..=9 => verdict(Some(0), None),
                    _ => verdict(None, None),
                })
                .collect();
            let mut mint = minter();
            let mut minted = Vec::new();
            for pass in 0..4_i64 {
                let outcome =
                    a.settle_pass(31_000 + pass * 1_000, false, 6, earlier, &groups, &mut mint);
                minted.extend(outcome.minted);
            }
            (minted, shown(&a))
        };
        let (minted, lines) = after(&[]);
        assert!(minted.is_empty());
        assert!(lines.iter().all(|line| line.as_deref() == Some("S-a")));
        let (minted, lines) = after(&[0, 1]);
        assert_eq!(minted.len(), 1);
        assert!(lines[..6].iter().all(|line| line.as_deref() == Some("S-a")));
        assert!(lines[6..]
            .iter()
            .all(|line| line.as_ref() == minted.first()));
    }
    #[test]
    fn a_speaker_whose_one_earlier_line_can_never_be_a_home_is_not_looked_for_by_voice() {
        // LUM-0330, the seventh review's first test, turned round to record what the measured
        // form does. "S-one" said one 12 s line (one unit), two others talked 120 lines by
        // turns of four, and S-one is back for ten lines that show nobody yet. A home needs two
        // units, so S-one's earlier line says nothing, yet it makes S-one a speaker the pass
        // has: the voice remembered for S-one is not tried, and the return gets a new speaker.
        // Without earlier lines the remembered voice brings S-one back. Leaving a speaker heard
        // on one unit out of the earlier lines, with the units dealt to at most half as many
        // speakers, was built and measured, and put up to 9 points more of the speech under a
        // wrong speaker on a long reference meeting (`earlier_units`); the first half alone is
        // not decided, and LUM-0341 follows the case up.
        let run = |earlier_lines: usize| {
            let mut a = LiveRowAttributor::new(Opts::default());
            a.set_display_rules(immediate_rules());
            a.opts.earlier_lines = earlier_lines;
            let mut state = 0x0330_u64;
            let people: Vec<Vec<f32>> = (0..3).map(|_| embedding(&mut state, None)).collect();
            let mut start = 0_i64;
            for i in 0..131_usize {
                let (who, len) = match i {
                    0 => (0, 12_000),
                    1..=120 => (1 + (i - 1) / 4 % 2, 3_000),
                    _ => (0, 3_000),
                };
                let (s, e) = (start, start + len);
                start = e + 500;
                let unit = a.push_unit(s, e);
                let shows = match i {
                    0 => Some("S-one".to_string()),
                    1..=120 => Some(format!("S-{who}")),
                    _ => None,
                };
                a.commit_row(&format!("r{i}"), s, e, vec![(unit, e - s)], e, shows);
                a.observe_unit(
                    unit,
                    Some(RowObservation {
                        embedding: embedding(&mut state, Some(&people[who])),
                        voiced: usize::try_from(len * 16).expect("samples"),
                    }),
                );
            }
            let remembered = a.units[0]
                .observation
                .as_ref()
                .expect("heard")
                .embedding
                .clone();
            a.id_voices.insert("S-one".to_string(), remembered);
            a.set_window_cap(40);
            let mut mint = minter();
            let mut minted = Vec::new();
            for _ in 0..3 {
                let outcome = a
                    .pass(i64::MAX / 4, nobody(), &[], &[], &[], &|| false, &mut mint)
                    .expect("live pass");
                minted.extend(outcome.minted);
            }
            (minted, shown(&a)[121..].to_vec())
        };
        let today = run(0);
        assert!(today.0.is_empty());
        assert!(today.1.iter().all(|line| line.as_deref() == Some("S-one")));
        let (minted, lines) = run(row_attribution::EARLIER_LINES);
        assert_eq!(minted.len(), 1);
        assert!(lines.iter().all(|line| line.as_ref() == minted.first()));
    }

    #[test]
    fn a_name_the_reader_gave_on_the_return_keeps_the_persons_next_lines() {
        // LUM-0330, the seventh review's second test. The reader renamed the return's speaker
        // while it held lines 120 to 125; lines 126 to 128 show another new speaker and line
        // 129 is new. The name holds two thirds.
        let back = |i: usize| match i {
            120..=125 => Some("S-named".to_string()),
            126..=128 => Some("S-again".to_string()),
            _ => None,
        };
        let run = |earlier_lines: usize| {
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
            renamed(&mut a, "S-named", 120..=125);
            named(&mut a, &["S-named"]);
            let mut mint = minter();
            for _ in 0..6 {
                live_pass(&mut a, &mut mint);
            }
            shown(&a)[120..].to_vec()
        };
        let today = run(0);
        assert!(today.iter().all(|line| line.as_deref() == Some("S-named")));
        assert_eq!(run(row_attribution::EARLIER_LINES), today);
    }

    #[test]
    fn a_look_alike_whose_earlier_lines_have_no_home_shows_under_the_quiet_one_until_stop() {
        // LUM-0330, the seventh review's third test, kept to record what the measured form does.
        // "S-a" said lines 0 to 3, "S-b" lines 4 to 9 (18 s), heard apart between 3 and 4; all
        // ten are earlier lines. S-b is back (10 to 13, nobody yet). Four of S-b's lines sit with
        // S-a's and the return, two apart: two thirds, so S-b has no home, S-a's lines speak, and
        // the return shows S-a. Nothing in a later live pass changes that; Stop or the reader
        // does. The rule that kept such a return off S-a (by the voices remembered for the two)
        // was measured and put up to 40 points more speech under a wrong speaker on the long
        // reference meetings (LUM-0330, the 60-line table of 2026-10-14; LUM-0340 is the
        // follow-up).
        let after = |earlier: &[usize]| {
            let spans: Vec<(i64, i64)> = (0..14).map(|i| (i * 3_000, i * 3_000 + 3_000)).collect();
            let mut a = attributor(&spans);
            for line in 0..10 {
                let id = if line < 4 { "S-a" } else { "S-b" };
                a.rows[line].display.displayed = Some(id.to_string());
            }
            a.heard_apart.insert((3, 4));
            let taken = !earlier.is_empty();
            let groups: Vec<RowVerdict> = (0..14)
                .map(|unit| match unit {
                    0..=7 if taken => verdict(Some(0), None),
                    8 | 9 if taken => verdict(Some(1), None),
                    10..=13 => verdict(Some(0), None),
                    _ => verdict(None, None),
                })
                .collect();
            let mut mint = minter();
            for pass in 0..2_i64 {
                a.settle_pass(
                    43_000 + pass * 1_000,
                    false,
                    10,
                    earlier,
                    &groups,
                    &mut mint,
                );
            }
            shown(&a)[10..].to_vec()
        };
        let today = after(&[]);
        assert!(today
            .iter()
            .all(|line| line.is_some() && line.as_deref() != Some("S-a")));
        let with_earlier_lines = after(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert!(
            with_earlier_lines
                .iter()
                .all(|line| line.as_deref() == Some("S-a")),
            "{with_earlier_lines:?}"
        );
    }

    #[test]
    fn a_pass_over_the_whole_meeting_reports_every_groups_voice_as_main_does() {
        // LUM-0330, the seventh review's fourth test. Unit 3 lies under no line. Its group is
        // named "p", which "S-x" carries, and S-x's own line sits in S-a's group, so the mapping
        // gives the named group to S-x.
        let mut a = attributor(&[(0, 3_000), (3_000, 6_000), (6_000, 9_000)]);
        a.push_unit(9_000, 12_000);
        observed(&mut a, &voice(7));
        for (line, id) in ["S-x", "S-a", "S-a"].into_iter().enumerate() {
            a.rows[line].display.displayed = Some(id.to_string());
        }
        a.id_profiles.insert("S-x".to_string(), "p".to_string());
        let verdicts = [
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(0), None),
            verdict(Some(1), Some("p")),
        ];
        let outcome = a.settle(13_000, false, 0, &verdicts, minter());
        assert!(outcome
            .evidence
            .iter()
            .any(|(id, _, _)| id.as_str() == "S-x"));
    }

    #[test]
    fn with_same_speaker_readings_off_one_heard_change_keeps_two_speakers_apart() {
        // LUM-0330, the seventh review's sixth test.
        let who = |i: usize| i / 4 % 2;
        let mut a = long_meeting_of(16, 700, 2, who, |i| Some(format!("S-{}", who(i))));
        a.opts.turn_agreements = false;
        a.heard_apart.insert((3, 4));
        a.heard_as_one
            .extend((0..4).flat_map(|first| (4..8).map(move |second| (first, second))));
        assert!(!a.speakers_heard_apart().is_empty());
    }

    #[test]
    fn a_raised_minimum_for_same_speaker_readings_counts_for_speakers_heard_apart_too() {
        // Review 8. A live pass lets same-speaker readings outvote a heard change of voice only
        // from max(min_turn_agreements, live_min_turn_agreements) of them. Sixteen are not
        // enough at twenty, so the pass keeps the two apart, and so should the earlier lines.
        let who = |i: usize| i / 4 % 2;
        let mut a = long_meeting_of(16, 700, 2, who, |i| Some(format!("S-{}", who(i))));
        a.opts.min_turn_agreements = 20;
        a.heard_apart.insert((3, 4));
        a.heard_as_one
            .extend((0..4).flat_map(|first| (4..8).map(move |second| (first, second))));
        assert!(!a.speakers_heard_apart().is_empty());
    }

    #[test]
    fn a_name_the_reader_gave_early_on_the_return_shows_the_old_speaker_until_stop() {
        // Review 8, its first test turned round to record what the code does. The reader
        // renamed the return's speaker when it held lines 120 to 122, and lines 123 to 129 show
        // nobody yet. The name leads the group, but its three fixed lines hold 9 s, and the
        // first speaker's five earlier lines, weighed as themselves, hold 15 s: the group is
        // the first speaker's, and while recording the person's next seven lines show the
        // first speaker, where without earlier lines they show the name. Stop decides the
        // whole meeting again and saves every line of the person under the name, as it does
        // without earlier lines. The two ways offered to give the name those lines while
        // recording were measured on long meetings with a rename, and each put a run more
        // than a point further under a wrong speaker (LUM-0330, the note on the eighth review).
        let back = |i: usize| (i <= 122).then(|| "S-named".to_string());
        let run = |earlier_lines: usize| {
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
            renamed(&mut a, "S-named", 120..=122);
            named(&mut a, &["S-named"]);
            let mut mint = minter();
            for _ in 0..6 {
                assert!(live_pass(&mut a, &mut mint).absorbed.is_empty());
            }
            let live = shown(&a);
            a.finish(nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("final pass");
            (live, shown(&a))
        };
        let (live_today, saved_today) = run(0);
        assert!(
            live_today[120..]
                .iter()
                .all(|line| line.as_deref() == Some("S-named")),
            "{:?}",
            &live_today[120..]
        );
        let (live, saved) = run(row_attribution::EARLIER_LINES);
        assert!(
            live[120..123]
                .iter()
                .all(|line| line.as_deref() == Some("S-named")),
            "{:?}",
            &live[120..]
        );
        assert!(
            live[123..130]
                .iter()
                .all(|line| line.as_deref() == Some("S-0")),
            "{:?}",
            &live[120..]
        );
        assert_eq!(saved, saved_today);
        for line in [0, 32, 120, 129] {
            assert_eq!(
                saved[line].as_deref(),
                Some("S-named"),
                "saved, line {line}"
            );
        }
    }

    #[test]
    fn a_name_the_window_shows_alone_keeps_the_meeting_as_today_at_stop() {
        // Review 8, its second test turned round to record what the code does. The last case
        // of `a_name_the_reader_gave_takes_a_group_where_it_shows_the_most` (three lines under
        // the name, seven that show nobody yet) with the shipped number of earlier lines: the
        // first speaker has five, 15 s against the name's 9 s. The review asked that the first
        // speaker be folded into the name. The earlier lines hold more, so nothing is folded,
        // and while recording the seven lines show the first speaker, where without earlier
        // lines they show the name, whether a rename fixed the three lines or they only show
        // the name. Stop decides the whole meeting again and saves what it saves without
        // earlier lines: after a rename every line of the person under the name, with the name
        // only shown the return under the first speaker (LUM-0328). This is one pass; over more
        // passes the three lines that only show the name move to the first speaker too
        // (`a_name_only_shown_on_the_return_loses_its_own_lines_while_recording`).
        let run = |earlier_lines: usize, rename: bool| {
            let back = |i: usize| (i < 123).then(|| "S-named".to_string());
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
            if rename {
                renamed(&mut a, "S-named", 120..=122);
            }
            named(&mut a, &["S-named"]);
            let mut mint = minter();
            let absorbed = live_pass(&mut a, &mut mint).absorbed;
            let live = shown(&a);
            a.finish(nobody(), &[], &[], &[], &|| false, &mut mint)
                .expect("final pass");
            (absorbed, live, shown(&a))
        };
        for rename in [true, false] {
            let (absorbed, live, saved) = run(row_attribution::EARLIER_LINES, rename);
            assert!(absorbed.is_empty(), "rename {rename}: {absorbed:?}");
            assert!(
                live[120..123]
                    .iter()
                    .all(|line| line.as_deref() == Some("S-named")),
                "rename {rename}: {:?}",
                &live[120..]
            );
            assert!(
                live[123..]
                    .iter()
                    .all(|line| line.as_deref() == Some("S-0")),
                "rename {rename}: {:?}",
                &live[120..]
            );
            assert_eq!(live[0].as_deref(), Some("S-0"));
            let (_, live_today, saved_today) = run(0, rename);
            assert!(
                live_today[120..]
                    .iter()
                    .all(|line| line.as_deref() == Some("S-named")),
                "rename {rename}: {:?}",
                &live_today[120..]
            );
            assert_eq!(saved, saved_today, "rename {rename}");
            let person = if rename { "S-named" } else { "S-0" };
            for line in [0, 32, 120, 129] {
                assert_eq!(
                    saved[line].as_deref(),
                    Some(person),
                    "saved, line {line}, rename {rename}"
                );
            }
        }
    }

    #[test]
    fn a_name_holding_more_than_the_earlier_lines_loses_to_the_old_speakers_own_return_lines() {
        // Review 9. Lines 120 and 121 of the return show the first speaker. The reader renamed
        // the speaker of lines 122 to 127 (18 s, more than the first speaker's five earlier lines,
        // 15 s); 128 and 129 show nobody yet. The first speaker's two lines of the return vote
        // beside its earlier lines (21 s): the group stays its own and nothing is folded.
        let back = |i: usize| match i {
            120 | 121 => Some("S-0".to_string()),
            122..=127 => Some("S-named".to_string()),
            _ => None,
        };
        let run = |earlier_lines: usize| {
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
            renamed(&mut a, "S-named", 122..=127);
            named(&mut a, &["S-named"]);
            let absorbed = live_pass(&mut a, minter()).absorbed;
            (absorbed, shown(&a)[120..].to_vec())
        };
        let (absorbed, today) = run(0);
        assert_eq!(absorbed, vec![("S-0".to_string(), "S-named".to_string())]);
        assert!(
            today.iter().all(|line| line.as_deref() == Some("S-named")),
            "{today:?}"
        );
        let (absorbed, live) = run(row_attribution::EARLIER_LINES);
        assert!(absorbed.is_empty(), "{absorbed:?}");
        assert_eq!(
            live[8..].to_vec(),
            vec![Some("S-0".to_string()); 2],
            "{live:?}"
        );
    }

    #[test]
    fn a_rename_eight_lines_into_a_return_loses_to_long_earlier_lines() {
        // Review 9. The meeting of `a_person_back_after_the_window_moved_on`, with the first
        // person's lines before the silence 9 s long. Earlier lines are a speaker's longest-heard,
        // so the five the pass takes hold 45 s. The reader renamed the return's speaker after
        // eight lines (24 s); 128 and 129 show nobody yet.
        let run = |earlier_lines: usize| {
            let mut a = LiveRowAttributor::new(Opts::default());
            a.set_display_rules(immediate_rules());
            a.opts.earlier_lines = earlier_lines;
            let mut state = 0x0328_u64;
            let people: Vec<Vec<f32>> = (0..3).map(|_| embedding(&mut state, None)).collect();
            let mut start = 0_i64;
            for i in 0..130_usize {
                let who = back_after_a_silence(i);
                let len: i64 = if who == 0 && i < 40 { 9_000 } else { 3_000 };
                let (s, e) = (start, start + len);
                start = e + 500;
                let unit = a.push_unit(s, e);
                let shows = match i {
                    0..=119 => Some(format!("S-{who}")),
                    120..=127 => Some("S-named".to_string()),
                    _ => None,
                };
                a.commit_row(&format!("r{i}"), s, e, vec![(unit, e - s)], e, shows);
                a.observe_unit(
                    unit,
                    Some(RowObservation {
                        embedding: embedding(&mut state, Some(&people[who])),
                        voiced: usize::try_from(len * 16).expect("samples"),
                    }),
                );
            }
            a.set_window_cap(40);
            renamed(&mut a, "S-named", 120..=127);
            named(&mut a, &["S-named"]);
            let mut mint = minter();
            for _ in 0..3 {
                a.pass(700_000, nobody(), &[], &[], &[], &|| false, &mut mint)
                    .expect("live pass");
            }
            shown(&a)[128..].to_vec()
        };
        assert_eq!(run(0), vec![Some("S-named".to_string()); 2]);
        assert_eq!(
            run(row_attribution::EARLIER_LINES),
            vec![Some("S-0".to_string()); 2]
        );
    }

    #[test]
    fn a_name_only_shown_on_the_return_loses_its_own_lines_while_recording() {
        // Review 9. `a_name_the_window_shows_alone_keeps_the_meeting_as_today_at_stop` without the
        // rename, over six passes: the three lines under the name are not fixed, and once enough
        // passes agree they move to the first speaker too. Without earlier lines all ten keep it.
        let run = |earlier_lines: usize| {
            let back = |i: usize| (i < 123).then(|| "S-named".to_string());
            let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
            named(&mut a, &["S-named"]);
            let mut mint = minter();
            for _ in 0..6 {
                assert!(live_pass(&mut a, &mut mint).absorbed.is_empty());
            }
            shown(&a)[120..].to_vec()
        };
        assert!(run(0).iter().all(|line| line.as_deref() == Some("S-named")));
        let live = run(row_attribution::EARLIER_LINES);
        assert!(
            live.iter().all(|line| line.as_deref() == Some("S-0")),
            "{live:?}"
        );
    }

    #[test]
    fn a_tie_between_the_names_and_an_unnamed_speaker_counts_as_led_by_the_name() {
        // Review 9. Two earlier lines of the first speaker (6 s). Lines 120 to 123 show a speaker
        // the reader named, line 124 the reader moved to it by hand (it does not vote), and 125 to
        // 129 another new speaker: 15 s shown each. At the tie the name leads, the earlier lines
        // weigh as themselves, the new speaker takes the group and the first is folded into it.
        // With `>` for `>=` the new speaker would be folded into the first instead.
        let back = |i: usize| match i {
            120..=124 => Some("S-named".to_string()),
            _ => Some("S-again".to_string()),
        };
        let mut a = a_person_back_after_the_window_moved_on(2, back);
        assert!(a.lock_row("r124", Some("S-named".to_string()), false));
        named(&mut a, &["S-named"]);
        assert_eq!(
            live_pass(&mut a, minter()).absorbed,
            vec![("S-0".to_string(), "S-again".to_string())]
        );
    }

    #[test]
    fn after_an_early_rename_on_the_return_stop_saves_every_line_as_today_in_one_pass_or_in_stretches(
    ) {
        // Review 9. The meeting of
        // `a_name_the_reader_gave_early_on_the_return_shows_the_old_speaker_until_stop`, checked on
        // every line at Stop, and again with Stop deciding the meeting in stretches of 40 lines, as
        // it does a meeting that outgrew one pass.
        let back = |i: usize| (i <= 122).then(|| "S-named".to_string());
        for stretch in [700, 40] {
            let saved = |earlier_lines: usize| {
                let mut a = a_person_back_after_the_window_moved_on(earlier_lines, back);
                renamed(&mut a, "S-named", 120..=122);
                named(&mut a, &["S-named"]);
                let mut mint = minter();
                for _ in 0..6 {
                    live_pass(&mut a, &mut mint);
                }
                a.opts.window_rows = stretch;
                a.finish(nobody(), &[], &[], &[], &|| false, &mut mint)
                    .expect("final pass");
                shown(&a)
            };
            let with_earlier_lines = saved(row_attribution::EARLIER_LINES);
            assert_eq!(with_earlier_lines, saved(0), "stretch {stretch}");
            for (i, line) in with_earlier_lines.iter().enumerate() {
                let expected = match back_after_a_silence(i) {
                    0 => "S-named".to_string(),
                    who => format!("S-{who}"),
                };
                assert_eq!(
                    line.as_deref(),
                    Some(expected.as_str()),
                    "line {i}, stretch {stretch}"
                );
            }
        }
    }
}
