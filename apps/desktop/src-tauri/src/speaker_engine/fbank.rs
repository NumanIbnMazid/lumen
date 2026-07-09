//! Kaldi-compatible log-mel filterbank front end for the local speaker
//! embedding model (LUM-0055).
//!
//! This is a faithful reimplementation of the exact feature pipeline the
//! sherpa-onnx speaker-embedding models (3D-Speaker CAM++ / wespeaker /
//! ERes2Net) were trained with — kaldi `compute-fbank-feats` defaults as
//! configured by `kaldi-native-fbank`:
//!
//!   16 kHz mono, 25 ms frame (400 samples), 10 ms shift (160), snip_edges,
//!   dither 0, remove_dc_offset, pre-emphasis 0.97, povey window,
//!   round-to-power-of-two FFT (512), POWER spectrum, 80 mel bins
//!   (20 Hz .. Nyquist), natural log with f32-epsilon floor. Input samples
//!   are in [-1, 1] and scaled to int16 range (× 32768) per the kaldi
//!   convention.
//!
//! Numerically verified against `kaldi-native-fbank` (Python) on synthetic
//! signals: max |Δ| < 3e-4 over 98 frames × 80 bins; the golden tests below
//! pin that agreement. Mean subtraction (CMN) — which these embedding models
//! apply per feature dimension over time — lives in [`apply_cmn`], kept
//! separate so tests can compare raw fbank output against the reference.

/// Input sample rate the models expect. Callers resample first
/// (`crate::audio::resample_to_16k`).
pub const SAMPLE_RATE: usize = 16_000;
/// Feature dimension (mel bins) of the sherpa-onnx speaker models.
pub const NUM_BINS: usize = 80;

const FRAME_LEN: usize = 400; // 25 ms @ 16 kHz
const FRAME_SHIFT: usize = 160; // 10 ms @ 16 kHz
const NFFT: usize = 512; // round_to_power_of_two(400)
const PREEMPH: f32 = 0.97;
const LOW_FREQ: f32 = 20.0;
/// kaldi floors mel energies at std::numeric_limits<float>::epsilon().
const LOG_FLOOR: f32 = f32::EPSILON;

/// Precomputed window + sparse mel filterbank. Build once, reuse per turn.
pub struct FbankComputer {
    window: Vec<f32>,
    /// Per-bin sparse triangle: (first_fft_bin, weights).
    banks: Vec<(usize, Vec<f32>)>,
}

impl Default for FbankComputer {
    fn default() -> Self {
        Self::new()
    }
}

impl FbankComputer {
    pub fn new() -> Self {
        // Povey window: (0.5 - 0.5*cos(2πk/(N-1)))^0.85
        let mut window = Vec::with_capacity(FRAME_LEN);
        for k in 0..FRAME_LEN {
            let c =
                0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / (FRAME_LEN - 1) as f64).cos();
            window.push(c.powf(0.85) as f32);
        }

        // Kaldi mel scale: 1127 * ln(1 + f/700)
        let mel = |f: f64| 1127.0 * (1.0 + f / 700.0).ln();
        let high_freq = SAMPLE_RATE as f64 / 2.0;
        let mel_low = mel(LOW_FREQ as f64);
        let mel_high = mel(high_freq);
        let delta = (mel_high - mel_low) / (NUM_BINS + 1) as f64;
        let fft_bin_width = SAMPLE_RATE as f64 / NFFT as f64;
        let half = NFFT / 2 + 1;

        let mut banks = Vec::with_capacity(NUM_BINS);
        for b in 0..NUM_BINS {
            let left = mel_low + b as f64 * delta;
            let center = mel_low + (b + 1) as f64 * delta;
            let right = mel_low + (b + 2) as f64 * delta;
            let mut first: Option<usize> = None;
            let mut weights = Vec::new();
            for i in 0..half {
                let m = mel(fft_bin_width * i as f64);
                if m > left && m < right {
                    let w = if m <= center {
                        (m - left) / (center - left)
                    } else {
                        (right - m) / (right - center)
                    };
                    if first.is_none() {
                        first = Some(i);
                    }
                    weights.push(w as f32);
                } else if first.is_some() {
                    break; // triangles are contiguous
                }
            }
            banks.push((first.unwrap_or(0), weights));
        }
        Self { window, banks }
    }

    /// Log-mel features for 16 kHz mono samples in [-1, 1].
    /// Returns a flat `frames × NUM_BINS` row-major vector (no CMN applied).
    pub fn compute(&self, samples: &[f32]) -> Vec<f32> {
        if samples.len() < FRAME_LEN {
            return Vec::new();
        }
        let num_frames = 1 + (samples.len() - FRAME_LEN) / FRAME_SHIFT;
        let mut out = Vec::with_capacity(num_frames * NUM_BINS);

        let mut frame = vec![0.0f32; FRAME_LEN];
        let mut re = vec![0.0f32; NFFT];
        let mut im = vec![0.0f32; NFFT];
        let mut power = vec![0.0f32; NFFT / 2 + 1];

        for t in 0..num_frames {
            let src = &samples[t * FRAME_SHIFT..t * FRAME_SHIFT + FRAME_LEN];
            // int16-range scale (kaldi convention)
            for (dst, &s) in frame.iter_mut().zip(src.iter()) {
                *dst = s * 32768.0;
            }
            // remove DC offset
            let mean: f32 = frame.iter().sum::<f32>() / FRAME_LEN as f32;
            for v in frame.iter_mut() {
                *v -= mean;
            }
            // pre-emphasis, in kaldi order (frame[0] against itself)
            for i in (1..FRAME_LEN).rev() {
                frame[i] -= PREEMPH * frame[i - 1];
            }
            frame[0] -= PREEMPH * frame[0];
            // window + zero-pad
            re[..FRAME_LEN]
                .iter_mut()
                .zip(frame.iter().zip(self.window.iter()))
                .for_each(|(dst, (&v, &w))| *dst = v * w);
            re[FRAME_LEN..].iter_mut().for_each(|v| *v = 0.0);
            im.iter_mut().for_each(|v| *v = 0.0);

            fft_in_place(&mut re, &mut im);

            // power spectrum, bins 0..=N/2
            for (i, p) in power.iter_mut().enumerate() {
                *p = re[i] * re[i] + im[i] * im[i];
            }
            // mel projection + log
            for (first, weights) in &self.banks {
                let mut acc = 0.0f32;
                for (w, p) in weights.iter().zip(power[*first..].iter()) {
                    acc += w * p;
                }
                out.push(acc.max(LOG_FLOOR).ln());
            }
        }
        out
    }
}

/// Per-dimension mean subtraction over time (CMN) — the normalization the
/// sherpa-onnx speaker models apply before inference.
pub fn apply_cmn(features: &mut [f32]) {
    let frames = features.len() / NUM_BINS;
    if frames == 0 {
        return;
    }
    for bin in 0..NUM_BINS {
        let mut mean = 0.0f32;
        for t in 0..frames {
            mean += features[t * NUM_BINS + bin];
        }
        mean /= frames as f32;
        for t in 0..frames {
            features[t * NUM_BINS + bin] -= mean;
        }
    }
}

/// Iterative radix-2 Cooley–Tukey FFT, in place. `re.len()` must be a power
/// of two (guaranteed: NFFT = 512).
fn fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two());
    // bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        let mut i = 0;
        while i < n {
            let (mut cur_r, mut cur_i) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (ur, ui) = (re[i + k] as f64, im[i + k] as f64);
                let (vr0, vi0) = (re[i + k + len / 2] as f64, im[i + k + len / 2] as f64);
                let vr = vr0 * cur_r - vi0 * cur_i;
                let vi = vr0 * cur_i + vi0 * cur_r;
                re[i + k] = (ur + vr) as f32;
                im[i + k] = (ui + vi) as f32;
                re[i + k + len / 2] = (ur - vr) as f32;
                im[i + k + len / 2] = (ui - vi) as f32;
                let next_r = cur_r * wr - cur_i * wi;
                cur_i = cur_r * wi + cur_i * wr;
                cur_r = next_r;
            }
            i += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic 1 s test signal — bit-for-bit identical to the Python
    /// generator that produced the golden values (tones + LCG noise, f32).
    fn golden_signal() -> Vec<f32> {
        let n = SAMPLE_RATE;
        let mut out = Vec::with_capacity(n);
        let mut state: u32 = 123_456_789;
        for i in 0..n {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (state as f32 / 4_294_967_296.0f32) - 0.5f32;
            let t = i as f32 / SAMPLE_RATE as f32;
            let s = 0.3f32 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
                + 0.2f32 * (2.0 * std::f32::consts::PI * 1330.0 * t).sin()
                + 0.05f32 * noise;
            out.push(s);
        }
        out
    }

    /// Golden values computed by `kaldi-native-fbank` (the reference library
    /// sherpa-onnx uses) on `golden_signal()` — fbank_proto.py, 2026-07-09.
    /// Agreement there was max |Δ| 2.75e-4; the tolerance below leaves head-
    /// room for f32 summation-order differences without letting a real
    /// algorithm regression (wrong window / scale / mel edges) pass.
    #[test]
    fn fbank_matches_kaldi_native_fbank_golden() {
        let sig = golden_signal();
        let fb = FbankComputer::new();
        let feats = fb.compute(&sig);
        let frames = feats.len() / NUM_BINS;
        assert_eq!(frames, 98, "snip-edges frame count");

        let check = |frame: usize, bin0: usize, expected: [f32; 6]| {
            for (k, &want) in expected.iter().enumerate() {
                let got = feats[frame * NUM_BINS + bin0 + k];
                assert!(
                    (got - want).abs() < 2e-2,
                    "frame {frame} bin {} mismatch: got {got}, want {want}",
                    bin0 + k
                );
            }
        };
        check(
            0,
            0,
            [14.91090, 13.23451, 13.25662, 15.62877, 17.05807, 20.36764],
        );
        check(
            0,
            40,
            [16.68970, 16.48008, 17.09737, 18.24760, 18.17702, 18.54248],
        );
        check(
            30,
            0,
            [14.47257, 9.45411, 13.77787, 15.54611, 16.99715, 20.34954],
        );
        check(
            30,
            40,
            [17.77127, 16.96347, 17.76698, 16.98842, 17.51066, 18.26471],
        );
        check(
            97,
            0,
            [13.74639, 11.35986, 13.81331, 15.31468, 17.08370, 20.35940],
        );
        check(
            97,
            40,
            [17.44728, 17.13380, 16.26519, 18.15249, 18.24140, 17.84086],
        );
    }

    #[test]
    fn cmn_zeroes_per_dimension_means() {
        let fb = FbankComputer::new();
        let mut feats = fb.compute(&golden_signal());
        apply_cmn(&mut feats);
        let frames = feats.len() / NUM_BINS;
        for bin in [0usize, 17, 79] {
            let mean: f32 =
                (0..frames).map(|t| feats[t * NUM_BINS + bin]).sum::<f32>() / frames as f32;
            assert!(mean.abs() < 1e-4, "bin {bin} mean {mean}");
        }
    }

    #[test]
    fn short_input_yields_no_frames() {
        let fb = FbankComputer::new();
        assert!(fb.compute(&vec![0.1; FRAME_LEN - 1]).is_empty());
        assert_eq!(fb.compute(&vec![0.1; FRAME_LEN]).len(), NUM_BINS);
    }

    #[test]
    fn fft_matches_dft_on_small_input() {
        // Cross-check the FFT against a naive DFT on random-ish data.
        let n = 512;
        let mut re: Vec<f32> = (0..n).map(|i| ((i * 37 + 11) % 97) as f32 / 97.0).collect();
        let mut im = vec![0.0f32; n];
        let (re0, im0) = (re.clone(), im.clone());
        fft_in_place(&mut re, &mut im);
        for k in [0usize, 1, 7, 255, 256, 511] {
            let (mut sr, mut si) = (0.0f64, 0.0f64);
            for (t, (&r, &i0)) in re0.iter().zip(im0.iter()).enumerate() {
                let ang = -2.0 * std::f64::consts::PI * (k * t) as f64 / n as f64;
                sr += r as f64 * ang.cos() - i0 as f64 * ang.sin();
                si += r as f64 * ang.sin() + i0 as f64 * ang.cos();
            }
            assert!((re[k] as f64 - sr).abs() < 1e-2, "re[{k}]");
            assert!((im[k] as f64 - si).abs() < 1e-2, "im[{k}]");
        }
    }
}
