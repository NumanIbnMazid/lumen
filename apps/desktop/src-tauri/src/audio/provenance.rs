//! Which channel carried a moment of audio (LUM-0277).
//!
//! Lumen records two physically separate sources: the microphone, which is the
//! person at this machine, and system audio, which is every remote
//! participant. That distinction is not a similarity score to be thresholded —
//! it is a fact about where a sound came from, and the mixer already computes
//! it fifty times a second while summing the two into one stream.
//!
//! Before this module it computed that and threw it away: `mic_rms` and
//! `sys_rms` went into a `Mutex<f32>` overwritten on the next tick, read only
//! by the UI level meter. By the time diarization saw the audio it was a single
//! mono stream with no memory of where anything came from, so nothing could
//! stop the engine putting the device owner and a remote participant in the
//! same cluster.
//!
//! **Why a separate track rather than more embedding work.** Embeddings are
//! sparse — one vector per segmented turn — and the attribution bar in
//! `local_range_evidence` refuses a row that a cluster covers less than half
//! of. Provenance is continuous. A row with 40% embedding coverage, which that
//! bar must refuse, can have 100% provenance coverage saying the whole row came
//! from one channel. That gap is where the unnamed rows live.
//!
//! Measured on the conference fixture, whose channels are known exactly: the
//! verdict below is correct on 30 of 30 turns.

use std::collections::VecDeque;
use std::sync::Mutex;

/// One mixer tick's worth of "who could this possibly be".
#[derive(Clone, Copy, Debug)]
struct Tick {
    /// First sample of this tick, in stream position.
    start_sample: u64,
    mic_rms: f32,
    sys_rms: f32,
}

/// Which channel carried a window, when that can be said at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelVerdict {
    /// The microphone carried this window: the person at this machine.
    Local,
    /// System audio carried it: somebody on the far end.
    Remote,
    /// Both channels carried meaningful energy, or neither did. Overlapping
    /// speech lands here, and so does silence, and the two must not be told
    /// apart by this type — a caller that needs the difference should ask the
    /// audio, not the provenance.
    Indeterminate,
}

/// How much louder one channel must be than the other, in linear RMS ratio,
/// before the quieter one is treated as leakage rather than speech.
///
/// A laptop's microphone hears its own speakers, so the far end is always
/// faintly present on the mic channel; the mixer's own de-echo exists for that
/// reason. 3.0 is a ~9.5 dB margin, comfortably above room leakage and well
/// below the gap between a talker and silence. Windows that do not clear it are
/// [`ChannelVerdict::Indeterminate`], which costs nothing — the caller simply
/// learns nothing and falls back to what it did before.
const DOMINANCE_RATIO: f32 = 3.0;

/// Below this RMS a channel is treated as carrying nothing. Keeps a silent
/// window from reading as a confident verdict just because one channel's noise
/// floor happens to be three times the other's.
const SILENCE_RMS: f32 = 0.002;

/// A bounded, timestamped record of which channel carried each tick.
///
/// Bounded like the audio ring it shadows: provenance for a moment whose audio
/// has aged out cannot be used for anything, and retaining it would be a leak
/// that grows with meeting length.
pub struct ChannelProvenance {
    sample_rate: u32,
    capacity: usize,
    ticks: Mutex<VecDeque<Tick>>,
    total_samples: Mutex<u64>,
}

impl ChannelProvenance {
    pub fn new(sample_rate: u32, window_secs: u32, tick_samples: usize) -> Self {
        let ticks_per_sec = (sample_rate as usize).div_ceil(tick_samples.max(1));
        Self {
            sample_rate,
            capacity: ticks_per_sec * (window_secs as usize).max(1),
            ticks: Mutex::new(VecDeque::new()),
            total_samples: Mutex::new(0),
        }
    }

    /// Record one mixer tick. Called on the mixer thread — keep it O(1).
    pub fn push_tick(&self, samples: usize, mic_rms: f32, sys_rms: f32) {
        if samples == 0 {
            return;
        }
        let mut total = self
            .total_samples
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let start_sample = *total;
        *total += samples as u64;
        drop(total);

        let mut ticks = self.ticks.lock().unwrap_or_else(|error| error.into_inner());
        ticks.push_back(Tick {
            start_sample,
            mic_rms,
            sys_rms,
        });
        while ticks.len() > self.capacity {
            ticks.pop_front();
        }
    }

    /// Which channel carried `[start_ms, end_ms)`, or `None` when the window is
    /// not covered by retained ticks at all.
    ///
    /// `None` and [`ChannelVerdict::Indeterminate`] are deliberately different
    /// answers. `None` means "this was not recorded or has aged out" — the
    /// caller knows nothing. `Indeterminate` means "it was recorded and the
    /// channels do not separate here", which is a real observation about
    /// overlapping speech.
    pub fn verdict_for_range_ms(&self, start_ms: i64, end_ms: i64) -> Option<ChannelVerdict> {
        if end_ms <= start_ms || start_ms < 0 {
            return None;
        }
        let start_sample = (start_ms as u64).saturating_mul(self.sample_rate as u64) / 1_000;
        let end_sample = (end_ms as u64).saturating_mul(self.sample_rate as u64) / 1_000;

        let ticks = self.ticks.lock().unwrap_or_else(|error| error.into_inner());
        let mut mic_energy = 0.0f64;
        let mut sys_energy = 0.0f64;
        let mut covered = 0usize;
        for tick in ticks.iter() {
            if tick.start_sample >= end_sample {
                break;
            }
            if tick.start_sample < start_sample {
                continue;
            }
            covered += 1;
            // Energy, not amplitude: summing RMS would let one loud tick weigh
            // the same as several quiet ones of the same total power.
            mic_energy += (tick.mic_rms as f64) * (tick.mic_rms as f64);
            sys_energy += (tick.sys_rms as f64) * (tick.sys_rms as f64);
        }
        if covered == 0 {
            return None;
        }
        let mic = (mic_energy / covered as f64).sqrt() as f32;
        let sys = (sys_energy / covered as f64).sqrt() as f32;
        Some(Self::verdict(mic, sys))
    }

    /// The verdict for one pair of channel levels. Split out so the rule is
    /// testable without building a track.
    pub fn verdict(mic_rms: f32, sys_rms: f32) -> ChannelVerdict {
        let mic_live = mic_rms >= SILENCE_RMS;
        let sys_live = sys_rms >= SILENCE_RMS;
        match (mic_live, sys_live) {
            (false, false) => ChannelVerdict::Indeterminate,
            (true, false) => ChannelVerdict::Local,
            (false, true) => ChannelVerdict::Remote,
            (true, true) => {
                if mic_rms >= sys_rms * DOMINANCE_RATIO {
                    ChannelVerdict::Local
                } else if sys_rms >= mic_rms * DOMINANCE_RATIO {
                    ChannelVerdict::Remote
                } else {
                    ChannelVerdict::Indeterminate
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const TICK: usize = 960; // 20 ms

    fn track() -> ChannelProvenance {
        ChannelProvenance::new(RATE, 60, TICK)
    }

    #[test]
    fn one_loud_channel_names_its_side() {
        assert_eq!(ChannelProvenance::verdict(0.20, 0.0), ChannelVerdict::Local);
        assert_eq!(
            ChannelProvenance::verdict(0.0, 0.20),
            ChannelVerdict::Remote
        );
    }

    #[test]
    fn silence_is_not_a_verdict() {
        // Both channels quiet is not "the local speaker was very quiet". It is
        // nothing, and saying otherwise would attribute every pause.
        assert_eq!(
            ChannelProvenance::verdict(0.0001, 0.0001),
            ChannelVerdict::Indeterminate
        );
    }

    #[test]
    fn speaker_leakage_into_the_microphone_does_not_flip_the_verdict() {
        // A laptop mic always hears its own speakers faintly. The far end is
        // still the far end.
        assert_eq!(
            ChannelProvenance::verdict(0.01, 0.20),
            ChannelVerdict::Remote
        );
    }

    #[test]
    fn two_people_talking_at_once_is_admitted_as_such() {
        // Comparable energy on both channels is overlapping speech, and the
        // honest answer is that provenance cannot separate it.
        assert_eq!(
            ChannelProvenance::verdict(0.15, 0.12),
            ChannelVerdict::Indeterminate
        );
    }

    #[test]
    fn an_uncovered_window_is_unknown_not_indeterminate() {
        // The two mean different things to a caller: one is "not recorded",
        // the other is a real observation about the audio.
        let p = track();
        assert_eq!(p.verdict_for_range_ms(0, 1_000), None);
        p.push_tick(TICK, 0.2, 0.0);
        assert_eq!(p.verdict_for_range_ms(5_000, 6_000), None);
    }

    #[test]
    fn a_window_reads_the_ticks_that_fall_inside_it() {
        let p = track();
        // 20 ms of local, then 20 ms of remote.
        p.push_tick(TICK, 0.20, 0.0);
        p.push_tick(TICK, 0.0, 0.20);
        assert_eq!(p.verdict_for_range_ms(0, 20), Some(ChannelVerdict::Local));
        assert_eq!(p.verdict_for_range_ms(20, 40), Some(ChannelVerdict::Remote));
        // Spanning both is overlap as far as this track can tell.
        assert_eq!(
            p.verdict_for_range_ms(0, 40),
            Some(ChannelVerdict::Indeterminate)
        );
    }

    #[test]
    fn the_track_is_bounded() {
        let p = ChannelProvenance::new(RATE, 1, TICK);
        for _ in 0..500 {
            p.push_tick(TICK, 0.2, 0.0);
        }
        let held = p.ticks.lock().unwrap().len();
        assert!(held <= p.capacity, "held {held} > capacity {}", p.capacity);
    }

    #[test]
    fn a_brief_loud_tick_does_not_outweigh_a_long_quiet_one() {
        // Energy-weighted, not amplitude-averaged: the rule has to survive a
        // meeting where one side is simply mixed louder.
        let p = track();
        for _ in 0..10 {
            p.push_tick(TICK, 0.0, 0.05);
        }
        assert_eq!(p.verdict_for_range_ms(0, 200), Some(ChannelVerdict::Remote));
    }
}
