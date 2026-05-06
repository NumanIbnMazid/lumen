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
}
