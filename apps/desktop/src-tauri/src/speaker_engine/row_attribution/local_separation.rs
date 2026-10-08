//! Independent local turn evidence for saved-row clustering.

use super::*;
use crate::speaker_engine::segmentation::ContextReading;
use std::collections::BTreeSet;

const CONTEXT_SAMPLES: usize = 160_000;
pub(crate) const HOP_SAMPLES: usize = CONTEXT_SAMPLES / 2;
const MAX_SEPARATIONS: usize = 1_000_000;
const MAX_CONTEXT_ROWS: usize = 512;

pub(super) fn collect(
    rows: &[AttributionRow],
    samples: usize,
    read: impl FnMut(usize, usize) -> Result<ContextReading, String>,
    cancelled: &dyn Fn() -> bool,
) -> Result<LocalEvidence, String> {
    collect_bounded(rows, samples, read, cancelled, MAX_SEPARATIONS)
}

fn collect_bounded(
    rows: &[AttributionRow],
    samples: usize,
    mut read: impl FnMut(usize, usize) -> Result<ContextReading, String>,
    cancelled: &dyn Fn() -> bool,
    max_pairs: usize,
) -> Result<LocalEvidence, String> {
    let mut pairs = BTreeSet::new();
    let mut agreements = BTreeSet::new();
    let mut voices = vec![VoiceCounts::default(); rows.len()];
    // A context ending before the first row starts holds no row, so the scan
    // begins at the first one that can: a caller that passes only its newest
    // rows reads only their stretch of audio, however long the meeting.
    let first = rows
        .iter()
        .map(|row| ms_to_sample(row.start_ms))
        .min()
        .unwrap_or(samples);
    let from = (first / HOP_SAMPLES).saturating_sub(1) * HOP_SAMPLES;
    for start in (from..samples).step_by(HOP_SAMPLES) {
        if cancelled() {
            return Err("cancelled".into());
        }
        let end = start.saturating_add(CONTEXT_SAMPLES).min(samples);
        let mut support = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            if index % 256 == 0 && cancelled() {
                return Err("cancelled".into());
            }
            if ms_to_sample(row.start_ms) < end && ms_to_sample(row.end_ms) > start {
                if support.len() == MAX_CONTEXT_ROWS {
                    return Err("too_many_context_rows".into());
                }
                support.push((index, [0usize; 3]));
            }
        }
        // Every context that holds a row says how many voices it heard there
        // (LUM-0311); only one that holds two rows can also tell them apart.
        if support.is_empty() {
            continue;
        }
        let reading = read(start, end)?;
        for run in &reading.voices {
            let heard = run.mask.count_ones();
            if heard == 0 {
                continue;
            }
            for (index, _) in &support {
                let row = &rows[*index];
                let a = ms_to_sample(row.start_ms).max(start.saturating_add(run.start));
                let b = ms_to_sample(row.end_ms).min(start.saturating_add(run.end));
                let counts = &mut voices[*index];
                if heard == 1 {
                    counts.one = counts.one.saturating_add(b.saturating_sub(a));
                } else {
                    counts.two = counts.two.saturating_add(b.saturating_sub(a));
                }
            }
        }
        if support.len() < 2 {
            continue;
        }
        // A context is never larger than one model window. Local indices are
        // discarded before advancing, so equal indices across windows cannot
        // manufacture agreement or disagreement.
        for span in &reading.turns {
            if cancelled() {
                return Err("cancelled".into());
            }
            if span.origin.window != 0 || !matches!(span.origin.local_speaker, 1 | 2 | 4) {
                continue;
            }
            let local = span.origin.local_speaker.trailing_zeros() as usize;
            for (index, counts) in &mut support {
                let row = &rows[*index];
                let a = ms_to_sample(row.start_ms).max(start.saturating_add(span.turn.start));
                let b = ms_to_sample(row.end_ms).min(start.saturating_add(span.turn.end).min(end));
                counts[local] = counts[local].saturating_add(b.saturating_sub(a));
            }
        }
        let owners: Vec<_> = support
            .iter()
            .filter_map(|(index, counts)| {
                let nonzero: Vec<_> = counts.iter().enumerate().filter(|(_, n)| **n > 0).collect();
                match nonzero.as_slice() {
                    [(local, count)] if **count >= super::super::embedder::MIN_EMBED_SAMPLES => {
                        Some((*index, *local))
                    }
                    _ => None,
                }
            })
            .collect();
        for (position, &(a, owner)) in owners.iter().enumerate() {
            if cancelled() {
                return Err("cancelled".into());
            }
            for &(b, other) in &owners[position + 1..] {
                if owner != other {
                    pairs.insert((a.min(b), a.max(b)));
                    if pairs.len() > max_pairs {
                        return Err("too_many_local_separations".into());
                    }
                } else if agreements.len() < max_pairs {
                    // Past the budget the rest are left out, which can only keep more
                    // neighbourhoods apart, never fewer ([`corroborate`]).
                    agreements.insert((a.min(b), a.max(b)));
                }
            }
        }
    }
    if cancelled() {
        return Err("cancelled".into());
    }
    Ok(LocalEvidence {
        separations: pairs.into_iter().collect(),
        agreements: agreements.into_iter().collect(),
        voices,
    })
}

#[derive(Default)]
pub(super) struct CorroboratedSeparations {
    direct: BTreeSet<(usize, usize)>,
    anchor_components: Vec<Option<usize>>,
    component_pairs: BTreeSet<(usize, usize)>,
}

#[cfg(test)]
impl CorroboratedSeparations {
    /// Separations that keep each of `pairs` of rows apart, and nothing else.
    pub(super) fn direct_for_tests(pairs: &[(usize, usize)]) -> Self {
        Self {
            direct: pairs.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect(),
            ..Self::default()
        }
    }
}

impl CorroboratedSeparations {
    pub(super) fn conflicts(&self, a: usize, b: usize) -> bool {
        if self.direct.contains(&(a.min(b), a.max(b))) {
            return true;
        }
        match (self.anchor_components.get(a), self.anchor_components.get(b)) {
            (Some(Some(left)), Some(Some(right))) => self
                .component_pairs
                .contains(&((*left).min(*right), (*left).max(*right))),
            _ => false,
        }
    }
}

/// Local indices alone are noisy. Require the two rows to agree with separate
/// groups of closest long-row examples before allowing an exclusion to affect
/// global linkage. These groups never assign final owners or force a merge.
/// `raw` holds the observations' plain cosines and `sim` their normalised
/// scores, both as the pass computed them.
///
/// The separations between two groups (neighbourhoods) count unless the model heard
/// more pairs of their rows as one speaker than as two (`agreements`,
/// [`Opts::turn_agreements`], LUM-0320), and at least [`Opts::min_turn_agreements`] of
/// them (LUM-0322: the live engine's passes before Stop ask for more). When they count,
/// each keeps its own two rows apart and the two neighbourhoods apart as a whole; when
/// outvoted, none of them does.
/// Both are counted as distinct pairs of rows, so a pair heard in two overlapping
/// stretches counts once. One wrong call used to keep a person's two neighbourhoods
/// apart for the rest of the meeting: on a whole public meeting through the app's own
/// audio path, the person who talked most stayed two speakers because of one separated
/// pair of their lines, against 23 pairs heard as one speaker; every pair of different
/// people there had 2-5 separated pairs and none heard as one.
#[allow(clippy::too_many_arguments)]
pub(super) fn corroborate(
    rows: &[AttributionRow],
    observed: &[Observed],
    raw: &[Vec<f32>],
    sim: &[Vec<f32>],
    stats: &[(f32, f32)],
    opts: Opts,
    pairs: &[(usize, usize)],
    agreements: &[(usize, usize)],
    cancelled: &dyn Fn() -> bool,
) -> Result<CorroboratedSeparations, String> {
    if cancelled() {
        return Err("cancelled".into());
    }
    let mut result = CorroboratedSeparations::default();
    if pairs.is_empty() {
        return Ok(result);
    }
    let anchors: Vec<_> = observed
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            (o.voiced >= opts.min_voiced_to_found && rows[o.index].locked_speaker.is_none())
                .then_some(i)
        })
        .collect();
    if anchors.len() < 2 {
        return Ok(result);
    }
    let mut labels: Vec<_> = (0..anchors.len()).collect();
    for (slot, &a) in anchors.iter().enumerate() {
        if cancelled() {
            return Err("cancelled".into());
        }
        let eligible: Vec<_> = anchors
            .iter()
            .enumerate()
            .filter(|(other, b)| {
                if slot == *other {
                    return false;
                }
                let x = &rows[observed[a].index];
                let y = &rows[observed[**b].index];
                !(x.start_ms < y.end_ms && y.start_ms < x.end_ms)
                    && sim[a][**b] >= opts.found_z
                    && raw[a][**b] >= opts.found_raw_floor
            })
            .map(|(other, &b)| (other, sim[a][b]))
            .collect();
        let best = eligible.iter().map(|(_, s)| *s).max_by(f32::total_cmp);
        for (other, score) in eligible {
            if Some(score) != best {
                continue;
            }
            let from = labels[other];
            let to = labels[slot];
            for label in &mut labels {
                if *label == from {
                    *label = to;
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (&index, &label) in anchors.iter().zip(&labels) {
        groups.entry(label).or_default().push(index);
    }
    let groups: Vec<_> = groups.into_values().collect();
    let mut centroids = Vec::new();
    for members in &groups {
        if cancelled() {
            return Err("cancelled".into());
        }
        let mut centroid = vec![0.0; observed[members[0]].embedding.len()];
        for &member in members {
            for (acc, x) in centroid.iter_mut().zip(&observed[member].embedding) {
                *acc += *x * observed[member].voiced as f32;
            }
        }
        normalise(&mut centroid);
        centroids.push(centroid);
    }
    let cohort = super::super::reference_cohort::reference_cohort_for(
        super::super::embedder::EMBEDDING_MODEL_TAG,
    );
    let centroid_stats: Vec<_> = centroids
        .iter()
        .map(|v| cohort_stats(v, cohort, COHORT_TOP_N))
        .collect();
    let mut component_for_row = vec![None; rows.len()];
    for (component, members) in groups.iter().enumerate() {
        for &member in members {
            component_for_row[observed[member].index] = Some(component);
        }
    }
    for (i, o) in observed.iter().enumerate() {
        if cancelled() {
            return Err("cancelled".into());
        }
        if component_for_row[o.index].is_some() || rows[o.index].locked_speaker.is_some() {
            continue;
        }
        let (best, runner) = best_two_z(&centroids, &centroid_stats, &o.embedding, stats[i]);
        if let Some((winner, score)) = best {
            if score >= opts.assign_z
                && score - runner.map_or(f32::NEG_INFINITY, |(_, s)| s) >= opts.assign_z_margin
            {
                component_for_row[o.index] = Some(winner);
            }
        }
    }
    result.anchor_components = component_for_row.clone();
    let neighbourhoods =
        |a: usize, b: usize| match (component_for_row.get(a), component_for_row.get(b)) {
            (Some(Some(left)), Some(Some(right))) if left != right => {
                Some(((*left).min(*right), (*left).max(*right)))
            }
            _ => None,
        };
    let mut agreed: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    if opts.turn_agreements {
        for &(a, b) in agreements {
            if cancelled() {
                return Err("cancelled".into());
            }
            if let Some(pair) = neighbourhoods(a, b) {
                *agreed.entry(pair).or_default() += 1;
            }
        }
    }
    let mut separated: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for &(a, b) in pairs {
        if cancelled() {
            return Err("cancelled".into());
        }
        if let Some(pair) = neighbourhoods(a, b) {
            separated
                .entry(pair)
                .or_default()
                .push((a.min(b), a.max(b)));
        }
    }
    // Outvoted separations count for nothing, not even for their own two rows: the model
    // heard those neighbourhoods as one speaker more often than as two. A tie still counts,
    // and so does a majority of fewer readings than the pass asks for.
    for (pair, rows_apart) in separated {
        let readings = agreed.get(&pair).copied().unwrap_or(0);
        if readings <= rows_apart.len() || readings < opts.min_turn_agreements {
            result.direct.extend(rows_apart);
            result.component_pairs.insert(pair);
        }
    }
    if cancelled() {
        return Err("cancelled".into());
    }
    Ok(result)
}

#[path = "local_separation/tests.rs"]
#[cfg(test)]
mod tests;
