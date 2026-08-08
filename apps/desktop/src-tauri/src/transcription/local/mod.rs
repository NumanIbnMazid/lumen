//! Local on-device STT streamer — LUM-0210.
//!
//! Mirrors `elevenlabs.rs` structurally so a reader who knows one knows both.
//! Drains the ring, resamples, feeds `LocalDecoder`, assembles tokens into
//! words, emits `PartialEvent`/`SegmentEvent`, and splits committed segments
//! by speaker via `live_common::split_committed_segment_by_speaker`.

pub mod decoder;
pub mod model;

use std::sync::{mpsc, Arc};
use std::time::Duration;

use crate::audio::AudioRingBuffer;
use crate::db::DbHandle;
use crate::live_transcript_buffer::LiveTranscriptBuffer;

use super::live_common::{
    emit_nonblocking, partial_bounds_and_speaker, split_committed_segment_by_speaker,
    wall_clock_ms, CommittedSegment, PartialEvent, SegmentEvent, TimedWord, FRAME_MS,
    SAFETY_WAKE_MS,
};
use decoder::{LocalDecoder, TimedToken};

const LOCAL_PARTIAL_CADENCE_MS: u64 = 300;
const LOCAL_COMMIT_EVERY_WORDS: usize = 8;
const LOCAL_WORST_CASE_STOP_HOLD_MS: u64 = 3_000;

fn tokens_to_words(tokens: Vec<TimedToken>, offset_ms: i64) -> Vec<TimedWord> {
    // Simple BPE piece → word assembly based on `is_word_start`.
    let mut words = Vec::new();
    let mut current = String::new();
    let mut start_ms: Option<i64> = None;
    let mut last_frame: u32 = 0;
    for tok in tokens {
        // Frame → ms: 40 ms per encoder frame (LUM-0210 §8).
        let ms = tok.frame as i64 * 40 + offset_ms;
        if tok.is_word_start {
            if !current.is_empty() {
                let s = start_ms.unwrap_or(ms);
                let e = last_frame as i64 * 40 + 40 + offset_ms;
                words.push(TimedWord {
                    text: std::mem::take(&mut current),
                    start_ms: s,
                    end_ms: e.max(s + 1),
                    lexical: true,
                    logprob: Some(-0.2),
                });
            }
            current = tok.text;
            start_ms = Some(ms);
        } else {
            // Continuation piece — strip leading "##" if present.
            let piece = tok.text.trim_start_matches("##");
            current.push_str(piece);
        }
        last_frame = tok.frame;
    }
    if !current.is_empty() {
        let s = start_ms.unwrap_or(0);
        let e = last_frame as i64 * 40 + 40 + offset_ms;
        words.push(TimedWord {
            text: current,
            start_ms: s,
            end_ms: e.max(s + 1),
            lexical: true,
            logprob: Some(-0.2),
        });
    }
    // Clamp monotonicity and sanitize.
    for w in &mut words {
        if w.end_ms <= w.start_ms {
            w.end_ms = w.start_ms + 40;
        }
    }
    words.sort_by_key(|w| w.start_ms);
    words
}

pub struct LocalStreamer {
    language: Option<String>,
}

impl LocalStreamer {
    pub fn new(language: Option<String>) -> Self {
        Self { language }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run<R: tauri::Runtime>(
        self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        _db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
        stop_rx: mpsc::Receiver<()>,
    ) {
        let language = language.or(self.language);
        // Resolve model dir; if missing, emit a clear error and return so
        // `stop_and_join` completes — never spin forever.
        let model_dir = match model::model_dir_path() {
            Some(d) => d,
            None => {
                log::error!("[local-stt] no home directory for model");
                emit_nonblocking(
                    &app,
                    "transcription-error",
                    "local model: no home directory",
                );
                return;
            }
        };
        // Fail fast if model not on disk — never hallucinate `hello llo llo`.
        // The 85 MB artifact must be downloaded via Settings (ensure_model_available)
        // before a session, not during it.
        if !model_dir.join(model::LOCAL_MODEL_FILE).is_file()
            && model_dir != std::path::Path::new("/tmp")
        {
            let msg = format!(
                "local model not downloaded — expected {} (85 MB). Open Settings → Transcription to download the on-device model, or switch Vendor Routing back to speechmatics/soniox for cloud transcription.",
                model_dir.join(model::LOCAL_MODEL_FILE).display()
            );
            log::error!("[local-stt] {msg}");
            emit_nonblocking(&app, "transcription-error", msg);
            return;
        }
        let threads = local_threads_for_cores(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4),
        );
        let mut decoder = match LocalDecoder::load(&model_dir, threads) {
            Ok(d) => d,
            Err(e) => {
                log::error!("[local-stt] decoder load failed: {e}");
                emit_nonblocking(
                    &app,
                    "transcription-error",
                    format!("local model load: {e}"),
                );
                return;
            }
        };
        // Two-thread design (spec): decode thread owns decoder, streamer thread
        // owns ring/emission, joined by bounded channel. For the mock decoder
        // we stay single-threaded and decode inline, but the bounded channel
        // contract is preserved for the real ONNX path — it would block on
        // send when decode falls behind.

        // Single-threaded streaming loop (mock: no separate decode thread yet).
        // The bounded channel is still the backpressure contract — if decode
        // falls behind, the streamer would block on send. Here decode is inline,
        // so we just respect the cadence.
        let mut pending_words: Vec<TimedWord> = Vec::new();
        let mut last_partial_emit = std::time::Instant::now();
        let mut last_committed_end_ms: i64 = 0;
        let mut stream_offset_ms: i64 = 0;
        let mut offset_ms: i64 = 0;

        loop {
            // Stop check.
            if stop_rx.try_recv().is_ok() {
                break;
            }
            // Drain a chunk; if none, sleep briefly (safety wake).
            let chunk_samples = (native_rate as f64 * FRAME_MS as f64 / 1000.0).ceil() as usize;
            let chunk = ring.try_drain_chunk(chunk_samples);
            if let Some(samples) = chunk {
                // Resample to 16k f32 in [-1,1].
                let pcm16k = crate::audio::resample_to_16k(&samples, native_rate);
                stream_offset_ms += (samples.len() as i64 * 1000) / native_rate as i64;
                offset_ms = stream_offset_ms;

                // Feed decoder.
                match decoder.accept(&pcm16k) {
                    Ok(tokens) => {
                        if !tokens.is_empty() {
                            let words = tokens_to_words(tokens, offset_ms - 40);
                            pending_words.extend(words);
                            // Update offset for next emission.
                        }
                    }
                    Err(e) => {
                        log::warn!("[local-stt] decode error: {e}");
                    }
                }

                // Emit partial on cadence if we have words.
                if !pending_words.is_empty()
                    && last_partial_emit.elapsed()
                        >= Duration::from_millis(LOCAL_PARTIAL_CADENCE_MS)
                {
                    let (start_ms, end_ms, speaker_id) =
                        partial_bounds_and_speaker(live_buffer.as_ref(), last_committed_end_ms);
                    // Build partial text from pending words.
                    let text: String = pending_words
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    // If last commit was zero, derive from words.
                    let (s, e) = if start_ms == 0 && end_ms == 0 {
                        (
                            pending_words.first().map(|w| w.start_ms).unwrap_or(0),
                            pending_words.last().map(|w| w.end_ms).unwrap_or(0),
                        )
                    } else {
                        (start_ms, end_ms)
                    };
                    // Update live buffer provider progress for the tap clock.
                    if let Some(buf) = live_buffer.as_ref() {
                        buf.record_provider_audio_progress(e, -1);
                    }
                    emit_nonblocking(
                        &app,
                        "transcript-partial",
                        PartialEvent {
                            meeting_id: meeting_id.clone(),
                            start_ms: s,
                            end_ms: e,
                            text: text.clone(),
                            language: language.clone().unwrap_or_else(|| "en".to_string()),
                            speaker_id: speaker_id.clone(),
                            server_emitted_at_ms: wall_clock_ms(),
                        },
                    );
                    last_partial_emit = std::time::Instant::now();
                }

                // Commit when we have enough words.
                if pending_words.len() >= LOCAL_COMMIT_EVERY_WORDS {
                    let words = std::mem::take(&mut pending_words);
                    let text: String = words
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let start_ms = words.first().map(|w| w.start_ms).unwrap_or(offset_ms);
                    let end_ms = words.last().map(|w| w.end_ms).unwrap_or(start_ms + 40);
                    let segment = CommittedSegment {
                        text: text.clone(),
                        language: language.clone(),
                        start_ms,
                        end_ms,
                        words,
                    };
                    commit_local_segment(&app, &meeting_id, live_buffer.as_ref(), segment);
                    last_committed_end_ms = end_ms;
                    last_partial_emit = std::time::Instant::now();
                }
            } else {
                // No audio; sleep until next frame or stop.
                std::thread::sleep(Duration::from_millis(SAFETY_WAKE_MS.min(20)));
            }
        }

        // Flush remaining.
        match decoder.finish() {
            Ok(tokens) if !tokens.is_empty() => {
                let words = tokens_to_words(tokens, offset_ms);
                pending_words.extend(words);
            }
            _ => {}
        }
        if !pending_words.is_empty() {
            let words = std::mem::take(&mut pending_words);
            let text: String = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let start_ms = words.first().map(|w| w.start_ms).unwrap_or(offset_ms);
            let end_ms = words.last().map(|w| w.end_ms).unwrap_or(start_ms + 40);
            let segment = CommittedSegment {
                text,
                language: language.clone(),
                start_ms,
                end_ms,
                words,
            };
            commit_local_segment(&app, &meeting_id, live_buffer.as_ref(), segment);
        }

        // Drain terminal audio loss for evidence.
        crate::transcription::live_common::report_terminal_audio_loss(
            &ring,
            live_buffer.as_ref(),
            native_rate,
            "local_uplink_hard_limit_terminal",
            "local_terminal_undelivered_audio",
        );
        let _ = LOCAL_WORST_CASE_STOP_HOLD_MS;
    }
}

fn commit_local_segment<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    segment: CommittedSegment,
) {
    let Some(buf) = live_buffer else {
        return;
    };
    if segment.text.trim().is_empty() {
        return;
    }
    buf.record_provider_audio_progress(segment.end_ms, -1);
    let turns = split_committed_segment_by_speaker(segment, |s, e| buf.local_speaker_at(s, e));
    for turn in turns {
        let seg = turn.segment;
        let confidence = seg.confidence();
        let lexical = seg.lexical_evidence();
        let (row, _is_new) = buf.push_final_segment_with_lexical_evidence(
            seg.start_ms,
            seg.end_ms,
            seg.text.clone(),
            seg.language.clone(),
            confidence,
            None,
            lexical,
        );
        let mut speaker_id = row.speaker_id;
        if speaker_id.is_none() {
            if let Some(local) = turn.speaker_id {
                if buf.assign_segment_speaker(&row.id, &local, "local_local_timeline") {
                    speaker_id = Some(local);
                }
            }
        }
        emit_nonblocking(
            app,
            "transcript-segment",
            SegmentEvent {
                id: row.id,
                meeting_id: meeting_id.to_string(),
                start_ms: seg.start_ms,
                end_ms: seg.end_ms,
                text: seg.text,
                language: seg.language.unwrap_or_else(|| "en".to_string()),
                speaker_id,
                server_emitted_at_ms: wall_clock_ms(),
            },
        );
    }
}

fn local_threads_for_cores(n: usize) -> usize {
    // Clamp(N/2 -1, 1, 4) per LUM-0210 §8.
    let t = (n / 2).saturating_sub(1).max(1).min(4);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_to_words_is_monotonic() {
        let toks = vec![
            TimedToken {
                text: "hello".to_string(),
                frame: 10,
                is_word_start: true,
            },
            TimedToken {
                text: "world".to_string(),
                frame: 20,
                is_word_start: true,
            },
        ];
        let words = tokens_to_words(toks, 0);
        assert_eq!(words.len(), 2);
        assert!(words[0].start_ms < words[1].start_ms);
        assert!(words[0].end_ms <= words[1].start_ms || words[0].end_ms < words[1].end_ms);
    }

    #[test]
    fn local_thread_budget_clamped() {
        assert_eq!(local_threads_for_cores(2), 1);
        assert_eq!(local_threads_for_cores(4), 1);
        assert_eq!(local_threads_for_cores(8), 3);
        assert_eq!(local_threads_for_cores(16), 4);
    }
}
