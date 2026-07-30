use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

use tokio::sync::Notify;

use crate::speaker_engine::turn_audio::TurnAudioTap;

/// Lock-based ring buffer that accumulates i16 mono PCM samples from the mic
/// thread and exposes chunk-drain for the transcription background thread.
pub struct AudioRingBuffer {
    /// `VecDeque`, not `Vec` (LUM-0165). `Vec::drain(..n)` memmoves the entire
    /// remaining tail when the drain guard drops, so every front-drain cost
    /// O(ring length) rather than O(chunk) and a full drain was O(n²). Measured
    /// on this type: a 900 s ring took 1873.8 ms to drain fully and 5.26 ms per
    /// 10-frame wake. `VecDeque` front-drain only advances the head.
    ///
    /// This is a hot-path cleanup, not the cause of the uplink stall — see the
    /// note on `try_drain_chunk`.
    samples: Mutex<VecDeque<i16>>,
    /// Absolute producer-side bound. A sender can be stuck inside a socket
    /// await and therefore cannot be the only component enforcing the live
    /// uplink ceiling. Zero means "not configured yet"; every transcription
    /// backend configures this before its worker starts.
    hard_limit_samples: AtomicUsize,
    /// Samples discarded by producer-side enforcement since the sender last
    /// reported them to the durable live-session degradation record.
    hard_limit_dropped_samples: AtomicUsize,
    /// Fires once per `push`. The Speechmatics send loop awaits this instead
    /// of a fixed 20 ms ticker so it fires within microseconds of the mixer
    /// producing a new chunk — eliminating the avg ~10 ms / worst ~20 ms
    /// alignment lag the prior tick-vs-tick design carried. Multiple
    /// `notify_one` calls coalesce into one wake; the consumer drains
    /// everything available in that wake.
    notify: Notify,
    /// Optional rolling PCM tap for per-turn speaker embeddings (LUM-0055).
    /// Fed the SAME samples the STT streamer consumes, at drain time — NOT
    /// every produced tick — so the tap's clock matches the vendor segment
    /// clock exactly. An explicitly enabled `skip_to_live` drops samples that
    /// are never drained and so never reach the tap, keeping the two clocks
    /// aligned across intentional backlog recovery (LUM-0063).
    turn_tap: Mutex<Option<Arc<TurnAudioTap>>>,
}

impl AudioRingBuffer {
    pub fn new() -> Self {
        Self {
            samples: Mutex::new(VecDeque::new()),
            hard_limit_samples: AtomicUsize::new(0),
            hard_limit_dropped_samples: AtomicUsize::new(0),
            notify: Notify::new(),
            turn_tap: Mutex::new(None),
        }
    }

    /// Attach the per-turn embedding tap. The tap now mirrors exactly what is
    /// sent to the vendor (fed on drain), so vendor `[start_ms, end_ms]` and
    /// `TurnAudioTap::extract_range_ms` share one clock.
    pub fn set_turn_tap(&self, tap: Arc<TurnAudioTap>) {
        *self.turn_tap.lock().unwrap() = Some(tap);
    }

    fn feed_tap(&self, chunk: &[i16]) {
        if let Some(tap) = self.turn_tap.lock().unwrap().as_ref() {
            tap.push(chunk);
        }
    }

    pub fn push(&self, samples: &[i16]) {
        let mut buffer = self.samples.lock().unwrap();
        buffer.extend(samples.iter().copied());
        let hard_limit = self.hard_limit_samples.load(Ordering::Relaxed);
        if hard_limit > 0 && buffer.len() > hard_limit {
            let dropped = buffer.len() - hard_limit;
            buffer.drain(..dropped);
            self.hard_limit_dropped_samples
                .fetch_add(dropped, Ordering::Relaxed);
        }
        drop(buffer);
        // Wake the send loop. Safe to call from any thread (including the
        // mixer worker, which is a plain OS thread) — `Notify` is cross-thread.
        self.notify.notify_one();
    }

    /// Configure the absolute number of samples the producer may retain.
    ///
    /// This is deliberately enforced in `push`, not merely observed by a
    /// vendor sender: a stalled WebSocket future cannot prevent the producer
    /// from preserving the ceiling. Existing pre-handshake audio is trimmed
    /// immediately and reported through `take_hard_limit_dropped_samples`.
    pub fn set_hard_limit_samples(&self, hard_limit_samples: usize) {
        let hard_limit_samples = hard_limit_samples.max(1);
        self.hard_limit_samples
            .store(hard_limit_samples, Ordering::Relaxed);
        let mut buffer = self.samples.lock().unwrap();
        if buffer.len() > hard_limit_samples {
            let dropped = buffer.len() - hard_limit_samples;
            buffer.drain(..dropped);
            self.hard_limit_dropped_samples
                .fetch_add(dropped, Ordering::Relaxed);
        }
    }

    /// Return and reset producer-side loss so the active adapter can persist a
    /// typed degradation signal exactly once.
    pub fn take_hard_limit_dropped_samples(&self) -> usize {
        self.hard_limit_dropped_samples.swap(0, Ordering::Relaxed)
    }

    /// Async wait until the next `push` lands. Permits collapse — if many
    /// pushes occurred since the last `notified().await`, this returns once
    /// and the caller drains whatever the ring now holds.
    pub async fn wait_for_push(&self) {
        self.notify.notified().await;
    }

    /// Drain exactly `chunk_samples` samples if enough have accumulated.
    /// The drained chunk is mirrored to the embedding tap (this is the audio
    /// actually sent to the vendor, so the tap and vendor clocks agree).
    ///
    /// O(`chunk_samples`), not O(ring length) — LUM-0165. Be careful what that
    /// ticket is claimed to buy: its large memmove estimate assumes a backlog
    /// from before the ring bound landed. With
    /// the shipped cap (4 s) and ceiling (10 s) that depth is unreachable, and
    /// at the ceiling the old `Vec` form cost 0.53 ms per 10-frame wake against
    /// a 1 s wake budget — 0.05%. It was never a plausible contributor to the
    /// ~1/5-realtime uplink stall, whose reproduced sufficient cause is
    /// head-of-line blocking on the shared current-thread runtime. What this
    /// does buy is the quadratic full-drain: a 900 s ring went 1873.8 ms →
    /// 105.3 ms (17.8x), and per-wake cost stopped growing with depth
    /// (0.53/0.87/5.26 ms → 0.31/0.16/0.12 ms at 10/100/900 s). That is what
    /// made deep-ring replay arms infeasible to run — see the preload note in
    /// the soniox head-of-line harness, which had to cut a 300 s preload to
    /// 30 s because of this exact drain.
    pub fn try_drain_chunk(&self, chunk_samples: usize) -> Option<Vec<i16>> {
        let chunk = {
            let mut buf = self.samples.lock().unwrap();
            if buf.len() >= chunk_samples {
                Some(buf.drain(..chunk_samples).collect::<Vec<i16>>())
            } else {
                None
            }
        };
        if let Some(chunk) = &chunk {
            self.feed_tap(chunk);
        }
        chunk
    }

    /// Drain all remaining samples (called on recording stop).
    pub fn drain_all(&self) -> Vec<i16> {
        let chunk: Vec<i16> = Vec::from(std::mem::take(&mut *self.samples.lock().unwrap()));
        self.feed_tap(&chunk);
        chunk
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.samples.lock().unwrap().len()
    }

    pub fn clear(&self) {
        self.samples.lock().unwrap().clear();
    }

    /// Jump to near-live audio: retain only the trailing `keep_samples`.
    pub fn skip_to_live(&self, keep_samples: usize) -> usize {
        let mut buf = self.samples.lock().unwrap();
        if buf.len() <= keep_samples {
            return 0;
        }
        let dropped = buf.len() - keep_samples;
        buf.drain(..dropped);
        dropped
    }
}

#[cfg(test)]
mod tests {
    use super::AudioRingBuffer;

    /// Address of the ring's last sample. Used to prove a front-drain did not
    /// relocate the tail, which is the whole O(chunk)-vs-O(ring) question.
    fn tail_addr(ring: &AudioRingBuffer) -> usize {
        let buf = ring.samples.lock().unwrap();
        let (front, back) = buf.as_slices();
        let last = back.last().or_else(|| front.last()).expect("ring is empty");
        last as *const i16 as usize
    }

    #[test]
    fn front_drain_does_not_relocate_the_ring_tail() {
        // LUM-0165, asserted as an INVARIANT rather than a wall-clock time —
        // a timing assertion is flaky on a loaded machine and would say nothing
        // about the mechanism.
        //
        // The mechanism is exact: `Vec::drain(..n)` memmoves every remaining
        // element down by `n` when the drain guard drops, so the tail's address
        // moves by `n * size_of::<i16>()` and the call costs O(ring length).
        // A `VecDeque` front-drain advances the head instead and the tail never
        // moves. Red against the `Vec` form: with a 160 000-sample ring and a
        // 1 600-sample chunk the tail address drops by exactly 3 200 bytes.
        const RING: usize = 160_000; // 10 s @ 16 kHz — the shipped ring ceiling
        const CHUNK: usize = 1_600; //  100 ms — one uplink frame

        let ring = AudioRingBuffer::new();
        ring.push(&(0..RING).map(|i| i as i16).collect::<Vec<i16>>());

        let before = tail_addr(&ring);
        assert_eq!(ring.try_drain_chunk(CHUNK).map(|c| c.len()), Some(CHUNK));
        assert_eq!(
            tail_addr(&ring),
            before,
            "draining {CHUNK} samples relocated the tail of a {RING}-sample ring, so the call \
             cost O(ring length), not O(chunk)"
        );

        // Depth-independence: the same holds after many drains, and after the
        // head has advanced far enough that a `Vec` would have moved megabytes.
        for _ in 0..50 {
            assert!(ring.try_drain_chunk(CHUNK).is_some());
        }
        assert_eq!(
            tail_addr(&ring),
            before,
            "tail moved across repeated drains"
        );
    }

    #[test]
    fn every_sample_pushed_is_drained_exactly_once_and_in_order() {
        // LUM-0165 acceptance: "audio in and audio out are byte-identical to
        // today for the same input — no sample is gained or lost by this
        // change." A data-structure swap that silently dropped or reordered a
        // frame would be far worse than the cost it removed.
        const CHUNK: usize = 1_600;
        const FRAMES: usize = 40;

        let ring = AudioRingBuffer::new();
        let mut expected: Vec<i16> = Vec::new();
        // Push in uneven batches so pushes and drains interleave off-boundary,
        // which is what the mixer's 20 ms ticks do against 100 ms frames.
        let mut produced = 0usize;
        let mut drained: Vec<i16> = Vec::new();
        for batch in 0..FRAMES * 5 {
            let n = 320 + (batch % 7) * 41;
            let samples: Vec<i16> = (produced..produced + n).map(|i| i as i16).collect();
            produced += n;
            expected.extend_from_slice(&samples);
            ring.push(&samples);
            while let Some(chunk) = ring.try_drain_chunk(CHUNK) {
                drained.extend_from_slice(&chunk);
            }
        }
        drained.extend_from_slice(&ring.drain_all());

        assert_eq!(drained.len(), expected.len(), "sample count changed");
        assert_eq!(
            drained, expected,
            "audio out is not byte-identical to audio in"
        );
        assert_eq!(ring.len(), 0);
    }

    #[test]
    fn skip_to_live_keeps_tail() {
        let ring = AudioRingBuffer::new();
        ring.push(&(0..10).collect::<Vec<i16>>());
        assert_eq!(ring.skip_to_live(4), 6);
        assert_eq!(ring.len(), 4);
        assert_eq!(ring.try_drain_chunk(4), Some(vec![6, 7, 8, 9]));
    }

    #[test]
    fn producer_side_hard_limit_keeps_the_newest_audio_and_counts_loss() {
        let ring = AudioRingBuffer::new();
        ring.set_hard_limit_samples(4);
        ring.push(&(0..10).collect::<Vec<i16>>());

        assert_eq!(ring.len(), 4);
        assert_eq!(ring.try_drain_chunk(4), Some(vec![6, 7, 8, 9]));
        assert_eq!(ring.take_hard_limit_dropped_samples(), 6);
        assert_eq!(ring.take_hard_limit_dropped_samples(), 0);
    }

    #[test]
    fn configuring_the_limit_trims_pre_handshake_audio() {
        let ring = AudioRingBuffer::new();
        ring.push(&(0..10).collect::<Vec<i16>>());
        ring.set_hard_limit_samples(3);

        assert_eq!(ring.drain_all(), vec![7, 8, 9]);
        assert_eq!(ring.take_hard_limit_dropped_samples(), 7);
    }

    #[test]
    fn tap_clock_tracks_the_vendor_stream_across_skip_to_live() {
        // LUM-0063: the tap must see EXACTLY the samples handed to the vendor
        // (fed on drain), so `skip_to_live` drops — which the vendor never
        // receives — must not appear in the tap, and the tap's sample index
        // must stay equal to the vendor's stream position.
        use std::sync::Arc;

        use crate::speaker_engine::turn_audio::TurnAudioTap;

        // 1 kHz rate: 1 sample per ms. Sample VALUE == its original position,
        // so we can assert exactly which audio the tap sliced.
        let ring = AudioRingBuffer::new();
        let tap = Arc::new(TurnAudioTap::new(1000, 10));
        ring.set_turn_tap(Arc::clone(&tap));

        // Produce 1000 samples (values 0..999); the streamer sends the first 500.
        ring.push(&(0..1000).map(|i| i as i16).collect::<Vec<i16>>());
        assert_eq!(ring.try_drain_chunk(500).map(|c| c.len()), Some(500));

        // Backlog management drops the next 400 (values 500..899) — the vendor
        // never sees them. Keep only the trailing 100 (values 900..999).
        assert_eq!(ring.skip_to_live(100), 400);
        assert_eq!(ring.try_drain_chunk(100).map(|c| c.len()), Some(100));

        // The vendor's stream position 500..509 corresponds to VALUES 900..909
        // (it skipped 500..899). The tap, sliced on the vendor clock, must
        // return exactly those — proving no desync from the drop.
        let got = tap.extract_range_ms(500, 510).expect("range present");
        assert_eq!(got, (900..910).map(|v| v as i16).collect::<Vec<i16>>());
    }
}
