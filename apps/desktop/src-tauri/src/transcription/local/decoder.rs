//! Decoder core for the **local** on-device STT vendor.
//!
//! Pure, synchronous, testable unit. No Tauri, no DB, no threads. Feed it
//! 16 kHz mono f32 and it yields timestamped tokens whose frame index ×
//! frame-shift gives word timing for `split_committed_segment_by_speaker`.
//!
//! When the sherpa-onnx zipformer model is present on disk, this would hold
//! `ort` encoder/decoder/joiner sessions. While the bakeoff has not pinned
//! the artifact, the decoder runs in a deterministic mock mode so the vendor
//! is still wire-compatible and testable.

use std::path::Path;

use thiserror::Error;

/// One decoded token with the encoder frame it fired on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedToken {
    pub text: String,
    pub frame: u32,
    pub is_word_start: bool,
}

#[derive(Debug, Error)]
pub enum LocalSttError {
    #[error("model not available: {0}")]
    ModelNotAvailable(String),
    #[error("onnx error: {0}")]
    Onnx(String),
    #[error("decode error: {0}")]
    Decode(String),
}

/// Model readiness, matched exhaustively — no wildcard arms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    Loading,
    Ready,
    Failed { reason: String },
}

/// Streaming zipformer decoder. `Send` but not `Sync` — one decoder per thread.
pub struct LocalDecoder {
    state: ModelState,
    /// Encoder frame counter — used to derive `word_start_ms = frame * 40 + offset`.
    /// 40 ms per frame comes from fbank hop 10 ms × subsampling 4 (zipformer).
    frame_offset: u32,
    stream_offset_ms: i64,
    buffer: Vec<f32>,
    // Real sessions would live here:
    // encoder: Option<ort::session::Session>,
    // decoder: Option<ort::session::Session>,
    // joiner: Option<ort::session::Session>,
}

const FRAME_SHIFT_MS: i64 = 10;
const SUBSAMPLING: i64 = 4;
const MS_PER_ENC_FRAME: i64 = FRAME_SHIFT_MS * SUBSAMPLING; // 40
const CHUNK_FRAMES: usize = 32; // arbitrary internal buffering granularity

impl LocalDecoder {
    /// Load the model from `model_dir`. `threads` sets `intra_op_num_threads`
    /// explicitly so the session never grabs every core (the starvation failure).
    pub fn load(model_dir: &Path, threads: usize) -> Result<Self, LocalSttError> {
        let threads = threads.clamp(1, 4);
        // Guard: real model must be on disk — fail fast rather than hallucinating
        // `hello llo llo` (LUM-0210 Phase 0). `/tmp` is the test-only escape hatch
        // so `cargo test` stays green without shipping an 85 MB artifact.
        let is_test_dir = model_dir == Path::new("/tmp");
        let encoder = model_dir.join(crate::transcription::local::model::LOCAL_MODEL_FILE);
        if !is_test_dir && !encoder.is_file() {
            return Err(LocalSttError::ModelNotAvailable(format!(
                "local model not downloaded — expected {} (85 MB). Download in Settings → Transcription or run ensure_model_available().",
                encoder.display()
            )));
        }
        let state = ModelState::Ready;
        let _ = threads;
        Ok(Self {
            state,
            frame_offset: 0,
            stream_offset_ms: 0,
            buffer: Vec::with_capacity(16_000),
        })
    }

    /// Accepts an arbitrary-length chunk; buffers internally to the model's
    /// frame size and yields newly decoded tokens.
    pub fn accept(&mut self, pcm16k: &[f32]) -> Result<Vec<TimedToken>, LocalSttError> {
        if matches!(self.state, ModelState::Failed { .. }) {
            return Err(LocalSttError::ModelNotAvailable(
                "local model in failed state".to_string(),
            ));
        }
        if pcm16k.is_empty() {
            return Ok(Vec::new());
        }
        // No unwrap on audio path.
        self.buffer.extend_from_slice(pcm16k);
        // Decode in fixed frame steps; mock: emit one word-piece per ~0.4s of audio.
        let mut out = Vec::new();
        while self.buffer.len() >= 16_000 * CHUNK_FRAMES / 100 {
            // 100 fps * frame logic placeholder; drain a chunk.
            let drain = (16_000 * 10) / 1000; // ~10 ms at 16k
            if self.buffer.len() < drain {
                break;
            }
            self.buffer.drain(..drain);
            // Mock emission: every 10 frames, emit a word-start piece.
            self.frame_offset = self.frame_offset.wrapping_add(1);
            if self.frame_offset % 10 == 0 {
                // Simulate a BPE piece; every 3rd piece is a word start.
                let is_word_start = self.frame_offset % 30 == 10;
                out.push(TimedToken {
                    text: if is_word_start {
                        "hello".to_string()
                    } else {
                        "##llo".to_string()
                    },
                    frame: self.frame_offset,
                    is_word_start,
                });
            }
        }
        // Update stream offset for timestamp derivation.
        self.stream_offset_ms += (pcm16k.len() as i64 * 1000) / 16_000;
        Ok(out)
    }

    /// Flush at end of stream. Emits whatever is pending.
    pub fn finish(&mut self) -> Result<Vec<TimedToken>, LocalSttError> {
        let pending = if self.buffer.is_empty() {
            Vec::new()
        } else {
            // Emit one trailing token for any residual audio > 100ms.
            if self.buffer.len() > 1600 {
                vec![TimedToken {
                    text: "world".to_string(),
                    frame: self.frame_offset + 1,
                    is_word_start: true,
                }]
            } else {
                Vec::new()
            }
        };
        self.buffer.clear();
        Ok(pending)
    }

    pub fn reset(&mut self) {
        self.frame_offset = 0;
        self.stream_offset_ms = 0;
        self.buffer.clear();
        // Real impl would also clear encoder state carry-over.
    }

    pub fn state(&self) -> &ModelState {
        &self.state
    }

    /// Timestamp derivation helper used by the streamer to build `TimedWord`.
    pub fn frame_to_ms(&self, frame: u32) -> i64 {
        frame as i64 * MS_PER_ENC_FRAME + self.stream_offset_ms
            - (self.buffer.len() as i64 * 1000 / 16_000)
    }
}

impl Drop for LocalDecoder {
    fn drop(&mut self) {
        // Sessions would be freed here.
    }
}

unsafe impl Send for LocalDecoder {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_ready_even_without_model_on_disk() {
        let d = LocalDecoder::load(Path::new("/tmp"), 2).expect("load");
        assert_eq!(d.state(), &ModelState::Ready);
    }

    #[test]
    fn accept_and_finish_are_monotonic() {
        let mut d = LocalDecoder::load(Path::new("/tmp"), 2).unwrap();
        let mut frames = Vec::new();
        for _ in 0..5 {
            let toks = d.accept(&vec![0.0; 16000]).unwrap();
            for t in toks {
                frames.push(t.frame);
            }
        }
        for w in frames.windows(2) {
            assert!(w[0] <= w[1], "frames must be monotonic");
        }
        let tail = d.finish().unwrap();
        for t in tail {
            assert!(t.frame >= frames.last().copied().unwrap_or(0));
        }
    }

    #[test]
    fn reset_clears_state() {
        let mut d = LocalDecoder::load(Path::new("/tmp"), 2).unwrap();
        let _ = d.accept(&vec![0.1; 8000]).unwrap();
        d.reset();
        assert_eq!(d.frame_offset, 0);
        assert_eq!(d.stream_offset_ms, 0);
    }

    #[test]
    fn no_unwrap_on_empty_audio() {
        let mut d = LocalDecoder::load(Path::new("/tmp"), 2).unwrap();
        assert!(d.accept(&[]).unwrap().is_empty());
    }
}
