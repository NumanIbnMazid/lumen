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
//! session ids already on screen, and a row that already shows a speaker only
//! changes after two passes agree.

pub(crate) mod engine_ops;
pub(crate) mod runtime;
pub(crate) mod stable_ids;

#[cfg(test)]
mod eval;

use std::collections::HashMap;

use super::row_attribution::{
    self, AttributionRow, LibraryEvidence, Opts, Reason, RowObservation, RowVerdict,
};
use stable_ids::{map_clusters, settle_row, PassRow, RowDisplay, Settle, MATURE_UNIT_MS};

/// Most units one pass re-clusters. Older rows keep what they show; newer
/// speech is still recognised against the window's speakers and the library.
/// Bounded by the pass's own admission and linkage limits, which refuse a
/// pass outright above roughly 255 founding units — a refused pass would
/// freeze every name on screen.
pub(crate) const MAX_WINDOW_UNITS: usize = 240;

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
    opts: Opts,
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

    /// Grow a unit's span. Its observation is dropped, because it no longer
    /// describes the whole span; the caller re-observes it.
    pub(crate) fn extend_unit(&mut self, unit: usize, end_ms: i64) {
        if let Some(u) = self.units.get_mut(unit) {
            if end_ms > u.end_ms {
                u.end_ms = end_ms;
                u.observation = None;
            }
        }
    }

    /// No more rows will join this unit, so its rows may show its verdict.
    pub(crate) fn close_unit(&mut self, unit: usize) {
        if let Some(u) = self.units.get_mut(unit) {
            u.closed = true;
        }
    }

    pub(crate) fn observe_unit(&mut self, unit: usize, observation: Option<RowObservation>) {
        if let Some(u) = self.units.get_mut(unit) {
            u.observation = observation;
        }
    }

    /// Record a committed row and the units under it. Re-committing an id
    /// updates its bounds and coverage but keeps what it shows.
    pub(crate) fn commit_row(
        &mut self,
        id: &str,
        start_ms: i64,
        end_ms: i64,
        units: Vec<(usize, i64)>,
        committed_ms: i64,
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
                    display: RowDisplay::default(),
                    committed_ms,
                    locked: None,
                });
            }
        }
    }

    /// The reader corrected a row. `speaker` is a session id, or `None` for an
    /// explicit "unknown". The row shows it at once and no pass changes it.
    pub(crate) fn lock_row(&mut self, id: &str, speaker: Option<String>) -> bool {
        let Some(&i) = self.row_index.get(id) else {
            return false;
        };
        let row = &mut self.rows[i];
        row.display.displayed = speaker.clone();
        row.display.pending = None;
        row.locked = Some(speaker);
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
    }

    /// Re-cluster everything heard so far and settle what every row shows.
    ///
    /// `separations` are unit index pairs known to be different people (for
    /// example two local speakers inside one segmentation window). `mint`
    /// creates a new session id when a new person appears.
    pub(crate) fn pass(
        &mut self,
        now_ms: i64,
        library: LibraryEvidence<'_>,
        separations: &[(usize, usize)],
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        self.run(now_ms, false, library, separations, cancelled, mint)
    }

    /// The pass at Stop: every unit is complete and nobody is watching lines
    /// change, so the best answer applies at once. Corrections still hold.
    pub(crate) fn finish(
        &mut self,
        library: LibraryEvidence<'_>,
        separations: &[(usize, usize)],
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        for unit in &mut self.units {
            unit.closed = true;
        }
        self.run(i64::MAX / 4, true, library, separations, cancelled, mint)
    }

    fn run(
        &mut self,
        now_ms: i64,
        final_pass: bool,
        library: LibraryEvidence<'_>,
        separations: &[(usize, usize)],
        cancelled: &dyn Fn() -> bool,
        mint: impl FnMut() -> String,
    ) -> Result<PassOutcome, PassRefused> {
        let first = self.window_start(library);
        let unit_speakers = self.unit_speakers();
        let attribution_rows: Vec<AttributionRow> = self.units[first..]
            .iter()
            .enumerate()
            .map(|(i, u)| AttributionRow {
                id: (first + i).to_string(),
                start_ms: u.start_ms,
                end_ms: u.end_ms,
                locked_speaker: unit_speakers[first + i].clone(),
            })
            .collect();
        let observations: Vec<Option<RowObservation>> = self.units[first..]
            .iter()
            .map(|u| u.observation.clone())
            .collect();
        let local_separations: Vec<(usize, usize)> = separations
            .iter()
            .filter(|(a, b)| *a >= first && *b >= first)
            .map(|(a, b)| (a - first, b - first))
            .collect();
        let windowed = row_attribution::attribute_observations(
            &attribution_rows,
            &observations,
            library,
            &local_separations,
            self.opts,
            cancelled,
        )
        .map_err(PassRefused)?;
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
    fn window_start(&self, library: LibraryEvidence<'_>) -> usize {
        let total = self.units.len();
        let mut size = total.min(MAX_WINDOW_UNITS);
        while size > 0 && row_attribution::admit_attribution(size, library).is_err() {
            size = size * 3 / 4;
        }
        total - size
    }

    /// A unit whose every covering row was corrected to the same speaker
    /// carries that correction into the pass as evidence.
    fn unit_speakers(&self) -> Vec<Option<String>> {
        let mut votes: Vec<Option<Option<String>>> = vec![None; self.units.len()];
        let mut mixed = vec![false; self.units.len()];
        for row in &self.rows {
            for &(u, _) in &row.units {
                match (&row.locked, &votes[u]) {
                    (Some(Some(speaker)), None) => votes[u] = Some(Some(speaker.clone())),
                    (Some(Some(speaker)), Some(Some(existing))) if speaker == existing => {}
                    _ => mixed[u] = true,
                }
            }
        }
        votes
            .into_iter()
            .zip(mixed)
            .map(|(vote, mixed)| if mixed { None } else { vote.flatten() })
            .collect()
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
            .map(|row| dominant_cluster(row, verdicts))
            .collect();
        let pass_rows: Vec<PassRow> = self
            .rows
            .iter()
            .zip(&row_cluster)
            .zip(&in_window)
            .filter(|(_, inside)| **inside)
            .map(|((row, cluster), _)| PassRow {
                weight: (row.end_ms - row.start_ms).max(1) as f64,
                cluster: if row.locked.is_some() { None } else { *cluster },
                displayed: row.display.displayed.clone(),
            })
            .collect();
        let mapping = map_clusters(&pass_rows, &cluster_profiles, &self.id_profiles, mint);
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
        let units = &self.units;
        for ((row, cluster), inside) in self.rows.iter_mut().zip(&row_cluster).zip(&in_window) {
            if !inside {
                continue;
            }
            let candidate = cluster.map(|c| mapping.ids[c].as_str());
            let absorbed = row
                .display
                .displayed
                .as_deref()
                .and_then(|shown| absorbed_into.get(shown).copied());
            let mature = row.units.iter().all(|&(u, _)| units[u].mature());
            let settle = Settle {
                candidate,
                absorbed_into: absorbed,
                locked: row.locked.is_some(),
                mature,
                age_ms: now_ms.saturating_sub(row.committed_ms),
                final_pass,
            };
            if settle_row(&mut row.display, settle) {
                outcome
                    .changed_rows
                    .push((row.id.clone(), row.display.displayed.clone()));
            }
        }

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
        for (c, (mut centroid, weight, count)) in sums.into_iter().enumerate() {
            if count == 0 || weight <= 0.0 {
                continue;
            }
            let norm = centroid.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                for x in &mut centroid {
                    *x /= norm;
                }
                outcome
                    .evidence
                    .push((mapping.ids[c].clone(), centroid, count));
            }
        }

        for (c, id) in mapping.ids.iter().enumerate() {
            let proposal = cluster_profiles[c].clone();
            let current = self.id_profiles.get(id).cloned();
            if proposal == current {
                self.name_pending.remove(id);
                continue;
            }
            // A first name shows at once; changing or withdrawing a shown one
            // waits for agreement. At Stop a decisive different name applies
            // at once, but a withdrawal still needs its passes.
            let needed = match (&current, &proposal) {
                (None, _) => 1,
                (Some(_), Some(_)) if final_pass => 1,
                (Some(_), Some(_)) => NAME_PASSES_TO_CHANGE,
                (Some(_), None) => NAME_PASSES_TO_WITHDRAW,
            };
            let count = match self.name_pending.get(id) {
                Some((pending, count)) if *pending == proposal => count.saturating_add(1),
                _ => 1,
            };
            if count < needed {
                self.name_pending.insert(id.clone(), (proposal, count));
                continue;
            }
            self.name_pending.remove(id);
            match &proposal {
                Some(p) => {
                    self.id_profiles.insert(id.clone(), p.clone());
                }
                None => {
                    self.id_profiles.remove(id);
                }
            }
            outcome.names.push((id.clone(), proposal));
        }
        for (from, _) in &mapping.absorbed {
            self.id_profiles.remove(from);
            self.name_pending.remove(from);
        }
        outcome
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

    fn attributor(rows: &[(i64, i64)]) -> LiveRowAttributor {
        let mut a = LiveRowAttributor::new(Opts::default());
        for (i, &(s, e)) in rows.iter().enumerate() {
            let u = a.push_unit(s, e);
            a.commit_row(&format!("r{i}"), s, e, vec![(u, e - s)], e);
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
    fn a_row_moves_to_another_speaker_only_after_two_passes() {
        let mut a = attributor(&[(0, 3000), (3000, 6000), (6000, 7000)]);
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
        let flip = [
            verdict(Some(0), None),
            verdict(Some(1), None),
            verdict(Some(1), None),
        ];
        assert!(a
            .settle(12_000, false, 0, &flip, &mut mint)
            .changed_rows
            .is_empty());
        let applied = a.settle(12_000, false, 0, &flip, &mut mint);
        assert_eq!(
            applied.changed_rows,
            vec![("r2".to_string(), Some("S2".to_string()))]
        );
    }

    #[test]
    fn a_locked_row_keeps_the_readers_choice_and_lends_it_to_the_pass() {
        let mut a = attributor(&[(0, 3000), (3000, 6000)]);
        let mut mint = minter();
        a.settle(
            12_000,
            false,
            0,
            &[verdict(Some(0), None), verdict(Some(0), None)],
            &mut mint,
        );
        assert!(a.lock_row("r1", Some("M1".into())));
        assert_eq!(a.unit_speakers(), vec![None, Some("M1".to_string())]);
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
        a.commit_row("r0", 0, 4000, vec![(u0, 1000), (u1, 3000)], 4000);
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
        a.commit_row("r0", 0, 4000, vec![(u0, 2000), (u1, 2000)], 4000);
        let v = [verdict(Some(0), None), verdict(Some(1), None)];
        assert_eq!(dominant_cluster(&a.rows()[0], &v), None);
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

    #[test]
    fn extending_a_unit_invalidates_its_observation() {
        let mut a = LiveRowAttributor::new(Opts::default());
        let u = a.push_unit(0, 1000);
        a.observe_unit(
            u,
            Some(RowObservation {
                embedding: vec![1.0],
                voiced: 16_000,
            }),
        );
        a.extend_unit(u, 900);
        assert!(a.units()[u].observation.is_some());
        a.extend_unit(u, 2000);
        assert!(a.units()[u].observation.is_none());
        assert_eq!(a.units()[u].end_ms, 2000);
    }
}
