//! Bounded source evidence retained outside the sealed boundary projection.
use super::*;
use crate::live_transcript_buffer::{AcousticSourceReceipt, SourceCorrectionLane};
use crate::speaker_engine::{
    embedder::SpeakerEmbedder,
    segmentation::{PyannoteSegmenter, SpeakerTurn},
    turn_audio::TurnAudioTap,
};

const CAP: usize = 8;
// Same 400 ms owned-run admission as the segmentation producer. This lane
// can only retain/withdraw/reuse an existing identity; it cannot found a voice.
const MIN_SOURCE_SAMPLES: usize = 6_400;
const MAX_SOURCE_SAMPLES: usize = 19_199;

#[derive(Clone)]
struct OriginalSource {
    receipt: AcousticSourceReceipt,
    job_base_ms: i64,
    turn: SpeakerTurn,
}

struct WithheldSource {
    receipt: AcousticSourceReceipt,
    embedding: Vec<f32>,
}

#[derive(Default)]
pub(super) struct SourceCorrections {
    originals: Vec<OriginalSource>,
    withheld: Vec<WithheldSource>,
    attempted: Vec<AcousticSourceReceipt>,
}

fn clean_owned_bounds(job_base_ms: i64, turn: SpeakerTurn) -> Option<(i64, i64)> {
    let samples = turn.end.checked_sub(turn.start)?;
    if job_base_ms < 0
        || !turn.is_padded()
        || !(MIN_SOURCE_SAMPLES..=MAX_SOURCE_SAMPLES).contains(&samples)
        || turn.end > 160_000
        || turn.embed_start > turn.start
        || turn.embed_end < turn.end
    {
        return None;
    }
    Some((
        job_base_ms.checked_add(i64::try_from(turn.start / 16).ok()?)?,
        job_base_ms.checked_add(i64::try_from(turn.end / 16).ok()?)?,
    ))
}

/// Silence may separate one source's speech, but dropped overlap, another
/// voice, gaps and unobserved model tails cannot certify the whole crop.
fn complete_single_speaker_support(
    support: &[segmentation::StrictMaskRun],
    samples: usize,
) -> bool {
    let mut cursor = 0;
    let mut voice = 0;
    for run in support {
        if run.start != cursor || run.end <= run.start || run.end > samples {
            return false;
        }
        if run.mask != 0 {
            if run.mask.count_ones() != 1 || (voice != 0 && voice != run.mask) {
                return false;
            }
            voice = run.mask;
        }
        cursor = run.end;
    }
    voice != 0 && cursor == samples
}

impl SourceCorrections {
    fn remember(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        base: i64,
        candidates: &[(SpeakerTurn, String)],
    ) {
        for (turn, cluster) in candidates.iter().take(CAP) {
            let Some((start, end)) = clean_owned_bounds(base, *turn) else {
                continue;
            };
            let receipts = buffer.acoustic_source_receipts_in_range(start, end, cluster);
            for receipt in receipts {
                if self.attempted.contains(&receipt)
                    || self
                        .originals
                        .iter()
                        .any(|source| source.receipt == receipt)
                {
                    continue;
                }
                if self.originals.len() == CAP {
                    self.originals.remove(0);
                }
                self.originals.push(OriginalSource {
                    receipt,
                    job_base_ms: base,
                    turn: *turn,
                });
            }
        }
    }

    fn repair_one(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        tap: &Arc<TurnAudioTap>,
        embedder: &SpeakerEmbedder,
        segmenter: Option<&PyannoteSegmenter>,
        lane: SourceCorrectionLane,
    ) {
        let Some(segmenter) = segmenter else {
            return;
        };
        self.repair_one_with(buffer, tap, lane, &mut |pcm| {
            let support = segmenter.strict_frame_support(pcm).ok()?;
            if !complete_single_speaker_support(&support, pcm.len()) {
                return None;
            }
            embedder
                .embed_samples_16k(pcm, MIN_SOURCE_SAMPLES)
                .ok()
                .flatten()
        });
    }

    fn repair_one_with(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        tap: &Arc<TurnAudioTap>,
        lane: SourceCorrectionLane,
        infer: &mut impl FnMut(&[f32]) -> Option<Vec<f32>>,
    ) {
        if self.originals.is_empty() {
            return;
        }
        if matches!(lane, SourceCorrectionLane::Live)
            && buffer
                .source_correction_context(&self.originals[0].receipt)
                .is_none()
            && buffer
                .source_correction_context_for(
                    &self.originals[0].receipt,
                    SourceCorrectionLane::Terminal,
                )
                .is_some()
        {
            return;
        }
        let source = self.originals.remove(0);
        if self.attempted.len() == CAP {
            self.attempted.remove(0);
        }
        self.attempted.push(source.receipt.clone());
        let mut clean_embedding = None;
        let changed = reembed_original_for(buffer, tap, &source, lane, &mut |pcm| {
            let embedding = infer(pcm)?;
            clean_embedding = Some(embedding.clone());
            Some(embedding)
        });
        if buffer.source_correction_context(&source.receipt).is_none()
            && buffer
                .source_correction_context_for(&source.receipt, SourceCorrectionLane::Terminal)
                .is_some()
            && matches!(lane, SourceCorrectionLane::Live)
        {
            // Stop interrupted this live attempt. Preserve the original source
            // for the explicit bounded terminal drain instead of consuming it.
            self.attempted.retain(|receipt| receipt != &source.receipt);
            self.originals.insert(0, source);
            return;
        }
        if let (Some(embedding), Some(receipt)) = (
            clean_embedding,
            buffer.withdrawn_source_receipt(&source.receipt),
        ) {
            if self.withheld.len() == CAP {
                self.withheld.remove(0);
            }
            self.withheld.push(WithheldSource { receipt, embedding });
        }
        if changed {
            emit_speaker_heal(buffer);
        }
    }

    fn resolve_withheld(&mut self, buffer: &LiveTranscriptBuffer) {
        self.resolve_withheld_for(buffer, SourceCorrectionLane::Live);
    }
    fn resolve_withheld_for(&mut self, buffer: &LiveTranscriptBuffer, lane: SourceCorrectionLane) {
        let mut changed = false;
        self.withheld.retain(|source| {
            if buffer.resolve_withheld_source_for(&source.receipt, &source.embedding, lane) {
                changed = true;
                false
            } else {
                buffer
                    .source_correction_context_for(&source.receipt, SourceCorrectionLane::Terminal)
                    .is_some()
            }
        });
        if changed {
            emit_speaker_heal(buffer);
        }
    }

    pub(super) fn finish_context(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        tap: &Arc<TurnAudioTap>,
        models: (&SpeakerEmbedder, Option<&PyannoteSegmenter>),
        base: i64,
        candidates: &[(SpeakerTurn, String)],
    ) {
        self.remember(buffer, base, candidates);
        self.repair_one(buffer, tap, models.0, models.1, SourceCorrectionLane::Live);
        self.resolve_withheld(buffer);
    }

    pub(super) fn finish_stop(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        tap: &Arc<TurnAudioTap>,
        models: (&SpeakerEmbedder, Option<&PyannoteSegmenter>),
    ) {
        // Explicit terminal lane: at most eight original crops before saving.
        for _ in 0..self.originals.len().min(CAP) {
            self.repair_one(
                buffer,
                tap,
                models.0,
                models.1,
                SourceCorrectionLane::Terminal,
            );
        }
        self.resolve_withheld_for(buffer, SourceCorrectionLane::Terminal);
    }
}

/// Only the original owned PCM reaches inference. The later observation and
/// the borrowed portion of the original crop cannot enter this callback.
#[cfg(test)]
fn reembed_original_with(
    buffer: &LiveTranscriptBuffer,
    tap: &Arc<TurnAudioTap>,
    source: &OriginalSource,
    infer: &mut impl FnMut(&[f32]) -> Option<Vec<f32>>,
) -> bool {
    reembed_original_for(buffer, tap, source, SourceCorrectionLane::Live, infer)
}

fn reembed_original_for(
    buffer: &LiveTranscriptBuffer,
    tap: &Arc<TurnAudioTap>,
    source: &OriginalSource,
    lane: SourceCorrectionLane,
    infer: &mut impl FnMut(&[f32]) -> Option<Vec<f32>>,
) -> bool {
    if !buffer.owns_source_tap(tap) {
        return false;
    }
    let Some((start, end)) = clean_owned_bounds(source.job_base_ms, source.turn) else {
        return false;
    };
    if !source.receipt.owns_exactly(start, end) {
        return false;
    }
    let Some(revisions) = buffer.source_correction_context_for(&source.receipt, lane) else {
        return false;
    };
    // Reproduce the original job resampling phase, then select exact owned
    // sample indices. Millisecond rounding at a 270-sample frame boundary must
    // never admit samples belonging to the adjacent speaker into inference.
    let Some(extract_end) = source
        .job_base_ms
        .checked_add(source.turn.end.div_ceil(16) as i64)
    else {
        return false;
    };
    let Some(pcm) = tap.extract_range_ms(source.job_base_ms, extract_end) else {
        return false;
    };
    let pcm = crate::audio::resample_to_16k(&pcm, tap.sample_rate());
    let Some(pcm) = pcm.get(source.turn.start..source.turn.end) else {
        return false;
    };
    let Some(embedding) = infer(pcm) else {
        return false;
    };
    let Some(transition) = buffer.begin_speaker_state_transition() else {
        return false;
    };
    buffer.correct_acoustic_source(
        &transition,
        &source.receipt,
        &embedding,
        (start, end),
        revisions,
    )
}

pub(super) fn observe_labelled_source(
    buffer: &LiveTranscriptBuffer,
    transition: &crate::live_transcript_buffer::SpeakerStateTransition<'_>,
    job: &TurnJob,
    job_base_ms: i64,
    turn: &SpeakerTurn,
    embedding: &[f32],
    sources: &mut SourceCorrections,
) -> Option<crate::speaker_engine::TurnEmbeddingOutcome> {
    if buffer.source_attribution_is_locked(&job.segment_id) {
        return None;
    }
    let start = job_base_ms.checked_add(i64::try_from(turn.start).ok()? / 16)?;
    let end = job_base_ms.checked_add(i64::try_from(turn.end).ok()? / 16)?;
    if job_base_ms != job.start_ms || start < job.start_ms || end > job.end_ms {
        return None;
    }
    let receipt = buffer.acoustic_source_receipt(&job.segment_id, start, end);
    match buffer.observe_source_label(&job.label, embedding)? {
        Ok(outcome) => {
            if outcome.forked && !turn.is_padded() && !turn.embed_crossed_speaker {
                if let Some(receipt) = receipt {
                    if buffer.correct_acoustic_source(
                        transition,
                        &receipt,
                        embedding,
                        (start, end),
                        buffer.source_correction_context(&receipt)?,
                    ) {
                        emit_speaker_heal(buffer);
                    }
                }
            }
            Some(outcome)
        }
        Err(conflict) => {
            if let Some(receipt) = receipt {
                if buffer.withdraw_acoustic_source(
                    transition,
                    &receipt,
                    &conflict.cluster_id,
                    conflict.revision,
                ) {
                    if let Some(receipt) = buffer.withdrawn_source_receipt(&receipt) {
                        if clean_owned_bounds(job_base_ms, *turn).is_some() {
                            if sources.originals.len() == CAP {
                                sources.originals.remove(0);
                            }
                            sources.originals.push(OriginalSource {
                                receipt,
                                job_base_ms,
                                turn: *turn,
                            });
                        } else if !turn.is_padded() && !turn.embed_crossed_speaker {
                            if sources.withheld.len() == CAP {
                                sources.withheld.remove(0);
                            }
                            sources.withheld.push(WithheldSource {
                                receipt,
                                embedding: embedding.to_vec(),
                            });
                        }
                    }
                    emit_speaker_heal(buffer);
                }
            } else if let Some(withdrawal) =
                buffer.acoustic_job_withdrawal_receipt(&job.segment_id, job.start_ms, job.end_ms)
            {
                if buffer.withdraw_acoustic_source(
                    transition,
                    &withdrawal,
                    &conflict.cluster_id,
                    conflict.revision,
                ) {
                    emit_speaker_heal(buffer);
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker_engine::segmentation::SpeakerTurn;

    #[test]
    fn source_conflict_withdraws_current_row_without_changing_earlier_source() {
        let buffer = LiveTranscriptBuffer::new("source-conflict".into());
        buffer.set_local_first(false);
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("b".into(), b.clone())]);
        buffer.load_profile_names(vec![("a".into(), "A".into()), ("b".into(), "B".into())]);
        let earlier = buffer
            .push_final_segment(0, 2000, "earlier A".into(), None, None, Some("S1"))
            .0;
        let a_id = earlier.speaker_id.clone().unwrap();
        buffer.observe_turn_embedding_for_label("S1", &a).unwrap();
        buffer.try_acoustic_recognition_for_label("S1");
        let current = buffer
            .push_final_segment(
                2000,
                4000,
                "current different voice".into(),
                None,
                None,
                Some("S1"),
            )
            .0;
        let before = buffer.embedding_for_speaker(&a_id).unwrap();
        let job = TurnJob {
            label: "S1".into(),
            segment_id: current.id.clone(),
            start_ms: 2000,
            end_ms: 4000,
        };
        let turn = SpeakerTurn {
            start: 0,
            end: 32000,
            embed_start: 0,
            embed_end: 32000,
            embed_crossed_speaker: false,
        };
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(observe_labelled_source(
            &buffer,
            &transition,
            &job,
            2000,
            &turn,
            &b,
            &mut SourceCorrections::default()
        )
        .is_none());
        drop(transition);
        let rows = buffer.snapshot_segments();
        assert_eq!(rows[0].speaker_id.as_deref(), Some(a_id.as_str()));
        assert!(
            rows[1].speaker_id.is_none(),
            "refused current source must not retain inherited A"
        );
        assert!(rows[1].speaker_updated_at > current.speaker_updated_at);
        assert_eq!(rows[1].text, current.text);
        assert_eq!(buffer.embedding_for_speaker(&a_id).unwrap(), before);
        assert!(!buffer.assign_segment_speaker(&current.id, &a_id, "acoustic_cluster"));
        buffer.record_local_speaker_segment(2000, 4000, a_id);
        buffer.set_local_first(true);
        buffer.attribute_segments_to_local_speakers_in_range(2000, 4000);
        buffer.finalize_adjacent_unattributed_fragments();
        buffer.finalize_provider_correlated_fragments();
        assert!(buffer.snapshot_segments()[1].speaker_id.is_none());
    }
    #[test]
    fn source_conflict_trimmed_dominant_withholds_exact_job_without_caching_partial_identity() {
        for foreign_job in [false, true] {
            let buffer = LiveTranscriptBuffer::new("source-trimmed-conflict".into());
            buffer.set_local_first(false);
            let a = vec![1.0, 0.0, 0.0, 0.0];
            let b = vec![0.0, 1.0, 0.0, 0.0];
            buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("b".into(), b.clone())]);
            buffer.load_profile_names(vec![("a".into(), "A".into()), ("b".into(), "B".into())]);
            buffer.push_final_segment(0, 2000, "earlier".into(), None, None, Some("S1"));
            buffer.observe_turn_embedding_for_label("S1", &a).unwrap();
            buffer.try_acoustic_recognition_for_label("S1");
            let current = buffer
                .push_final_segment(2000, 4000, "current".into(), None, None, Some("S1"))
                .0;
            let a_id = current.speaker_id.clone().unwrap();
            let job = TurnJob {
                label: "S1".into(),
                segment_id: current.id.clone(),
                start_ms: if foreign_job { 1000 } else { 2000 },
                end_ms: 4000,
            };
            let turn = SpeakerTurn {
                start: 270,
                end: 31050,
                embed_start: 270,
                embed_end: 31050,
                embed_crossed_speaker: false,
            };
            let mut sources = SourceCorrections::default();
            let transition = buffer.begin_speaker_state_transition().unwrap();
            assert!(observe_labelled_source(
                &buffer,
                &transition,
                &job,
                job.start_ms,
                &turn,
                &b,
                &mut sources
            )
            .is_none());
            drop(transition);
            let rows = buffer.snapshot_segments();
            assert_eq!(rows[0].speaker_id.as_deref(), Some(a_id.as_str()));
            assert_eq!(rows[1].speaker_id.is_none(), !foreign_job);
            assert!(
                sources.originals.is_empty() && sources.withheld.is_empty(),
                "a partial dominant source cannot authorize a later whole-row identity"
            );
            assert_eq!(buffer.embedding_for_speaker(&a_id).unwrap().1, 1);
        }
    }

    struct CropFixture {
        buffer: LiveTranscriptBuffer,
        tap: Arc<TurnAudioTap>,
        source: OriginalSource,
        a_id: String,
        b_id: String,
    }

    fn crop_fixture(first_embedding: &[f32]) -> CropFixture {
        crop_fixture_with_target(first_embedding, &[0.0, 1.0, 0.0, 0.0])
    }

    fn crop_fixture_with_target(first_embedding: &[f32], target_embedding: &[f32]) -> CropFixture {
        let buffer = LiveTranscriptBuffer::new("source-crop".into());
        buffer.set_local_first(false);
        let tap = Arc::new(TurnAudioTap::new(16000, 30));
        buffer.attach_turn_tap(tap.clone());
        for level in [1000, 7000, 1000, 15000] {
            tap.push(&vec![level; 32000]);
        }
        buffer.load_profile_embeddings(vec![
            ("a".into(), vec![1.0, 0.0, 0.0, 0.0]),
            ("b".into(), vec![0.0, 1.0, 0.0, 0.0]),
        ]);
        buffer.load_profile_names(vec![("a".into(), "A".into()), ("b".into(), "B".into())]);
        buffer.push_final_segment(0, 2000, "real A".into(), None, None, Some("S1"));
        let original = buffer
            .push_final_segment(2000, 2800, "original source".into(), None, None, Some("S1"))
            .0;
        let a_id = original.speaker_id.unwrap();
        let turn = SpeakerTurn {
            start: 32000,
            end: 44800,
            embed_start: 28800,
            embed_end: 48000,
            embed_crossed_speaker: true,
        };
        let job = TurnJob {
            label: "S1".into(),
            segment_id: original.id,
            start_ms: 0,
            end_ms: 6000,
        };
        let transition = buffer.begin_speaker_state_transition().unwrap();
        assert!(observe_labelled_source(
            &buffer,
            &transition,
            &job,
            0,
            &turn,
            first_embedding,
            &mut SourceCorrections::default()
        )
        .is_some());
        drop(transition);
        buffer.try_acoustic_recognition_for_label("S1");
        buffer.record_local_speaker_segment(2000, 2800, a_id.clone());
        let mut sources = SourceCorrections::default();
        sources.remember(&buffer, 0, &[(turn, a_id.clone())]);
        assert_eq!(sources.originals.len(), 1);
        let later = buffer
            .push_final_segment(6000, 8000, "later B".into(), None, None, Some("S2"))
            .0;
        let b_id = later.speaker_id.unwrap();
        buffer
            .observe_turn_embedding_for_label("S2", target_embedding)
            .unwrap();
        buffer.try_acoustic_recognition_for_label("S2");
        CropFixture {
            buffer,
            tap,
            source: sources.originals.remove(0),
            a_id,
            b_id,
        }
    }

    #[test]
    fn source_corrected_row_canonicalizes_real_merge_without_losing_source_protection() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        assert!(reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| Some(vec![0.0, 1.0, 0.0, 0.0])
        ));
        let before = f.buffer.snapshot_segments()[1].clone();
        assert_eq!(before.speaker_id.as_deref(), Some(f.b_id.as_str()));
        assert_eq!(
            f.buffer
                .reassign_all_segments_from_speaker(&f.b_id, &f.a_id, "untrusted_merge_reason"),
            1,
            "only the ordinary later B row may be reassigned generically"
        );
        assert_eq!(
            f.buffer.snapshot_segments()[1].speaker_id,
            before.speaker_id
        );
        let mut target = f
            .buffer
            .snapshot_speakers()
            .into_iter()
            .find(|row| row.id == f.b_id)
            .unwrap();
        target.id = "source-canonical-b".into();
        target.label = "S3".into();
        assert!(f.buffer.redirect_diarization_label_to_speaker(
            "S2",
            target.clone(),
            "manual_merge"
        ));
        assert!(f
            .buffer
            .snapshot_speakers()
            .iter()
            .all(|row| row.id != f.b_id));
        let after = f.buffer.snapshot_segments()[1].clone();
        assert_eq!(
            after.speaker_id.as_deref(),
            Some(target.id.as_str()),
            "engine merge must not strand a corrected source on its removed owner"
        );
        assert_eq!(
            after.speaker_update_reason.as_deref(),
            Some("acoustic_source_corrected")
        );
        assert!(after.speaker_updated_at > before.speaker_updated_at);
        assert_eq!(after.text, before.text);
        assert_eq!(after.turn_key, before.turn_key);
        assert!(!f
            .buffer
            .assign_segment_speaker(&after.id, &f.a_id, "local_first_relabel"));
        assert_eq!(
            f.buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(f.a_id.as_str())
        );
    }

    #[test]
    fn thin_observation_requires_original_pcm_to_repair_only_original_source() {
        // Identical thin first observation and later Bob evidence are
        // compatible with both a correct A source and a misattributed B
        // source. Only the original owned crop distinguishes those cases.
        for original_is_b in [false, true] {
            let f = crop_fixture(&[0.75, 0.30, 0.30, 0.5074446]);
            let before = f.buffer.snapshot_segments();
            let counts = (
                f.buffer.embedding_for_speaker(&f.a_id).unwrap(),
                f.buffer.embedding_for_speaker(&f.b_id).unwrap(),
            );
            assert_eq!(counts.0 .1, 1);
            let current = f
                .buffer
                .push_final_segment(
                    8000,
                    10000,
                    "later reused label".into(),
                    None,
                    None,
                    Some("S1"),
                )
                .0;
            let job = TurnJob {
                label: "S1".into(),
                segment_id: current.id,
                start_ms: 8000,
                end_ms: 10000,
            };
            let turn = SpeakerTurn {
                start: 0,
                end: 32000,
                embed_start: 0,
                embed_end: 32000,
                embed_crossed_speaker: false,
            };
            let mut sources = SourceCorrections::default();
            let transition = f.buffer.begin_speaker_state_transition().unwrap();
            assert!(observe_labelled_source(
                &f.buffer,
                &transition,
                &job,
                8000,
                &turn,
                &[0.0, 1.0, 0.0, 0.0],
                &mut sources,
            )
            .is_none());
            drop(transition);
            f.buffer.try_acoustic_recognition_for_label("S1");
            let conflicted = f.buffer.snapshot_segments();
            assert_eq!(conflicted[0].speaker_id, before[0].speaker_id);
            assert_eq!(conflicted[1].speaker_id, before[1].speaker_id);
            assert!(conflicted[3].speaker_id.is_none());
            assert_eq!(
                conflicted[3].speaker_update_reason.as_deref(),
                Some("acoustic_source_uncertain")
            );
            assert_eq!(f.buffer.embedding_for_speaker(&f.a_id).unwrap(), counts.0);

            let mut inferred = false;
            let repaired = reembed_original_with(&f.buffer, &f.tap, &f.source, &mut |pcm| {
                inferred = true;
                assert_eq!(pcm.len(), 12800);
                assert!(pcm
                    .iter()
                    .all(|sample| (*sample - 7000.0 / 32768.0).abs() < 0.00001));
                Some(if original_is_b {
                    vec![0.0, 1.0, 0.0, 0.0]
                } else {
                    vec![1.0, 0.0, 0.0, 0.0]
                })
            });
            assert!(inferred);
            assert_eq!(repaired, original_is_b);
            let after = f.buffer.snapshot_segments();
            assert_eq!(
                after[1].speaker_id.as_deref(),
                Some(if original_is_b {
                    f.b_id.as_str()
                } else {
                    f.a_id.as_str()
                })
            );
            if repaired {
                assert_eq!(
                    after[1].speaker_update_reason.as_deref(),
                    Some("acoustic_source_corrected")
                );
                assert!(after[1].speaker_updated_at > before[1].speaker_updated_at);
            }
            for index in [0, 2, 3] {
                assert_eq!(
                    serde_json::to_value(&after[index]).unwrap(),
                    serde_json::to_value(&conflicted[index]).unwrap()
                );
            }
            assert_eq!(after[1].text, before[1].text);
            assert_eq!(after[1].turn_key, before[1].turn_key);
            assert_eq!(
                (
                    f.buffer.embedding_for_speaker(&f.a_id).unwrap(),
                    f.buffer.embedding_for_speaker(&f.b_id).unwrap()
                ),
                counts
            );
        }
    }

    #[test]
    fn source_crop_retains_correct_source_corrects_wrong_source_and_withdraws_unseen_source() {
        for first in [vec![1.0, 0.0, 0.0, 0.0], vec![0.75, 0.30, 0.30, 0.5074446]] {
            for clean in 0..3 {
                let f = crop_fixture(&first);
                let before = f.buffer.snapshot_segments();
                let counts = (
                    f.buffer.embedding_for_speaker(&f.a_id).unwrap(),
                    f.buffer.embedding_for_speaker(&f.b_id).unwrap(),
                );
                let changed = reembed_original_with(&f.buffer, &f.tap, &f.source, &mut |pcm| {
                    assert_eq!(pcm.len(), 12800);
                    assert!(pcm.iter().all(|s| (*s - 7000.0 / 32768.0).abs() < 0.00001));
                    Some(match clean {
                        0 => vec![1.0, 0.0, 0.0, 0.0],
                        1 => vec![0.0, 1.0, 0.0, 0.0],
                        _ => vec![0.0, 0.0, 1.0, 0.0],
                    })
                });
                assert_eq!(changed, clean != 0);
                let after = f.buffer.snapshot_segments();
                assert_eq!(after[0].speaker_id, before[0].speaker_id);
                assert_eq!(after[2].speaker_id, before[2].speaker_id);
                assert_eq!(
                    after[1].speaker_id.as_deref(),
                    match clean {
                        0 => Some(f.a_id.as_str()),
                        1 => Some(f.b_id.as_str()),
                        _ => None,
                    }
                );
                assert_eq!(after[1].text, before[1].text);
                assert_eq!(after[1].turn_key, before[1].turn_key);
                if changed {
                    assert!(!f.buffer.assign_segment_speaker(
                        &after[1].id,
                        &f.a_id,
                        "local_first_relabel"
                    ));
                    f.buffer
                        .record_local_speaker_segment(2000, 2800, f.a_id.clone());
                    f.buffer.set_local_first(true);
                    f.buffer
                        .attribute_segments_to_local_speakers_in_range(2000, 2800);
                    assert_eq!(
                        f.buffer.snapshot_segments()[1].speaker_id,
                        after[1].speaker_id
                    );
                }
                assert_eq!(
                    (
                        f.buffer.embedding_for_speaker(&f.a_id).unwrap(),
                        f.buffer.embedding_for_speaker(&f.b_id).unwrap()
                    ),
                    counts
                );
                if changed {
                    assert!(after[1].speaker_updated_at > before[1].speaker_updated_at);
                    assert!(!reembed_original_with(
                        &f.buffer,
                        &f.tap,
                        &f.source,
                        &mut |_| panic!("stale source must not reach inference")
                    ));
                }
            }
        }
    }

    #[test]
    fn source_crop_refuses_wrong_bounds_foreign_tap_and_changed_state_during_inference() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        let mut wrong = f.source.clone();
        wrong.job_base_ms = 4000;
        assert!(!reembed_original_with(
            &f.buffer,
            &f.tap,
            &wrong,
            &mut |_| panic!("wrong source")
        ));
        wrong = f.source.clone();
        wrong.turn.embed_start = wrong.turn.start;
        wrong.turn.embed_end = wrong.turn.end;
        assert!(!reembed_original_with(
            &f.buffer,
            &f.tap,
            &wrong,
            &mut |_| panic!("identical crop is not fresh evidence")
        ));
        let foreign = Arc::new(TurnAudioTap::new(16000, 30));
        assert!(!reembed_original_with(
            &f.buffer,
            &foreign,
            &f.source,
            &mut |_| panic!("foreign tap")
        ));
        let before = serde_json::to_value(f.buffer.snapshot_segments()).unwrap();
        assert!(!reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| {
                f.buffer
                    .record_local_speaker_segment(10000, 11000, "other".into());
                Some(vec![0.0, 1.0, 0.0, 0.0])
            }
        ));
        assert_eq!(
            serde_json::to_value(f.buffer.snapshot_segments()).unwrap(),
            before
        );
    }

    #[test]
    fn source_crop_reuses_ordinary_same_profile_admission_and_refuses_rival_profile() {
        let own = vec![0.0, 0.7, 0.71414286, 0.0];
        let target = vec![0.0, 0.7, 0.0, 0.71414286];
        assert!(
            (crate::speaker_engine::gates::cosine_similarity(&own, &target) - 0.49).abs() < 0.001
        );
        for rival in [false, true] {
            let f = crop_fixture_with_target(&[1.0, 0.0, 0.0, 0.0], &target);
            if rival {
                f.buffer
                    .load_profile_embeddings(vec![("rival".into(), own.clone())]);
                f.buffer
                    .load_profile_names(vec![("rival".into(), "Rival".into())]);
            }
            assert!(reembed_original_with(
                &f.buffer,
                &f.tap,
                &f.source,
                &mut |_| Some(own.clone())
            ));
            assert_eq!(
                f.buffer.snapshot_segments()[1].speaker_id.as_deref(),
                if rival { None } else { Some(f.b_id.as_str()) }
            );
            assert_eq!(f.buffer.embedding_for_speaker(&f.b_id).unwrap().1, 1);
        }
    }

    #[test]
    fn source_crop_invalid_embedding_cannot_withdraw_or_reassign_source() {
        for invalid in [
            vec![],
            vec![0.0; 4],
            vec![f32::NAN; 4],
            vec![f32::INFINITY; 4],
            vec![f32::MAX; 4],
            vec![1.0, 0.0],
        ] {
            let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
            let before = serde_json::to_value(f.buffer.snapshot_segments()).unwrap();
            assert!(
                !reembed_original_with(&f.buffer, &f.tap, &f.source, &mut |_| Some(
                    invalid.clone()
                )),
                "invalid evidence cannot become a source verdict: {invalid:?}"
            );
            assert_eq!(
                serde_json::to_value(f.buffer.snapshot_segments()).unwrap(),
                before
            );
            assert_eq!(f.buffer.embedding_for_speaker(&f.a_id).unwrap().1, 1);
        }
    }

    #[test]
    fn source_crop_stop_preserves_live_queue_for_the_terminal_drain() {
        for stop_during_inference in [false, true] {
            let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
            let mut sources = SourceCorrections::default();
            sources.originals.push(f.source.clone());
            if !stop_during_inference {
                f.buffer.request_soniox_boundary_stop();
            }
            sources.repair_one_with(&f.buffer, &f.tap, SourceCorrectionLane::Live, &mut |_| {
                assert!(
                    stop_during_inference,
                    "already stopped source must not infer"
                );
                f.buffer.request_soniox_boundary_stop();
                Some(vec![0.0, 1.0, 0.0, 0.0])
            });
            assert_eq!(sources.originals.len(), 1);
            assert!(sources.attempted.is_empty());
            assert_eq!(
                f.buffer.snapshot_segments()[1].speaker_id.as_deref(),
                Some(f.a_id.as_str())
            );
            sources.repair_one_with(
                &f.buffer,
                &f.tap,
                SourceCorrectionLane::Terminal,
                &mut |_| Some(vec![0.0, 1.0, 0.0, 0.0]),
            );
            assert!(sources.originals.is_empty());
            assert_eq!(
                f.buffer.snapshot_segments()[1].speaker_id.as_deref(),
                Some(f.b_id.as_str())
            );
            assert_eq!(f.buffer.embedding_for_speaker(&f.a_id).unwrap().1, 1);
        }
    }

    #[test]
    fn source_crop_stop_preserves_withheld_evidence_for_terminal_resolution() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        assert!(reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| Some(vec![0.0, 0.0, 0.0, 1.0])
        ));
        let receipt = f
            .buffer
            .withdrawn_source_receipt(&f.source.receipt)
            .unwrap();
        let mut sources = SourceCorrections::default();
        sources.withheld.push(WithheldSource {
            receipt,
            embedding: vec![0.0, 1.0, 0.0, 0.0],
        });
        f.buffer.request_soniox_boundary_stop();
        sources.resolve_withheld(&f.buffer);
        assert_eq!(sources.withheld.len(), 1);
        assert!(f.buffer.snapshot_segments()[1].speaker_id.is_none());
        sources.resolve_withheld_for(&f.buffer, SourceCorrectionLane::Terminal);
        assert!(sources.withheld.is_empty());
        assert_eq!(
            f.buffer.snapshot_segments()[1].speaker_id.as_deref(),
            Some(f.b_id.as_str())
        );
        assert_eq!(
            f.buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(f.a_id.as_str())
        );
    }

    #[test]
    fn source_crop_stop_rejects_live_result_but_terminal_lane_is_explicit() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        let before = serde_json::to_value(f.buffer.snapshot_segments()).unwrap();
        assert!(!reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| {
                f.buffer.request_soniox_boundary_stop();
                Some(vec![0.0, 1.0, 0.0, 0.0])
            }
        ));
        assert_eq!(
            serde_json::to_value(f.buffer.snapshot_segments()).unwrap(),
            before
        );
        assert!(!reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| panic!("stopped live crop must not reach inference")
        ));
        assert!(reembed_original_for(
            &f.buffer,
            &f.tap,
            &f.source,
            SourceCorrectionLane::Terminal,
            &mut |_| Some(vec![0.0, 1.0, 0.0, 0.0])
        ));
        assert_eq!(
            f.buffer.snapshot_segments()[1].speaker_id.as_deref(),
            Some(f.b_id.as_str())
        );
        assert_eq!(
            f.buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(f.a_id.as_str())
        );
    }

    #[test]
    fn source_crop_complete_support_refuses_overlap_tiny_interjection_and_unobserved_tail() {
        use segmentation::StrictMaskRun;
        let solo = StrictMaskRun {
            start: 0,
            end: 8100,
            mask: 1,
        };
        assert!(complete_single_speaker_support(&[solo], 8100));
        assert!(!complete_single_speaker_support(&[solo], 8101));
        for mask in [2, 3] {
            assert!(!complete_single_speaker_support(
                &[
                    StrictMaskRun {
                        start: 0,
                        end: 4050,
                        mask: 1
                    },
                    StrictMaskRun {
                        start: 4050,
                        end: 4320,
                        mask
                    },
                    StrictMaskRun {
                        start: 4320,
                        end: 8100,
                        mask: 1
                    },
                ],
                8100
            ));
        }
        assert!(complete_single_speaker_support(
            &[
                StrictMaskRun {
                    start: 0,
                    end: 4050,
                    mask: 1
                },
                StrictMaskRun {
                    start: 4050,
                    end: 4320,
                    mask: 0
                },
                StrictMaskRun {
                    start: 4320,
                    end: 8100,
                    mask: 1
                },
            ],
            8100
        ));
        assert!(!complete_single_speaker_support(
            &[StrictMaskRun {
                start: 0,
                end: 8100,
                mask: 0
            }],
            8100
        ));
    }

    #[test]
    fn source_crop_non_millisecond_frame_boundaries_select_exact_owned_samples() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        let pcm: Vec<i16> = (0..96000).map(|sample| (sample % 30000) as i16).collect();
        let tap = Arc::new(TurnAudioTap::new(16000, 30));
        tap.push(&pcm);
        f.buffer.attach_turn_tap(tap.clone());
        let row = f
            .buffer
            .push_final_segment(
                2025,
                2818,
                "frame-aligned source".into(),
                None,
                None,
                Some("S1"),
            )
            .0;
        let source = OriginalSource {
            receipt: f
                .buffer
                .acoustic_source_receipt(&row.id, 2025, 2818)
                .unwrap(),
            job_base_ms: 0,
            turn: SpeakerTurn {
                start: 32400,
                end: 45090,
                embed_start: 30000,
                embed_end: 49200,
                embed_crossed_speaker: true,
            },
        };
        let mut called = false;
        assert!(!reembed_original_with(
            &f.buffer,
            &tap,
            &source,
            &mut |samples| {
                called = true;
                assert_eq!(samples.len(), 12690);
                for (sample, expected) in samples.iter().zip(&pcm[32400..45090]) {
                    assert_eq!(*sample, *expected as f32 / 32768.0);
                }
                Some(vec![1.0, 0.0, 0.0, 0.0])
            }
        ));
        assert!(called);
    }

    #[test]
    fn source_crop_full_matcher_honors_negative_and_duplicate_profiles() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        f.buffer
            .load_profile_negative_examples(vec![("b".into(), vec![0.0, 1.0, 0.0, 0.0])]);
        assert!(reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| Some(vec![0.0, 1.0, 0.0, 0.0])
        ));
        assert!(
            f.buffer.snapshot_segments()[1].speaker_id.is_none(),
            "negative evidence cannot authorize B"
        );
        assert_eq!(
            f.buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(f.a_id.as_str())
        );

        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        f.buffer.load_profile_embeddings(vec![(
            "duplicate-a".into(),
            vec![0.995, 0.0998749, 0.0, 0.0],
        )]);
        f.buffer
            .load_profile_names(vec![("duplicate-a".into(), "Duplicate A".into())]);
        assert!(!reembed_original_with(
            &f.buffer,
            &f.tap,
            &f.source,
            &mut |_| Some(vec![0.995, 0.0998749, 0.0, 0.0])
        ));
        assert_eq!(
            f.buffer.snapshot_segments()[1].speaker_id.as_deref(),
            Some(f.a_id.as_str()),
            "duplicate enrolled profiles do not establish a different person"
        );
    }

    #[test]
    fn source_crop_receipt_queue_is_bounded_deduplicated_and_rejects_insufficient_audio() {
        let f = crop_fixture(&[1.0, 0.0, 0.0, 0.0]);
        let mut sources = SourceCorrections::default();
        for index in 0..20 {
            f.buffer.push_final_segment(
                2000 + index * 50,
                2025 + index * 50,
                format!("bounded {index}"),
                None,
                None,
                Some("S1"),
            );
        }
        let candidates = [(f.source.turn, f.a_id)];
        sources.remember(&f.buffer, 0, &candidates);
        assert_eq!(sources.originals.len(), CAP);
        sources.remember(&f.buffer, 0, &candidates);
        assert_eq!(sources.originals.len(), CAP);
        sources.attempted = sources
            .originals
            .iter()
            .map(|source| source.receipt.clone())
            .collect();
        sources.originals.clear();
        sources.remember(&f.buffer, 0, &candidates);
        assert!(
            sources.originals.is_empty(),
            "retained receipt gets one native attempt"
        );
        let mut thin = f.source.turn;
        thin.end = thin.start + MIN_SOURCE_SAMPLES - 16;
        assert!(clean_owned_bounds(0, thin).is_none());
        let mut huge = f.source.turn;
        huge.end = huge.start + MAX_SOURCE_SAMPLES + 16;
        huge.embed_end = huge.end;
        assert!(clean_owned_bounds(0, huge).is_none());
    }

    #[test]
    fn source_conflict_resolves_only_clean_withheld_source_after_a_real_later_fork() {
        let buffer = LiveTranscriptBuffer::new("source-fork".into());
        buffer.set_local_first(false);
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("b".into(), b.clone())]);
        buffer.load_profile_names(vec![("a".into(), "A".into()), ("b".into(), "B".into())]);
        let earlier = buffer
            .push_final_segment(0, 2000, "A source".into(), None, None, Some("S1"))
            .0;
        let a_id = earlier.speaker_id.unwrap();
        buffer.observe_turn_embedding_for_label("S1", &a).unwrap();
        buffer.try_acoustic_recognition_for_label("S1");
        let turn = SpeakerTurn {
            start: 0,
            end: 32000,
            embed_start: 0,
            embed_end: 32000,
            embed_crossed_speaker: false,
        };
        let mut sources = SourceCorrections::default();
        for index in 1..=2 {
            let start = index * 2000;
            let row = buffer
                .push_final_segment(
                    start,
                    start + 2000,
                    format!("B source {index}"),
                    None,
                    None,
                    Some("S1"),
                )
                .0;
            let job = TurnJob {
                label: "S1".into(),
                segment_id: row.id,
                start_ms: start,
                end_ms: start + 2000,
            };
            let transition = buffer.begin_speaker_state_transition().unwrap();
            let result =
                observe_labelled_source(&buffer, &transition, &job, start, &turn, &b, &mut sources);
            drop(transition);
            if index == 1 {
                assert!(result.is_none());
                assert!(buffer.snapshot_segments()[1].speaker_id.is_none());
            } else {
                assert!(result.unwrap().forked);
            }
            buffer.try_acoustic_recognition_for_label("S1");
            sources.resolve_withheld(&buffer);
        }
        let rows = buffer.snapshot_segments();
        assert_eq!(rows[0].speaker_id.as_deref(), Some(a_id.as_str()));
        assert!(rows[1].speaker_id.is_some());
        assert_eq!(rows[1].speaker_id, rows[2].speaker_id);
        assert_ne!(rows[1].speaker_id.as_deref(), Some(a_id.as_str()));
        assert_eq!(buffer.embedding_for_speaker(&a_id).unwrap().1, 1);
        assert_eq!(
            buffer
                .embedding_for_speaker(rows[1].speaker_id.as_ref().unwrap())
                .unwrap()
                .1,
            1
        );
        sources.resolve_withheld(&buffer);
        assert!(sources.withheld.is_empty());
    }
}

#[cfg(test)]
#[path = "source_correction_model_tests.rs"]
mod model_tests;
