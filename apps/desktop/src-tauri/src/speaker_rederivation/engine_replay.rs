//! The replay half of LUM-0224: a meeting's own stored audio and stored finals,
//! driven through the *current* engine, writing nothing.
//!
//! This is `speaker_engine::der_eval::captured_live_local_first_replay`
//! promoted to production. That harness proved the approach on real audio this
//! week; what is here is the same sequence with the harness's assertions,
//! printing, and environment switches removed, and cancellation added.
//!
//! # What it borrows from the capture, and what it re-decides
//!
//! Each stored final is pushed with the capture's own `turn_key` standing in for
//! the vendor's diarization label, because **no column anywhere stores that
//! label** — not `transcript_segment`, not the document blob. `ReplayTurnTokens`
//! in `der_eval.rs` documents the substitution and its cost in full. The short
//! version: a turn the original run got wrong is replayed as though the vendor
//! had said so, so this reproduces turn *shape* rather than ground truth.
//! Attribution is never fed back — `speaker_id` is deliberately not read — so
//! who spoke is genuinely re-decided from audio.
//!
//! Expect this to correct attribution more reliably than it corrects boundaries.
//!
//! # One writer, not two
//!
//! The bounded boundary planner — the second of the two writers that can replace
//! a visible speaker name — only commits under real-time pacing: measured on a
//! 192-second capture as 17 attempts, 15 stale retries and zero commits in fast
//! mode against 24 of 24 when paced (`der_eval.rs`). A shipped re-derivation
//! cannot take the wall-clock duration of the meeting, so this drives the
//! rolling local-window writer only, and says so rather than implying coverage
//! it does not have.

use std::sync::Arc;
use std::time::Duration;

use super::{RederiveError, ReplayRequest, ReplayedRow, SpeakerReplaySource};

/// How long one audio-clock context may take to drain before the run gives up.
/// The same bound the capture harness uses.
const CONTEXT_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Ceiling on the wait for the queue to empty after the last final.
const FINAL_DRAIN_TIMEOUT: Duration = Duration::from_secs(20);

/// Decrypted scratch WAV that removes itself on every exit path, including a
/// cancel and a panic — the shape `TempReembedWav` (`ipc/pipeline.rs`) uses.
struct TempDecryptedWav(std::path::PathBuf);

impl Drop for TempDecryptedWav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Monotonic suffix so two re-derivations can never share a decrypt scratch
/// path and read each other's half-written bytes.
static DECRYPT_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The production replay.
pub struct EngineReplay;

impl SpeakerReplaySource for EngineReplay {
    fn replay(
        &self,
        request: &ReplayRequest<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<ReplayedRow>, RederiveError> {
        use crate::live_transcript_buffer::{
            LiveTranscriptBuffer, DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
        };
        use crate::speaker_engine::embedding_worker::{spawn_embedding_worker, LocalContextClock};
        use crate::speaker_engine::turn_audio::TurnAudioTap;

        if cancelled() {
            return Err(RederiveError::new("cancelled", "Stopped before starting."));
        }

        // The engine cannot re-decide anything without its embedder. Say so
        // rather than silently returning "nothing changed", which would read as
        // "the fix does not help this meeting".
        let model = match crate::speaker_engine::embedder::embedding_model_path() {
            Some(path) if path.is_file() => path,
            _ => {
                return Err(RederiveError::new(
                    "engine_unavailable",
                    "The voice model is not on this device yet, so speakers cannot be worked \
                     out again. The transcript is unchanged.",
                ))
            }
        };
        let _ = model;

        let pcm16 = decode_recording(&request.audio_path)?;
        if pcm16.is_empty() {
            return Err(RederiveError::new(
                "audio_unreadable",
                "This session's recording contains no audio, so there is nothing to listen to \
                 again. The transcript is unchanged.",
            ));
        }
        if cancelled() {
            return Err(RederiveError::new("cancelled", "Stopped."));
        }

        let cadence_ms = DEFAULT_LOCAL_CONTEXT_ADVANCE_MS;
        // A throwaway buffer, never attached to the meeting and never persisted.
        // The replay's only output is the in-memory snapshot read at the end.
        let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
            format!("rederive-{}", request.meeting_id),
            crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
            cadence_ms,
        ));
        buffer.set_local_first(true);
        buffer.activate_audio_clock_contexts();
        // Seed the enrolled library before any audio is fed, so a cluster can
        // be recognised on the turn it becomes eligible rather than after the
        // whole meeting has gone past (LUM-0245). Without this the replay had
        // no candidates at all and could only ever produce `Speaker N`.
        if !request.profile_embeddings.is_empty() {
            buffer.load_profile_embeddings(request.profile_embeddings.clone());
            buffer.load_profile_names(request.profile_names.clone());
        }
        if !request.profile_negatives.is_empty() {
            buffer.load_profile_negative_examples(request.profile_negatives.clone());
        }
        let tap = Arc::new(TurnAudioTap::new(16_000, 180));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
        buffer.attach_embedding_pipeline(sender.clone());

        // Stored row id -> the buffer row that final landed in.
        //
        // Keyed on the returned row, never zipped by index:
        // `already_committed_in` folds an exactly repeated final into the
        // existing row, so one duplicated stored line would otherwise shift
        // every later row's owner by one.
        let mut buffer_row_for_stored: Vec<(String, String)> =
            Vec::with_capacity(request.finals.len());

        let samples_per_context = (cadence_ms as usize) * 16_000 / 1000;
        // LUM-0192 cause 3 / review finding A-1: this used to seed
        // `next_context_end_ms = cadence_ms` and hand-roll its own loop, so a
        // re-derivation ran the 4 s grid used before commit 563cfc5d forever, independently
        // of what a live recording of the same meeting would now do.
        // `LocalContextClock` is the one schedule both callers share.
        let mut clock = LocalContextClock::new(cadence_ms);
        let mut audio_cursor = 0usize;
        let mut final_cursor = 0usize;

        while audio_cursor < pcm16.len() {
            // Once per audio-clock step, the way `batch_transcript_persist`
            // checks `should_abort_post_processing` once per item.
            if cancelled() {
                return Err(RederiveError::new("cancelled", "Stopped."));
            }
            let next_cursor = (audio_cursor + samples_per_context).min(pcm16.len());
            tap.push(&pcm16[audio_cursor..next_cursor]);
            let context_end_ms = (next_cursor as i64) * 1000 / 16_000;

            while request
                .finals
                .get(final_cursor)
                .is_some_and(|row| row.end_ms <= context_end_ms)
            {
                let stored = &request.finals[final_cursor];
                let (row, _) = buffer.push_final_segment(
                    stored.start_ms,
                    stored.end_ms,
                    stored.text.clone(),
                    stored.language.clone(),
                    stored.confidence,
                    // The capture's own turn membership standing in for the
                    // vendor label that no column stores. See the module docs.
                    stored.turn_key.as_deref(),
                );
                buffer_row_for_stored.push((stored.id.clone(), row.id));
                final_cursor += 1;
            }

            for due_end_ms in clock.due_through(context_end_ms) {
                if buffer.enqueue_local_context_at(due_end_ms) {
                    // Fast mode: wait for each context rather than pace at the
                    // meeting's real duration, which a per-meeting action
                    // obviously cannot do. A context that does not land inside
                    // the bound is dropped rather than failing the run — the
                    // outcome is then simply a smaller change, never a wrong one.
                    let _ = sender.drain(CONTEXT_DRAIN_TIMEOUT);
                }
            }
            audio_cursor = next_cursor;
        }

        // Finals whose end sits past the recording's last sample — a stop that
        // cut the audio short. They still belong to the meeting.
        while let Some(stored) = request.finals.get(final_cursor) {
            let (row, _) = buffer.push_final_segment(
                stored.start_ms,
                stored.end_ms,
                stored.text.clone(),
                stored.language.clone(),
                stored.confidence,
                stored.turn_key.as_deref(),
            );
            buffer_row_for_stored.push((stored.id.clone(), row.id));
            final_cursor += 1;
        }

        let _ = buffer.drain_embedding_pipeline(FINAL_DRAIN_TIMEOUT);
        if cancelled() {
            return Err(RederiveError::new("cancelled", "Stopped."));
        }
        // The same terminal sequence a meeting stop runs, so the replay's rows
        // are the rows the live path would have finished with.
        let _ = buffer.finalize_provider_correlated_fragments();
        let _ = buffer.finalize_adjacent_unattributed_fragments();

        // Who the engine decided each cluster is. Without carrying this out,
        // every cluster the replay recognised would be minted anonymously
        // downstream and render as "Speaker N" (LUM-0245).
        let identities: std::collections::HashMap<String, (Option<String>, Option<String>)> =
            buffer
                .snapshot_speakers()
                .into_iter()
                .map(|speaker| {
                    (
                        speaker.id,
                        (
                            speaker.name.filter(|n| !n.trim().is_empty()),
                            speaker.voice_profile_id.filter(|p| !p.trim().is_empty()),
                        ),
                    )
                })
                .collect();

        let snapshot = buffer.snapshot_segments();
        let by_buffer_id: std::collections::HashMap<&str, &crate::db::TranscriptSegmentRow> =
            snapshot.iter().map(|row| (row.id.as_str(), row)).collect();

        Ok(buffer_row_for_stored
            .into_iter()
            .filter_map(|(stored_id, buffer_id)| {
                let row = by_buffer_id.get(buffer_id.as_str())?;
                Some(ReplayedRow {
                    require_admitted_owner: false,
                    clear_automatic_owner: false,
                    rejected_profile_ids: Vec::new(),
                    refused_cluster_ids: Vec::new(),
                    segment_id: stored_id,
                    // Rows the buffer left without a turn key group only with
                    // themselves; using the row id keeps them separate rather
                    // than silently merging every keyless row into one turn.
                    turn_group: row
                        .turn_key
                        .clone()
                        .unwrap_or_else(|| format!("row:{buffer_id}")),
                    recognised_name: row
                        .speaker_id
                        .as_ref()
                        .and_then(|id| identities.get(id))
                        .and_then(|(name, _)| name.clone()),
                    recognised_profile_id: row
                        .speaker_id
                        .as_ref()
                        .and_then(|id| identities.get(id))
                        .and_then(|(_, profile)| profile.clone()),
                    cluster_id: row.speaker_id.clone(),
                })
            })
            .collect())
    }
}

/// Decrypt if needed, decode, downmix, resample to the 16 kHz mono the engine
/// listens at. The recording itself is only ever read.
///
/// Shared with [`super::row_replay`], which needs the identical bytes: two
/// replay sources decoding a recording differently would make their results
/// incomparable, and comparing them is the point.
pub(super) fn decode_recording(path: &std::path::Path) -> Result<Vec<i16>, RederiveError> {
    let unreadable = |detail: &str| {
        log::warn!("[rederive] {detail}");
        RederiveError::new(
            "audio_unreadable",
            "This session's recording could not be read — it may have been encrypted on a \
             different device. The transcript is unchanged.",
        )
    };

    let mut _scratch: Option<TempDecryptedWav> = None;
    let wav_path = if path.extension().is_some_and(|extension| extension == "enc") {
        let sequence = DECRYPT_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let scratch = std::env::temp_dir().join(format!(
            "lumen_rederive_{}_{sequence}.wav",
            std::process::id()
        ));
        // Arm the cleanup guard BEFORE the decrypt, so a failure part-way
        // through still removes the plaintext fragment it wrote.
        let guard = TempDecryptedWav(scratch.clone());
        crate::crypto::decrypt_file(path, &scratch)
            .map_err(|error| unreadable(&format!("decrypt failed: {error}")))?;
        _scratch = Some(guard);
        scratch
    } else {
        path.to_path_buf()
    };

    // Each copy is let go as soon as the next exists: a long recording is hundreds of megabytes
    // an hour at the capture rate, and the saved pass now takes long meetings (LUM-0328).
    let bytes =
        std::fs::read(&wav_path).map_err(|error| unreadable(&format!("read failed: {error}")))?;
    let Some((samples, rate, channels)) = crate::audio::wav_slice::read_wav_pcm16(&bytes) else {
        return Err(unreadable("WAV decode failed"));
    };
    drop(bytes);
    let resampled = {
        let mono = crate::audio::wav_slice::downmix_to_mono(&samples, channels);
        crate::audio::resample_to_16k(&mono, rate)
    };
    drop(samples);
    Ok(resampled
        .into_iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS;
    use crate::speaker_engine::embedding_worker::LocalContextClock;

    /// Review finding A-1 (LUM-0192 cause 3): `EngineReplay::replay` drives
    /// exactly this type, this constructor, and this method as its own audio
    /// arrives, incrementally, one chunk at a time. `due_through`'s
    /// accumulator does not care how finely its input grows -- calling it
    /// once here with the whole clip's length is equivalent to the replay
    /// loop's own repeated calls at each `cadence_ms`-sized chunk boundary --
    /// so this pins the exact schedule a re-derivation now produces: the
    /// same early-first-context schedule (commit `563cfc5d`) a live recording of
    /// the same meeting produces, not the old grid the hand-rolled loop used
    /// to hard-code independently.
    ///
    /// This is a unit test of the shared clock rather than an end-to-end run
    /// of `EngineReplay::replay` itself, matching this module's existing
    /// principle (see `SpeakerReplaySource`'s doc comment): the engine
    /// implementation is exercised without an ONNX model here, and covered
    /// with one separately by `speaker_engine::der_eval::captured_live_local_first_replay`.
    #[test]
    fn engine_replay_schedule_matches_the_shipping_early_first_context_clock() {
        // LUM-0192 cause 3's phase-shift fix: the seed lands at 2 s, and the
        // schedule then resumes the un-shifted 4 s grid exactly where it
        // always ran (4 s, 8 s, 12 s) rather than re-based from the seed
        // (which would read 6 s, 10 s).
        let mut clock = LocalContextClock::new(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
        assert_eq!(clock.due_through(12_000), vec![2_000, 4_000, 8_000, 12_000]);
    }

    /// The decrypt scratch file is removed on every exit path, so a cancelled or
    /// failed run never leaves plaintext meeting audio behind.
    #[test]
    fn the_decrypt_scratch_file_removes_itself() {
        let path = std::env::temp_dir().join("lumen-rederive-scratch-guard-test.wav");
        std::fs::write(&path, b"plaintext").unwrap();
        assert!(path.exists());
        {
            let _guard = TempDecryptedWav(path.clone());
        }
        assert!(!path.exists(), "the guard removed it on drop");
    }

    /// Garbage where a recording should be is reported, not decoded into
    /// silence that would look like an engine with nothing to say.
    #[test]
    fn a_recording_that_is_not_a_wav_is_reported_as_unreadable() {
        let path = std::env::temp_dir().join("lumen-rederive-not-a-wav-test.wav");
        std::fs::write(&path, b"this is not a RIFF header").unwrap();
        let error = decode_recording(&path).expect_err("must refuse");
        let _ = std::fs::remove_file(&path);
        assert_eq!(error.code, "audio_unreadable");
    }
}
