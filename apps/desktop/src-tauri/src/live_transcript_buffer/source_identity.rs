//! Source receipts authorize row-local acoustic correction. Serialized reasons
//! explain a result; they never grant permission to assign an identity.
use super::*;

const UNCERTAIN: &str = "acoustic_source_uncertain";
const CORRECTED: &str = "acoustic_source_corrected";

#[derive(Clone, Copy)]
pub(crate) enum SourceCorrectionLane {
    Live,
    Terminal,
}

#[derive(Clone, Copy)]
pub(crate) struct SourceCorrectionContext {
    engine: (u64, u64),
    timeline: u64,
    generation: u64,
    stopped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SourceReceiptAuthority {
    OwnedSource,
    WithdrawRowOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AcousticSourceReceipt {
    id: String,
    session_id: Uuid,
    epoch: VendorEpoch,
    epoch_frontier: u64,
    start_ms: i64,
    end_ms: i64,
    owned_start_ms: i64,
    owned_end_ms: i64,
    speaker_id: String,
    speaker_revision: u64,
    uncertain: bool,
    authority: SourceReceiptAuthority,
}

impl AcousticSourceReceipt {
    pub(crate) fn owns_exactly(&self, start_ms: i64, end_ms: i64) -> bool {
        self.authority == SourceReceiptAuthority::OwnedSource
            && self.owned_start_ms == start_ms
            && self.owned_end_ms == end_ms
    }

    fn matches(&self, row: &LiveTranscriptSegment) -> bool {
        let owner = if self.uncertain {
            None
        } else {
            Some(self.speaker_id.as_str())
        };
        self.id == row.id
            && self.start_ms == row.start_ms
            && self.end_ms == row.end_ms
            && self.epoch == row.turn_epoch
            && self.speaker_revision == row.speaker_revision
            && row.speaker_id.as_deref() == owner
            && row.source_attribution_locked == self.uncertain
    }
}

impl LiveTranscriptBuffer {
    pub(crate) fn acoustic_source_receipt(
        &self,
        segment_id: &str,
        owned_start_ms: i64,
        owned_end_ms: i64,
    ) -> Option<AcousticSourceReceipt> {
        if owned_start_ms < 0 || owned_end_ms <= owned_start_ms {
            return None;
        }
        let ledger = self.turn_ledger.read().unwrap_or_else(|e| e.into_inner());
        let frontier = ledger.next_epoch_sequence;
        let row = self
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|row| row.id == segment_id)?
            .clone();
        drop(ledger);
        if row.start_ms < owned_start_ms
            || row.end_ms > owned_end_ms
            || row.end_ms <= row.start_ms
            || row.turn_epoch.sequence != frontier
            || !late_boundary::automatic(&row, self)
        {
            return None;
        }
        Some(AcousticSourceReceipt {
            id: row.id,
            session_id: self.source_session_id,
            epoch: row.turn_epoch,
            epoch_frontier: frontier,
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            owned_start_ms,
            owned_end_ms,
            speaker_id: row.speaker_id?,
            speaker_revision: row.speaker_revision,
            uncertain: false,
            authority: SourceReceiptAuthority::OwnedSource,
        })
    }

    /// Contradictory dominant evidence can make an entire vendor row uncertain,
    /// but cannot assign a replacement identity to its uncovered words.
    pub(crate) fn acoustic_job_withdrawal_receipt(
        &self,
        id: &str,
        job_start_ms: i64,
        job_end_ms: i64,
    ) -> Option<AcousticSourceReceipt> {
        let mut receipt = self.acoustic_source_receipt(id, job_start_ms, job_end_ms)?;
        if receipt.start_ms != job_start_ms || receipt.end_ms != job_end_ms {
            return None;
        }
        receipt.authority = SourceReceiptAuthority::WithdrawRowOnly;
        Some(receipt)
    }

    pub(crate) fn acoustic_source_receipts_in_range(
        &self,
        start_ms: i64,
        end_ms: i64,
        speaker_id: &str,
    ) -> Vec<AcousticSourceReceipt> {
        let ids: Vec<_> = self
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|row| {
                row.start_ms >= start_ms
                    && row.end_ms <= end_ms
                    && row.speaker_id.as_deref() == Some(speaker_id)
            })
            .take(8)
            .map(|row| row.id.clone())
            .collect();
        ids.iter()
            .filter_map(|id| self.acoustic_source_receipt(id, start_ms, end_ms))
            .collect()
    }

    /// An engine-approved merge changes the canonical ID of the same person.
    /// It must not erase a source decision or leave it on a deleted cluster.
    pub(super) fn canonicalize_source_rows_after_merge(&self, effect: &MergeEffect) -> usize {
        if self.engine.contains_cluster(&effect.orphan_id)
            || !self.engine.contains_cluster(&effect.canonical_id)
        {
            return 0;
        }
        let Some(mut rows) = self.segments_write() else {
            return 0;
        };
        let now = self.next_live_update_ms();
        let mut changed = 0;
        for row in rows.iter_mut() {
            if !row.source_attribution_locked
                || row.speaker_id.as_deref() != Some(effect.orphan_id.as_str())
                || !Self::advance_row_speaker_revision(row)
            {
                continue;
            }
            row.speaker_id = Some(effect.canonical_id.clone());
            row.speaker_updated_at = Some(now);
            // Keep both the source marker and its protection. A merge receipt
            // canonicalizes identity; it is not a new acoustic attribution.
            changed += 1;
        }
        changed
    }

    pub(crate) fn source_attribution_is_locked(&self, id: &str) -> bool {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|row| row.id == id && row.source_attribution_locked)
    }

    pub(crate) fn acoustic_source_revision(&self) -> (u64, u64) {
        self.engine.acoustic_assignment_epoch()
    }
    pub(crate) fn source_timeline_revision(&self) -> u64 {
        self.local_timeline_content_epoch.load(Ordering::Acquire)
    }

    pub(crate) fn source_correction_context(
        &self,
        receipt: &AcousticSourceReceipt,
    ) -> Option<SourceCorrectionContext> {
        self.source_correction_context_for(receipt, SourceCorrectionLane::Live)
    }

    pub(crate) fn source_correction_context_for(
        &self,
        receipt: &AcousticSourceReceipt,
        lane: SourceCorrectionLane,
    ) -> Option<SourceCorrectionContext> {
        let stopped = self.soniox_boundary_stop_pending.load(Ordering::Acquire);
        let generation = self.soniox_boundary_plan_generation.load(Ordering::Acquire);
        if (stopped && matches!(lane, SourceCorrectionLane::Live))
            || receipt.session_id != self.source_session_id
            || receipt.authority != SourceReceiptAuthority::OwnedSource
        {
            return None;
        }
        let revision = self.acoustic_source_revision();
        self.engine
            .with_source_identity_revision(revision, &receipt.speaker_id, || {
                let ledger = self.turn_ledger.read().unwrap_or_else(|e| e.into_inner());
                if ledger.next_epoch_sequence != receipt.epoch_frontier {
                    return None;
                }
                let rows = self.segments.read().unwrap_or_else(|e| e.into_inner());
                rows.iter()
                    .any(|row| receipt.matches(row))
                    .then(|| SourceCorrectionContext {
                        engine: revision,
                        timeline: self.source_timeline_revision(),
                        generation,
                        stopped,
                    })
            })?
    }

    pub(crate) fn owns_source_tap(&self, tap: &Arc<TurnAudioTap>) -> bool {
        self.turn_tap
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|owned| Arc::ptr_eq(owned, tap))
    }

    pub(crate) fn observe_source_label(
        &self,
        label: &str,
        embedding: &[f32],
    ) -> Option<
        Result<
            crate::speaker_engine::TurnEmbeddingOutcome,
            crate::speaker_engine::SourceIdentityConflict,
        >,
    > {
        self.engine
            .observe_turn_embedding_with_conflict(label, embedding)
    }

    pub(crate) fn withdraw_acoustic_source(
        &self,
        transition: &SpeakerStateTransition<'_>,
        receipt: &AcousticSourceReceipt,
        refused_cluster: &str,
        revision: (u64, u64),
    ) -> bool {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return false;
        }
        if !std::ptr::eq(transition.epoch, &self.speaker_state_transition_epoch)
            || receipt.session_id != self.source_session_id
            || refused_cluster != receipt.speaker_id
        {
            return false;
        }
        self.engine
            .with_source_identity_revision(revision, refused_cluster, || {
                let ledger = self.turn_ledger.read().unwrap_or_else(|e| e.into_inner());
                if ledger.next_epoch_sequence != receipt.epoch_frontier {
                    return false;
                }
                let Some(mut rows) = self.segments_write() else {
                    return false;
                };
                let Some(row) = rows.iter_mut().find(|row| receipt.matches(row)) else {
                    return false;
                };
                let reason = Some(UNCERTAIN.to_string());
                let gate = self
                    .soniox_boundary_mutation_gate
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if self.soniox_boundary_stop_pending.load(Ordering::Acquire)
                    || !Self::advance_row_speaker_revision(row)
                {
                    return false;
                }
                let old_owner = row.speaker_id.take();
                row.source_attribution_locked = true;
                row.speaker_updated_at = Some(self.next_live_update_ms());
                let old_reason = std::mem::replace(&mut row.speaker_update_reason, reason);
                drop(gate);
                drop((old_owner, old_reason));
                true
            })
            .unwrap_or(false)
    }

    pub(crate) fn withdrawn_source_receipt(
        &self,
        original: &AcousticSourceReceipt,
    ) -> Option<AcousticSourceReceipt> {
        if original.session_id != self.source_session_id
            || original.authority != SourceReceiptAuthority::OwnedSource
        {
            return None;
        }
        if original.uncertain {
            self.source_correction_context_for(original, SourceCorrectionLane::Terminal)?;
            return Some(original.clone());
        }
        let mut updated = original.clone();
        updated.speaker_revision = original.speaker_revision.checked_add(1)?;
        updated.uncertain = true;
        self.source_correction_context_for(&updated, SourceCorrectionLane::Terminal)?;
        Some(updated)
    }

    pub(crate) fn correct_acoustic_source(
        &self,
        transition: &SpeakerStateTransition<'_>,
        receipt: &AcousticSourceReceipt,
        embedding: &[f32],
        owned: (i64, i64),
        revisions: SourceCorrectionContext,
    ) -> bool {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return false;
        }
        if !std::ptr::eq(transition.epoch, &self.speaker_state_transition_epoch)
            || receipt.session_id != self.source_session_id
            || !receipt.owns_exactly(owned.0, owned.1)
        {
            return false;
        }
        let decision =
            self.engine
                .source_identity_decision(&receipt.speaker_id, embedding, revisions.engine);
        let target = match decision {
            Some(crate::speaker_engine::SourceIdentityDecision::Assign(target)) => Some(target),
            Some(crate::speaker_engine::SourceIdentityDecision::Retain) if receipt.uncertain => {
                Some(receipt.speaker_id.clone())
            }
            Some(crate::speaker_engine::SourceIdentityDecision::Withdraw) => None,
            _ => return false,
        };
        if target.is_none() && receipt.uncertain {
            return false;
        }
        self.engine
            .with_source_identity_revision(revisions.engine, &receipt.speaker_id, || {
                let ledger = self.turn_ledger.read().unwrap_or_else(|e| e.into_inner());
                if ledger.next_epoch_sequence != receipt.epoch_frontier {
                    return false;
                }
                let Some(mut rows) = self.segments_write() else {
                    return false;
                };
                let Some(row) = rows.iter_mut().find(|row| receipt.matches(row)) else {
                    return false;
                };
                let Some(mut timeline) = self.timeline_commit_write(revisions.timeline) else {
                    return false;
                };
                if row.speaker_revision == u64::MAX {
                    return false;
                }
                if timeline.len() > LOCAL_TIMELINE_CAP {
                    return false;
                }
                let mut replacement = timeline
                    .iter()
                    .filter_map(|span| {
                        let owns = span.start_ms == owned.0
                            && span.end_ms == owned.1
                            && span.cluster_id == receipt.speaker_id;
                        if owns {
                            target.as_ref().map(|id| LocalSpeakerSegment {
                                start_ms: span.start_ms,
                                end_ms: span.end_ms,
                                cluster_id: id.clone(),
                            })
                        } else {
                            Some(span.clone())
                        }
                    })
                    .collect::<VecDeque<_>>();
                let reason = Some(
                    if target.is_none() {
                        UNCERTAIN
                    } else {
                        CORRECTED
                    }
                    .to_string(),
                );
                let gate = self
                    .soniox_boundary_mutation_gate
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if self.soniox_boundary_plan_generation.load(Ordering::Acquire)
                    != revisions.generation
                    || self.soniox_boundary_stop_pending.load(Ordering::Acquire)
                        != revisions.stopped
                {
                    return false;
                }
                // Only fixed swaps and scalar publication occur after stop's
                // gate. Allocation, lock acquisition and scans happened above;
                // old strings/timeline are reclaimed after releasing the gate.
                if !Self::advance_row_speaker_revision(row) {
                    return false;
                }
                std::mem::swap(&mut *timeline, &mut replacement);
                timeline.publish_revision = true;
                row.source_attribution_locked = true;
                let old_owner = std::mem::replace(&mut row.speaker_id, target);
                row.speaker_updated_at = Some(self.next_live_update_ms());
                let old_reason = std::mem::replace(&mut row.speaker_update_reason, reason);
                drop(gate);
                drop((replacement, old_owner, old_reason));
                true
            })
            .unwrap_or(false)
    }

    pub(crate) fn resolve_withheld_source_for(
        &self,
        receipt: &AcousticSourceReceipt,
        embedding: &[f32],
        lane: SourceCorrectionLane,
    ) -> bool {
        // The live row attributor owns row speakers; the grid only builds its timeline.
        if self.grid_row_writers_retired() {
            return false;
        }
        if !receipt.uncertain {
            return false;
        }
        let Some(revisions) = self.source_correction_context_for(receipt, lane) else {
            return false;
        };
        if !matches!(
            self.engine
                .source_identity_decision(&receipt.speaker_id, embedding, revisions.engine),
            Some(
                crate::speaker_engine::SourceIdentityDecision::Assign(_)
                    | crate::speaker_engine::SourceIdentityDecision::Retain
            )
        ) {
            return false;
        }
        let Some(transition) = self.begin_speaker_state_transition() else {
            return false;
        };
        self.correct_acoustic_source(
            &transition,
            receipt,
            embedding,
            (receipt.owned_start_ms, receipt.owned_end_ms),
            revisions,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (LiveTranscriptBuffer, String, AcousticSourceReceipt) {
        let buffer = LiveTranscriptBuffer::new("source-receipt".into());
        buffer.set_local_first(false);
        let row = buffer
            .push_final_segment(
                2000,
                4000,
                "synthetic source".into(),
                None,
                None,
                Some("S1"),
            )
            .0;
        let receipt = buffer.acoustic_source_receipt(&row.id, 2000, 4000).unwrap();
        (buffer, row.id, receipt)
    }

    fn corrected_fixture() -> (LiveTranscriptBuffer, String, String) {
        let (buffer, id, receipt) = fixture();
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("b".into(), b.clone())]);
        buffer.load_profile_names(vec![("a".into(), "A".into()), ("b".into(), "B".into())]);
        buffer.observe_turn_embedding_for_label("S1", &a).unwrap();
        let target = buffer.engine.observe_final("S2").unwrap().cluster_id;
        buffer.observe_turn_embedding_for_label("S2", &b).unwrap();
        let context = buffer.source_correction_context(&receipt).unwrap();
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(buffer.correct_acoustic_source(&transition, &receipt, &b, (2000, 4000), context));
        drop(transition);
        (buffer, id, target)
    }

    #[test]
    fn source_merge_canonicalization_rejects_uncommitted_effect_and_resolves_real_batch_chain() {
        let (buffer, id, owner) = corrected_fixture();
        let middle = buffer.engine.observe_final("S3").unwrap().cluster_id;
        let final_owner = buffer.engine.observe_final("S4").unwrap().cluster_id;
        let forged = MergeEffect {
            orphan_id: owner.clone(),
            canonical_id: middle.clone(),
            reason: "acoustic_relabel_heal".into(),
        };
        let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
        assert_eq!(buffer.canonicalize_source_rows_after_merge(&forged), 0);
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            before
        );
        let first = buffer
            .engine
            .merge_clusters(&owner, &middle, "manual_merge")
            .unwrap();
        let second = buffer
            .engine
            .merge_clusters(&middle, &final_owner, "manual_merge")
            .unwrap();
        assert_eq!(
            buffer.canonicalize_source_rows_after_merge(&first),
            0,
            "a removed intermediate canonical is not a valid single receipt"
        );
        buffer.apply_merge_effects(&[first, second]);
        let row = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == id)
            .unwrap();
        assert_eq!(row.speaker_id.as_deref(), Some(final_owner.as_str()));
        assert_eq!(row.speaker_update_reason.as_deref(), Some(CORRECTED));
        assert!(buffer.source_attribution_is_locked(&id));
    }

    #[test]
    fn source_withdrawal_remains_null_when_original_cluster_is_merged() {
        let (buffer, id, receipt) = fixture();
        let revision = buffer.acoustic_source_revision();
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(buffer.withdraw_acoustic_source(
            &transition,
            &receipt,
            &receipt.speaker_id,
            revision
        ));
        drop(transition);
        let target = buffer.engine.observe_final("S2").unwrap().cluster_id;
        let effect = buffer
            .engine
            .merge_clusters(&receipt.speaker_id, &target, "manual_merge")
            .unwrap();
        buffer.apply_merge_effect(&effect);
        let row = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == id)
            .unwrap();
        assert!(row.speaker_id.is_none());
        assert_eq!(row.speaker_update_reason.as_deref(), Some(UNCERTAIN));
        assert!(buffer.source_attribution_is_locked(&id));
    }

    #[test]
    fn source_withdrawal_only_capability_cannot_become_correction_evidence() {
        let (buffer, id, owned) = fixture();
        let withdrawal = buffer
            .acoustic_job_withdrawal_receipt(&id, 2000, 4000)
            .unwrap();
        assert!(buffer
            .acoustic_job_withdrawal_receipt(&id, 1900, 4000)
            .is_none());
        assert!(!withdrawal.owns_exactly(2000, 4000));
        assert!(buffer.source_correction_context(&withdrawal).is_none());
        let context = buffer.source_correction_context(&owned).unwrap();
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(!buffer.correct_acoustic_source(
            &transition,
            &withdrawal,
            &[0.0, 1.0, 0.0, 0.0],
            (2000, 4000),
            context
        ));
        assert!(buffer.withdraw_acoustic_source(
            &transition,
            &withdrawal,
            &withdrawal.speaker_id,
            context.engine
        ));
        drop(transition);
        assert!(buffer.withdrawn_source_receipt(&withdrawal).is_none());
        assert!(!buffer.resolve_withheld_source_for(
            &withdrawal,
            &[0.0, 1.0, 0.0, 0.0],
            SourceCorrectionLane::Terminal
        ));
        assert!(buffer
            .snapshot_segments()
            .iter()
            .find(|row| row.id == id)
            .unwrap()
            .speaker_id
            .is_none());
    }

    #[test]
    fn source_receipt_refuses_stale_row_epoch_engine_and_foreign_transition() {
        for changed in 0..8 {
            let (buffer, id, mut receipt) = fixture();
            if changed >= 4 {
                receipt.authority = SourceReceiptAuthority::WithdrawRowOnly;
            }
            let other = LiveTranscriptBuffer::new("other-source".into());
            let revision = buffer.acoustic_source_revision();
            match changed % 4 {
                0 => {
                    buffer.assign_segment_speaker(&id, "replacement", "local_first_window");
                }
                1 => {
                    buffer.begin_vendor_epoch("speechmatics");
                }
                2 => {
                    buffer.load_profile_embeddings(vec![("new".into(), vec![1.0, 0.0, 0.0, 0.0])]);
                }
                _ => {}
            }
            let transition = if changed % 4 == 3 {
                other.begin_speaker_state_transition().unwrap()
            } else {
                buffer.begin_speaker_state_transition().unwrap()
            };
            let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
            assert!(!buffer.withdraw_acoustic_source(
                &transition,
                &receipt,
                &receipt.speaker_id,
                revision
            ));
            assert_eq!(
                serde_json::to_value(buffer.snapshot_segments()).unwrap(),
                before
            );
        }
    }

    #[test]
    fn source_receipt_requires_owned_coverage_and_manual_override_clears_uncertainty() {
        let (buffer, id, receipt) = fixture();
        assert!(buffer.acoustic_source_receipt(&id, 2100, 4000).is_none());
        assert!(buffer.acoustic_source_receipt(&id, 2000, 3900).is_none());
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(buffer.withdraw_acoustic_source(
            &transition,
            &receipt,
            &receipt.speaker_id,
            buffer.acoustic_source_revision()
        ));
        let stamp = buffer.snapshot_segments()[0].speaker_updated_at;
        assert!(!buffer.withdraw_acoustic_source(
            &transition,
            &receipt,
            &receipt.speaker_id,
            buffer.acoustic_source_revision()
        ));
        assert_eq!(buffer.snapshot_segments()[0].speaker_updated_at, stamp);
        drop(transition);
        assert_eq!(
            buffer.assign_speaker_for_range_restricted(
                2000,
                4000,
                Some("chosen"),
                "manual",
                RangeOwnerRestriction::AnyOwner
            ),
            1
        );
        assert!(!buffer.source_attribution_is_locked(&id));
        assert!(buffer.acoustic_source_receipt(&id, 2000, 4000).is_none());
        assert_eq!(
            buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some("chosen")
        );
        assert!(buffer.snapshot_segments()[0].speaker_updated_at > stamp);
    }

    #[test]
    fn source_conflict_carries_the_exact_refusal_revision_across_library_change() {
        let (buffer, _, receipt) = fixture();
        buffer.load_profile_embeddings(vec![
            ("a".into(), vec![1.0, 0.0, 0.0, 0.0]),
            ("b".into(), vec![0.0, 1.0, 0.0, 0.0]),
        ]);
        buffer
            .observe_source_label("S1", &[1.0, 0.0, 0.0, 0.0])
            .unwrap()
            .unwrap();
        let conflict = buffer
            .observe_source_label("S1", &[0.0, 1.0, 0.0, 0.0])
            .unwrap()
            .unwrap_err();
        assert_eq!(conflict.revision, buffer.acoustic_source_revision());
        buffer.load_profile_negative_examples(vec![("b".into(), vec![0.0, 1.0, 0.0, 0.0])]);
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(!buffer.withdraw_acoustic_source(
            &transition,
            &receipt,
            &conflict.cluster_id,
            conflict.revision
        ));
        assert_eq!(
            buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(receipt.speaker_id.as_str())
        );
    }

    #[test]
    fn source_receipt_manual_identity_and_foreign_session_refuse() {
        let (buffer, _, receipt) = fixture();
        let revision = buffer.acoustic_source_revision();
        assert!(buffer
            .apply_speaker_name_if_in_buffer(&receipt.speaker_id, "Chosen")
            .is_some());
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(!buffer.withdraw_acoustic_source(
            &transition,
            &receipt,
            &receipt.speaker_id,
            revision
        ));
        assert!(!buffer.withdraw_acoustic_source(
            &transition,
            &receipt,
            &receipt.speaker_id,
            buffer.acoustic_source_revision()
        ));
        let (other, _, mut foreign) = fixture();
        foreign.id = receipt.id.clone();
        foreign.speaker_id = receipt.speaker_id.clone();
        assert!(buffer.source_correction_context(&foreign).is_none());
        assert!(other.source_correction_context(&receipt).is_none());
        assert!(buffer.snapshot_segments()[0].speaker_id.is_some());
    }
}
