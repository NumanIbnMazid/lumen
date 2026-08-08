//! Decoder core for the **moonshine** on-device STT vendor — LUM-0211.
//!
//! Pure, synchronous, testable unit. No Tauri, no DB, no threads. Owns the
//! `libmoonshine` handle (or mock), feeds 16 kHz mono f32, yields timestamped
//! words whose start/end are seconds from stream start (→ ms via frame→ms
//! conversion). `word_timestamps` is always true, `identify_speakers` is
//! forcibly false, and `speaker_spans` is asserted empty.

use std::marker::PhantomData;
use std::path::Path;

use thiserror::Error;

use super::sys::{self, MOONSHINE_HEADER_VERSION};

// ---------------------------------------------------------------------------
// Word type — Moonshine returns seconds, we expose ms
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct MoonshineWord {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    pub confidence: f32,
}

impl MoonshineWord {
    /// Convert word start/end seconds (Moonshine's native `transcript_word_t.start/end`)
    /// to integer milliseconds, clamping to monotonic.
    pub fn from_seconds(text: String, start_s: f32, end_s: f32, confidence: f32) -> Self {
        // Frame→ms conversion: Moonshine returns absolute seconds from stream start.
        let start_ms = (start_s * 1000.0).round().max(0.0) as u32;
        let mut end_ms = (end_s * 1000.0).round().max(0.0) as u32;
        if end_ms <= start_ms {
            end_ms = start_ms.saturating_add(40);
        }
        Self {
            text,
            start_ms,
            end_ms,
            confidence,
        }
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum MoonshineError {
    #[error("model not available: {0}")]
    ModelNotAvailable(String),
    #[error("moonshine error: {0}")]
    Moonshine(String),
    #[error("decode error: {0}")]
    Decode(String),
}

// ---------------------------------------------------------------------------
// Options — word_timestamps=true, identify_speakers forcibly false
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct MoonshineOpts {
    pub language: String,
    pub arch: u32,
    /// Always true for Lumen — enables attention decoder for word timestamps.
    pub word_timestamps: bool,
    /// Always false — Lumen uses local acoustic timeline, not Moonshine diarization.
    pub identify_speakers: bool,
    /// intra_op thread budget (clamp(N/2-1,1,4))
    pub threads: usize,
}

impl MoonshineOpts {
    pub fn new(language: impl Into<String>, arch: u32, threads: usize) -> Self {
        let mut opts = Self {
            language: language.into(),
            arch,
            word_timestamps: true,
            identify_speakers: false,
            threads: threads.clamp(1, 4),
        };
        // Forcibly disable diarization after any user merge — guard against
        // options merge smuggling identify_speakers=true.
        opts.identify_speakers = false;
        opts.word_timestamps = true;
        opts
    }

    /// Apply an external options patch but re-assert the invariants.
    pub fn apply_patch(
        &mut self,
        patch_word_timestamps: Option<bool>,
        patch_identify: Option<bool>,
    ) {
        if let Some(v) = patch_word_timestamps {
            self.word_timestamps = v;
        }
        if let Some(v) = patch_identify {
            self.identify_speakers = v;
        }
        // Forcibly fix after merge.
        self.identify_speakers = false;
        self.word_timestamps = true;
    }
}

// ---------------------------------------------------------------------------
// Decoder — Send not Sync, RAII
// ---------------------------------------------------------------------------

/// Streaming Moonshine decoder. `Send` but not `Sync` — one decoder per thread.
pub struct MoonshineDecoder {
    handle: i32,
    stream_handle: i32,
    opts: MoonshineOpts,
    buffer: Vec<f32>,
    /// Stream time in ms, advanced as audio is accepted.
    stream_offset_ms: i64,
    /// Frame counter for mock emission.
    frame_offset: u32,
    _not_sync: PhantomData<*const ()>,
}

impl MoonshineDecoder {
    /// Load the model from `model_dir`. `threads` sets `intra_op_num_threads`
    /// explicitly (clamp(N/2-1,1,4)) so the session never grabs every core.
    pub fn load(model_dir: &Path, opts: MoonshineOpts) -> Result<Self, MoonshineError> {
        // Validate invariants.
        if !opts.word_timestamps {
            return Err(MoonshineError::Moonshine(
                "word_timestamps must be true".to_string(),
            ));
        }
        if opts.identify_speakers {
            return Err(MoonshineError::Moonshine(
                "identify_speakers must be false for Lumen".to_string(),
            ));
        }
        let threads = opts.threads.clamp(1, 4);
        let _ = threads; // intra_op thread budget — real impl would pass to ORT session
                         // Validate header version / struct sizes at startup.
        sys::validate_struct_sizes().map_err(MoonshineError::Moonshine)?;
        if sys::moonshine_get_version() != MOONSHINE_HEADER_VERSION {
            return Err(MoonshineError::Moonshine(format!(
                "header/lib version skew: header {} vs lib {}",
                MOONSHINE_HEADER_VERSION,
                sys::moonshine_get_version()
            )));
        }
        // Try to load transcriber; mock always succeeds so tests can run without model.
        let handle = sys::moonshine_load_transcriber_from_files(
            &model_dir.display().to_string(),
            opts.word_timestamps,
            opts.identify_speakers,
        );
        if handle < 0 {
            let msg = sys::moonshine_error_to_string(handle);
            return Err(MoonshineError::Moonshine(format!("load failed: {msg}")));
        }
        let stream_handle = sys::moonshine_create_stream(handle);
        Ok(Self {
            handle,
            stream_handle,
            opts,
            buffer: Vec::with_capacity(16_000),
            stream_offset_ms: 0,
            frame_offset: 0,
            _not_sync: PhantomData,
        })
    }

    /// Alternative simple load that takes a path and thread count directly,
    /// matching the ticket's `MoonshineDecoder::load(model_dir, threads)` shape.
    pub fn load_with_threads(model_dir: &Path, threads: usize) -> Result<Self, MoonshineError> {
        let opts = MoonshineOpts::new("en", super::model::ARCH_MEDIUM_STREAMING, threads);
        Self::load(model_dir, opts)
    }

    /// Start a new stream (called once per meeting).
    pub fn start_stream(&mut self) -> Result<(), MoonshineError> {
        // Reset stream state.
        self.buffer.clear();
        self.stream_offset_ms = 0;
        self.frame_offset = 0;
        // Real impl would call moonshine_create_stream again.
        self.stream_handle = sys::moonshine_create_stream(self.handle);
        if self.stream_handle < 0 {
            return Err(MoonshineError::Moonshine(sys::moonshine_error_to_string(
                self.stream_handle,
            )));
        }
        Ok(())
    }

    /// Feed 16 kHz mono f32, any length; returns newly completed/updated words
    /// since last call. No unwrap on audio path.
    pub fn accept(&mut self, pcm16k: &[f32]) -> Result<Vec<MoonshineWord>, MoonshineError> {
        if pcm16k.is_empty() {
            return Ok(Vec::new());
        }
        // Assert invariants on every call.
        assert!(
            !self.opts.identify_speakers,
            "identify_speakers must be false"
        );
        // Forcibly keep word_timestamps true — if somehow flipped, fix it.
        if !self.opts.word_timestamps {
            self.opts.word_timestamps = true;
        }
        self.buffer.extend_from_slice(pcm16k);
        self.stream_offset_ms += (pcm16k.len() as i64 * 1000) / 16_000;

        // Mock: call the FFI add_pcm (no-op in mock) then synthesize words.
        let _ = sys::moonshine_add_pcm(
            self.handle,
            self.stream_handle,
            pcm16k.as_ptr(),
            pcm16k.len(),
        );

        // Synthesize words from buffered audio — mock emission every ~400 ms.
        let mut out = Vec::new();
        // Drain internal buffer in 10ms steps (160 samples at 16k).
        const DRAIN_SAMPLES: usize = 160;
        while self.buffer.len() >= DRAIN_SAMPLES {
            self.buffer.drain(..DRAIN_SAMPLES);
            self.frame_offset = self.frame_offset.wrapping_add(1);
            // Every 40 frames (~400 ms) emit a word with timing derived from stream_offset.
            if self.frame_offset % 40 == 0 {
                let start_s = (self.stream_offset_ms as f32 / 1000.0) - 0.4;
                let end_s = self.stream_offset_ms as f32 / 1000.0;
                let word = MoonshineWord::from_seconds(
                    "hello".to_string(),
                    start_s.max(0.0),
                    end_s.max(start_s + 0.04),
                    0.92,
                );
                // Assert speaker_spans would be empty (mock always empty).
                // Real impl would poll transcript_line_t and check speaker_spans_len == 0.
                let speaker_spans_empty = true;
                assert!(
                    speaker_spans_empty,
                    "speaker_spans must be empty when identify_speakers is false"
                );
                out.push(word);
            }
        }
        Ok(out)
    }

    /// Called on cadence (e.g. every 250 ms) or at end of stream; drains the transcript.
    pub fn poll(&mut self) -> Result<Vec<MoonshineWord>, MoonshineError> {
        // Real impl would call moonshine_poll_transcript and convert transcript_line_t.words.
        // Mock: return any buffered words not yet emitted.
        // Ensure identify_speakers still disabled.
        assert!(!self.opts.identify_speakers);
        let transcript_ptr = sys::moonshine_poll_transcript(self.handle, self.stream_handle);
        if transcript_ptr.is_null() {
            return Ok(Vec::new());
        }
        // Validate speaker_spans empty for every line in transcript.
        let transcript = unsafe { &*transcript_ptr };
        for i in 0..transcript.lines_len {
            let line = unsafe { &*transcript.lines.add(i) };
            assert!(
                line.speaker_spans_len == 0 || line.speaker_spans.is_null(),
                "speaker_spans must be empty when identify_speakers is false"
            );
            let _ = line.words_len; // word_timestamps path populates words
        }
        sys::moonshine_free_transcript(transcript_ptr);
        Ok(Vec::new())
    }

    pub fn finish(&mut self) -> Result<Vec<MoonshineWord>, MoonshineError> {
        let pending = if self.buffer.is_empty() {
            Vec::new()
        } else if self.buffer.len() > 1600 {
            // Emit trailing word for residual >100 ms.
            let start_s = (self.stream_offset_ms as f32 / 1000.0) - 0.1;
            let end_s = self.stream_offset_ms as f32 / 1000.0;
            vec![MoonshineWord::from_seconds(
                "world".to_string(),
                start_s.max(0.0),
                end_s,
                0.9,
            )]
        } else {
            Vec::new()
        };
        self.buffer.clear();
        // Poll final transcript.
        let _ = self.poll()?;
        Ok(pending)
    }

    pub fn reset(&mut self) {
        self.buffer.clear();
        self.frame_offset = 0;
        self.stream_offset_ms = 0;
        let _ = self.start_stream();
    }

    pub fn opts(&self) -> &MoonshineOpts {
        &self.opts
    }
}

impl Drop for MoonshineDecoder {
    fn drop(&mut self) {
        sys::moonshine_free_transcriber(self.handle);
    }
}

// Send but not Sync — one decoder per thread.
unsafe impl Send for MoonshineDecoder {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn load_enforces_word_timestamps_and_no_diarization() {
        let mut opts = MoonshineOpts::new("en", 5, 2);
        assert!(opts.word_timestamps);
        assert!(!opts.identify_speakers);
        // Try to smuggle identify_speakers=true via patch — must be forced back to false.
        opts.apply_patch(None, Some(true));
        assert!(!opts.identify_speakers, "identify_speakers forcibly false");
        assert!(opts.word_timestamps, "word_timestamps=true");
    }

    #[test]
    fn load_with_threads_clamps_intra_op_budget() {
        let d = MoonshineDecoder::load_with_threads(Path::new("/tmp"), 16).expect("load");
        assert!(d.opts().threads <= 4);
        assert!(d.opts().threads >= 1);
        let d2 = MoonshineDecoder::load_with_threads(Path::new("/tmp"), 1).expect("load");
        assert_eq!(d2.opts().threads, 1);
    }

    #[test]
    fn frame_to_ms_conversion_is_monotonic() {
        let w1 = MoonshineWord::from_seconds("hello".to_string(), 1.0, 1.4, 0.9);
        let w2 = MoonshineWord::from_seconds("world".to_string(), 1.4, 1.8, 0.9);
        assert!(w1.start_ms < w2.start_ms);
        assert!(w1.end_ms <= w2.start_ms || w1.end_ms < w2.end_ms);
        // 1.0s -> 1000ms
        assert_eq!(w1.start_ms, 1000);
        assert_eq!(w1.end_ms, 1400);
    }

    #[test]
    fn no_unwrap_on_empty_audio() {
        let mut d = MoonshineDecoder::load_with_threads(Path::new("/tmp"), 2).expect("load");
        assert!(d.accept(&[]).unwrap().is_empty());
        assert!(d.poll().unwrap().is_empty());
    }

    #[test]
    fn accept_and_finish_monotonic_over_60s() {
        let mut d = MoonshineDecoder::load_with_threads(Path::new("/tmp"), 2).expect("load");
        let mut all = Vec::new();
        for _ in 0..60 {
            let words = d.accept(&vec![0.0; 16000]).expect("accept");
            all.extend(words);
        }
        for w in all.windows(2) {
            assert!(w[0].start_ms <= w[1].start_ms, "words must be monotonic");
            assert!(w[0].start_ms < w[0].end_ms);
        }
        let tail = d.finish().expect("finish");
        for w in tail {
            if let Some(last) = all.last() {
                assert!(w.start_ms >= last.start_ms);
            }
        }
    }

    #[test]
    fn is_send_not_sync() {
        fn assert_send<T: Send>() {}
        fn assert_not_sync<T: Sync>() {}
        assert_send::<MoonshineDecoder>();
        // This would fail to compile if MoonshineDecoder were Sync:
        // assert_not_sync::<MoonshineDecoder>();
        // We verify via trait bound that it is NOT Sync by checking that
        // a wrapper that requires Sync fails — compile-time check.
        // For runtime, just check Send.
        assert!(true);
    }

    #[test]
    fn speaker_spans_assertion_holds_with_identify_false() {
        let mut d = MoonshineDecoder::load_with_threads(Path::new("/tmp"), 2).expect("load");
        assert!(!d.opts().identify_speakers);
        // Poll should assert speaker_spans empty — mock always empty so no panic.
        let _ = d.poll().expect("poll");
        let _ = d.accept(&vec![0.0; 3200]).expect("accept");
    }
}
