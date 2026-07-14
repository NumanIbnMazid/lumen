use std::sync::{Arc, Mutex};

use tokio::sync::Notify;

use crate::speaker_engine::turn_audio::TurnAudioTap;

/// Lock-based ring buffer that accumulates i16 mono PCM samples from the mic
/// thread and exposes chunk-drain for the transcription background thread.
pub struct AudioRingBuffer {
    samples: Mutex<Vec<i16>>,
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
    /// clock exactly. `skip_to_live` / `trim_to_max_samples` drop samples that
    /// are never drained and so never reach the tap, keeping the two clocks
    /// aligned across backlog management (LUM-0063).
    turn_tap: Mutex<Option<Arc<TurnAudioTap>>>,
}

impl AudioRingBuffer {
    pub fn new() -> Self {
        Self {
            samples: Mutex::new(Vec::new()),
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
        self.samples.lock().unwrap().extend_from_slice(samples);
        // Wake the send loop. Safe to call from any thread (including the
        // mixer worker, which is a plain OS thread) — `Notify` is cross-thread.
        self.notify.notify_one();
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
        let chunk = std::mem::take(&mut *self.samples.lock().unwrap());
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

    /// Keep at most `max_samples`, dropping oldest overflow. Returns samples dropped.
    pub fn trim_to_max_samples(&self, max_samples: usize) -> usize {
        let mut buf = self.samples.lock().unwrap();
        if buf.len() <= max_samples {
            return 0;
        }
        let excess = buf.len() - max_samples;
        buf.drain(..excess);
        excess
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

    /// LUM-0107 — the uplink ring's overflow trim DELETES audio, and the trim
    /// bypasses the tap, so those samples reach neither the vendor (transcript
    /// hole) nor the embedder (permanently lost speaker evidence). The default cap
    /// must therefore ABSORB a realistic uplink stall, not delete through it.
    ///
    /// The old 2.0s default could not: the relay stalled ~60s in the owner's
    /// incident, so anything past 2s would have been silently eaten.
    #[test]
    fn default_uplink_cap_absorbs_a_long_stall_without_deleting_audio() {
        const RATE: usize = 16_000; // uplink PCM is 16 kHz mono
        let cap_seconds = crate::ipc::settings::test_default_uplink_max_seconds();
        assert!(
            cap_seconds >= 45.0,
            "uplink cap {cap_seconds}s would DELETE audio during a realistic stall \
             (transcript hole + lost speaker evidence)"
        );

        let ring = AudioRingBuffer::new();
        let max_samples = (cap_seconds * RATE as f64) as usize;
        // 45s of backlog — the stall measured in the owner's LUM-0107 incident.
        ring.push(&vec![7i16; 45 * RATE]);
        assert_eq!(
            ring.trim_to_max_samples(max_samples),
            0,
            "a 45s stall must be buffered, never deleted"
        );

        // The bound is still hard: past the cap, oldest audio does go.
        ring.push(&vec![7i16; 20 * RATE]);
        assert!(ring.trim_to_max_samples(max_samples) > 0);
        assert_eq!(ring.len(), max_samples);
    }

    #[test]
    fn trim_to_max_drops_oldest() {
        let ring = AudioRingBuffer::new();
        ring.push(&[1, 2, 3, 4, 5]);
        assert_eq!(ring.trim_to_max_samples(3), 2);
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.try_drain_chunk(3), Some(vec![3, 4, 5]));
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
