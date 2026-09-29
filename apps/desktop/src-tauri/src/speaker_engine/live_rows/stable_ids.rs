//! Keeping the speaker a reader sees on a row stable while the live pass
//! re-clusters the whole meeting.
//!
//! Every live pass clusters all rows heard so far from scratch, so its cluster
//! indices mean nothing from one pass to the next: the person who was cluster 0
//! a moment ago can be cluster 2 now. Printing those indices would repaint
//! every name on screen each pass. Two things stop that.
//!
//! 1. **Identity carry-over.** Each new cluster is matched to the session
//!    speaker ids already on screen by the rows the two share, weighted by how
//!    much audio each row carries — a maximum-weight assignment, so the pairing
//!    that preserves the most displayed audio wins as a whole instead of each
//!    cluster greedily grabbing the id it overlaps most. A cluster with no
//!    shared rows can still recover an id through the library profile both
//!    carry. Anything left over is a new person and gets a new id.
//! 2. **Hysteresis.** A row shows its first speaker, or changes the one it
//!    shows, only when several consecutive passes agree (see
//!    [`PASSES_TO_FIRST_SHOW`] and [`PASSES_TO_CHANGE`]); going back to a
//!    speaker the row already showed takes longer still. A pass that wobbles
//!    across a decision boundary therefore never reaches the screen.
//!
//!    A row once took its first answer at once, on the reasoning that a wait
//!    for a name costs more than a rare correction. Measured with nobody
//!    enrolled (LUM-0296), the correction was not rare: one line in five was
//!    first shown with the wrong speaker — a new voice's opening words shown
//!    as the most similar voice already known, until its own group formed two
//!    to three seconds later — and 13 changes went back to a speaker a line had
//!    already shown. The owner's rule is that a line with nobody's name is
//!    better than a line with somebody else's.
//!
//! Merges are the one change applied at once: when every row of an id moves
//! into another id's cluster, the two were one person all along, and showing
//! the old id any longer only keeps an error on screen. An id a reader's
//! correction points at is never merged away, because moving that row would
//! overrule the reader.

use std::collections::HashMap;

/// How many consecutive passes must agree before a row that already shows a
/// speaker is repainted with a different one. Three rather than two: with two,
/// the offline benchmark (native runs 5 and 7 and the AMI meeting on three
/// vendors, with and without a library) showed lines swinging between two
/// speakers; together with [`PASSES_TO_RETURN`] and [`PASSES_TO_CHANGE_SETTLED`]
/// three removed 60% of those returns.
pub(crate) const PASSES_TO_CHANGE: u8 = 3;

/// Consecutive passes that must propose the same speaker before a row that
/// shows nobody shows it — about a second at one pass a second.
///
/// Measured (LUM-0296): of the lines first shown with the wrong speaker, about
/// 40% were corrected within two seconds. On the benchmark with native runs,
/// waiting for three agreeing passes instead of one cut later speaker changes
/// by 46% and wrong first names by 27%, at a median of 2.6 s to a first name.
/// Re-measured on the real AMI meeting, the wait helps only on word-sized
/// lines (Speechmatics) and costs every vendor time; two passes keep most of
/// that gain (wrong first names 19 → 15 and 25 → 23, changes 28 → 22) at a
/// median of 1.0–1.7 s, and the owner chose two on 2026-09-29. Final accuracy
/// is unchanged either way.
pub(crate) const PASSES_TO_FIRST_SHOW: u8 = 2;

/// Passes needed to put a row back on a speaker it already showed. A line that
/// went A → B and is now proposed A again is the pass oscillating, not new
/// evidence, so it needs the settled-row count.
pub(crate) const PASSES_TO_RETURN: u8 = 6;

/// Maximum-weight bipartite assignment between `weights.len()` rows and
/// `weights[0].len()` columns (Kuhn–Munkres with potentials, O(n³)).
///
/// Returns, for each row, the column it was paired with — only when that pair
/// carries strictly positive weight, so a cluster is never "matched" to an id it
/// shares nothing with just because the square padding needed a partner.
pub(crate) fn max_weight_assignment(weights: &[Vec<f64>]) -> Vec<Option<usize>> {
    let rows = weights.len();
    let cols = weights.iter().map(Vec::len).max().unwrap_or(0);
    if rows == 0 || cols == 0 {
        return vec![None; rows];
    }
    let n = rows.max(cols);
    let top = weights
        .iter()
        .flat_map(|row| row.iter().copied())
        .filter(|w| w.is_finite())
        .fold(0.0_f64, f64::max);
    // Minimise cost = top - weight over a square matrix; padded cells cost
    // `top`, the same as a zero-weight real pair, so padding never wins a tie
    // against real shared evidence.
    let cost = |i: usize, j: usize| -> f64 {
        let w = weights
            .get(i)
            .and_then(|row| row.get(j))
            .copied()
            .filter(|w| w.is_finite() && *w > 0.0)
            .unwrap_or(0.0);
        top - w
    };
    // 1-indexed potentials, as in the classic formulation.
    let mut u = vec![0.0_f64; n + 1];
    let mut v = vec![0.0_f64; n + 1];
    let mut p = vec![0usize; n + 1];
    let mut way = vec![0usize; n + 1];
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0usize;
        let mut minv = vec![f64::INFINITY; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let mut delta = f64::INFINITY;
            let mut j1 = 0usize;
            for j in 1..=n {
                if used[j] {
                    continue;
                }
                let cur = cost(i0 - 1, j - 1) - u[i0] - v[j];
                if cur < minv[j] {
                    minv[j] = cur;
                    way[j] = j0;
                }
                if minv[j] < delta {
                    delta = minv[j];
                    j1 = j;
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut out = vec![None; rows];
    for (j, &i) in p.iter().enumerate().skip(1) {
        if i == 0 || i > rows || j > cols {
            continue;
        }
        let w = weights[i - 1].get(j - 1).copied().unwrap_or(0.0);
        if w.is_finite() && w > 0.0 {
            out[i - 1] = Some(j - 1);
        }
    }
    out
}

/// One row as a pass left it, in the terms carry-over needs.
#[derive(Debug, Clone)]
pub(crate) struct PassRow {
    /// Voiced audio the row carries, in ms — the weight of its vote.
    pub weight: f64,
    /// This pass's cluster for the row, if it decided one.
    pub cluster: Option<usize>,
    /// The session id the row currently shows, if any.
    pub displayed: Option<String>,
    /// The id the row is counting passes toward before it shows it or changes
    /// to it. It only chooses among spare ids, so it never takes an id a row
    /// shows, merges one away, or names a speaker.
    pub pending: Option<String>,
    /// A reader's correction. It still votes — the reader said whose voice
    /// this is, which is the best evidence of which id the cluster holding it
    /// should carry — but it never moves, so its id is never merged away.
    pub locked: bool,
}

/// How this pass's clusters map onto session ids.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ClusterMapping {
    /// Session id per pass cluster index.
    pub ids: Vec<String>,
    /// Ids minted this pass, in cluster order.
    pub minted: Vec<String>,
    /// `(absorbed, into)`: every row that showed `absorbed` and was decided this
    /// pass now belongs to the cluster carrying `into`.
    pub absorbed: Vec<(String, String)>,
}

/// Match this pass's clusters to the session ids already on screen.
///
/// `cluster_profiles[c]` is the library profile the pass named cluster `c`
/// after, and `id_profiles` the profile each existing session id carries; they
/// only break ties for clusters that share no displayed rows with any id.
/// `recall[c]` lists ids heard earlier whose remembered voice is clearly
/// cluster `c`'s, best first — the way a speaker silent for longer than the
/// pass's window comes back as themselves instead of as somebody new.
///
/// A cluster no row points at gets no id at all (an empty string), and a
/// cluster that needs a new id first takes one from `spare` — ids created
/// earlier that no row shows — so a voice whose rows are still waiting to show
/// does not create a new speaker on every pass. A spare that this cluster's
/// rows are already counting toward goes to it first: rows wait for agreeing
/// passes before they show a speaker, and without that vote a pass that merely
/// numbers its clusters differently hands them another spare and every one of
/// them starts counting again.
pub(crate) fn map_clusters(
    rows: &[PassRow],
    cluster_profiles: &[Option<String>],
    id_profiles: &HashMap<String, String>,
    recall: &[Vec<(String, f32)>],
    spare: &[String],
    mut mint: impl FnMut() -> String,
) -> ClusterMapping {
    let clusters = cluster_profiles.len();
    let mut known: Vec<String> = Vec::new();
    let mut known_index: HashMap<String, usize> = HashMap::new();
    for row in rows {
        if let Some(id) = &row.displayed {
            if !known_index.contains_key(id) {
                known_index.insert(id.clone(), known.len());
                known.push(id.clone());
            }
        }
    }
    let mut weights = vec![vec![0.0_f64; known.len()]; clusters];
    // Where each displayed id's decided rows went this pass.
    let mut outflow = vec![vec![0.0_f64; clusters]; known.len()];
    // Ids a reader's correction points at: never merged away.
    let mut pinned = vec![false; known.len()];
    for row in rows {
        let Some(id) = row.displayed.as_ref() else {
            continue;
        };
        let k = known_index[id];
        pinned[k] |= row.locked;
        let Some(c) = row.cluster.filter(|&c| c < clusters) else {
            continue;
        };
        let w = row.weight.max(0.0);
        weights[c][k] += w;
        if !row.locked {
            outflow[k][c] += w;
        }
    }
    let assignment = max_weight_assignment(&weights);
    let mut ids: Vec<Option<String>> = assignment
        .iter()
        .map(|m| m.map(|k| known[k].clone()))
        .collect();
    let mut taken: Vec<bool> = vec![false; known.len()];
    for k in assignment.iter().flatten() {
        taken[*k] = true;
    }
    // A cluster that shares no displayed rows can still be a person already on
    // screen under the same library name — keep that id rather than minting a
    // second "same name, different speaker".
    for c in 0..clusters {
        if ids[c].is_some() {
            continue;
        }
        let Some(profile) = cluster_profiles[c].as_deref() else {
            continue;
        };
        let reusable = known.iter().enumerate().find(|(k, id)| {
            !taken[*k] && id_profiles.get(id.as_str()).map(String::as_str) == Some(profile)
        });
        if let Some((k, id)) = reusable {
            taken[k] = true;
            ids[c] = Some(id.clone());
            continue;
        }
        let unseen = id_profiles
            .iter()
            .filter(|(id, p)| p.as_str() == profile && !known_index.contains_key(id.as_str()))
            .map(|(id, _)| id.clone())
            .min();
        if let Some(id) = unseen {
            if !ids.iter().flatten().any(|used| *used == id) {
                ids[c] = Some(id);
            }
        }
    }
    // Still unmatched: the spare id this cluster's rows are counting toward.
    let spare_pool: Vec<&String> = spare
        .iter()
        .filter(|id| !known_index.contains_key(id.as_str()))
        .filter(|id| !ids.iter().flatten().any(|used| used == *id))
        .collect();
    let mut votes = vec![vec![0.0_f64; spare_pool.len()]; clusters];
    for row in rows {
        let (Some(pending), Some(c)) =
            (row.pending.as_ref(), row.cluster.filter(|&c| c < clusters))
        else {
            continue;
        };
        if ids[c].is_some() {
            continue;
        }
        if let Some(p) = spare_pool.iter().position(|id| *id == pending) {
            votes[c][p] += row.weight.max(0.0);
        }
    }
    for (c, choice) in max_weight_assignment(&votes).into_iter().enumerate() {
        if let Some(p) = choice {
            ids[c] = Some(spare_pool[p].clone());
        }
    }
    // Still unmatched: a voice heard before the window, recognised by its
    // remembered voice. Strongest recollection first, so two clusters never
    // contend for one id in visiting order.
    let best = |c: usize| {
        recall
            .get(c)
            .and_then(|r| r.first())
            .map_or(f32::NEG_INFINITY, |r| r.1)
    };
    let mut unmatched: Vec<usize> = (0..clusters).filter(|&c| ids[c].is_none()).collect();
    unmatched.sort_by(|&a, &b| best(b).total_cmp(&best(a)).then(a.cmp(&b)));
    for c in unmatched {
        let Some(candidates) = recall.get(c) else {
            continue;
        };
        let pick = candidates.iter().find(|(id, _)| {
            !known_index.contains_key(id.as_str()) && !ids.iter().flatten().any(|used| used == id)
        });
        if let Some((id, _)) = pick {
            ids[c] = Some(id.clone());
        }
    }
    let mut referenced = vec![false; clusters];
    for row in rows {
        if let Some(c) = row.cluster.filter(|&c| c < clusters) {
            referenced[c] = true;
        }
    }
    let mut minted = Vec::new();
    let mut spare = spare
        .iter()
        .filter(|id| !known_index.contains_key(id.as_str()))
        .filter(|id| !ids.iter().flatten().any(|used| used == *id))
        .cloned()
        .collect::<Vec<_>>()
        .into_iter();
    let ids: Vec<String> = ids
        .into_iter()
        .enumerate()
        .map(|(c, id)| match id {
            Some(id) => id,
            None if !referenced[c] => String::new(),
            None => spare.next().unwrap_or_else(|| {
                let fresh = mint();
                minted.push(fresh.clone());
                fresh
            }),
        })
        .collect();
    let mut absorbed = Vec::new();
    for (k, id) in known.iter().enumerate() {
        if taken[k] || pinned[k] {
            continue;
        }
        let total: f64 = outflow[k].iter().sum();
        if total <= 0.0 {
            continue;
        }
        // Absorbed only when ALL of the id's decided rows landed in one other
        // cluster. A split (rows spread over several clusters) is not a merge;
        // those rows move one by one under hysteresis.
        let targets: Vec<usize> = (0..clusters).filter(|c| outflow[k][*c] > 0.0).collect();
        if let [only] = targets.as_slice() {
            if ids[*only] != *id {
                absorbed.push((id.clone(), ids[*only].clone()));
            }
        }
    }
    ClusterMapping {
        ids,
        minted,
        absorbed,
    }
}

/// What a row shows, plus any change it is waiting to confirm.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RowDisplay {
    pub displayed: Option<String>,
    /// A different candidate and how many consecutive passes proposed it.
    pub pending: Option<(Option<String>, u8)>,
    /// How many times the displayed speaker has changed after first display.
    pub changes: u32,
    /// Speakers this row showed before the one it shows now.
    pub shown_before: Vec<String>,
}

/// When a live row first shows a speaker, and when a shown speaker may change.
/// The defaults are the shipped rules; the offline evaluator overrides them to
/// measure alternatives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DisplayRules {
    /// Consecutive passes that must propose the same speaker before a row that
    /// shows nobody shows it.
    pub first_passes: u8,
    /// Consecutive passes that must agree before a shown speaker changes.
    pub change_passes: u8,
    /// The same, once the row has been on screen [`DisplayRules::settled_after_ms`].
    pub settled_change_passes: u8,
    /// How long a row must have been on screen before
    /// [`DisplayRules::settled_change_passes`] applies to it.
    pub settled_after_ms: i64,
    /// Passes needed to go back, from another speaker, to one the row already
    /// showed. A row that lost its speaker and shows nobody gets one back like
    /// a first show: nothing on screen flips between two names.
    pub return_passes: u8,
}

impl Default for DisplayRules {
    fn default() -> Self {
        Self {
            first_passes: PASSES_TO_FIRST_SHOW,
            change_passes: PASSES_TO_CHANGE,
            settled_change_passes: PASSES_TO_CHANGE_SETTLED,
            settled_after_ms: SETTLED_AFTER_MS,
            return_passes: PASSES_TO_RETURN,
        }
    }
}

/// A unit shorter than this, whose turn is still growing, has not said enough
/// to be recognised reliably: measured on a natural meeting, the first half
/// second of a new turn was routinely given to the previous speaker and then
/// corrected two to four seconds later. Its rows wait instead of flashing a
/// name that is about to change.
pub(crate) const MATURE_UNIT_MS: i64 = 1_500;

/// However immature its unit, a row whose passes agree shows their answer after
/// this long. It still needs [`DisplayRules::first_passes`] agreeing passes: a
/// row whose proposed speaker keeps changing shows nobody until they agree, or
/// until Stop.
pub(crate) const MAX_PENDING_MS: i64 = 4_000;

/// A row on screen at least this long has been read. It changes only when
/// [`PASSES_TO_CHANGE_SETTLED`] passes agree, because a late re-split of old
/// rows was the other measured source of names jumping around.
pub(crate) const SETTLED_AFTER_MS: i64 = 15_000;
pub(crate) const PASSES_TO_CHANGE_SETTLED: u8 = 6;

/// Passes in a row that must find no speaker for a row, with its audio in
/// hand, before a speaker it shows is taken away. A pass that cannot place a
/// row is weaker evidence than one that places it with somebody else: on real
/// vendor sessions most withdrawals were rows whose speaker came back a few
/// passes later.
pub(crate) const PASSES_TO_WITHDRAW: u8 = 5;

/// What a pass knows about one row when it decides what the row shows.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Settle<'a> {
    pub candidate: Option<&'a str>,
    /// Set when the row's displayed id was absorbed this pass (see
    /// [`ClusterMapping::absorbed`]).
    pub absorbed_into: Option<&'a str>,
    /// A reader's correction; never revisited by a pass.
    pub locked: bool,
    /// The unit under the row has heard enough, or its turn has ended.
    pub mature: bool,
    /// How long since the row was committed, in audio-clock ms.
    pub age_ms: i64,
    /// The recording has stopped: nobody is watching the line change, so the
    /// best final answer applies at once (still never over a correction).
    pub final_pass: bool,
    /// Every unit under the row was heard this pass. Without its audio a pass
    /// that finds no speaker has learned nothing, so what the row shows stays.
    pub heard: bool,
    /// When a first show or a change is agreed enough to happen.
    pub rules: DisplayRules,
}

fn remember_shown(row: &mut RowDisplay) {
    if let Some(shown) = row.displayed.as_ref() {
        if !row.shown_before.contains(shown) {
            row.shown_before.push(shown.clone());
        }
    }
}

/// Decide what a row shows after this pass. Returns true when the displayed
/// speaker changed.
pub(crate) fn settle_row(row: &mut RowDisplay, s: Settle<'_>) -> bool {
    if s.locked {
        row.pending = None;
        return false;
    }
    let current = row.displayed.as_deref();
    if current == s.candidate {
        row.pending = None;
        return false;
    }
    if let (None, Some(candidate)) = (current, s.candidate) {
        let count = match &row.pending {
            Some((Some(pending), count)) if pending == candidate => count.saturating_add(1),
            _ => 1,
        };
        let agreed = count >= s.rules.first_passes;
        if s.final_pass || (agreed && (s.mature || s.age_ms >= MAX_PENDING_MS)) {
            row.displayed = Some(candidate.to_owned());
            row.pending = None;
            return true;
        }
        row.pending = Some((Some(candidate.to_owned()), count));
        return false;
    }
    if s.absorbed_into.is_some() && s.absorbed_into == s.candidate {
        remember_shown(row);
        row.displayed = s.candidate.map(str::to_owned);
        row.pending = None;
        row.changes = row.changes.saturating_add(1);
        return true;
    }
    if s.candidate.is_none() && !s.heard {
        row.pending = None;
        return false;
    }
    let needed = if s.candidate.is_none() {
        if s.final_pass {
            1
        } else {
            PASSES_TO_WITHDRAW
        }
    } else if s.final_pass {
        1
    } else {
        let base = if s.age_ms >= s.rules.settled_after_ms {
            s.rules.settled_change_passes
        } else {
            s.rules.change_passes
        };
        let returning = s
            .candidate
            .is_some_and(|id| row.shown_before.iter().any(|shown| shown == id));
        if returning {
            base.max(s.rules.return_passes)
        } else {
            base
        }
    };
    let proposal = s.candidate.map(str::to_owned);
    let count = match &row.pending {
        Some((pending, count)) if *pending == proposal => count.saturating_add(1),
        _ => 1,
    };
    if count >= needed {
        remember_shown(row);
        row.displayed = proposal;
        row.pending = None;
        row.changes = row.changes.saturating_add(1);
        true
    } else {
        row.pending = Some((proposal, count));
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minter() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            format!("new{n}")
        }
    }

    fn row(weight: f64, cluster: Option<usize>, displayed: Option<&str>) -> PassRow {
        PassRow {
            weight,
            cluster,
            displayed: displayed.map(str::to_owned),
            pending: None,
            locked: false,
        }
    }

    fn waiting(weight: f64, cluster: usize, pending: &str) -> PassRow {
        PassRow {
            pending: Some(pending.to_owned()),
            ..row(weight, Some(cluster), None)
        }
    }

    fn locked(weight: f64, cluster: Option<usize>, displayed: &str) -> PassRow {
        PassRow {
            locked: true,
            ..row(weight, cluster, Some(displayed))
        }
    }

    #[test]
    fn assignment_prefers_the_pairing_that_keeps_the_most_weight() {
        // Greedy would give row 0 column 0 (9) and leave row 1 with column 1
        // (1): total 10. The optimum crosses them: 8 + 8 = 16.
        let w = vec![vec![9.0, 8.0], vec![8.0, 1.0]];
        assert_eq!(max_weight_assignment(&w), vec![Some(1), Some(0)]);
    }

    #[test]
    fn assignment_never_pairs_on_zero_weight() {
        let w = vec![vec![5.0, 0.0, 0.0], vec![0.0, 0.0, 0.0]];
        assert_eq!(max_weight_assignment(&w), vec![Some(0), None]);
    }

    #[test]
    fn assignment_handles_more_clusters_than_ids_and_the_reverse() {
        assert_eq!(
            max_weight_assignment(&[vec![1.0], vec![3.0], vec![2.0]]),
            vec![None, Some(0), None]
        );
        assert_eq!(max_weight_assignment(&[vec![1.0, 4.0, 2.0]]), vec![Some(1)]);
        assert_eq!(max_weight_assignment(&[]), Vec::<Option<usize>>::new());
    }

    #[test]
    fn assignment_ignores_non_finite_weights() {
        let w = vec![vec![f64::NAN, 2.0], vec![f64::INFINITY, 0.0]];
        assert_eq!(max_weight_assignment(&w), vec![Some(1), None]);
    }

    #[test]
    fn permuted_cluster_indices_keep_their_ids() {
        // Last pass: rows 0-1 were A, rows 2-3 were B. This pass numbers the
        // same two groups the other way round.
        let rows = vec![
            row(2000.0, Some(1), Some("A")),
            row(1500.0, Some(1), Some("A")),
            row(2500.0, Some(0), Some("B")),
            row(900.0, Some(0), Some("B")),
        ];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["B".to_string(), "A".to_string()]);
        assert!(map.minted.is_empty());
        assert!(map.absorbed.is_empty());
    }

    #[test]
    fn a_new_voice_gets_a_new_id_and_old_ids_survive() {
        let rows = vec![row(2000.0, Some(0), Some("A")), row(3000.0, Some(1), None)];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["A".to_string(), "new1".to_string()]);
        assert_eq!(map.minted, vec!["new1".to_string()]);
    }

    #[test]
    fn two_ids_collapsing_into_one_cluster_is_reported_as_absorption() {
        // A had more audio, so the merged cluster keeps A and B is absorbed.
        let rows = vec![
            row(4000.0, Some(0), Some("A")),
            row(1000.0, Some(0), Some("B")),
            row(800.0, Some(0), Some("B")),
        ];
        let map = map_clusters(&rows, &[None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["A".to_string()]);
        assert_eq!(map.absorbed, vec![("B".to_string(), "A".to_string())]);
    }

    #[test]
    fn a_split_is_not_an_absorption() {
        // One displayed id now spans two clusters: the bigger part keeps it,
        // the smaller part is a new person, and nothing is "absorbed".
        let rows = vec![
            row(3000.0, Some(0), Some("A")),
            row(2500.0, Some(1), Some("A")),
        ];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["A".to_string(), "new1".to_string()]);
        assert!(map.absorbed.is_empty());
    }

    #[test]
    fn a_library_name_brings_a_person_back_to_their_id_without_shared_rows() {
        // Rows of this cluster are all new, but it carries the same profile as
        // an id already on screen.
        let rows = vec![row(2000.0, Some(0), Some("A")), row(2500.0, Some(1), None)];
        let profiles: HashMap<String, String> = [("B".to_string(), "prof-b".to_string())]
            .into_iter()
            .collect();
        let rows_with_b = {
            let mut r = rows.clone();
            r.push(row(1000.0, None, Some("B")));
            r
        };
        let map = map_clusters(
            &rows_with_b,
            &[None, Some("prof-b".to_string())],
            &profiles,
            &[],
            &[],
            minter(),
        );
        assert_eq!(map.ids, vec!["A".to_string(), "B".to_string()]);
        assert!(map.minted.is_empty());
    }

    #[test]
    fn a_library_name_can_reclaim_an_id_that_no_row_shows_any_more() {
        let rows = vec![row(2500.0, Some(0), None)];
        let profiles: HashMap<String, String> = [("B".to_string(), "prof-b".to_string())]
            .into_iter()
            .collect();
        let map = map_clusters(
            &rows,
            &[Some("prof-b".to_string())],
            &profiles,
            &[],
            &[],
            minter(),
        );
        assert_eq!(map.ids, vec!["B".to_string()]);
    }

    #[test]
    fn a_readers_corrections_carry_their_speaker_to_the_voice_they_name() {
        // A reader renamed B, which locked all of B's rows. The pass found B's
        // voice again (cluster 1) with one new, unlocked row: it keeps B.
        let rows = vec![
            row(3000.0, Some(0), Some("A")),
            locked(2500.0, Some(1), "B"),
            locked(2000.0, Some(1), "B"),
            row(1500.0, Some(1), None),
        ];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["A".to_string(), "B".to_string()]);
        assert!(map.minted.is_empty());
    }

    #[test]
    fn an_id_a_reader_pointed_a_row_at_is_never_merged_away() {
        // Every automatic row of B joined A's cluster, but the reader moved one
        // row to B: absorbing B would move that row.
        let rows = vec![
            row(4000.0, Some(0), Some("A")),
            row(1000.0, Some(0), Some("B")),
            locked(800.0, None, "B"),
        ];
        let map = map_clusters(&rows, &[None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["A".to_string()]);
        assert!(map.absorbed.is_empty());
        // Control: without the correction B is absorbed.
        let map = map_clusters(&rows[..2], &[None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.absorbed, vec![("B".to_string(), "A".to_string())]);
    }

    #[test]
    fn a_voice_heard_before_the_window_comes_back_as_itself() {
        // Only A is on screen in the window; cluster 1 is new here, but its
        // voice is clearly B's, heard long ago. C is a weaker recollection.
        let rows = vec![row(3000.0, Some(0), Some("A")), row(2000.0, Some(1), None)];
        let recall = vec![
            Vec::new(),
            vec![("B".to_string(), 3.1_f32), ("C".to_string(), 2.0)],
        ];
        let map = map_clusters(
            &rows,
            &[None, None],
            &HashMap::new(),
            &recall,
            &[],
            minter(),
        );
        assert_eq!(map.ids, vec!["A".to_string(), "B".to_string()]);
        assert!(map.minted.is_empty());
        // An id already on screen in the window is not recalled.
        let recall = vec![Vec::new(), vec![("A".to_string(), 3.1_f32)]];
        let map = map_clusters(
            &rows,
            &[None, None],
            &HashMap::new(),
            &recall,
            &[],
            minter(),
        );
        assert_eq!(map.ids, vec!["A".to_string(), "new1".to_string()]);
    }

    #[test]
    fn a_cluster_no_row_points_at_gets_no_speaker() {
        let rows = vec![row(2000.0, Some(0), Some("A"))];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &[], minter());
        assert_eq!(map.ids, vec!["A".to_string(), String::new()]);
        assert!(map.minted.is_empty());
    }

    #[test]
    fn a_new_voice_reuses_a_speaker_nobody_was_shown_before_minting() {
        let rows = vec![row(2000.0, Some(0), Some("A")), row(1000.0, Some(1), None)];
        let spare = vec!["S7".to_string(), "A".to_string()];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &spare, minter());
        assert_eq!(map.ids, vec!["A".to_string(), "S7".to_string()]);
        assert!(map.minted.is_empty());
    }

    #[test]
    fn two_clusters_recalling_one_voice_give_it_to_the_closer_one() {
        let rows = vec![row(2000.0, Some(0), None), row(2000.0, Some(1), None)];
        let recall = vec![
            vec![("B".to_string(), 2.2_f32)],
            vec![("B".to_string(), 3.0_f32)],
        ];
        let map = map_clusters(
            &rows,
            &[None, None],
            &HashMap::new(),
            &recall,
            &[],
            minter(),
        );
        assert_eq!(map.ids, vec!["new1".to_string(), "B".to_string()]);
    }

    fn settle(
        r: &mut RowDisplay,
        candidate: Option<&str>,
        absorbed: Option<&str>,
        locked: bool,
    ) -> bool {
        settle_row(
            r,
            Settle {
                candidate,
                absorbed_into: absorbed,
                locked,
                mature: true,
                age_ms: 0,
                final_pass: false,
                heard: true,
                rules: DisplayRules::default(),
            },
        )
    }

    #[test]
    fn a_row_without_a_speaker_shows_one_once_passes_agree() {
        let mut r = RowDisplay::default();
        for _ in 1..PASSES_TO_FIRST_SHOW {
            assert!(!settle(&mut r, Some("A"), None, false));
            assert_eq!(r.displayed, None);
        }
        assert!(settle(&mut r, Some("A"), None, false));
        assert_eq!(r.displayed.as_deref(), Some("A"));
        assert_eq!(r.changes, 0);
    }

    #[test]
    fn a_first_answer_that_wavers_starts_counting_again() {
        // A new voice's opening line is proposed as the nearest known voice,
        // then as its own once its group forms (LUM-0296): only the second
        // answer, once it holds, may reach the screen.
        let mut r = RowDisplay::default();
        for _ in 1..PASSES_TO_FIRST_SHOW {
            assert!(!settle(&mut r, Some("A"), None, false));
        }
        for _ in 1..PASSES_TO_FIRST_SHOW {
            assert!(!settle(&mut r, Some("B"), None, false));
        }
        assert!(settle(&mut r, Some("B"), None, false));
        assert_eq!(r.displayed.as_deref(), Some("B"));
        assert!(r.shown_before.is_empty());
    }

    #[test]
    fn the_final_pass_shows_a_first_answer_at_once() {
        let mut r = RowDisplay::default();
        assert!(settle_row(
            &mut r,
            Settle {
                candidate: Some("A"),
                final_pass: true,
                ..Settle::default()
            }
        ));
        assert_eq!(r.displayed.as_deref(), Some("A"));
    }

    #[test]
    fn a_shown_speaker_changes_only_after_agreeing_passes() {
        let mut r = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        for _ in 1..PASSES_TO_CHANGE {
            assert!(!settle(&mut r, Some("B"), None, false));
            assert_eq!(r.displayed.as_deref(), Some("A"));
        }
        assert!(settle(&mut r, Some("B"), None, false));
        assert_eq!(r.displayed.as_deref(), Some("B"));
        assert_eq!(r.changes, 1);
        assert_eq!(r.shown_before, vec!["A".to_string()]);
    }

    #[test]
    fn going_back_to_a_speaker_the_row_showed_takes_longer() {
        let mut r = RowDisplay {
            displayed: Some("B".into()),
            shown_before: vec!["A".into()],
            ..Default::default()
        };
        for _ in 1..PASSES_TO_RETURN {
            assert!(!settle(&mut r, Some("A"), None, false));
        }
        assert!(settle(&mut r, Some("A"), None, false));
        assert_eq!(r.displayed.as_deref(), Some("A"));
        // A speaker the row never showed still needs only the ordinary count.
        let mut fresh = RowDisplay {
            displayed: Some("B".into()),
            shown_before: vec!["A".into()],
            ..Default::default()
        };
        for _ in 1..PASSES_TO_CHANGE {
            assert!(!settle(&mut fresh, Some("C"), None, false));
        }
        assert!(settle(&mut fresh, Some("C"), None, false));
    }

    #[test]
    fn a_wobble_never_reaches_the_screen() {
        let mut r = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        for candidate in ["B", "A", "C", "A", "B"] {
            assert!(!settle(&mut r, Some(candidate), None, false));
        }
        assert_eq!(r.displayed.as_deref(), Some("A"));
        assert_eq!(r.changes, 0);
    }

    #[test]
    fn withdrawing_a_speaker_needs_several_passes_that_heard_the_row() {
        let mut r = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        for _ in 1..PASSES_TO_WITHDRAW {
            assert!(!settle(&mut r, None, None, false));
        }
        assert!(settle(&mut r, None, None, false));
        assert_eq!(r.displayed, None);
    }

    #[test]
    fn a_pass_without_the_rows_audio_never_takes_its_speaker_away() {
        let mut r = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        let unheard = Settle {
            mature: true,
            heard: false,
            ..Settle::default()
        };
        for _ in 0..PASSES_TO_WITHDRAW * 2 {
            assert!(!settle_row(&mut r, unheard));
        }
        // Not even at Stop: the last turn's audio can end past the tap.
        assert!(!settle_row(
            &mut r,
            Settle {
                final_pass: true,
                ..unheard
            }
        ));
        assert_eq!(r.displayed.as_deref(), Some("A"));
        // With its audio heard, the final pass does withdraw.
        assert!(settle_row(
            &mut r,
            Settle {
                final_pass: true,
                heard: true,
                ..unheard
            }
        ));
        assert_eq!(r.displayed, None);
    }

    #[test]
    fn an_absorbed_id_moves_at_once() {
        let mut r = RowDisplay {
            displayed: Some("B".into()),
            ..Default::default()
        };
        assert!(settle(&mut r, Some("A"), Some("A"), false));
        assert_eq!(r.displayed.as_deref(), Some("A"));
    }

    #[test]
    fn an_immature_unit_waits_until_it_matures_or_has_waited_long_enough() {
        let mut r = RowDisplay::default();
        // Maturity on its own: agreement is covered above.
        let young = Settle {
            candidate: Some("A"),
            age_ms: 500,
            rules: DisplayRules {
                first_passes: 1,
                ..DisplayRules::default()
            },
            ..Settle::default()
        };
        assert!(!settle_row(&mut r, young));
        assert_eq!(r.displayed, None);
        assert!(settle_row(
            &mut r,
            Settle {
                mature: true,
                ..young
            }
        ));
        let mut waited = RowDisplay::default();
        assert!(settle_row(
            &mut waited,
            Settle {
                age_ms: MAX_PENDING_MS,
                ..young
            }
        ));
    }

    #[test]
    fn a_settled_row_needs_more_agreeing_passes_to_change() {
        let mut r = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        let old = Settle {
            candidate: Some("B"),
            mature: true,
            age_ms: SETTLED_AFTER_MS,
            ..Settle::default()
        };
        for _ in 1..PASSES_TO_CHANGE_SETTLED {
            assert!(!settle_row(&mut r, old));
        }
        assert!(settle_row(&mut r, old));
        assert_eq!(r.displayed.as_deref(), Some("B"));
    }

    #[test]
    fn the_final_pass_applies_the_best_answer_but_never_over_a_correction() {
        let mut r = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        let last = Settle {
            candidate: Some("B"),
            age_ms: SETTLED_AFTER_MS * 10,
            final_pass: true,
            ..Settle::default()
        };
        assert!(settle_row(&mut r, last));
        assert_eq!(r.displayed.as_deref(), Some("B"));
        let mut fresh = RowDisplay::default();
        assert!(settle_row(&mut fresh, last));
        let mut corrected = RowDisplay {
            displayed: Some("M".into()),
            ..Default::default()
        };
        assert!(!settle_row(
            &mut corrected,
            Settle {
                locked: true,
                ..last
            }
        ));
    }

    #[test]
    fn a_locked_row_never_changes() {
        let mut r = RowDisplay {
            displayed: Some("M".into()),
            ..Default::default()
        };
        for _ in 0..3 {
            assert!(!settle(&mut r, Some("A"), Some("A"), true));
        }
        assert_eq!(r.displayed.as_deref(), Some("M"));
    }

    #[test]
    fn a_waiting_voice_keeps_the_spare_its_rows_count_toward() {
        // The same grouping, numbered the other way round. Handing spares out
        // in order would swap the two voices' ids, and every waiting row would
        // start counting its agreeing passes again.
        let rows = vec![waiting(3000.0, 0, "S3"), waiting(3000.0, 1, "S2")];
        let spare = ["S2".to_string(), "S3".to_string()];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &spare, minter());
        assert_eq!(map.ids, vec!["S3".to_string(), "S2".to_string()]);
        assert!(map.minted.is_empty());
    }

    #[test]
    fn a_row_changing_speaker_keeps_the_spare_it_counts_toward() {
        // A shown row whose group split away counts toward the new group's id;
        // that id must not move to another spare between passes either.
        let changing = PassRow {
            pending: Some("S3".to_owned()),
            ..row(1000.0, Some(1), Some("S1"))
        };
        let rows = vec![row(3000.0, Some(0), Some("S1")), changing];
        let spare = ["S2".to_string(), "S3".to_string()];
        let map = map_clusters(&rows, &[None, None], &HashMap::new(), &[], &spare, minter());
        assert_eq!(map.ids, vec!["S1".to_string(), "S3".to_string()]);
        assert!(map.absorbed.is_empty());
    }

    #[test]
    fn pending_votes_are_weighed_by_audio_not_counted_by_rows() {
        // Two short rows count toward S2, one long row toward S3: the audio decides.
        let rows = vec![
            waiting(1000.0, 0, "S2"),
            waiting(1000.0, 0, "S2"),
            waiting(5000.0, 0, "S3"),
        ];
        let spare = ["S2".to_string(), "S3".to_string()];
        let map = map_clusters(&rows, &[None], &HashMap::new(), &[], &spare, minter());
        assert_eq!(map.ids, vec!["S3".to_string()]);
    }

    #[test]
    fn a_pending_vote_never_takes_a_shown_id_or_one_outside_the_spares() {
        let rows = vec![
            row(3000.0, Some(0), Some("S1")),
            // S1 is on screen, so it is nobody's spare.
            waiting(9000.0, 1, "S1"),
            // Not a spare either (a reader's speaker is never handed out).
            waiting(9000.0, 2, "M1"),
        ];
        let spare = ["S2".to_string()];
        let map = map_clusters(
            &rows,
            &[None, None, None],
            &HashMap::new(),
            &[],
            &spare,
            minter(),
        );
        assert_eq!(
            map.ids,
            vec!["S1".to_string(), "S2".to_string(), "new1".to_string()]
        );
        assert!(map.absorbed.is_empty());
    }

    #[test]
    fn the_shipped_display_rules_are_the_measured_lum_0296_values() {
        // LUM-0296's benchmark chose these numbers. Tests that loop up to the
        // constants pin the mechanism, not the numbers.
        let r = DisplayRules::default();
        assert_eq!(
            (
                r.first_passes,
                r.change_passes,
                r.settled_change_passes,
                r.settled_after_ms,
                r.return_passes
            ),
            (2, 3, 6, 15_000, 6)
        );
    }

    #[test]
    fn a_change_a_settled_change_and_a_return_take_three_six_and_six_passes() {
        let pass = |r: &mut RowDisplay, candidate: &str, age_ms: i64| {
            settle_row(
                r,
                Settle {
                    candidate: Some(candidate),
                    mature: true,
                    heard: true,
                    age_ms,
                    ..Settle::default()
                },
            )
        };
        let mut fresh = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        assert!(!pass(&mut fresh, "B", 0));
        assert!(!pass(&mut fresh, "B", 0));
        assert!(pass(&mut fresh, "B", 0));

        let mut read = RowDisplay {
            displayed: Some("A".into()),
            ..Default::default()
        };
        for _ in 0..5 {
            assert!(!pass(&mut read, "B", 15_000));
        }
        assert!(pass(&mut read, "B", 15_000));

        let mut back = RowDisplay {
            displayed: Some("B".into()),
            shown_before: vec!["A".into()],
            ..Default::default()
        };
        for _ in 0..5 {
            assert!(!pass(&mut back, "A", 0));
        }
        assert!(pass(&mut back, "A", 0));
    }
}
