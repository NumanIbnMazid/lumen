use std::sync::Mutex;

/// Lock-based ring buffer that accumulates i16 mono PCM samples from the mic
/// thread and exposes chunk-drain for the transcription background thread.
pub struct AudioRingBuffer {
    samples: Mutex<Vec<i16>>,
}

impl AudioRingBuffer {
    pub fn new() -> Self {
        Self {
            samples: Mutex::new(Vec::new()),
        }
    }

    pub fn push(&self, samples: &[i16]) {
        self.samples.lock().unwrap().extend_from_slice(samples);
    }

    /// Drain exactly `chunk_samples` samples if enough have accumulated.
    pub fn try_drain_chunk(&self, chunk_samples: usize) -> Option<Vec<i16>> {
        let mut buf = self.samples.lock().unwrap();
        if buf.len() >= chunk_samples {
            Some(buf.drain(..chunk_samples).collect())
        } else {
            None
        }
    }

    /// Drain all remaining samples (called on recording stop).
    pub fn drain_all(&self) -> Vec<i16> {
        std::mem::take(&mut self.samples.lock().unwrap())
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
}
