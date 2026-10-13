//! A person's small leftover groups join them at Stop (LUM-0324).

use super::*;

/// How alike a held-back group's voice must be to a shown group's before it may join it: the
/// plain cosine of the two groups' voice averages (LUM-0324).
pub const SMALL_GROUP_JOIN_COSINE: f32 = 0.50;

/// How much closer to that group than to the runner-up a held-back group must be (LUM-0324).
pub const SMALL_GROUP_JOIN_MARGIN: f32 = 0.05;

/// Join each anonymous group holding less line time than the speaker floor
/// ([`speaker_floor_ms`]) to the shown group its voice clearly matches ([`Opts::join_small_groups`]).
///
/// Over a whole meeting some of a person's lines found small groups of their own. The app does
/// not number a group under the floor (LUM-0318), so those lines read "Unknown speaker" although
/// their person is on screen. Such a group joins the group, among those at or above the floor,
/// whose voice average is closest, when that plain cosine reaches [`SMALL_GROUP_JOIN_COSINE`]
/// and beats the runner-up by [`SMALL_GROUP_JOIN_MARGIN`]. With fewer than two such groups there
/// is no runner-up to beat, and nothing joins: a quiet second person in a one-speaker meeting
/// stays unnamed. A named group under the floor (the app shows it anyway) is neither a target
/// nor a runner-up. Every row of the joining group must be able to join: none overlaps a row of
/// the target or a row already carrying the target's name, none is held apart from them, and
/// none refused the target or that name.
///
/// A group stays where it is when it carries a name of its own, holds a row the reader decided
/// (a [`Reason::Locked`] row, or a row in `reader_rows`: a line of a speaker the reader named,
/// and in the live engine also a correction, which it hands the pass as an ordinary row), or
/// has no heard voice. The target's name is the one the naming step gave its rows, never a
/// reader's label: neither a reader's row nor a row the neighbour fill labelled between two of
/// them gives it.
///
/// Voices, held times and the shown groups come from the groups as they were before any join;
/// the joins are then accepted one at a time, in group order, each checked against the rows
/// already joined. Refusals of a joined group carry over to its target. The emptied groups are
/// returned so the caller can close the gaps in the numbering.
///
/// Joining groups while they form, on the same evidence, also joined two different people whose
/// voices sound alike (LUM-0311). Here only groups the floor would hide anyway move, and only into
/// a group at or above it, so two groups at or above the floor never merge.
pub(super) fn join_small_groups(
    rows: &[AttributionRow],
    observed: &[Observed],
    verdicts: &mut [RowVerdict],
    reader_rows: &[super::ReaderRow],
    separations: &local_separation::CorroboratedSeparations,
    work: &mut AttributionWork<'_>,
) -> Result<std::collections::BTreeSet<usize>, String> {
    let mut held: BTreeMap<usize, i64> = BTreeMap::new();
    for (row, verdict) in rows.iter().zip(verdicts.iter()) {
        if let Some(cluster) = verdict.cluster {
            *held.entry(cluster).or_default() += (row.end_ms - row.start_ms).max(0);
        }
    }
    let floor = speaker_floor_ms(covered_ms(
        rows.iter().map(|row| (row.start_ms, row.end_ms)).collect(),
    ));
    let mut voices: BTreeMap<usize, Vec<f32>> = BTreeMap::new();
    for o in observed {
        work.spend(0)?;
        if let Some(cluster) = verdicts[o.index].cluster {
            let voice = voices
                .entry(cluster)
                .or_insert_with(|| vec![0.0; o.embedding.len()]);
            for (acc, x) in voice.iter_mut().zip(&o.embedding) {
                *acc += *x * o.voiced as f32;
            }
        }
    }
    for voice in voices.values_mut() {
        normalise(voice);
    }
    let fixed: std::collections::BTreeSet<usize> = verdicts
        .iter()
        .enumerate()
        .filter(|(i, v)| {
            v.reason == Reason::Locked
                || v.speaker.is_some()
                || reader_rows.get(*i).is_some_and(Option::is_some)
        })
        .filter_map(|(_, v)| v.cluster)
        .collect();
    // A reader's row keeps the reader's own label, and the neighbour fill can copy that label
    // onto the rows between two of them; only the other rows carry the naming step's name.
    let names: BTreeMap<usize, String> = verdicts
        .iter()
        .filter(|v| !matches!(v.reason, Reason::Locked | Reason::Enclosed))
        .filter_map(|v| Some((v.cluster?, v.speaker.clone()?)))
        .collect();
    let shown: Vec<usize> = held
        .iter()
        .filter(|(_, ms)| **ms >= floor)
        .map(|(cluster, _)| *cluster)
        .collect();
    let mut emptied = std::collections::BTreeSet::new();
    for (&small, &ms) in &held {
        work.spend(shown.len())?;
        if ms >= floor || fixed.contains(&small) {
            continue;
        }
        let Some(voice) = voices.get(&small) else {
            continue;
        };
        let mut scored: Vec<(f32, usize)> = shown
            .iter()
            .filter_map(|c| voices.get(c).map(|other| (cosine(voice, other), *c)))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (Some(&(best, target)), Some(&(runner_up, _))) = (scored.first(), scored.get(1)) else {
            continue;
        };
        // Written as what qualifies, so a score that is not a number never joins.
        if !(best >= SMALL_GROUP_JOIN_COSINE && best - runner_up >= SMALL_GROUP_JOIN_MARGIN) {
            continue;
        }
        let name = names.get(&target).cloned();
        let members: Vec<usize> = (0..verdicts.len())
            .filter(|&i| verdicts[i].cluster == Some(small))
            .collect();
        work.spend(members.len().saturating_mul(rows.len()).saturating_mul(2))?;
        let all_may_join = members.iter().all(|&i| {
            row_can_join_cluster(rows, i, target, verdicts, separations)
                && !verdicts[i].refused_clusters.contains(&target)
                && name.as_ref().is_none_or(|name| {
                    !verdicts[i].rejected_profile_ids.contains(name)
                        && row_can_join_members(rows, i, verdicts, separations, |v| {
                            v.speaker.as_ref() == Some(name)
                        })
                })
        });
        if !all_may_join {
            continue;
        }
        for verdict in verdicts.iter_mut() {
            if verdict.cluster == Some(small) {
                verdict.cluster = Some(target);
                verdict.speaker = name.clone();
            }
            if let Some(slot) = verdict.refused_clusters.iter().position(|&c| c == small) {
                verdict.refused_clusters.remove(slot);
                if !verdict.refused_clusters.contains(&target) {
                    verdict.refused_clusters.push(target);
                }
            }
        }
        emptied.insert(small);
    }
    Ok(emptied)
}
