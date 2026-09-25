//! Lossless late partitions of finals whose word timing outlived a delayed
//! acoustic context. Planning is separate from the atomic ledger/row mutation.

use super::*;

const MAX_SOURCE_ROWS: usize = 512;
const MAX_PARTITIONS: usize = 32;
const MAX_RECEIPTS: usize = 128;
const MAX_SUPPORT_VISITS: usize = 800_000;
const MAX_PREPARED_ROWS: usize = 1_024;
const MAX_SOURCE_BYTES: usize = 64 * 1024;
const REASON: &str = "late_acoustic_boundary";
const UNKNOWN_REASON: &str = "late_acoustic_boundary_unknown";

#[derive(Clone, PartialEq)]
pub(super) struct ReplayReceipt {
    id: String,
    start_ms: i64,
    end_ms: i64,
    text: Arc<str>,
    lexical: Vec<TranscriptLexicalEvidenceJson>,
    epoch: VendorEpoch,
    provider: Option<ScopedProviderTurn>,
    children: Vec<String>,
    original_turn_key: Option<Arc<str>>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "scoped source receipt plus exact timed lexical replay proof"
)]
pub(super) fn replayed_partition<'a>(
    receipts: &VecDeque<ReplayReceipt>,
    rows: &'a VecDeque<LiveTranscriptSegment>,
    start: i64,
    end: i64,
    text: &str,
    epoch: &VendorEpoch,
    provider: Option<&ScopedProviderTurn>,
    lexical: &[TranscriptLexicalEvidenceJson],
) -> Option<&'a LiveTranscriptSegment> {
    let mut matching_child = None;
    for receipt in receipts.iter().rev() {
        let scoped = receipt.epoch.vendor == epoch.vendor
            && ((receipt.epoch.sequence == epoch.sequence
                && receipt.provider.as_ref() == provider)
                || receipt.epoch.sequence.abs_diff(epoch.sequence) == 1);
        if !scoped {
            continue;
        }
        if receipt.start_ms == start && receipt.end_ms == end && receipt.text.as_ref() == text {
            return rows.iter().find(|row| row.id == receipt.id);
        }
        // The early adapter lookup can race the atomic repair. Recognize an
        // already-prepared child only with the exact timed lexical payload of
        // that receipt's child. This is not whitespace-only global dedup.
        if lexical.is_empty() || start < receipt.start_ms || end > receipt.end_ms {
            continue;
        }
        // At most one row scan per replay lookup, and none for an ordinary
        // new final beyond retained source intervals.
        let candidate = *matching_child.get_or_insert_with(|| {
            rows.iter().find(|row| {
                row.lexical_evidence
                    .first()
                    .is_some_and(|unit| unit.start_ms == start)
                    && row
                        .lexical_evidence
                        .last()
                        .is_some_and(|unit| unit.end_ms == end)
                    && row.text.trim() == text.trim()
                    && row.lexical_evidence == lexical
            })
        });
        if let Some(row) = candidate {
            if receipt.children.iter().any(|id| id == &row.id) {
                return Some(row);
            }
        }
    }
    None
}

struct Patch {
    start: usize,
    count: usize,
    rows: Vec<LiveTranscriptSegment>,
}

struct Plan {
    row_epoch: u64,
    timeline_epoch: u64,
    engine_epoch: (u64, u64),
    transition_epoch: u64,
    stop: bool,
    generation: u64,
    expected_ledger: LiveTurnLedger,
    ledger: LiveTurnLedger,
    tail_offset: usize,
    tail: Vec<(LiveTranscriptSegment, bool)>,
    garbage: Vec<LiveTranscriptSegment>,
    repaired: usize,
    added: usize,
    terminal: bool,
    started: std::time::Instant,
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct LateBoundaryRepair {
    pub candidate_memberships: usize,
    pub repaired_memberships: usize,
    pub added_rows: usize,
    pub refused_memberships: usize,
    pub stale: bool,
    pub elapsed_ms: u64,
    pub support_visits: usize,
}

pub(super) fn automatic(row: &LiveTranscriptSegment, buffer: &LiveTranscriptBuffer) -> bool {
    let safe_reason = matches!(
        row.speaker_update_reason.as_deref(),
        None | Some(LOCAL_FIRST_WINDOW)
            | Some(LOCAL_FIRST_RELABEL)
            | Some(VENDOR_EPOCH_BRIDGE)
            | Some("acoustic_cluster")
            | Some("local_boundary")
            | Some("voice_library_live")
            | Some("speechmatics_live")
            | Some("elevenlabs_local_timeline")
            | Some(REASON)
    );
    !row.source_attribution_locked
        && safe_reason
        && row
            .speaker_id
            .as_deref()
            .and_then(|id| buffer.engine.row_for_cluster(id))
            .is_none_or(|speaker| speaker.match_source != "manual")
}

/// Every non-punctuation byte must be accounted for by timed evidence. Greedy
/// ordered matching admits repeated words only when none are skipped/left over.
pub(super) fn align(row: &LiveTranscriptSegment) -> Option<Vec<usize>> {
    if row.lexical_evidence.is_empty()
        || row.text.len() > MAX_SOURCE_BYTES
        || row.lexical_evidence.len() >= MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT
    {
        return None;
    }
    let mut starts = Vec::new();
    let mut cursor = 0;
    let mut end = row.start_ms;
    for unit in &row.lexical_evidence {
        let word = unit.text.trim();
        if word.is_empty()
            || unit.start_ms < end
            || unit.end_ms <= unit.start_ms
            || unit.start_ms < row.start_ms
            || unit.end_ms > row.end_ms
        {
            return None;
        }
        let offset = row.text[cursor..].find(word)? + cursor;
        if row.text[cursor..offset].chars().any(char::is_alphanumeric) {
            return None;
        }
        starts.push(offset);
        cursor = offset + word.len();
        end = unit.end_ms;
    }
    if row.text[cursor..].chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(starts)
}

fn owner(
    buffer: &LiveTranscriptBuffer,
    timeline: &[LocalSpeakerSegment],
    start: i64,
    end: i64,
    visits: &mut usize,
) -> Option<String> {
    if end <= start {
        return None;
    }
    let admits = buffer.channel_admits_for(start, end);
    let mut owner: Option<&str> = None;
    let mut intervals = Vec::new();
    for span in timeline {
        if *visits >= MAX_SUPPORT_VISITS {
            return None;
        }
        *visits += 1;
        let a = span.start_ms.max(start);
        let b = span.end_ms.min(end);
        if b <= a
            || admits
                .as_ref()
                .is_some_and(|admit| !admit(&span.cluster_id))
        {
            continue;
        }
        if owner.is_some_and(|id| id != span.cluster_id) {
            return None;
        }
        owner = Some(&span.cluster_id);
        intervals.push((a, b));
    }
    intervals.sort_unstable();
    let mut covered = 0;
    let mut frontier = start;
    for (a, b) in intervals {
        covered += (b - a.max(frontier)).max(0);
        frontier = frontier.max(b);
    }
    if covered.saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_DEN)
        < (end - start).saturating_mul(MIN_LOCAL_WINDOW_COVERAGE_NUM)
    {
        return None;
    }
    let id = owner?;
    let speaker = buffer.engine.row_for_cluster(id)?;
    if speaker.match_source == "manual" {
        return None;
    }
    Some(id.to_string())
}

fn distinct(buffer: &LiveTranscriptBuffer, a: &str, b: &str, visits: &mut usize) -> bool {
    if a == b {
        return false;
    }
    if buffer
        .engine
        .trusted_distinct_library_profiles(a, b, visits)
    {
        return true;
    }
    let (Some((ea, na)), Some((eb, nb))) = (
        buffer.engine.embedding_for_cluster(a),
        buffer.engine.embedding_for_cluster(b),
    ) else {
        return false;
    };
    let floor =
        if na.min(nb) < crate::speaker_engine::gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY {
            crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT_SINGLE_OBS
        } else {
            crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
        };
    ea.len() == eb.len() && crate::speaker_engine::gates::cosine_similarity(&ea, &eb) < floor
}

fn protected_unknown(row: &LiveTranscriptSegment) -> bool {
    row.source_attribution_locked
        && row.speaker_id.is_none()
        && row.speaker_update_reason.as_deref() == Some(UNKNOWN_REASON)
        && !row.lexical_evidence.is_empty()
}

fn receipted_unknown(
    row: &LiveTranscriptSegment,
    ledger: &LiveTurnLedger,
    rows: &[LiveTranscriptSegment],
    visits: &mut usize,
) -> bool {
    if !protected_unknown(row) {
        return false;
    }
    for receipt in &ledger.boundary_replays {
        let mut contains_row = false;
        for id in &receipt.children {
            if *visits >= MAX_SUPPORT_VISITS {
                return false;
            }
            *visits += 1;
            contains_row |= id == &row.id;
        }
        if !contains_row {
            continue;
        }
        let mut children = Vec::new();
        for id in &receipt.children {
            let mut child = None;
            for current in rows {
                if *visits >= MAX_SUPPORT_VISITS {
                    return false;
                }
                *visits += 1;
                if &current.id == id {
                    child = Some(current);
                    break;
                }
            }
            let Some(child) = child else {
                return false;
            };
            children.push(child);
        }
        if children
            .first()
            .is_none_or(|child| child.start_ms != receipt.start_ms)
            || children
                .last()
                .is_none_or(|child| child.end_ms != receipt.end_ms)
            || children
                .windows(2)
                .any(|pair| pair[0].end_ms != pair[1].start_ms)
            || children.iter().any(|child| {
                child.turn_epoch != receipt.epoch
                    || child.provider_turn != receipt.provider
                    || child.end_ms <= child.start_ms
                    || child
                        .lexical_evidence
                        .iter()
                        .any(|unit| unit.start_ms < child.start_ms || unit.end_ms > child.end_ms)
            })
        {
            return false;
        }
        return children
            .iter()
            .map(|child| child.text.as_ref())
            .collect::<String>()
            == receipt.text.as_ref()
            && children
                .iter()
                .flat_map(|child| child.lexical_evidence.iter())
                .eq(receipt.lexical.iter());
    }
    false
}

fn partition(
    buffer: &LiveTranscriptBuffer,
    timeline: &[LocalSpeakerSegment],
    source: &LiveTranscriptSegment,
    recovery: bool,
    visits: &mut usize,
) -> Option<Vec<LiveTranscriptSegment>> {
    if !automatic(source, buffer) && !recovery {
        return None;
    }
    if source.lexical_evidence.is_empty() {
        let mut row = source.clone();
        row.speaker_id = Some(owner(
            buffer,
            timeline,
            source.start_ms,
            source.end_ms,
            visits,
        )?);
        return Some(vec![row]);
    }
    let offsets = align(source)?;
    let owners: Vec<_> = source
        .lexical_evidence
        .iter()
        .map(|unit| owner(buffer, timeline, unit.start_ms, unit.end_ms, visits))
        .collect();
    if *visits >= MAX_SUPPORT_VISITS {
        return None;
    }
    let mut boundaries = vec![0];
    for index in 1..owners.len() {
        if owners[index] != owners[index - 1] {
            boundaries.push(index);
        }
    }
    if boundaries.len() > MAX_PARTITIONS {
        return None;
    }
    boundaries.push(owners.len());
    let mut rows = Vec::new();
    for pair in boundaries.windows(2) {
        let (first, last) = (pair[0], pair[1]);
        let mut row = source.clone();
        if first > 0 {
            row.id = Uuid::new_v4().to_string();
        }
        let byte_start = if first == 0 { 0 } else { offsets[first] };
        let byte_end = if last == owners.len() {
            source.text.len()
        } else {
            offsets[last]
        };
        row.presentation = match &source.presentation {
            Some(lineage) => Some(lineage.partition(&source.text, byte_start, byte_end)?),
            None => None,
        };
        row.text = Arc::from(&source.text[byte_start..byte_end]);
        row.start_ms = if first == 0 {
            source.start_ms
        } else {
            source.lexical_evidence[first].start_ms
        };
        row.end_ms = if last == owners.len() {
            source.end_ms
        } else {
            source.lexical_evidence[last].start_ms
        };
        row.lexical_evidence = source.lexical_evidence[first..last].to_vec();
        row.speaker_id = owners[first].clone();
        rows.push(row);
    }
    Some(rows)
}

impl LiveTranscriptBuffer {
    /// Synthetic headless captures only: inspect the real predicates without
    /// applying a plan or exporting acoustic vectors/profile names.
    #[cfg(test)]
    pub(crate) fn late_boundary_diagnostic_for_test(&self) -> serde_json::Value {
        const CAPTURE_ROWS: usize = 32;
        const CAPTURE_SPANS: usize = 4096;
        const CAPTURE_WORDS: usize = 512;
        const CAPTURE_WORD_OVERLAPS: usize = 16;
        const CAPTURE_DISTINCT_PAIRS: usize = 256;
        let revisions_before = self.atomic_boundary_revisions_for_test();
        let engine_before = self.engine.acoustic_assignment_epoch();
        let timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let rows = self
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rev()
            .take(CAPTURE_ROWS)
            .cloned()
            .collect::<Vec<_>>();
        let ledger = self
            .turn_ledger
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let captured_rows = rows.iter().rev().map(|row| {
            let mut visits = 0;
            let mut known_owners = Vec::new();
            let words = row.lexical_evidence.iter().take(CAPTURE_WORDS).map(|word| {
                let resolved = owner(self, &timeline, word.start_ms, word.end_ms, &mut visits);
                if let Some(id) = &resolved {
                    if !known_owners.contains(id) { known_owners.push(id.clone()); }
                }
                let overlapping = timeline.iter().filter(|span| span.start_ms < word.end_ms && span.end_ms > word.start_ms)
                    .take(CAPTURE_WORD_OVERLAPS).map(|span| serde_json::json!({
                        "startMs":span.start_ms.max(word.start_ms), "endMs":span.end_ms.min(word.end_ms), "clusterId":span.cluster_id
                    })).collect::<Vec<_>>();
                let overlaps_truncated = timeline.iter().filter(|span| span.start_ms < word.end_ms && span.end_ms > word.start_ms)
                    .nth(CAPTURE_WORD_OVERLAPS).is_some();
                serde_json::json!({"evidence":word, "actualOwner":resolved, "overlappingLocalSpans":overlapping,"overlapsTruncated":overlaps_truncated,
                    "unresolvedLocalSpeech":self.unresolved_local_speech_at(word.start_ms, word.end_ms)})
            }).collect::<Vec<_>>();
            let mut partition_visits = 0;
            let recovery = receipted_unknown(row,&ledger,&rows,&mut partition_visits);
            let parts = partition(self, &timeline, row, recovery, &mut partition_visits);
            let mut distinct_visits = 0;
            let mut distinct_pairs = Vec::new();
            'pairs: for (index,a) in known_owners.iter().enumerate() {
                for b in &known_owners[index+1..] {
                    if distinct_pairs.len() == CAPTURE_DISTINCT_PAIRS { break 'pairs; }
                    distinct_pairs.push(serde_json::json!({"from":a,"to":b,"actualDistinct":distinct(self,a,b,&mut distinct_visits)}));
                }
            }
            serde_json::json!({"rowId":row.id,"startMs":row.start_ms,"endMs":row.end_ms,
                "actualAutomatic":automatic(row,self),"actualLexicalAlignment":align(row).is_some(),
                "actualPartitionAccepted":parts.is_some(),"partitionRows":parts.as_ref().map(Vec::len),
                "partitionSupportVisits":partition_visits,"wordSupportVisits":visits,"words":words,
                "wordsTruncated":row.lexical_evidence.len()>CAPTURE_WORDS,"knownOwnerDistinctPairs":distinct_pairs,
                "distinctPairsTruncated":known_owners.len()*known_owners.len().saturating_sub(1)/2>CAPTURE_DISTINCT_PAIRS})
        }).collect::<Vec<_>>();
        let (plan, outcome) = self.plan_late_boundary_for(true);
        let revisions_after = self.atomic_boundary_revisions_for_test();
        let stable = revisions_before.segments == revisions_after.segments
            && revisions_before.timeline == revisions_after.timeline
            && revisions_before.transition == revisions_after.transition
            && engine_before == self.engine.acoustic_assignment_epoch();
        let result = serde_json::json!({"rows":captured_rows,"rowsTruncated":self.snapshot_segments().len()>CAPTURE_ROWS,
            "timeline":timeline.iter().take(CAPTURE_SPANS).map(|span| serde_json::json!({"startMs":span.start_ms,"endMs":span.end_ms,"clusterId":span.cluster_id})).collect::<Vec<_>>(),
            "timelineTruncated":timeline.len()>CAPTURE_SPANS,"terminalPlanAvailable":plan.is_some(),"terminalPlanningOutcome":outcome,
            "snapshotStable":stable});
        drop(plan);
        result
    }

    /// A timestamp cursor shared by creation and later mutation. It also stays
    /// ahead of a correction batch when multiple writes happen in one ms.
    pub(super) fn next_live_update_ms(&self) -> i64 {
        let now = now_ms();
        self.live_update_clock_ms
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |previous| {
                Some(now.max(previous.saturating_add(1)))
            })
            .map(|previous| now.max(previous.saturating_add(1)))
            .expect("timestamp update")
    }

    /// Adapters that partition a final themselves must check its exact original
    /// receipt before transforming it. Return the retained current first child,
    /// never the old source text; untimed repetition is deliberately excluded.
    pub(crate) fn replayed_final_partition(
        &self,
        start_ms: i64,
        end_ms: i64,
        text: &str,
        epoch: &VendorEpoch,
        provider_token: Option<&str>,
    ) -> Option<TranscriptSegmentRow> {
        if start_ms < 0 || end_ms <= start_ms {
            return None;
        }
        let ledger = self
            .turn_ledger
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let provider = ledger.scoped_provider_turn(epoch, provider_token);
        let rows = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner());
        replayed_partition(
            &ledger.boundary_replays,
            &rows,
            start_ms,
            end_ms,
            text,
            epoch,
            provider.as_ref(),
            &[],
        )
        .map(|row| self.snapshot_row(row))
    }

    /// Persistence must read lexical evidence and its partitioned rows together.
    pub fn snapshot_segments_with_lexical_evidence(
        &self,
    ) -> (
        Vec<TranscriptSegmentRow>,
        HashMap<String, Vec<TranscriptLexicalEvidenceJson>>,
    ) {
        let rows = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner());
        (
            rows.iter().map(|row| self.snapshot_row(row)).collect(),
            rows.iter()
                .filter(|row| !row.lexical_evidence.is_empty())
                .map(|row| (row.id.clone(), row.lexical_evidence.clone()))
                .collect(),
        )
    }

    #[cfg(test)]
    fn plan_late_boundary(&self) -> (Option<Plan>, LateBoundaryRepair) {
        self.plan_late_boundary_for(false)
    }

    fn plan_late_boundary_for(&self, terminal: bool) -> (Option<Plan>, LateBoundaryRepair) {
        let started = std::time::Instant::now();
        let mut outcome = LateBoundaryRepair::default();
        if !self.local_first() {
            return (None, outcome);
        }
        let stop = self.soniox_boundary_stop_pending.load(Ordering::Acquire);
        if stop && !terminal {
            return (None, outcome);
        }
        let generation = self.soniox_boundary_plan_generation.load(Ordering::Acquire);
        let transition_epoch = self.speaker_state_transition_epoch.load(Ordering::Acquire);
        if transition_epoch & 1 != 0 {
            return (None, outcome);
        }
        let Ok(engine) = self.engine.snapshot_local_boundary_candidates() else {
            return (None, outcome);
        };
        let timeline_guard = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let timeline = timeline_guard.iter().cloned().collect::<Vec<_>>();
        let timeline_epoch = self.local_timeline_content_epoch.load(Ordering::Acquire);
        drop(timeline_guard);
        if timeline.is_empty() {
            return (None, outcome);
        }
        let ledger_guard = self
            .turn_ledger
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let expected_ledger = ledger_guard.clone();
        let mut ledger = expected_ledger.clone();
        let guard = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let row_epoch = self.segments_content_epoch.load(Ordering::Acquire);
        let offset = guard.len().saturating_sub(MAX_SOURCE_ROWS);
        // Never partition just the tail of a membership that began outside the
        // bounded planning horizon; leave the whole membership unchanged.
        let excluded_key = if offset > 0 {
            guard[offset - 1].turn_key.clone()
        } else {
            None
        };
        let rows: Vec<_> = guard.iter().skip(offset).cloned().collect();
        drop(guard);
        drop(ledger_guard);
        let mut patches = Vec::new();
        let mut prepared_rows = 0;
        let mut cursor = 0;
        while cursor < rows.len() {
            let start = cursor;
            cursor += 1;
            while cursor < rows.len()
                && rows[start].turn_key.is_some()
                && rows[cursor].turn_key == rows[start].turn_key
                && rows[cursor].turn_epoch == rows[start].turn_epoch
            {
                cursor += 1;
            }
            let source = &rows[start..cursor];
            if source[0].turn_key.is_some() && source[0].turn_key == excluded_key {
                continue;
            }
            outcome.candidate_memberships += 1;
            if source
                .windows(2)
                .any(|pair| pair[0].end_ms > pair[1].start_ms)
            {
                outcome.refused_memberships += 1;
                continue;
            }
            let recoveries = source
                .iter()
                .map(|row| {
                    receipted_unknown(row, &expected_ledger, &rows, &mut outcome.support_visits)
                })
                .collect::<Vec<_>>();
            let Some(parts) = source
                .iter()
                .zip(&recoveries)
                .map(|(row, recovery)| {
                    partition(self, &timeline, row, *recovery, &mut outcome.support_visits)
                })
                .collect::<Option<Vec<_>>>()
            else {
                outcome.refused_memberships += 1;
                continue;
            };
            if parts.iter().zip(&recoveries).any(|(parts, recovery)| {
                *recovery && parts.iter().any(|row| row.speaker_id.is_none())
            }) {
                outcome.refused_memberships += 1;
                continue;
            }
            let mut replacement: Vec<_> = parts.iter().flatten().cloned().collect();
            if prepared_rows + replacement.len() > MAX_PREPARED_ROWS {
                outcome.refused_memberships += 1;
                continue;
            }
            let changes: Vec<_> = (1..replacement.len())
                .filter(|index| {
                    replacement[*index].speaker_id != replacement[*index - 1].speaker_id
                })
                .collect();
            let known_owners = replacement
                .iter()
                .filter_map(|row| row.speaker_id.as_deref())
                .collect::<Vec<_>>();
            let known_changes = known_owners
                .windows(2)
                .filter(|pair| pair[0] != pair[1])
                .collect::<Vec<_>>();
            let complete_recovery = recoveries.iter().all(|recovery| *recovery)
                && replacement.iter().all(|row| row.speaker_id.is_some());
            if known_changes.is_empty() && !complete_recovery {
                if replacement.iter().any(|row| row.speaker_id.is_none()) {
                    outcome.refused_memberships += 1;
                }
                continue;
            }
            if changes.len() >= MAX_PARTITIONS
                || known_changes
                    .iter()
                    .any(|pair| !distinct(self, pair[0], pair[1], &mut outcome.support_visits))
            {
                outcome.refused_memberships += 1;
                continue;
            }
            // Keep replay proof for every still-live repaired source. At the
            // bounded receipt limit, refuse this whole membership atomically.
            if ledger.boundary_replays.len() + source.len() > MAX_RECEIPTS {
                outcome.refused_memberships += 1;
                continue;
            }
            let original_key = source[0].turn_key.clone();
            let epoch = source[0].turn_epoch.clone();
            let was_active = original_key
                .as_ref()
                .is_some_and(|key| ledger.active_by_epoch.get(&epoch.sequence) == Some(key));
            let old_active_end = ledger
                .active(epoch.sequence)
                .map(|membership| membership.end_ms);
            let mut run_start = 0;
            let mut run_key = original_key;
            for run_end in changes
                .iter()
                .copied()
                .chain(std::iter::once(replacement.len()))
            {
                let activate = was_active
                    && run_end == replacement.len()
                    && old_active_end == Some(source.last().unwrap().end_ms);
                if run_start == 0 {
                    if let Some(key) = &run_key {
                        if let Some(membership) = ledger
                            .memberships
                            .iter_mut()
                            .find(|membership| &membership.key == key)
                        {
                            membership.end_ms = replacement[run_end - 1].end_ms;
                            membership.local_owner =
                                replacement[0].speaker_id.as_deref().map(Arc::from);
                            membership.closed = true;
                        }
                        if was_active {
                            ledger.active_by_epoch.remove(&epoch.sequence);
                        }
                    }
                }
                if run_start > 0 || run_key.is_none() {
                    run_key = ledger
                        .allocate(
                            &epoch,
                            source[0].provider_turn.clone(),
                            replacement[run_start].speaker_id.as_deref(),
                            replacement[run_start].start_ms,
                            replacement[run_end - 1].end_ms,
                            AllocationIntent {
                                activate,
                                from_final: true,
                            },
                        )
                        .turn_key
                        .map(Arc::from);
                }
                for row in &mut replacement[run_start..run_end] {
                    row.turn_key = run_key.clone();
                    row.turn_assignment_reason = TurnAssignmentReason::LocalStrictCoverage;
                    row.source_attribution_locked = row.speaker_id.is_none();
                    row.speaker_update_reason = Some(
                        if row.source_attribution_locked {
                            UNKNOWN_REASON
                        } else {
                            REASON
                        }
                        .into(),
                    );
                }
                run_start = run_end;
            }
            for (original, children) in source.iter().zip(&parts) {
                let ids: Vec<_> = children.iter().map(|row| row.id.clone()).collect();
                for receipt in &mut ledger.boundary_replays {
                    if let Some(index) = receipt.children.iter().position(|id| id == &original.id) {
                        receipt.children.splice(index..=index, ids.clone());
                    }
                }
                ledger.boundary_replays.push_back(ReplayReceipt {
                    id: original.id.clone(),
                    start_ms: original.start_ms,
                    end_ms: original.end_ms,
                    text: Arc::clone(&original.text),
                    lexical: original.lexical_evidence.clone(),
                    epoch: original.turn_epoch.clone(),
                    provider: original.provider_turn.clone(),
                    original_turn_key: original.turn_key.clone(),
                    children: ids,
                });
            }
            prepared_rows += replacement.len();
            patches.push(Patch {
                start: offset + start,
                count: source.len(),
                rows: replacement,
            });
        }
        if patches.is_empty() {
            return (None, outcome);
        }
        let repaired = patches.len();
        let added = patches
            .iter()
            .map(|patch| patch.rows.len() - patch.count)
            .sum();
        let garbage = Vec::with_capacity(rows.len());
        let mut tail: Vec<_> = rows.into_iter().map(|row| (row, false)).collect();
        for patch in patches.into_iter().rev() {
            let start = patch.start - offset;
            tail.splice(
                start..start + patch.count,
                patch.rows.into_iter().map(|row| (row, true)),
            );
        }
        (
            Some(Plan {
                row_epoch,
                timeline_epoch,
                engine_epoch: (engine.assignment_epoch, engine.library_identity_epoch),
                transition_epoch,
                stop,
                generation,
                expected_ledger,
                ledger,
                tail_offset: offset,
                tail,
                garbage,
                repaired,
                added,
                terminal,
                started,
            }),
            outcome,
        )
    }

    fn apply_late_boundary(&self, mut plan: Plan) -> Option<(usize, usize)> {
        #[cfg(test)]
        allocation_mark(0);
        let mutation_gate = self
            .soniox_boundary_mutation_gate
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let next_even = plan.transition_epoch.checked_add(2)?;
        self.speaker_state_transition_epoch
            .compare_exchange(
                plan.transition_epoch,
                plan.transition_epoch.checked_add(1)?,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .ok()?;
        let _transition = SpeakerStateTransition {
            epoch: &self.speaker_state_transition_epoch,
            next_even,
        };
        if self.engine.acoustic_assignment_epoch() != plan.engine_epoch {
            return None;
        }
        #[cfg(test)]
        allocation_mark(1);
        let mut ledger = self
            .turn_ledger
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if *ledger != plan.expected_ledger {
            return None;
        }
        #[cfg(test)]
        allocation_mark(2);
        let mut rows = self.segments_commit_write(plan.row_epoch)?;
        let _timeline = self
            .local_timeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        if self.local_timeline_content_epoch.load(Ordering::Acquire) != plan.timeline_epoch
            || self.soniox_boundary_stop_pending.load(Ordering::Acquire) != plan.stop
            || self.soniox_boundary_plan_generation.load(Ordering::Acquire) != plan.generation
        {
            return None;
        }
        if (plan.stop && !plan.terminal)
            || rows.len().checked_add(plan.added)? > MAX_SEGMENTS_IN_MEMORY
            || plan
                .tail
                .iter()
                .any(|(row, changed)| *changed && row.speaker_revision == u64::MAX)
            || rows.len() - plan.tail_offset > plan.garbage.capacity()
            || rows.capacity() < rows.len() + plan.added
        {
            return None;
        }
        #[cfg(test)]
        BEFORE_MUTATION.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook();
            }
        });
        #[cfg(test)]
        allocation_mark(3);
        let stamp = self.next_live_update_ms();
        for (row, changed) in &mut plan.tail {
            if *changed {
                row.speaker_revision += 1;
                row.speaker_updated_at = Some(stamp);
            }
        }
        // All allocation and shifting happened during planning. Only the
        // bounded retained tail moves while stop is linearized by the gate.
        #[cfg(test)]
        allocation_mark(4);
        plan.garbage.extend(rows.drain(plan.tail_offset..));
        #[cfg(test)]
        allocation_mark(5);
        rows.extend(plan.tail.into_iter().map(|(row, _)| row));
        #[cfg(test)]
        allocation_mark(6);
        let old_ledger = std::mem::replace(&mut *ledger, plan.ledger);
        rows.mark_mutated();
        #[cfg(test)]
        allocation_mark(7);
        drop(_timeline);
        drop(rows);
        drop(ledger);
        drop(_transition);
        drop(mutation_gate);
        #[cfg(test)]
        allocation_mark(8);
        drop(old_ledger);
        #[cfg(test)]
        allocation_mark(9);
        Some((plan.repaired, plan.added))
    }

    /// Called outside the sealed boundary commit. No event is emitted for a
    /// refusal/no-op; the worker publishes one complete heal after a repair.
    pub fn repair_late_acoustic_boundaries(&self) -> LateBoundaryRepair {
        self.repair_late_acoustic_boundaries_for(false)
    }

    /// Only the FIFO terminal drain may repair after stop was requested.
    pub(crate) fn repair_terminal_acoustic_boundaries(&self) -> LateBoundaryRepair {
        self.repair_late_acoustic_boundaries_for(true)
    }

    fn repair_late_acoustic_boundaries_for(&self, terminal: bool) -> LateBoundaryRepair {
        // Partitions follow grid spans; the attributor keeps rows whole.
        if self.grid_row_writers_retired() {
            return LateBoundaryRepair::default();
        }
        let (plan, mut outcome) = self.plan_late_boundary_for(terminal);
        let Some(plan) = plan else {
            return outcome;
        };
        let started = plan.started;
        match self.apply_late_boundary(plan) {
            Some((count, added)) => {
                outcome.repaired_memberships = count;
                outcome.added_rows = added;
            }
            None => outcome.stale = true,
        }
        outcome.elapsed_ms = started.elapsed().as_millis() as u64;
        log::debug!("[speaker-boundary] candidates={} repaired={} added={} refused={} stale={} visits={} elapsed_ms={}", outcome.candidate_memberships, outcome.repaired_memberships, outcome.added_rows, outcome.refused_memberships, outcome.stale, outcome.support_visits, outcome.elapsed_ms);
        outcome
    }

    /// A capture may accept a changed source only with a conservation receipt,
    /// never merely because a row carries the repair reason string.
    #[cfg(test)]
    pub fn has_lossless_boundary_receipt(&self, source: &TranscriptSegmentRow) -> bool {
        let ledger = self
            .turn_ledger
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let rows = self
            .segments
            .read()
            .unwrap_or_else(|error| error.into_inner());
        ledger.boundary_replays.iter().any(|receipt| {
            if receipt.id != source.id
                || receipt.start_ms != source.start_ms
                || receipt.end_ms != source.end_ms
                || receipt.text.as_ref() != source.text
                || receipt.original_turn_key.as_deref() != source.turn_key.as_deref()
            {
                return false;
            }
            let Some(children) = receipt
                .children
                .iter()
                .map(|id| rows.iter().find(|row| &row.id == id))
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            if children
                .first()
                .is_none_or(|row| row.start_ms != receipt.start_ms)
                || children
                    .last()
                    .is_none_or(|row| row.end_ms != receipt.end_ms)
                || children
                    .windows(2)
                    .any(|pair| pair[0].end_ms != pair[1].start_ms)
                || children.iter().any(|row| {
                    row.turn_epoch != receipt.epoch
                        || row.provider_turn != receipt.provider
                        || row.end_ms <= row.start_ms
                        || row
                            .lexical_evidence
                            .iter()
                            .any(|unit| unit.start_ms < row.start_ms || unit.end_ms > row.end_ms)
                })
            {
                return false;
            }
            children
                .iter()
                .map(|row| row.text.as_ref())
                .collect::<String>()
                == receipt.text.as_ref()
                && children
                    .iter()
                    .flat_map(|row| row.lexical_evidence.clone())
                    .collect::<Vec<_>>()
                    == receipt.lexical
        })
    }
}

#[cfg(test)]
thread_local! { static APPLY_ALLOCATION_MARKS: std::cell::Cell<[usize; 10]> = const { std::cell::Cell::new([0;10]) }; }
#[cfg(test)]
fn allocation_mark(index: usize) {
    APPLY_ALLOCATION_MARKS.with(|marks| {
        let mut values = marks.get();
        values[index] = boundary_commit_allocations::count();
        marks.set(values);
    });
}
#[cfg(test)]
thread_local! { static BEFORE_MUTATION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = std::cell::RefCell::new(None); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    #[ignore = "local synthetic capture replay only; set LUMEN_PARTIAL_BOUNDARY_CAPTURE (no model or vendor call)"]
    fn partial_unknown_replays_exact_registered_capture_with_controlled_vectors() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::path::PathBuf::from(
            std::env::var_os("LUMEN_PARTIAL_BOUNDARY_CAPTURE").expect("set local capture path"),
        );
        let allowed = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.qa-fixtures/live-sequence")
            .canonicalize()
            .unwrap();
        let path = path.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(allowed.as_path()));
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("assemblyai-relay-local-"));
        let metadata = std::fs::metadata(&path).unwrap();
        assert!(metadata.is_file() && metadata.len() < 4 * 1024 * 1024);
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        let capture: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(capture["lane"], "headless_native_core");
        assert_eq!(capture["fixture"], "librispeech-baseline-32s");
        assert_eq!(capture["samples"], 512000);
        let diagnostic = &capture["terminalBoundaryDiagnostic"];
        assert_eq!(diagnostic["snapshotStable"], true);
        assert_eq!(diagnostic["timelineTruncated"], false);
        let selected = diagnostic["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["words"]
                    .as_array()
                    .is_some_and(|words| words.len() == 40)
            })
            .expect("the observed 40-word source");
        let final_row = capture["frames"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == selected["rowId"])
            .unwrap();
        let buffer = LiveTranscriptBuffer::new("captured-component".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("assemblyai");
        let mut ids = HashMap::new();
        for span in diagnostic["timeline"].as_array().unwrap() {
            let original = span["clusterId"].as_str().unwrap();
            if !ids.contains_key(original) {
                assert!(ids.len() < 256);
                // Explicitly controlled orthogonal vectors: this tests captured
                // partition bounds, not the real model's distinctness verdict.
                ids.insert(
                    original.to_string(),
                    buffer.originate_pending_voice(&voice(ids.len())).unwrap(),
                );
            }
            buffer.record_local_speaker_segment(
                span["startMs"].as_i64().unwrap(),
                span["endMs"].as_i64().unwrap(),
                ids[original].clone(),
            );
        }
        let words = selected["words"].as_array().unwrap();
        let lexical = words
            .iter()
            .map(|word| {
                serde_json::from_value::<TranscriptLexicalEvidenceJson>(word["evidence"].clone())
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let evidence = TurnEvidence {
            epoch,
            provider_token: None,
            local_evidence: LocalRangeEvidence::None,
            continues_previous_word: false,
        };
        let source = buffer
            .push_final_segment_with_turn_evidence(
                final_row["start_ms"].as_i64().unwrap(),
                final_row["end_ms"].as_i64().unwrap(),
                final_row["text"].as_str().unwrap().into(),
                None,
                None,
                None,
                lexical.clone(),
                Some(&evidence),
            )
            .0;
        let prior = &ids[final_row["speaker_id"].as_str().unwrap()];
        buffer.assign_segment_speaker(&source.id, prior, "acoustic_cluster");
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        let (rows, children) = buffer.snapshot_segments_with_lexical_evidence();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows.iter().map(|row| row.text.as_str()).collect::<String>(),
            source.text
        );
        assert_eq!(
            rows.iter()
                .flat_map(|row| children[&row.id].clone())
                .collect::<Vec<_>>(),
            lexical
        );
        for (word, unit) in words.iter().zip(&lexical) {
            let row = rows
                .iter()
                .find(|row| children[&row.id].contains(unit))
                .unwrap();
            let expected = word["actualOwner"].as_str().map(|id| ids[id].as_str());
            assert_eq!(
                row.speaker_id.as_deref(),
                expected,
                "each captured supported or unsupported word retains its exact ownership evidence"
            );
        }
        assert!(buffer.has_lossless_boundary_receipt(&source));
        println!("exact captured 40-word component: 6 conserved rows; controlled vectors only");
    }

    fn mixed_gap_fixture() -> (LiveTranscriptBuffer, String, String, TranscriptSegmentRow) {
        let (buffer, a, b, row) = fixture_with_source(
            "assemblyai",
            "Alpha gap 世界 fin.",
            vec![
                unit("Alpha", 0, 800),
                unit("gap", 800, 2000),
                unit("世界", 2000, 3000),
                unit("fin.", 3000, 4000),
            ],
        );
        buffer.timeline_write().unwrap().clear();
        buffer.record_local_speaker_segment(0, 800, a.clone());
        buffer.record_local_speaker_segment(2000, 4000, b.clone());
        buffer.assign_segment_speaker(&row.id, &a, "acoustic_cluster");
        (buffer, a, b, row)
    }

    #[test]
    fn mixed_known_owners_keep_unsupported_words_unknown_losslessly() {
        let (buffer, a, b, source) = mixed_gap_fixture();
        let before = buffer.snapshot_segments_with_lexical_evidence();
        let outcome = buffer.repair_late_acoustic_boundaries();
        assert_eq!(outcome.repaired_memberships, 1);
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter()
                .map(|r| r.speaker_id.as_deref())
                .collect::<Vec<_>>(),
            vec![Some(a.as_str()), None, Some(b.as_str())]
        );
        assert_eq!(
            rows.iter().map(|r| r.text.as_str()).collect::<String>(),
            source.text
        );
        assert_eq!(
            rows.iter()
                .map(|r| (r.start_ms, r.end_ms))
                .collect::<Vec<_>>(),
            vec![(0, 800), (800, 2000), (2000, 4000)]
        );
        let (_, lexical) = buffer.snapshot_segments_with_lexical_evidence();
        assert_eq!(
            rows.iter()
                .flat_map(|r| lexical[&r.id].clone())
                .collect::<Vec<_>>(),
            before.1[&source.id]
        );
        assert!(buffer.has_lossless_boundary_receipt(&source));
        let mut byte_frontier = 0;
        for row in &rows {
            let lineage = row.presentation.as_ref().unwrap();
            assert_eq!(lineage.source_id, source.id);
            assert_eq!(lineage.byte_start, byte_frontier);
            assert_eq!(
                &source.text[lineage.byte_start as usize..lineage.byte_end as usize],
                row.text
            );
            byte_frontier = lineage.byte_end;
        }
        assert_eq!(byte_frontier as usize, source.text.len());
        assert!(!buffer.assign_segment_speaker(&rows[1].id, &a, "acoustic_cluster"));
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            serde_json::to_value(&rows).unwrap()
        );
        buffer.record_local_speaker_segment(800, 2000, b.clone());
        assert_eq!(
            buffer.local_speaker_at(800, 2000).as_deref(),
            Some(b.as_str())
        );
        buffer.finalize_adjacent_unattributed_fragments();
        buffer.attribute_segments_to_local_speakers_in_range(800, 2000);
        assert!(
            buffer.snapshot_segments()[1].speaker_id.is_none(),
            "broad timeline/neighbor writers cannot bypass the precise recovery receipt"
        );
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        assert_eq!(
            buffer.snapshot_segments()[1].speaker_id.as_deref(),
            Some(b.as_str())
        );
        assert!(buffer.has_lossless_boundary_receipt(&source));
    }

    #[test]
    fn partial_unknown_requires_two_distinct_known_owners() {
        for case in ["none", "one", "close", "manual", "source_lock"] {
            let (buffer, a, _, source) = mixed_gap_fixture();
            match case {
                "none" => buffer.timeline_write().unwrap().clear(),
                "one" => buffer
                    .timeline_write()
                    .unwrap()
                    .retain(|span| span.cluster_id == a),
                "close" => {
                    let mut close = voice(0);
                    close[1] = 0.1;
                    let b = buffer.originate_pending_voice(&close).unwrap();
                    buffer
                        .timeline_write()
                        .unwrap()
                        .retain(|span| span.cluster_id == a);
                    buffer.record_local_speaker_segment(2000, 4000, b);
                }
                "manual" => {
                    buffer.assign_speaker_for_range_restricted(
                        0,
                        4000,
                        Some(&a),
                        "manual",
                        RangeOwnerRestriction::AnyOwner,
                    );
                }
                "source_lock" => {
                    buffer.segments_write().unwrap()[0].source_attribution_locked = true;
                }
                _ => unreachable!(),
            }
            let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
            assert_eq!(
                buffer
                    .repair_late_acoustic_boundaries()
                    .repaired_memberships,
                0,
                "{case}"
            );
            assert_eq!(
                serde_json::to_value(buffer.snapshot_segments()).unwrap(),
                before,
                "{case}"
            );
            assert_eq!(buffer.snapshot_segments()[0].id, source.id);
        }
    }

    #[test]
    fn partial_unknown_keeps_overlapping_word_indivisible() {
        let (buffer, a, b, source) = mixed_gap_fixture();
        buffer.record_local_speaker_segment(2500, 3000, a.clone());
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.iter()
                .map(|row| (row.text.as_str(), row.speaker_id.as_deref()))
                .collect::<Vec<_>>(),
            vec![
                ("Alpha ", Some(a.as_str())),
                ("gap 世界 ", None),
                ("fin.", Some(b.as_str()))
            ]
        );
        assert_eq!((rows[1].start_ms, rows[1].end_ms), (800, 3000));
        assert!(buffer.has_lossless_boundary_receipt(&source));
    }

    #[test]
    fn partial_unknown_recovery_waits_for_every_word() {
        let (buffer, a, b, source) = fixture_with_source(
            "assemblyai",
            "Alpha one two three 世界 fin.",
            vec![
                unit("Alpha", 0, 500),
                unit("one", 500, 1000),
                unit("two", 1000, 1500),
                unit("three", 1500, 2000),
                unit("世界", 2000, 3000),
                unit("fin.", 3000, 4000),
            ],
        );
        buffer.timeline_write().unwrap().clear();
        buffer.record_local_speaker_segment(0, 500, a.clone());
        buffer.record_local_speaker_segment(2000, 4000, b.clone());
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        buffer.record_local_speaker_segment(500, 1000, a.clone());
        buffer.record_local_speaker_segment(1500, 2000, b.clone());
        let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            before
        );
        buffer.record_local_speaker_segment(1000, 1500, a);
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        assert!(buffer
            .snapshot_segments()
            .iter()
            .all(|row| row.speaker_id.is_some()));
        assert!(buffer.has_lossless_boundary_receipt(&source));
    }

    #[test]
    fn partial_unknown_commit_remains_preallocated_and_recovery_rechecks_revisions() {
        for recovering in [false, true] {
            let (buffer, _, b, _) = mixed_gap_fixture();
            if recovering {
                buffer.repair_late_acoustic_boundaries();
                buffer.record_local_speaker_segment(800, 2000, b);
            }
            let (plan, _) = buffer.plan_late_boundary();
            let (result, allocations) =
                boundary_commit_allocations::measure(|| buffer.apply_late_boundary(plan.unwrap()));
            assert!(result.is_some());
            assert_eq!(allocations, 0);
        }
        for change in ["manual", "timeline", "library", "receipt"] {
            let (buffer, _, b, _) = mixed_gap_fixture();
            buffer.repair_late_acoustic_boundaries();
            buffer.record_local_speaker_segment(800, 2000, b.clone());
            let (plan, _) = buffer.plan_late_boundary();
            let plan = plan.expect("full support creates a recovery plan");
            match change {
                "manual" => {
                    buffer.assign_speaker_for_range_restricted(
                        800,
                        2000,
                        None,
                        "manual",
                        RangeOwnerRestriction::AnyOwner,
                    );
                }
                "timeline" => buffer.record_local_speaker_segment(800, 2000, b),
                "library" => buffer
                    .engine
                    .load_profile_embeddings(vec![("new-profile".into(), voice(2))]),
                "receipt" => buffer.turn_ledger.write().unwrap().boundary_replays.clear(),
                _ => unreachable!(),
            }
            let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
            assert!(buffer.apply_late_boundary(plan).is_none(), "{change}");
            assert_eq!(
                serde_json::to_value(buffer.snapshot_segments()).unwrap(),
                before,
                "{change}"
            );
        }
    }

    #[test]
    fn partial_unknown_recovery_requires_exact_shape_and_conserved_receipt() {
        for case in [
            "missing_receipt",
            "changed_text",
            "changed_lexical",
            "changed_epoch",
            "changed_provider",
            "other_lock",
            "manual",
        ] {
            let (buffer, _, b, _) = mixed_gap_fixture();
            assert_eq!(
                buffer
                    .repair_late_acoustic_boundaries()
                    .repaired_memberships,
                1
            );
            buffer.record_local_speaker_segment(800, 2000, b.clone());
            match case {
                "missing_receipt" => buffer.turn_ledger.write().unwrap().boundary_replays.clear(),
                "changed_text" => {
                    buffer.segments_write().unwrap()[1].text = Arc::from("different ")
                }
                "changed_lexical" => {
                    buffer.segments_write().unwrap()[1].lexical_evidence[0].end_ms -= 1
                }
                "changed_epoch" => buffer.segments_write().unwrap()[1].turn_epoch.sequence += 1,
                "changed_provider" => {
                    buffer.turn_ledger.write().unwrap().boundary_replays[0]
                        .epoch
                        .vendor = "different".into()
                }
                "other_lock" => {
                    buffer.segments_write().unwrap()[1].speaker_update_reason =
                        Some("source_specific_withdrawal".into())
                }
                "manual" => {
                    buffer.assign_speaker_for_range_restricted(
                        800,
                        2000,
                        None,
                        "manual",
                        RangeOwnerRestriction::AnyOwner,
                    );
                }
                _ => unreachable!(),
            }
            let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
            assert_eq!(
                buffer
                    .repair_late_acoustic_boundaries()
                    .repaired_memberships,
                0,
                "{case}"
            );
            assert_eq!(
                serde_json::to_value(buffer.snapshot_segments()).unwrap(),
                before,
                "{case}"
            );
            assert!(buffer.snapshot_segments()[1].speaker_id.is_none(), "{case}");
        }
        let (buffer, _, _, _) = mixed_gap_fixture();
        {
            let mut rows = buffer.segments_write().unwrap();
            rows[0].speaker_id = None;
            rows[0].source_attribution_locked = true;
            rows[0].speaker_update_reason = Some(UNKNOWN_REASON.into());
        }
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0,
            "reason and shape cannot fabricate a receipt"
        );
    }

    #[test]
    fn late_boundary_diagnostic_is_read_only_and_identifies_word_owner_gap() {
        let (buffer, _, _, _) = fixture("assemblyai");
        let before_rows =
            serde_json::to_value(buffer.snapshot_segments_with_lexical_evidence()).unwrap();
        let before_timeline = buffer.local_timeline_snapshot_for_test();
        let before_ledger = buffer.turn_ledger.read().unwrap().clone();
        let before_engine = serde_json::to_value(buffer.snapshot_speakers()).unwrap();
        let before_clock = buffer.live_update_clock_ms.load(Ordering::Acquire);
        let initial = buffer.late_boundary_diagnostic_for_test();
        assert_eq!(initial["snapshotStable"], true);
        assert_eq!(initial["rows"][0]["actualPartitionAccepted"], true);
        assert_eq!(initial["terminalPlanAvailable"], true);
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments_with_lexical_evidence()).unwrap(),
            before_rows
        );
        assert_eq!(buffer.local_timeline_snapshot_for_test(), before_timeline);
        assert!(*buffer.turn_ledger.read().unwrap() == before_ledger);
        assert_eq!(
            serde_json::to_value(buffer.snapshot_speakers()).unwrap(),
            before_engine
        );
        assert_eq!(
            buffer.live_update_clock_ms.load(Ordering::Acquire),
            before_clock
        );
        // Remove all support for the final lexical unit. Alignment remains
        // valid; the actual owner predicate now vetoes the entire partition.
        buffer
            .timeline_write()
            .unwrap()
            .retain(|span| span.start_ms < 2_000);
        let gap = buffer.late_boundary_diagnostic_for_test();
        assert_eq!(gap["rows"][0]["actualLexicalAlignment"], true);
        assert_eq!(
            gap["rows"][0]["words"][2]["actualOwner"],
            serde_json::Value::Null
        );
        // Candidate construction retains None; two-known-owner admission
        // still refuses this single-known-owner source.
        assert_eq!(gap["rows"][0]["actualPartitionAccepted"], true);
        assert_eq!(gap["terminalPlanningOutcome"]["refused_memberships"], 1);
        assert_eq!(gap["terminalPlanAvailable"], false);
        let (unaligned, _, _, _) = fixture_with_source(
            "assemblyai",
            "Alpha extra 世界",
            vec![unit("Alpha", 0, 2000), unit("世界", 2000, 4000)],
        );
        let diagnostic = unaligned.late_boundary_diagnostic_for_test();
        assert_eq!(diagnostic["rows"][0]["actualPartitionAccepted"], false);
        assert_eq!(
            diagnostic["rows"][0]["knownOwnerDistinctPairs"][0]["actualDistinct"],
            true
        );
        assert_eq!(diagnostic["rows"][0]["distinctPairsTruncated"], false);
    }

    fn fixture(vendor: &str) -> (LiveTranscriptBuffer, String, String, TranscriptSegmentRow) {
        fixture_with_source(
            vendor,
            "Héllo, héllo! 世界?",
            vec![
                unit("Héllo", 0, 1_000),
                unit("héllo", 1_000, 2_000),
                unit("世界", 2_000, 4_000),
            ],
        )
    }

    fn fixture_with_source(
        vendor: &str,
        text: &str,
        lexical: Vec<TranscriptLexicalEvidenceJson>,
    ) -> (LiveTranscriptBuffer, String, String, TranscriptSegmentRow) {
        let buffer = LiveTranscriptBuffer::new("late-boundary-fixture".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch(vendor);
        let evidence = TurnEvidence {
            epoch,
            provider_token: None,
            local_evidence: LocalRangeEvidence::None,
            continues_previous_word: false,
        };
        let row = buffer
            .push_final_segment_with_turn_evidence(
                0,
                4_000,
                text.into(),
                Some("en".into()),
                Some(0.8),
                None,
                lexical,
                Some(&evidence),
            )
            .0;
        let a = buffer.assign_turn_acoustically(&voice(0)).unwrap();
        let b = buffer.originate_pending_voice(&voice(1)).unwrap();
        buffer.record_local_speaker_segment(0, 2_000, a.clone());
        buffer.record_local_speaker_segment(2_000, 4_000, b.clone());
        (buffer, a, b, row)
    }

    fn voice(axis: usize) -> Vec<f32> {
        let mut result = vec![0.0; 256];
        result[axis] = 1.0;
        result
    }

    fn unit(text: &str, start_ms: i64, end_ms: i64) -> TranscriptLexicalEvidenceJson {
        TranscriptLexicalEvidenceJson {
            text: text.into(),
            start_ms,
            end_ms,
            score: Some(0.73),
        }
    }

    #[test]
    fn late_acoustic_boundary_accepts_disjoint_library_evidence_in_the_cosine_gray_zone() {
        let (buffer, a, b, _) = fixture("elevenlabs");
        let av = voice(0);
        let mut cv = voice(1);
        cv[0] = 0.6;
        cv[1] = 0.8;
        // Reconstruct a retained second voice with gray-zone cross similarity.
        for _ in 0..100 {
            assert!(buffer.attach_embedding_to_cluster(&b, &cv, true));
        }
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        buffer.load_profile_embeddings(vec![("a".into(), av), ("c".into(), cv)]);
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        assert_eq!(
            buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(a.as_str())
        );
    }

    #[test]
    fn late_acoustic_boundary_conserves_unicode_lexical_scores_and_replay_all_vendors() {
        for vendor in ["elevenlabs", "speechmatics", "soniox"] {
            let (buffer, a, b, original) = fixture(vendor);
            let evidence = TurnEvidence {
                epoch: buffer.segments.read().unwrap()[0].turn_epoch.clone(),
                provider_token: None,
                local_evidence: LocalRangeEvidence::None,
                continues_previous_word: false,
            };
            let source_lexical = buffer
                .snapshot_segments_with_lexical_evidence()
                .1
                .remove(&original.id)
                .unwrap();
            let result = buffer.repair_late_acoustic_boundaries();
            assert_eq!(
                (result.repaired_memberships, result.added_rows),
                (1, 1),
                "{vendor}: {result:?}"
            );
            let (rows, lexical) = buffer.snapshot_segments_with_lexical_evidence();
            assert_eq!(rows[0].id, original.id);
            assert_eq!(rows[0].text, "Héllo, héllo! ");
            assert_eq!(rows[1].text, "世界?");
            assert_eq!(rows[0].speaker_id.as_ref(), Some(&a));
            assert_eq!(rows[1].speaker_id.as_ref(), Some(&b));
            assert_ne!(rows[0].turn_key, rows[1].turn_key);
            let lineage = original.presentation.as_ref().unwrap();
            let mut frontier = 0;
            for row in &rows {
                let child = row.presentation.as_ref().unwrap();
                assert_eq!(child.turn_key, lineage.turn_key);
                assert_eq!(child.source_id, original.id);
                assert_eq!(child.source_order, lineage.source_order);
                assert_eq!(child.source_bytes, original.text.len() as u32);
                assert_eq!(child.byte_start, frontier);
                assert_eq!(child.byte_end - child.byte_start, row.text.len() as u32);
                frontier = child.byte_end;
            }
            assert_eq!(frontier, lineage.source_bytes);
            assert_eq!(
                rows.iter()
                    .flat_map(|row| lexical[&row.id].clone())
                    .collect::<Vec<_>>(),
                source_lexical
            );
            assert!(buffer.has_lossless_boundary_receipt(&original));
            let (replay, inserted) = buffer.push_final_segment_with_turn_evidence(
                0,
                4_000,
                original.text.clone(),
                None,
                None,
                None,
                Vec::new(),
                Some(&evidence),
            );
            assert!(!inserted);
            assert_eq!(replay.id, rows[0].id);
            assert_eq!(replay.text, rows[0].text);
            assert_eq!(buffer.snapshot_segments().len(), 2);
            let first_lexical = lexical[&rows[0].id].clone();
            let (child_replay, child_inserted) = buffer.push_final_segment_with_turn_evidence(
                first_lexical[0].start_ms,
                first_lexical.last().unwrap().end_ms,
                rows[0].text.trim().into(),
                None,
                None,
                None,
                first_lexical,
                Some(&evidence),
            );
            assert!(
                !child_inserted,
                "an adapter transform racing repair still deduplicates by exact lexical receipt"
            );
            assert_eq!(child_replay.id, rows[0].id);
            assert_eq!(child_replay.text, rows[0].text);

            assert_eq!(
                buffer
                    .repair_late_acoustic_boundaries()
                    .repaired_memberships,
                0
            );
            assert_eq!(buffer.snapshot_segments()[1].id, rows[1].id);
            let cursor = rows
                .iter()
                .filter_map(|row| row.speaker_updated_at)
                .max()
                .unwrap();
            assert!(cursor > original.created_at);
            assert!(buffer.assign_segment_speaker(&rows[0].id, &b, "manual"));
            assert!(buffer.snapshot_segments()[0].speaker_updated_at.unwrap() > cursor);
            let later = buffer
                .push_final_segment(5_000, 6_000, "later".into(), None, None, None)
                .0;
            assert!(later.created_at > cursor);
        }
    }

    #[test]
    fn late_acoustic_boundary_partitions_shared_membership_without_changing_rows() {
        let buffer = LiveTranscriptBuffer::new("late-shared".into());
        buffer.set_local_first(true);
        buffer.begin_vendor_epoch("speechmatics");
        for (start, text) in [(0, "alpha"), (2_000, "beta"), (4_000, "gamma")] {
            buffer.push_final_segment(
                start,
                start + 2_000,
                text.into(),
                None,
                None,
                Some("speaker_1"),
            );
        }
        let before = buffer.snapshot_segments();
        assert!(before.iter().all(|row| row.turn_key == before[0].turn_key));
        let a = buffer.assign_turn_acoustically(&voice(0)).unwrap();
        let b = buffer.originate_pending_voice(&voice(1)).unwrap();
        buffer.record_local_speaker_segment(0, 2_000, a);
        buffer.record_local_speaker_segment(2_000, 6_000, b);
        let result = buffer.repair_late_acoustic_boundaries();
        assert_eq!((result.repaired_memberships, result.added_rows), (1, 0));
        let after = buffer.snapshot_segments();
        assert_ne!(after[0].turn_key, after[1].turn_key);
        assert_eq!(after[1].turn_key, after[2].turn_key);
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(old.presentation, new.presentation);
            assert_eq!(
                (&old.id, &old.text, old.start_ms, old.end_ms),
                (&new.id, &new.text, new.start_ms, new.end_ms)
            );
        }
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
    }

    #[test]
    fn presentation_lineage_composes_repeated_unicode_partition_and_manual_assignment() {
        let (buffer, a, _, original) = fixture("soniox");
        assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 1);
        let c = buffer.originate_pending_voice(&voice(2)).unwrap();
        {
            let mut timeline = buffer.timeline_write().unwrap();
            timeline.retain(|span| span.start_ms >= 2_000);
        }
        buffer.record_local_speaker_segment(0, 1_000, a);
        buffer.record_local_speaker_segment(1_000, 2_000, c.clone());
        assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 1);
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter().map(|row| row.text.as_str()).collect::<String>(),
            original.text
        );
        let mut frontier = 0;
        for row in &rows {
            let lineage = row.presentation.as_ref().unwrap();
            assert_eq!(lineage.source_id, original.id);
            assert_eq!(
                lineage.turn_key,
                original.presentation.as_ref().unwrap().turn_key
            );
            assert_eq!(lineage.byte_start, frontier);
            assert_eq!(
                &original.text[lineage.byte_start as usize..lineage.byte_end as usize],
                row.text
            );
            frontier = lineage.byte_end;
        }
        assert_eq!(frontier as usize, original.text.len());
        assert!(buffer.assign_segment_speaker(&rows[0].id, &c, "manual"));
        assert_eq!(
            buffer.snapshot_segments()[0].presentation,
            rows[0].presentation
        );
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        buffer.begin_vendor_epoch("assemblyai");
        let later = buffer
            .push_final_segment(6_000, 7_000, "next".into(), None, None, None)
            .0;
        assert!(
            later.presentation.as_ref().unwrap().source_order
                > rows[0].presentation.as_ref().unwrap().source_order
        );
        assert_ne!(later.presentation.as_ref().unwrap().source_id, original.id);
        assert_ne!(
            later.presentation.as_ref().unwrap().turn_key,
            original.presentation.as_ref().unwrap().turn_key
        );
        let oversized = "界".repeat(22_000);
        let legacy = buffer
            .push_final_segment(8_000, 9_000, oversized.clone(), None, None, None)
            .0;
        assert_eq!(legacy.text, oversized);
        assert!(
            legacy.presentation.is_none(),
            "oversize sources remain complete legacy rows"
        );
    }

    #[test]
    fn late_acoustic_boundary_refuses_bad_alignment_overlap_missing_and_manual() {
        for case in [
            "missing",
            "truncated",
            "reverse",
            "mismatch",
            "overlap",
            "insufficient",
            "manual_none",
            "manual_row",
            "same_owner",
        ] {
            let (buffer, a, _, _) = fixture("elevenlabs");
            match case {
                "overlap" => buffer.record_local_speaker_segment(1_500, 3_000, a.clone()),
                "manual_none" => {
                    buffer.assign_speaker_for_range_restricted(
                        0,
                        4_000,
                        None,
                        "manual",
                        RangeOwnerRestriction::AnyOwner,
                    );
                }
                "manual_row" => {
                    let id = buffer.snapshot_segments()[0].id.clone();
                    buffer.assign_segment_speaker(&id, &a, "manual");
                }
                "insufficient" => {
                    let mut timeline = buffer.timeline_write().unwrap();
                    timeline.retain(|span| span.start_ms == 0);
                }
                "same_owner" => {
                    let mut timeline = buffer.timeline_write().unwrap();
                    for span in timeline.iter_mut() {
                        span.cluster_id = a.clone();
                    }
                }
                _ => {
                    let mut rows = buffer.segments_write().unwrap();
                    let row = &mut rows[0];
                    match case {
                        "missing" => row.lexical_evidence.clear(),
                        "truncated" => {
                            row.lexical_evidence.pop();
                        }
                        "reverse" => row.lexical_evidence[1].start_ms = 0,
                        "mismatch" => row.lexical_evidence[1].text = "absent".into(),
                        _ => unreachable!(),
                    }
                }
            }
            let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
            assert_eq!(
                buffer
                    .repair_late_acoustic_boundaries()
                    .repaired_memberships,
                0,
                "{case}"
            );
            assert_eq!(
                serde_json::to_value(buffer.snapshot_segments()).unwrap(),
                before,
                "{case}"
            );
        }
    }

    #[test]
    fn late_acoustic_boundary_rejects_stale_rows_timeline_engine_epoch_and_stop() {
        for case in [
            "row",
            "timeline",
            "engine",
            "epoch",
            "stop",
            "manual_cluster",
        ] {
            let (buffer, a, _, original) = fixture("elevenlabs");
            let (plan, _) = buffer.plan_late_boundary();
            let plan = plan.expect("supported plan");
            match case {
                "row" => {
                    buffer.assign_speaker_for_range_restricted(
                        0,
                        4_000,
                        None,
                        "manual",
                        RangeOwnerRestriction::AnyOwner,
                    );
                }
                "timeline" => buffer.record_local_speaker_segment(1_000, 3_000, a),
                "engine" => {
                    buffer.originate_pending_voice(&voice(2));
                }
                "manual_cluster" => {
                    buffer.apply_speaker_name_if_in_buffer(&a, "Corrected");
                }
                "epoch" => {
                    buffer.begin_vendor_epoch("elevenlabs");
                }
                "stop" => {
                    buffer.request_soniox_boundary_stop();
                }
                _ => unreachable!(),
            }
            assert!(buffer.apply_late_boundary(plan).is_none(), "{case}");
            assert!(!buffer.has_lossless_boundary_receipt(&original));
            assert_eq!(buffer.snapshot_segments().len(), 1);
        }
    }

    #[test]
    fn late_acoustic_boundary_keeps_short_supported_interjection_and_refuses_unknown_gap() {
        let (buffer, a, b, _) = fixture_with_source(
            "elevenlabs",
            "one yes two",
            vec![
                unit("one", 0, 2_000),
                unit("yes", 2_000, 2_200),
                unit("two", 2_200, 4_000),
            ],
        );
        {
            let mut timeline = buffer.timeline_write().unwrap();
            timeline.clear();
        }
        buffer.record_local_speaker_segment(0, 2_000, a.clone());
        buffer.record_local_speaker_segment(2_200, 4_000, a);
        assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 0);
        buffer.record_local_speaker_segment(2_000, 2_200, b);
        assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 2);
        let rows = buffer.snapshot_segments();
        assert_eq!(rows[1].end_ms - rows[1].start_ms, 200);
        assert_eq!(rows[0].speaker_id, rows[2].speaker_id);
        assert_ne!(rows[0].turn_key, rows[2].turn_key);
    }

    #[test]
    fn late_acoustic_boundary_support_work_and_partial_memberships_are_bounded() {
        let (buffer, _, _, _) = fixture("elevenlabs");
        let timeline = buffer
            .local_timeline
            .read()
            .unwrap()
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let mut visits = MAX_SUPPORT_VISITS;
        assert!(owner(&buffer, &timeline, 0, 2_000, &mut visits).is_none());
        assert_eq!(visits, MAX_SUPPORT_VISITS);
        let key = buffer.snapshot_segments()[0].turn_key.clone();
        {
            let mut rows = buffer.segments_write().unwrap();
            let template = rows[0].clone();
            for _ in 0..MAX_SOURCE_ROWS {
                let mut row = template.clone();
                row.id = Uuid::new_v4().to_string();
                rows.push_back(row);
            }
        }
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        assert_eq!(buffer.snapshot_segments()[0].turn_key, key);
        assert_eq!(buffer.snapshot_segments().len(), MAX_SOURCE_ROWS + 1);
    }

    #[test]
    fn late_acoustic_boundary_apply_uses_only_preallocated_storage() {
        let (buffer, _, _, _) = fixture("soniox");
        let (plan, _) = buffer.plan_late_boundary();
        let (result, allocations) =
            boundary_commit_allocations::measure(|| buffer.apply_late_boundary(plan.unwrap()));
        assert_eq!(result, Some((1, 1)));
        assert_eq!(
            allocations,
            0,
            "stop gate admits only the preallocated bounded row transaction: {:?}",
            APPLY_ALLOCATION_MARKS.with(|marks| marks.get())
        );
    }

    #[test]
    fn late_acoustic_boundary_stop_linearizes_before_return_and_terminal_is_explicit() {
        use std::sync::mpsc;
        use std::time::Duration;
        let (buffer, _, _, _) = fixture("soniox");
        let buffer = Arc::new(buffer);
        let (plan, _) = buffer.plan_late_boundary();
        let plan = plan.unwrap();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let writer_buffer = Arc::clone(&buffer);
        let writer = std::thread::spawn(move || {
            BEFORE_MUTATION.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move || {
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                }))
            });
            writer_buffer.apply_late_boundary(plan)
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let stop_buffer = Arc::clone(&buffer);
        let (stopped_tx, stopped_rx) = mpsc::channel();
        let stopper = std::thread::spawn(move || {
            stop_buffer.request_soniox_boundary_stop();
            stopped_tx.send(()).unwrap();
        });
        assert!(
            stopped_rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "stop cannot return while an accepted mutation is still pending"
        );
        release_tx.send(()).unwrap();
        assert_eq!(writer.join().unwrap(), Some((1, 1)));
        stopped_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        stopper.join().unwrap();
        assert_eq!(buffer.snapshot_segments().len(), 2);
        let (terminal_buffer, _, _, _) = fixture("soniox");
        terminal_buffer.request_soniox_boundary_stop();
        assert_eq!(
            terminal_buffer.repair_late_acoustic_boundaries().added_rows,
            0
        );
        assert_eq!(
            terminal_buffer
                .repair_terminal_acoustic_boundaries()
                .added_rows,
            1
        );
    }

    #[test]
    fn late_acoustic_boundary_receipt_limit_preserves_earlier_replay_proof() {
        let buffer = LiveTranscriptBuffer::new("receipt-bound".into());
        buffer.set_local_first(true);
        for index in 0..MAX_RECEIPTS {
            buffer.push_final_segment(
                index as i64 * 2_000,
                (index as i64 + 1) * 2_000,
                format!("word{index}"),
                None,
                None,
                Some("same"),
            );
        }
        let first = buffer.snapshot_segments()[0].clone();
        let a = buffer.assign_turn_acoustically(&voice(0)).unwrap();
        let b = buffer.originate_pending_voice(&voice(1)).unwrap();
        buffer.record_local_speaker_segment(0, 2_000, a.clone());
        buffer.record_local_speaker_segment(2_000, MAX_RECEIPTS as i64 * 2_000, b.clone());
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            1
        );
        assert!(buffer.has_lossless_boundary_receipt(&first));
        let later = buffer
            .push_final_segment_with_lexical_evidence(
                300_000,
                304_000,
                "later words".into(),
                None,
                None,
                Some("next"),
                vec![
                    unit("later", 300_000, 302_000),
                    unit("words", 302_000, 304_000),
                ],
            )
            .0;
        buffer.record_local_speaker_segment(300_000, 302_000, a);
        buffer.record_local_speaker_segment(302_000, 304_000, b);
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        assert_eq!(buffer.snapshot_segments().last().unwrap().id, later.id);
        assert!(buffer.has_lossless_boundary_receipt(&first));
        let (_, inserted) = buffer.push_final_segment(
            first.start_ms,
            first.end_ms,
            first.text.clone(),
            None,
            None,
            Some("same"),
        );
        assert!(!inserted);
        assert_eq!(buffer.snapshot_segments().len(), MAX_RECEIPTS + 1);
    }

    #[test]
    fn late_acoustic_boundary_accepts_automatic_histories_and_rejects_corrupted_receipts() {
        for reason in [
            "voice_library_live",
            "speechmatics_live",
            "elevenlabs_local_timeline",
        ] {
            let (buffer, a, _, _) = fixture("elevenlabs");
            {
                let mut rows = buffer.segments_write().unwrap();
                rows[0].speaker_id = Some(a);
                rows[0].speaker_update_reason = Some(reason.into());
            }
            assert_eq!(
                buffer.repair_late_acoustic_boundaries().added_rows,
                1,
                "{reason}"
            );
        }
        for corruption in ["start", "end", "epoch", "provider"] {
            let (buffer, _, _, source) = fixture("elevenlabs");
            assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 1);
            {
                let mut rows = buffer.segments_write().unwrap();
                match corruption {
                    "start" => rows[1].start_ms += 1,
                    "end" => rows[0].end_ms -= 1,
                    "epoch" => rows[1].turn_epoch.sequence += 1,
                    "provider" => {
                        rows[1].provider_turn = Some(ScopedProviderTurn {
                            vendor: Arc::from("elevenlabs"),
                            epoch_sequence: 0,
                            opaque_token: Arc::from("wrong"),
                        })
                    }
                    _ => unreachable!(),
                }
            }
            assert!(
                !buffer.has_lossless_boundary_receipt(&source),
                "{corruption}"
            );
        }
    }

    #[test]
    fn late_acoustic_boundary_receipt_requires_actual_conservation() {
        let (buffer, _, _, source) = fixture("elevenlabs");
        {
            let mut rows = buffer.segments_write().unwrap();
            rows[0].speaker_update_reason = Some(REASON.into());
        }
        assert!(!buffer.has_lossless_boundary_receipt(&source));
        assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 1);
        assert!(buffer.has_lossless_boundary_receipt(&source));
        {
            let mut rows = buffer.segments_write().unwrap();
            rows[1].lexical_evidence[0].score = Some(0.2);
        }
        assert!(!buffer.has_lossless_boundary_receipt(&source));
    }

    #[test]
    fn late_acoustic_boundary_coherent_snapshot_is_all_before_or_all_after() {
        let (buffer, _, _, source) = fixture("elevenlabs");
        let buffer = Arc::new(buffer);
        let original_text = source.text.clone();
        let reader_buffer = Arc::clone(&buffer);
        let reader = std::thread::spawn(move || {
            for _ in 0..200 {
                let (rows, lexical) = reader_buffer.snapshot_segments_with_lexical_evidence();
                assert!(matches!(rows.len(), 1 | 2));
                assert_eq!(
                    rows.iter().map(|row| row.text.as_str()).collect::<String>(),
                    original_text
                );
                assert_eq!(
                    rows.iter().map(|row| lexical[&row.id].len()).sum::<usize>(),
                    3
                );
                for row in rows {
                    assert!(lexical[&row.id]
                        .iter()
                        .all(|unit| unit.start_ms >= row.start_ms && unit.end_ms <= row.end_ms));
                }
            }
        });
        assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 1);
        reader.join().unwrap();
    }
}
