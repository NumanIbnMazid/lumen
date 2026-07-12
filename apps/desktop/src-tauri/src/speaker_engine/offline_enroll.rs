//! Offline speaker re-embedding from a persisted recording (LUM-0089 slice A).
//!
//! Cross-vendor speaker identity relies entirely on a **vendor-neutral acoustic
//! voiceprint** stamped on `voice_profile.acoustic_embedding` (a Speechmatics
//! `voice_profile_identifier` can never be consumed by Soniox). Today that column
//! is written in only two places — the live-enrollment call sites in
//! `ipc/pipeline.rs` — both gated on a **live buffer + a present cluster centroid**.
//! Naming a speaker in a **past/finished session** (the common flow) has neither,
//! so only the per-vendor identifier is written and the profile stays NULL on
//! `acoustic_embedding` → filtered out of the recognition seed query → a *separate*
//! identity under the other vendor. That is the LUM-0089 root cause.
//!
//! This module is the pure, side-effect-free building block that lets the
//! past-session path rebuild the same voiceprint the live path would have: given
//! the decoded recording PCM and the speaker's turn ranges, embed each usable
//! window with the production embedder and merge them into one L2-normalized
//! vector — the same shape the live engine accumulates as a cluster centroid, so
//! the offline stamp is interchangeable with a live one. No DB / file I/O here;
//! the orchestration (decrypt, read WAV, gather ranges, stamp) is wired in slice B.

use super::embedder::SpeakerEmbedder;
use crate::audio::resample_to_16k;

/// Convert a millisecond offset to a sample index at `native_rate`.
#[allow(dead_code)] // reachable only via embed_speaker_from_ranges (wired in LUM-0089 slice B)
fn ms_to_sample(ms: i64, native_rate: u32) -> usize {
    if ms <= 0 {
        return 0;
    }
    ((ms as u64 * native_rate as u64) / 1000) as usize
}

/// Build one vendor-neutral voiceprint for a speaker from their turn ranges in a
/// past session's recording.
///
/// - `pcm16_mono`: the full meeting recording as 16-bit **mono** PCM at `native_rate`
///   (downmix first with [`crate::audio::wav_slice::downmix_to_mono`]).
/// - `ranges_ms`: `[start_ms, end_ms)` windows where the speaker spoke (recording-
///   relative, from `transcript_segment`).
///
/// Each range is resampled to 16 kHz and embedded via [`SpeakerEmbedder::embed_turn_16k`]
/// (which itself skips windows too short/quiet to carry a signature). The per-window
/// unit vectors are summed and L2-normalized — a scale-invariant centroid identical in
/// shape to the live path's accumulation. Returns `Some((embedding, window_count))`, or
/// `None` when no window produced an embedding (all too short/quiet, or empty ranges).
/// `window_count` is the observation weight to pass to
/// `save_voice_profile_acoustic_embedding`'s count-weighted merge.
#[allow(dead_code)] // wired into the enrollment else-branch in LUM-0089 slice B
pub fn embed_speaker_from_ranges(
    embedder: &SpeakerEmbedder,
    pcm16_mono: &[i16],
    native_rate: u32,
    ranges_ms: &[(i64, i64)],
) -> Result<Option<(Vec<f32>, u32)>, String> {
    if native_rate == 0 {
        return Err("native_rate is 0".into());
    }
    let mut sum: Vec<f32> = Vec::new();
    let mut count: u32 = 0;

    for &(start_ms, end_ms) in ranges_ms {
        if end_ms <= start_ms {
            continue;
        }
        let s = ms_to_sample(start_ms, native_rate).min(pcm16_mono.len());
        let e = ms_to_sample(end_ms, native_rate).min(pcm16_mono.len());
        if e <= s {
            continue;
        }
        let window16k = resample_to_16k(&pcm16_mono[s..e], native_rate);
        let Some(emb) = embedder.embed_turn_16k(&window16k)? else {
            continue; // too short / too quiet — the live path skips these too
        };
        if sum.is_empty() {
            sum = vec![0.0; emb.len()];
        }
        if sum.len() != emb.len() {
            continue; // model dimension mismatch (defensive; shouldn't happen)
        }
        for (acc, v) in sum.iter_mut().zip(emb) {
            *acc += v;
        }
        count += 1;
    }

    if count == 0 {
        return Ok(None);
    }
    let norm = sum.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return Ok(None);
    }
    for x in sum.iter_mut() {
        *x /= norm;
    }
    Ok(Some((sum, count)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ms_to_sample_maps_time_to_index() {
        assert_eq!(ms_to_sample(0, 48_000), 0);
        assert_eq!(ms_to_sample(-5, 48_000), 0);
        assert_eq!(ms_to_sample(1000, 48_000), 48_000);
        assert_eq!(ms_to_sample(500, 16_000), 8_000);
    }

    // Behavior of the range→embedding reduction is exercised end-to-end against a
    // real voice in `der_eval::offline_reembed_voiceprint_is_library_matchable`
    // (needs the ONNX model). Here we only pin the no-signal / empty-range guards,
    // which need no model.
    #[test]
    fn empty_or_degenerate_ranges_yield_none() {
        let model = super::super::embedder::embedding_model_path();
        // Skip if the model isn't present (CI without the download) — the guard
        // paths below return before touching the embedder anyway when ranges are
        // empty, so load lazily only if needed.
        let embedder = match model.as_ref().filter(|p| p.is_file()) {
            Some(p) => SpeakerEmbedder::load(p).ok(),
            None => None,
        };
        let Some(embedder) = embedder else {
            return; // model unavailable; the real-audio test covers the signal path
        };
        let pcm = vec![0i16; 48_000];
        // No ranges → None.
        assert!(embed_speaker_from_ranges(&embedder, &pcm, 48_000, &[])
            .unwrap()
            .is_none());
        // Inverted / zero-length ranges → None.
        assert!(
            embed_speaker_from_ranges(&embedder, &pcm, 48_000, &[(500, 500), (900, 400)])
                .unwrap()
                .is_none()
        );
        // Pure silence → embedder's RMS gate rejects every window → None.
        assert!(
            embed_speaker_from_ranges(&embedder, &pcm, 48_000, &[(0, 3000)])
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn zero_rate_is_an_error() {
        // No embedder needed; the rate guard returns first.
        let model = super::super::embedder::embedding_model_path();
        let embedder = match model.as_ref().filter(|p| p.is_file()) {
            Some(p) => SpeakerEmbedder::load(p).ok(),
            None => None,
        };
        let Some(embedder) = embedder else {
            return;
        };
        assert!(embed_speaker_from_ranges(&embedder, &[0i16; 10], 0, &[(0, 5)]).is_err());
    }
}
