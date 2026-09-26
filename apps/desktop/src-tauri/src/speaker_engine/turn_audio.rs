//! Rolling PCM tap for per-turn speaker embeddings (LUM-0055).
//!
//! The STT ring feeds this tap the exact samples it hands to the vendor, at
//! drain time (`AudioRingBuffer::try_drain_chunk` / `drain_all`) — NOT every
//! mixer tick. That is what makes stream time here and the vendors' segment
//! timestamps share one clock: sample 0 == the first sample sent to the vendor,
//! and an explicit skip-to-live drop bypasses the drain
//! so they never reach the tap or desync it (LUM-0063). When a final transcript
//! segment arrives with `[start_ms, end_ms]`, the embedding worker slices that
//! window out of this buffer and embeds it.
//!
//! Bounded: keeps the most recent `window_secs` of audio (default 120 s —
//! finals always refer to the recent past). `extract_range_ms` returns
//! `None` when the requested window was already evicted or is still ahead
//! of the stream.

use std::collections::VecDeque;
use std::sync::Mutex;

/// Default rolling window kept for turn extraction.
pub const DEFAULT_WINDOW_SECS: u32 = 120;

struct TapState {
    buf: VecDeque<i16>,
    /// Absolute sample index of `buf[0]` since stream start.
    start_sample: u64,
    /// Total samples ever pushed (== absolute index one past the end).
    total: u64,
}

pub struct TurnAudioTap {
    sample_rate: u32,
    capacity: usize,
    state: Mutex<TapState>,
}

impl TurnAudioTap {
    pub fn new(sample_rate: u32, window_secs: u32) -> Self {
        let capacity = (sample_rate as usize) * (window_secs as usize);
        Self {
            sample_rate,
            capacity,
            state: Mutex::new(TapState {
                buf: VecDeque::with_capacity(capacity.min(sample_rate as usize * 8)),
                start_sample: 0,
                total: 0,
            }),
        }
    }

    /// Append one mixer tick. Called on the mixer thread — keep it O(chunk).
    pub fn push(&self, chunk: &[i16]) {
        if chunk.is_empty() {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.buf.extend(chunk.iter().copied());
        st.total += chunk.len() as u64;
        let over = st.buf.len().saturating_sub(self.capacity);
        if over > 0 {
            st.buf.drain(0..over);
            st.start_sample += over as u64;
        }
    }

    /// Samples for `[start_ms, end_ms]` (stream-relative), or `None` when the
    /// range is invalid, evicted, or not fully captured yet.
    pub fn extract_range_ms(&self, start_ms: i64, end_ms: i64) -> Option<Vec<i16>> {
        if start_ms < 0 || end_ms <= start_ms {
            return None;
        }
        let rate = self.sample_rate as u64;
        let start = (start_ms as u64).checked_mul(rate)? / 1000;
        let end = (end_ms as u64).checked_mul(rate)? / 1000;
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if start < st.start_sample || end > st.total {
            return None;
        }
        let a = (start - st.start_sample) as usize;
        let b = (end - st.start_sample) as usize;
        Some(st.buf.range(a..b).copied().collect())
    }

    /// Whatever part of `start_ms..end_ms` the tap still holds: a start that
    /// has already left the window moves up to the oldest retained sample, and
    /// an end past the newest sample is cut there. `None` only when nothing of
    /// the range remains.
    ///
    /// For callers that would rather judge a span from most of its audio than
    /// from none of it — a vendor's last final at Stop routinely ends a few ms
    /// past the audio actually streamed.
    pub fn extract_available_ms(&self, start_ms: i64, end_ms: i64) -> Option<Vec<i16>> {
        if end_ms <= start_ms || end_ms <= 0 {
            return None;
        }
        let rate = self.sample_rate as u64;
        let start = (start_ms.max(0) as u64).checked_mul(rate)? / 1000;
        let end = (end_ms as u64).checked_mul(rate)? / 1000;
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let start = start.max(st.start_sample);
        let end = end.min(st.total);
        if end <= start {
            return None;
        }
        let a = (start - st.start_sample) as usize;
        let b = (end - st.start_sample) as usize;
        Some(st.buf.range(a..b).copied().collect())
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Stream position in ms: total audio ever drained-and-sent to the vendor.
    /// Shares the vendors' segment clock (sample 0 == first sample sent), so
    /// `stream_end_ms() - final.end_ms` is the lag between what the tap has
    /// streamed and what the vendor has finalized — the live caption latency
    /// (LUM-0090) and, when it drifts upward and stays there, the relay-hop
    /// clock desync that starves the acoustic engine (LUM-0089 / LUM-0091).
    pub fn stream_end_ms(&self) -> i64 {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        ((st.total.saturating_mul(1000)) / self.sample_rate.max(1) as u64) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_exact_stream_ranges() {
        // 1 kHz rate for easy math: 1 sample per ms.
        let tap = TurnAudioTap::new(1000, 10);
        let chunk: Vec<i16> = (0..1000).map(|i| i as i16).collect();
        tap.push(&chunk);
        let got = tap.extract_range_ms(100, 110).expect("range");
        assert_eq!(got, (100..110).map(|i| i as i16).collect::<Vec<_>>());
        // Not captured yet.
        assert!(tap.extract_range_ms(900, 1100).is_none());
        // Degenerate ranges.
        assert!(tap.extract_range_ms(-5, 10).is_none());
        assert!(tap.extract_range_ms(50, 50).is_none());
    }

    #[test]
    fn stream_end_ms_tracks_total_drained() {
        // 1 kHz rate → 1 sample per ms, so stream_end_ms == samples pushed.
        let tap = TurnAudioTap::new(1000, 10);
        assert_eq!(tap.stream_end_ms(), 0);
        tap.push(&(0..250).map(|i| i as i16).collect::<Vec<_>>());
        assert_eq!(tap.stream_end_ms(), 250);
        // Eviction advances start_sample but NOT the stream position: the tap
        // clock must keep pace with the vendor stream even after the window
        // rolls, so a vendor-vs-tap lag stays meaningful across a long session.
        let tap = TurnAudioTap::new(1000, 2); // 2000-sample window
        tap.push(&(0..5000).map(|i| i as i16).collect::<Vec<_>>());
        assert_eq!(tap.stream_end_ms(), 5000);
    }

    #[test]
    fn available_extraction_keeps_what_the_tap_still_holds() {
        let tap = TurnAudioTap::new(1000, 2); // keeps 2000 samples
        tap.push(&(0..5000).map(|i| i as i16).collect::<Vec<_>>());
        // End past the newest sample: cut at the stream end.
        let tail = tap.extract_available_ms(4900, 5003).expect("tail");
        assert_eq!(tail, (4900..5000).map(|i| i as i16).collect::<Vec<_>>());
        // Start already evicted: begins at the oldest retained sample.
        let head = tap.extract_available_ms(2500, 3010).expect("head");
        assert_eq!(head.first(), Some(&3000i16));
        assert_eq!(head.len(), 10);
        // Nothing of the range remains, or nothing was asked for.
        assert!(tap.extract_available_ms(1000, 2000).is_none());
        assert!(tap.extract_available_ms(6000, 7000).is_none());
        assert!(tap.extract_available_ms(4000, 4000).is_none());
    }

    #[test]
    fn eviction_moves_the_window_forward() {
        let tap = TurnAudioTap::new(1000, 2); // keeps 2000 samples
        for k in 0..5 {
            let chunk: Vec<i16> = (0..1000).map(|i| (k * 1000 + i) as i16).collect();
            tap.push(&chunk);
        }
        // 5 s pushed, first 3 s evicted.
        assert!(tap.extract_range_ms(2500, 2600).is_none());
        let got = tap.extract_range_ms(3500, 3510).expect("recent range");
        assert_eq!(got[0], 3500i16);
        assert_eq!(got.len(), 10);
    }
}
