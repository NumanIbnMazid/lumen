//! Only turn an acoustic cluster into a saved speaker when the whole meeting supports it.
use super::*;
use crate::speaker_engine::live_rows::quiet_speakers::{
    QUIET_SPEAKER_MAX_SIMILARITY, QUIET_SPEAKER_MIN_MS, QUIET_SPEAKER_MIN_SELF_SIMILARITY,
    QUIET_SPEAKER_MIN_TURNS,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Group {
    spans: Vec<(i64, i64)>,
    duration: i64,
    centroid: Vec<f32>,
    long_sum: Vec<f32>,
    long_count: usize,
    has_founder: bool,
    name: Option<String>,
    reader: Option<String>,
    members: Vec<usize>,
}

impl Group {
    fn observe(&mut self, observation: &Observed) {
        let voice = &observation.embedding;
        self.has_founder |= observation.voiced >= MIN_VOICED_SAMPLES_TO_FOUND;
        if self.centroid.is_empty() {
            self.centroid.resize(voice.len(), 0.);
            self.long_sum.resize(voice.len(), 0.);
        }
        for (sum, value) in self.centroid.iter_mut().zip(voice) {
            *sum += *value * observation.voiced as f32;
        }
        if observation.voiced >= SAMPLE_RATE {
            self.long_count += 1;
            for (sum, value) in self.long_sum.iter_mut().zip(voice) {
                *sum += *value;
            }
        }
    }

    fn consistent_turns(&self) -> bool {
        // For unit vectors, the squared norm of their sum is n plus twice the sum of pairwise cosines.
        let n = self.long_count as f32;
        self.long_count >= QUIET_SPEAKER_MIN_TURNS
            && (cosine(&self.long_sum, &self.long_sum) - n) / (n * (n - 1.))
                >= QUIET_SPEAKER_MIN_SELF_SIMILARITY
    }
    fn corroborated_quiet_voice(&self) -> bool {
        self.duration >= QUIET_SPEAKER_MIN_MS && self.consistent_turns()
    }
}

fn select_groups(
    groups: &BTreeMap<usize, Group>,
    floor: i64,
    expected: Option<usize>,
    reader_count: usize,
    work: &mut AttributionWork<'_>,
) -> Result<BTreeSet<usize>, String> {
    let mut ranked: Vec<_> = groups.keys().copied().collect();
    ranked.sort_by_key(|id| (std::cmp::Reverse(groups[id].duration), *id));
    let mut kept = BTreeSet::new();
    if let Some(limit) = expected {
        if reader_count > limit {
            return Err("speaker_count_conflict".into());
        }
        // A correction without an acoustic cluster still occupies its place in the count.
        let mut readers = BTreeSet::new();
        for &id in &ranked {
            if groups[&id]
                .reader
                .as_ref()
                .is_some_and(|r| readers.insert(r.as_str()))
            {
                kept.insert(id);
            }
        }
        for _ in 0..limit - reader_count {
            let mut winner = None;
            let mut best = 0.;
            for &id in &ranked {
                let group = &groups[&id];
                if kept.contains(&id) || group.reader.is_some() || group.centroid.is_empty() {
                    continue;
                }
                // A supplied count is an upper bound. It cannot turn a noisy
                // fragment that lacks ordinary founding evidence into a participant.
                if group.name.is_none()
                    && group.duration < floor
                    && !group.corroborated_quiet_voice()
                {
                    continue;
                }
                work.spend(kept.len() + 1)?;
                let nearest = kept
                    .iter()
                    .map(|k| cosine(&group.centroid, &groups[k].centroid))
                    .fold(0., f32::max);
                let support = group.duration as f32 * (1. - nearest.clamp(0., 1.));
                if support > best {
                    best = support;
                    winner = Some(id);
                }
            }
            if let Some(id) = winner {
                kept.insert(id);
            } else {
                break;
            }
        }
    } else {
        let anchored = groups
            .values()
            .any(|g| g.reader.is_some() || g.name.is_some() || g.has_founder);
        for &id in &ranked {
            let group = &groups[&id];
            // Several clipped or overlapping snippets can add up to the duration
            // floor without supplying even one clean founding turn. Beside an
            // established voice, require repeatable voice evidence before numbering them.
            if group.reader.is_some()
                || group.name.is_some()
                || (group.duration >= floor
                    && (!anchored || group.has_founder || group.consistent_turns()))
            {
                kept.insert(id);
            }
        }
        for &id in &ranked {
            let group = &groups[&id];
            if !kept.contains(&id) && group.corroborated_quiet_voice() {
                work.spend(kept.len())?;
                if kept.iter().all(|s| {
                    cosine(&groups[s].centroid, &group.centroid) < QUIET_SPEAKER_MAX_SIMILARITY
                }) {
                    kept.insert(id);
                }
            }
        }
    }
    Ok(kept)
}

pub(super) fn reconcile(
    rows: &[AttributionRow],
    observed: &[Observed],
    evidence: &LocalEvidence,
    reader_rows: &[ReaderRow],
    verdicts: &mut [RowVerdict],
    opts: Opts,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let expected = opts.expected_speaker_count;
    let mixed = |i: usize| {
        opts.two_voice_bar
            .is_some_and(|bar| evidence.voices.get(i).is_some_and(|v| v.reaches(bar)))
    };
    if observed.is_empty() {
        return Ok(());
    }
    let mut work = AttributionWork::new(cancelled);
    let mut groups: BTreeMap<usize, Group> = BTreeMap::new();
    let mut reader_ids = BTreeSet::new();
    for (i, (row, verdict)) in rows.iter().zip(verdicts.iter()).enumerate() {
        let reader = row
            .locked_speaker
            .as_ref()
            .or_else(|| reader_rows.get(i).and_then(Option::as_ref))
            .filter(|id| !id.is_empty());
        reader_ids.extend(reader.cloned());
        if let Some(cluster) = verdict.cluster {
            let group = groups.entry(cluster).or_default();
            group.members.push(i);
            group.spans.push((row.start_ms, row.end_ms));
            if !matches!(verdict.reason, Reason::Locked | Reason::Enclosed)
                && verdict.speaker.is_some()
            {
                group.name.clone_from(&verdict.speaker);
            }
            if let Some(id) = reader {
                group.reader.get_or_insert_with(|| id.clone());
            }
        }
    }
    let mut observations = vec![None; rows.len()];
    for o in observed {
        observations[o.index] = Some(o);
        if !mixed(o.index) {
            if let Some(group) = verdicts[o.index].cluster.and_then(|c| groups.get_mut(&c)) {
                group.observe(o);
            }
        }
    }
    for group in groups.values_mut() {
        group.duration = covered_ms(std::mem::take(&mut group.spans));
        normalise(&mut group.centroid);
    }
    let floor = speaker_floor_ms(covered_ms(
        rows.iter().map(|row| (row.start_ms, row.end_ms)).collect(),
    ));
    let kept = select_groups(&groups, floor, expected, reader_ids.len(), &mut work)?;
    let mut members: BTreeMap<_, _> = kept
        .iter()
        .map(|&id| (id, groups[&id].members.clone()))
        .collect();
    let separated: BTreeSet<_> = evidence
        .separations
        .iter()
        .map(|&(a, b)| (a.min(b), a.max(b)))
        .collect();
    for i in 0..rows.len() {
        work.spend(0)?;
        let source = verdicts[i].cluster;
        if source.is_some_and(|id| kept.contains(&id)) || verdicts[i].reason == Reason::Locked {
            continue;
        }
        // Auto already tried the small-group join. With a known count, compare unplaced voices
        // against the retained roster. A veto on the acoustic winner cannot promote a runner-up.
        let mut scores = Vec::new();
        let quiet_fragment = source.is_some_and(|id| {
            groups[&id].duration < floor && groups[&id].corroborated_quiet_voice()
        });
        if (expected.is_some() || quiet_fragment) && !mixed(i) {
            if let Some(o) = observations[i] {
                work.spend(kept.len())?;
                for &id in &kept {
                    let target = &groups[&id];
                    let mut score = cosine(&o.embedding, &target.centroid);
                    if let Some(group) = source.map(|s| &groups[&s]) {
                        if score >= MIN_LIBRARY_SIMILARITY
                            && cosine(&o.embedding, &group.centroid) >= FOUND_RAW_FLOOR
                        {
                            score = score.max(cosine(&group.centroid, &target.centroid));
                        }
                    }
                    scores.push((score, id));
                }
            }
        }
        scores.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        if let Some(&(best, target)) = scores.first() {
            let next = scores.get(1).map_or(-1., |p| p.0);
            let name = groups[&target].name.as_ref();
            let qualifies = best >= FOUND_RAW_FLOOR
                && best - next >= small_groups::SMALL_GROUP_JOIN_MARGIN
                && !verdicts[i].refused_clusters.contains(&target)
                && name.is_none_or(|n| !verdicts[i].rejected_profile_ids.contains(n));
            let compatible = if qualifies {
                work.spend(members[&target].len())?;
                members[&target].iter().all(|&j| {
                    !rows_overlap(&rows[i], &rows[j])
                        && !separated.contains(&(i.min(j), i.max(j)))
                        && source.is_none_or(|s| !verdicts[j].refused_clusters.contains(&s))
                })
            } else {
                false
            };
            if compatible {
                verdicts[i].cluster = Some(target);
                verdicts[i].speaker = name.cloned();
                verdicts[i].score = best;
                verdicts[i].reason = Reason::Recognised;
                members.get_mut(&target).expect("retained cluster").push(i);
                continue;
            }
        }
        if source.is_some() || !kept.is_empty() {
            verdicts[i].cluster = None;
            verdicts[i].speaker = None;
            verdicts[i].reason = if source.is_some() {
                Reason::OutsideSavedRoster
            } else {
                Reason::UnconfirmedSpeaker
            };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        specs: &[(usize, i64, Vec<f32>)],
        expected: Option<usize>,
        separated: &[(usize, usize)],
    ) -> Vec<RowVerdict> {
        let mut rows = Vec::new();
        let mut observed = Vec::new();
        let mut verdicts = Vec::new();
        let mut start = 0;
        for (i, (group, ms, voice)) in specs.iter().enumerate() {
            let id = format!("row-{i}");
            rows.push(AttributionRow {
                id: id.clone(),
                start_ms: start,
                end_ms: start + ms,
                locked_speaker: None,
            });
            observed.push(Observed {
                index: i,
                embedding: voice.clone(),
                voiced: (*ms as usize) * 16,
            });
            verdicts.push(RowVerdict {
                id,
                cluster: Some(*group),
                speaker: None,
                score: 1.,
                reason: Reason::Founded,
                rejected_profile_ids: vec![],
                refused_clusters: vec![],
            });
            start += ms;
        }
        let evidence = LocalEvidence {
            separations: separated.to_vec(),
            ..Default::default()
        };
        reconcile(
            &rows,
            &observed,
            &evidence,
            &[],
            &mut verdicts,
            Opts {
                expected_speaker_count: expected,
                ..Default::default()
            },
            &|| false,
        )
        .unwrap();
        verdicts
    }

    #[test]
    fn auto_does_not_publish_isolated_fragments_and_preserves_a_corroborated_quiet_third_voice() {
        let mut rows = Vec::new();
        for _ in 0..20 {
            rows.push((0, 20_000, vec![1., 0., 0., 0.]));
            rows.push((1, 20_000, vec![0., 1., 0., 0.]));
        }
        rows.extend((0..4).map(|_| (2, 3_000, vec![0., 0., 1., 0.])));
        rows.push((3, 2_100, vec![0., 0., 0., 1.]));
        let result = run(&rows, None, &[]);
        assert!(result[40..44].iter().all(|v| v.cluster == Some(2)));
        assert_eq!(result[44].reason, Reason::OutsideSavedRoster);
        assert_eq!(result[44].cluster, None);
        rows.extend((0..4).map(|_| (4, 3_000, vec![0., 0., 1., 0.])));
        let repeated = run(&rows, None, &[]);
        assert!(
            repeated[45..].iter().all(|v| v.cluster == Some(2)),
            "both short stretches belong to the same quiet third speaker"
        );
    }

    #[test]
    fn saved_roster_distinguishes_repeated_short_speech_from_a_fragment_with_no_clean_turn() {
        let mut rows = vec![(0, 4000, vec![1., 0., 0.]), (1, 4000, vec![0., 1., 0.])];
        rows.extend((0..3).map(|_| (2, 1200, vec![0., 0., 1.])));
        rows.extend((0..4).map(|_| (3, 750, vec![0.707, 0.707, 0.])));
        let result = run(&rows, None, &[]);
        assert!(result[2..5].iter().all(|v| v.cluster == Some(2)));
        assert!(result[5..].iter().all(|v| v.cluster.is_none()));
    }

    #[test]
    fn guided_refit_rescues_rows_for_both_voices_and_respects_a_turn_change_and_ambiguity() {
        let rows = vec![
            (0, 12_000, vec![1., 0., 0.]),
            (1, 12_000, vec![0., 1., 0.]),
            (2, 1_200, vec![0.8, 0., 0.6]),
            (3, 1_200, vec![0., 0.8, 0.6]),
            (4, 1_200, vec![0.8, 0., 0.6]),
            (5, 1_200, vec![0., 0., 1.]),
        ];
        let result = run(&rows, Some(2), &[(0, 4)]);
        assert_eq!(
            result.iter().map(|v| v.cluster).collect::<Vec<_>>(),
            vec![Some(0), Some(1), Some(0), Some(1), None, None]
        );
        let generous = run(&rows, Some(64), &[(0, 4)]);
        assert!(generous.iter().all(|v| v.cluster.is_none_or(|id| id < 2)));
    }
}
