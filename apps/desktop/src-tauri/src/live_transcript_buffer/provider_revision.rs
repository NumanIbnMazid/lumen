//! Provider revisions can change only the exact automatic rows they emitted.
use super::*;
use sha2::{Digest, Sha256};

// AssemblyAI's definitive assignments arrive at termination, so receipts must
// cover the supported session, not just a moving window of recent turns.
const SOURCE_CAP: usize = 20_000;
const ROWS_PER_SOURCE: usize = 512;
const TOTAL_ROW_CAP: usize = 200_000;
const ACCOUNTED_BYTE_CAP: usize = 128 * 1024 * 1024;
// Conservative charges include bounded strings, vector growth and indexes.
const SOURCE_BYTES: usize = 1024;
const ROW_BYTES: usize = 768;
const SPAN_BYTES: usize = 256;
const CAPACITY_SIGNAL: &str = "provider_revision_capacity_exceeded";
pub(crate) const SPAN_CAP: usize = 512;
const REASON: &str = "provider_speaker_revision";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProviderSpeakerSpan {
    pub start_ms: i64,
    pub end_ms: i64,
    pub speaker: Option<String>,
}

#[derive(Clone)]
struct RowReceipt {
    id: String,
    position: usize,
    start_ms: i64,
    end_ms: i64,
    text_hash: [u8; 32],
    owner: Option<String>,
    revision: u64,
}

impl RowReceipt {
    fn from_row(row: &LiveTranscriptSegment, position: usize) -> Self {
        Self {
            id: row.id.clone(),
            position,
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            text_hash: Sha256::digest(row.text.as_bytes()).into(),
            owner: row.speaker_id.clone(),
            revision: row.speaker_revision,
        }
    }

    fn matches(&self, row: &LiveTranscriptSegment) -> bool {
        self.id == row.id
            && self.start_ms == row.start_ms
            && self.end_ms == row.end_ms
            && self.text_hash == <[u8; 32]>::from(Sha256::digest(row.text.as_bytes()))
            && self.owner == row.speaker_id
            && self.revision == row.speaker_revision
    }
}

struct Source {
    epoch: VendorEpoch,
    rows: Vec<RowReceipt>,
    // Retain the provider's actual known/unknown spans even when they cannot
    // safely assign a whole text row. These are never word timings or vectors.
    spans: Vec<ProviderSpeakerSpan>,
}

#[derive(Default)]
pub(super) struct ProviderRevisionSources {
    sources: Vec<Source>,
    source_index: HashMap<(u64, String), usize>,
    row_ids: HashSet<String>,
    accounted_bytes: usize,
    capacity_exceeded: bool,
}

fn source_id_valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_graphic())
}

/// Gaps between accurately timed words are fine; gaps inside a word or an
/// untimed text row are unknown. A mixed row is never split by invented times.
fn owner_for_range(spans: &[ProviderSpeakerSpan], start: i64, end: i64) -> Option<&str> {
    if end <= start {
        return None;
    }
    let mut cursor = start;
    let mut owner = None;
    for span in spans
        .iter()
        .filter(|span| span.end_ms > start && span.start_ms < end)
    {
        if span.start_ms > cursor {
            return None;
        }
        let label = span.speaker.as_deref()?;
        if owner.is_some_and(|previous| previous != label) {
            return None;
        }
        owner = Some(label);
        cursor = cursor.max(span.end_ms.min(end));
    }
    (cursor >= end).then_some(owner).flatten()
}

fn owner_for_row<'a>(
    spans: &'a [ProviderSpeakerSpan],
    row: &LiveTranscriptSegment,
) -> Option<&'a str> {
    if late_boundary::align(row).is_none() {
        return owner_for_range(spans, row.start_ms, row.end_ms);
    }
    let mut owner = None;
    for word in &row.lexical_evidence {
        let label = owner_for_range(spans, word.start_ms, word.end_ms)?;
        if owner.is_some_and(|previous| previous != label) {
            return None;
        }
        owner = Some(label);
    }
    owner
}

impl LiveTranscriptBuffer {
    pub(crate) fn provider_revision_storage_complete(&self) -> bool {
        !self
            .provider_revision_sources
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capacity_exceeded
    }

    pub(crate) fn complete_relay_stream(&self) {
        if self.provider_revision_storage_complete() {
            self.mark_stream_complete("relay_finished");
        } else {
            self.mark_stream_incomplete(CAPACITY_SIGNAL);
        }
    }

    pub(crate) fn provider_revision_row(&self, row_id: &str) -> Option<TranscriptSegmentRow> {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|row| row.id == row_id)
            .map(|row| self.snapshot_row(row))
    }
    pub(crate) fn register_provider_source(
        &self,
        epoch: &VendorEpoch,
        source: &str,
        row_id: &str,
    ) -> bool {
        if self.local_first() || !source_id_valid(source) || epoch.sequence == u64::MAX {
            return false;
        }
        let mut sources = self
            .provider_revision_sources
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let rows = self.segments.read().unwrap_or_else(|e| e.into_inner());
        let Some((position, row)) = rows
            .iter()
            .enumerate()
            .rev()
            .find(|(_, row)| row.id == row_id && &row.turn_epoch == epoch)
        else {
            return false;
        };
        if !late_boundary::automatic(row, self) {
            return false;
        }
        if sources.row_ids.contains(row_id) {
            // A duplicate final must not refresh an old receipt after a manual
            // correction, acoustic reassignment, or a different source claim.
            return false;
        }
        let key = (epoch.sequence, source.to_string());
        let index = sources.source_index.get(&key).copied();
        let additional_bytes = ROW_BYTES + if index.is_none() { SOURCE_BYTES } else { 0 };
        if sources.row_ids.len() >= TOTAL_ROW_CAP
            // Retaining a receipt cannot recover text the live buffer evicted.
            || sources.row_ids.len() >= MAX_SEGMENTS_IN_MEMORY
            || index.is_some_and(|index| sources.sources[index].rows.len() >= ROWS_PER_SOURCE)
            || (index.is_none() && sources.sources.len() >= SOURCE_CAP)
            || sources.accounted_bytes.saturating_add(additional_bytes) > ACCOUNTED_BYTE_CAP
            || row.id.len() > 128
            || row.speaker_id.as_ref().is_some_and(|id| id.len() > 128)
            || epoch.vendor.len() > 32
        {
            sources.capacity_exceeded = true;
            drop(rows);
            drop(sources);
            self.mark_stream_incomplete(CAPACITY_SIGNAL);
            return false;
        }
        let receipt = RowReceipt::from_row(row, position);
        if let Some(index) = index {
            if sources.sources[index].epoch != *epoch {
                return false;
            }
            sources.sources[index].rows.push(receipt);
        } else {
            let index = sources.sources.len();
            sources.sources.push(Source {
                epoch: epoch.clone(),
                rows: vec![receipt],
                spans: Vec::new(),
            });
            sources.source_index.insert(key, index);
        }
        sources.row_ids.insert(row_id.to_string());
        sources.accounted_bytes += additional_bytes;
        true
    }

    /// A revision invalidates only the original row's queued vendor job. New
    /// finals for that voice remain eligible for ordinary acoustic learning.
    pub(crate) fn provider_revision_allows_job(&self, row_id: &str) -> bool {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|row| row.id == row_id)
            .is_none_or(|row| !row.provider_revision_applied)
    }

    pub(crate) fn apply_provider_speaker_revision(
        &self,
        epoch: &VendorEpoch,
        source: &str,
        spans: Vec<ProviderSpeakerSpan>,
    ) -> usize {
        if self.local_first()
            || !source_id_valid(source)
            || spans.is_empty()
            || spans.len() > SPAN_CAP
        {
            return 0;
        }
        let mut previous_end = None;
        for span in &spans {
            if span.start_ms < 0
                || span.end_ms <= span.start_ms
                || previous_end.is_some_and(|end| span.start_ms < end)
                || span.speaker.as_deref().is_some_and(|label| {
                    Self::validated_provider_label(epoch, Some(label)) != Some(label)
                })
            {
                return 0;
            }
            previous_end = Some(span.end_ms);
        }
        let Some(_transition) = self.begin_speaker_state_transition() else {
            return 0;
        };
        let mut sources = self
            .provider_revision_sources
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(index) = sources
            .source_index
            .get(&(epoch.sequence, source.to_string()))
            .copied()
        else {
            return 0;
        };
        if sources.sources[index].epoch != *epoch {
            return 0;
        }
        let ledger = self.turn_ledger.read().unwrap_or_else(|e| e.into_inner());
        if ledger.next_epoch_sequence != epoch.sequence {
            return 0;
        }
        let next_bytes = sources
            .accounted_bytes
            .saturating_sub(sources.sources[index].spans.len() * SPAN_BYTES)
            .saturating_add(spans.len() * SPAN_BYTES);
        if next_bytes > ACCOUNTED_BYTE_CAP {
            sources.capacity_exceeded = true;
            drop(ledger);
            drop(sources);
            self.mark_stream_incomplete(CAPACITY_SIGNAL);
            return 0;
        }
        let entry = &mut sources.sources[index];
        let Some(mut rows) = self.segments_write() else {
            return 0;
        };
        let now = self.next_live_update_ms();
        let mut changed = 0;
        for receipt in &mut entry.rows {
            // Most finals retain their position. The receipt still verifies
            // every field; a split or removal falls back to an exact search.
            let position = match rows.get(receipt.position) {
                Some(row) if row.id == receipt.id => {
                    (receipt.matches(row) && &row.turn_epoch == epoch).then_some(receipt.position)
                }
                _ => rows
                    .iter()
                    .position(|row| receipt.matches(row) && &row.turn_epoch == epoch),
            };
            let Some(position) = position else {
                continue;
            };
            let row = &mut rows[position];
            if row.source_attribution_locked
                || !(late_boundary::automatic(row, self)
                    || (row.provider_revision_applied
                        && row.speaker_update_reason.as_deref() == Some(REASON)))
                || row
                    .speaker_id
                    .as_deref()
                    .and_then(|id| self.engine.row_for_cluster(id))
                    .is_some_and(|speaker| speaker.match_source == "manual")
            {
                continue;
            }
            let label = owner_for_row(&spans, row);
            let owner = label
                .and_then(|label| Self::vendor_identity_label(Some(epoch), Some(label)))
                .and_then(|alias| {
                    self.engine
                        .resolve_label(&alias)
                        .map(|resolved| resolved.cluster_id)
                });
            if row.speaker_id == owner && (owner.is_some() || row.provider_revision_applied) {
                continue;
            }
            if !Self::advance_row_speaker_revision(row) {
                continue;
            }
            row.speaker_id = owner;
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some(REASON.into());
            row.provider_revision_applied = true;
            *receipt = RowReceipt::from_row(row, position);
            changed += 1;
        }
        entry.spans = spans;
        sources.accounted_bytes = next_bytes;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        buffer: &LiveTranscriptBuffer,
        epoch: &VendorEpoch,
        source: &str,
        start: i64,
        label: Option<&str>,
    ) -> String {
        let evidence = TurnEvidence {
            epoch: epoch.clone(),
            provider_token: label.map(str::to_string),
            local_evidence: LocalRangeEvidence::None,
            continues_previous_word: false,
        };
        let row = buffer
            .push_final_segment_with_turn_evidence(
                start,
                start + 500,
                "synthetic words".into(),
                None,
                None,
                label,
                Vec::new(),
                Some(&evidence),
            )
            .0;
        buffer.register_provider_source(epoch, source, &row.id);
        row.id
    }
    fn span(start: i64, end: i64, label: Option<&str>) -> ProviderSpeakerSpan {
        ProviderSpeakerSpan {
            start_ms: start,
            end_ms: end,
            speaker: label.map(str::to_string),
        }
    }
    fn fixture() -> (LiveTranscriptBuffer, VendorEpoch) {
        let buffer = LiveTranscriptBuffer::new("synthetic-provider-revision".into());
        let epoch = buffer.begin_vendor_epoch("assemblyai");
        (buffer, epoch)
    }
    fn owner(buffer: &LiveTranscriptBuffer, id: &str) -> Option<String> {
        buffer.provider_revision_row(id).unwrap().speaker_id
    }

    #[test]
    fn source_revision_updates_split_rows_only_and_blocks_only_original_jobs() {
        let (buffer, epoch) = fixture();
        let first = row(&buffer, &epoch, "turn:1", 0, Some("A"));
        let second = row(&buffer, &epoch, "turn:1", 500, Some("A"));
        let other = row(&buffer, &epoch, "turn:2", 1000, Some("A"));
        let original = owner(&buffer, &other);
        let before: Vec<_> = buffer
            .snapshot_segments()
            .into_iter()
            .map(|row| (row.id, row.text, row.start_ms, row.end_ms, row.turn_key))
            .collect();
        assert_eq!(
            buffer.apply_provider_speaker_revision(
                &epoch,
                "turn:1",
                vec![span(0, 1000, Some("B"))]
            ),
            2
        );
        assert_eq!(owner(&buffer, &first), owner(&buffer, &second));
        assert_ne!(owner(&buffer, &first), original);
        assert_eq!(owner(&buffer, &other), original);
        assert!(!buffer.provider_revision_allows_job(&first));
        assert!(buffer.provider_revision_allows_job(&other));
        assert!(!buffer.assign_segment_speaker(
            &first,
            original.as_deref().unwrap(),
            "acoustic_cluster"
        ));
        assert!(buffer
            .embedding_for_speaker(owner(&buffer, &first).as_deref().unwrap())
            .is_none());
        let after: Vec<_> = buffer
            .snapshot_segments()
            .into_iter()
            .map(|row| (row.id, row.text, row.start_ms, row.end_ms, row.turn_key))
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn mixed_unknown_and_incomplete_spans_withdraw_without_inventing_words() {
        let (buffer, epoch) = fixture();
        let id = row(&buffer, &epoch, "turn", 0, Some("A"));
        let mixed = vec![span(0, 200, Some("A")), span(200, 500, None)];
        assert_eq!(
            buffer.apply_provider_speaker_revision(&epoch, "turn", mixed.clone()),
            1
        );
        assert!(owner(&buffer, &id).is_none());
        assert_eq!(
            buffer.provider_revision_sources.lock().unwrap().sources[0].spans,
            mixed
        );
        assert_eq!(
            buffer.apply_provider_speaker_revision(&epoch, "turn", vec![span(0, 400, Some("B"))]),
            0
        );
        assert!(owner(&buffer, &id).is_none());
        assert_eq!(
            buffer.apply_provider_speaker_revision(&epoch, "turn", vec![span(0, 500, Some("B"))]),
            1
        );
        assert!(owner(&buffer, &id).is_some());
        assert!(!buffer.source_attribution_is_locked(&id));
    }

    #[test]
    fn an_unknown_revision_also_invalidates_an_unlabelled_original_job() {
        let (buffer, epoch) = fixture();
        let id = row(&buffer, &epoch, "turn", 0, None);
        assert_eq!(
            buffer.apply_provider_speaker_revision(&epoch, "turn", vec![span(0, 500, None)]),
            1
        );
        assert!(!buffer.provider_revision_allows_job(&id));
        assert!(!buffer.assign_segment_speaker(&id, "stale-dominant-voice", "acoustic_cluster"));
    }

    #[test]
    fn manual_source_lock_foreign_epoch_and_local_mode_are_preserved() {
        for guard in ["manual-row", "manual-name", "source-lock", "epoch", "local"] {
            let (buffer, epoch) = fixture();
            let id = row(&buffer, &epoch, "turn", 0, Some("A"));
            match guard {
                "manual-row" => {
                    buffer.assign_speaker_for_range_restricted(
                        0,
                        500,
                        None,
                        "manual_sentence_reset",
                        RangeOwnerRestriction::AnyOwner,
                    );
                }
                "manual-name" => {
                    buffer.apply_speaker_name_if_in_buffer(
                        owner(&buffer, &id).as_deref().unwrap(),
                        "Synthetic manual voice",
                    );
                }
                "source-lock" => {
                    buffer
                        .segments_write()
                        .unwrap()
                        .iter_mut()
                        .find(|row| row.id == id)
                        .unwrap()
                        .source_attribution_locked = true;
                }
                "epoch" => {
                    buffer.begin_vendor_epoch("assemblyai");
                }
                "local" => buffer.set_local_first(true),
                _ => unreachable!(),
            }
            let before = owner(&buffer, &id);
            assert_eq!(
                buffer.apply_provider_speaker_revision(
                    &epoch,
                    "turn",
                    vec![span(0, 500, Some("B"))]
                ),
                0,
                "{guard}"
            );
            assert_eq!(owner(&buffer, &id), before, "{guard}");
            assert!(!buffer.register_provider_source(&epoch, "turn", &id));
        }
    }

    #[test]
    fn timed_words_allow_silence_gaps_but_partial_lexical_evidence_does_not_claim_whole_row() {
        for text in ["one two", "one two missing"] {
            let (buffer, epoch) = fixture();
            let evidence = TurnEvidence {
                epoch: epoch.clone(),
                provider_token: Some("A".into()),
                local_evidence: LocalRangeEvidence::None,
                continues_previous_word: false,
            };
            let words = vec![
                TranscriptLexicalEvidenceJson {
                    text: "one".into(),
                    start_ms: 0,
                    end_ms: 100,
                    score: None,
                },
                TranscriptLexicalEvidenceJson {
                    text: "two".into(),
                    start_ms: 200,
                    end_ms: 300,
                    score: None,
                },
            ];
            let row = buffer
                .push_final_segment_with_turn_evidence(
                    0,
                    300,
                    text.into(),
                    None,
                    None,
                    Some("A"),
                    words,
                    Some(&evidence),
                )
                .0;
            buffer.register_provider_source(&epoch, "turn", &row.id);
            assert_eq!(
                buffer.apply_provider_speaker_revision(
                    &epoch,
                    "turn",
                    vec![span(0, 100, Some("B")), span(200, 300, Some("B"))]
                ),
                1
            );
            assert_eq!(owner(&buffer, &row.id).is_some(), text == "one two");
        }
    }

    #[test]
    fn termination_revision_retains_first_of_129_sources_and_more_than_16_split_rows() {
        let (buffer, epoch) = fixture();
        let first = row(&buffer, &epoch, "first", 0, Some("A"));
        for index in 1..129 {
            row(
                &buffer,
                &epoch,
                &format!("source-{index}"),
                index * 500,
                Some("A"),
            );
        }
        assert_eq!(
            buffer.apply_provider_speaker_revision(&epoch, "first", vec![span(0, 500, Some("B"))]),
            1
        );
        assert!(owner(&buffer, &first).is_some());
        let split_start = 100_000;
        for index in 0..17 {
            row(
                &buffer,
                &epoch,
                "split-source",
                split_start + index * 500,
                Some("A"),
            );
        }
        assert_eq!(
            buffer.apply_provider_speaker_revision(
                &epoch,
                "split-source",
                vec![span(split_start, split_start + 17 * 500, Some("B"))]
            ),
            17
        );
    }

    #[test]
    fn invalid_and_over_capacity_revisions_are_bounded_noops() {
        let (buffer, epoch) = fixture();
        let id = row(&buffer, &epoch, "turn", 0, Some("A"));
        let before = owner(&buffer, &id);
        for spans in [
            vec![],
            vec![span(0, 500, Some("PENDING"))],
            vec![span(0, 300, Some("B")), span(200, 500, Some("B"))],
            vec![span(0, 500, Some("B")); SPAN_CAP + 1],
        ] {
            assert_eq!(
                buffer.apply_provider_speaker_revision(&epoch, "turn", spans),
                0
            );
            assert_eq!(owner(&buffer, &id), before);
        }
        assert!(buffer.provider_revision_storage_complete());
    }

    #[test]
    fn receipt_position_hint_rechecks_identity_after_rows_move() {
        let (buffer, epoch) = fixture();
        let first = row(&buffer, &epoch, "first", 0, Some("A"));
        let other = row(&buffer, &epoch, "other", 500, Some("A"));
        let other_owner = owner(&buffer, &other);
        buffer.segments_write().unwrap().swap(0, 1);
        assert_eq!(
            buffer.apply_provider_speaker_revision(&epoch, "first", vec![span(0, 500, Some("B"))]),
            1
        );
        assert_eq!(owner(&buffer, &other), other_owner);
        assert_ne!(owner(&buffer, &first), other_owner);
    }

    #[test]
    fn receipt_and_span_budget_excess_is_sticky_incomplete_without_eviction() {
        for kind in ["receipt", "span"] {
            let (buffer, epoch) = fixture();
            let first = row(&buffer, &epoch, "first", 0, Some("A"));
            buffer
                .provider_revision_sources
                .lock()
                .unwrap()
                .accounted_bytes = ACCOUNTED_BYTE_CAP;
            if kind == "receipt" {
                row(&buffer, &epoch, "excess", 500, Some("A"));
            } else {
                assert_eq!(
                    buffer.apply_provider_speaker_revision(
                        &epoch,
                        "first",
                        vec![span(0, 500, Some("B"))]
                    ),
                    0
                );
            }
            assert!(!buffer.provider_revision_storage_complete());
            buffer.complete_relay_stream();
            let evidence = buffer.stream_evidence_snapshot();
            assert_eq!(evidence.completion_state, "incomplete");
            assert!(evidence
                .degradation_signals
                .iter()
                .any(|signal| signal == CAPACITY_SIGNAL));
            let mut sources = buffer.provider_revision_sources.lock().unwrap();
            assert_eq!(sources.sources.len(), 1);
            assert_eq!(sources.sources[0].rows[0].id, first);
            sources.accounted_bytes = ROW_BYTES + SOURCE_BYTES;
            drop(sources);
            assert_eq!(
                buffer.apply_provider_speaker_revision(
                    &epoch,
                    "first",
                    vec![span(0, 500, Some("B"))]
                ),
                1
            );
            buffer.complete_relay_stream();
            assert_eq!(
                buffer.stream_evidence_snapshot().completion_state,
                "incomplete"
            );
        }
    }

    #[test]
    fn full_supported_source_group_count_is_retained_and_excess_is_visible() {
        let (buffer, epoch) = fixture();
        for index in 0..ROWS_PER_SOURCE + 1 {
            row(&buffer, &epoch, "split", index as i64 * 500, Some("A"));
        }
        assert!(!buffer.provider_revision_storage_complete());
        assert_eq!(
            buffer.apply_provider_speaker_revision(
                &epoch,
                "split",
                vec![span(0, (ROWS_PER_SOURCE as i64 + 1) * 500, Some("B"))]
            ),
            ROWS_PER_SOURCE
        );
        buffer.complete_relay_stream();
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            "incomplete"
        );
    }
}
