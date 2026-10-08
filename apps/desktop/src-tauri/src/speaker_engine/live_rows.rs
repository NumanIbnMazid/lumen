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

#[cfg(test)]
mod eval;

use std::collections::{BTreeMap, HashMap};

use super::row_attribution::{
    self, AttributionRow, LibraryEvidence, Opts, Reason, RowObservation, RowVerdict, VoiceCounts,
};
use stable_ids::{map_clusters, settle_row, PassRow, RowDisplay, Settle, MATURE_UNIT_MS};

/// Most units one pass re-clusters. Older rows keep what they show; newer
/// speech is still recognised against the window's speakers and the library.
///
/// Set by [`row_attribution::admit_attribution`], which caps row-pair and
/// library scoring: at the model's 256 dimensions it admits 724 units with no
/// library and 700 with up to 24 library vectors (enrolled voices plus
/// rejected examples). A larger library shrinks the window through
/// [`LiveRowAttributor::window_start`] rather than refusing the pass — a
/// refused pass would freeze every name on screen. Linkage no longer binds
/// first: it used to refuse a pass above roughly 255 founding units.
pub(crate) const MAX_WINDOW_UNITS: usize = 700;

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

/// Why a pass could not run. Nothing is changed when it fails.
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
    /// A smaller window for live passes, set by the caller when passes run
    /// slow. `None` is [`MAX_WINDOW_UNITS`]. The final pass ignores it.
    window_cap: Option<usize>,
    /// The library could not be admitted at all, so passes ran without it.
    library_refused: bool,
    opts: Opts,
    display_rules: stable_ids::DisplayRules,
    /// Per row, the reason and score the last pass placed its first unit by.
    #[cfg(test)]
    pub(crate) debug_verdicts: HashMap<String, (&'static str, f32)>,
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

    /// Re-cluster at most `units` per live pass (at least one). The final
    /// pass at Stop still takes the full window.
    pub(crate) fn set_window_cap(&mut self, units: usize) {
        self.window_cap = Some(units.clamp(1, MAX_WINDOW_UNITS));
    }

    /// Whether the last pass re-clustered every unit of the meeting. When it
    /// did not, rows before its window kept what they showed, and the whole-
    /// meeting pass after Stop still has something to add.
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
        let cap = if final_pass {
            MAX_WINDOW_UNITS
        } else {
            self.window_cap.unwrap_or(MAX_WINDOW_UNITS)
        };
        let first = self.window_start(library, cap);
        self.last_window_first = first;
        // A corrected row's audio still says whose voice it is, so it takes
        // part like any other; only the display of a corrected row is fixed.
        // Handing the pass the correction as a lock instead would keep the
        // reader's own speaker from ever founding a cluster, and that
        // speaker's next lines would come back as a stranger.
        let nobody = self.units_marked_nobody();
        let attribution_rows: Vec<AttributionRow> = self.units[first..]
            .iter()
            .enumerate()
            .map(|(i, u)| AttributionRow {
                id: (first + i).to_string(),
                start_ms: u.start_ms,
                end_ms: u.end_ms,
                locked_speaker: None,
            })
            .collect();
        let observations: Vec<Option<RowObservation>> = self.units[first..]
            .iter()
            .enumerate()
            .map(|(i, u)| {
                if nobody[first + i] {
                    None
                } else {
                    u.observation.clone()
                }
            })
            .collect();
        let in_window = |pairs: &[(usize, usize)]| -> Vec<(usize, usize)> {
            pairs
                .iter()
                .filter(|(a, b)| *a >= first && *b >= first)
                .map(|(a, b)| (a - first, b - first))
                .collect()
        };
        let local_separations = in_window(separations);
        let local_agreements = in_window(agreements);
        let local_voices: &[VoiceCounts] = voices.get(first..).unwrap_or(&[]);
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
        // Rows under a reader's decision: a correction, or a line showing a speaker the reader
        // named. The pass takes them as ordinary rows (see above); the small-group join at Stop
        // leaves their groups where they are (LUM-0324).
        let reader_rows: Vec<bool> = {
            let mut marked = vec![false; self.units.len()];
            for row in &self.rows {
                let reader_named = row
                    .display
                    .displayed
                    .as_ref()
                    .is_some_and(|id| self.manual_ids.contains_key(id));
                if row.locked.is_some() || reader_named {
                    for &(unit, _) in &row.units {
                        if let Some(slot) = marked.get_mut(unit) {
                            *slot = true;
                        }
                    }
                }
            }
            marked.split_off(first)
        };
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
        // Units before the window keep no verdict; rows entirely before it are
        // left exactly as they are shown.
        let mut verdicts: Vec<RowVerdict> = (0..first)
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
        verdicts.extend(windowed);
        Ok(self.settle(now_ms, final_pass, first, &verdicts, mint))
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

    fn settle(
        &mut self,
        now_ms: i64,
        final_pass: bool,
        first_unit: usize,
        verdicts: &[RowVerdict],
        mint: impl FnMut() -> String,
    ) -> PassOutcome {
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
        let in_window: Vec<bool> = self
            .rows
            .iter()
            .map(|row| row.units.iter().any(|&(u, _)| u >= first_unit))
            .collect();
        let row_cluster: Vec<Option<usize>> = self
            .rows
            .iter()
            .zip(&in_window)
            .map(|(row, inside)| inside.then(|| dominant_cluster(row, verdicts)).flatten())
            .collect();
        let pass_rows: Vec<PassRow> = self
            .rows
            .iter()
            .zip(&row_cluster)
            .zip(&in_window)
            .filter(|(_, inside)| **inside)
            .map(|((row, cluster), _)| PassRow {
                weight: (row.end_ms - row.start_ms).max(1) as f64,
                cluster: if row.locked.is_some() && !row.lock_votes {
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
        let mapping = map_clusters(
            &pass_rows,
            &cluster_profiles,
            &known_profiles,
            &recall,
            &spare,
            mint,
        );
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
        for ((row, cluster), inside) in self.rows.iter_mut().zip(&row_cluster).zip(&in_window) {
            if !inside {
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

        for (c, centroid) in centroids.into_iter().enumerate() {
            let (Some((centroid, count)), id) = (centroid, &mapping.ids[c]) else {
                continue;
            };
            if id.is_empty() {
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
            if !id.is_empty() {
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
        // LUM-0324: a meeting longer than the window leaves its oldest units out even at Stop,
        // so the marks for a reader's decisions must move to the window's own indices.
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
        // Counts come by unit index. A meeting longer than the window leaves its oldest
        // units out even at Stop, so the window's units must be judged by their own counts.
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
        // LUM-0320: readings come by unit index like separations. A meeting longer than the
        // window leaves its oldest units out even at Stop, so both must move to the window's
        // own indices. The talker's six lines are the newest units.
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
}
