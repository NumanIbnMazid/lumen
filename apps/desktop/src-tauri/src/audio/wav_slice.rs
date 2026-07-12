//! Pure PCM-WAV time-range extraction (LUM-0034 phase E, per-speaker snippet).
//!
//! Foundation for the repair-queue "listen before naming" affordance: given a
//! decoded meeting WAV and a `[start_ms, end_ms]` window (a speaker's turn),
//! return a standalone WAV of just that slice. No I/O — the caller decrypts the
//! recording to a temp WAV (existing playback path) and feeds the bytes here.
//!
//! Tolerates Lumen's recorder quirk where the `data` chunk length is left 0
//! (never back-patched on close): the real data length is taken from the file
//! tail, not the (possibly-bogus) header field.

/// Parsed PCM format + the byte span of the `data` chunk within the file.
struct WavLayout {
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    data_start: usize,
    data_len: usize,
}

fn u32_le(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn u16_le(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn parse_layout(bytes: &[u8]) -> Option<WavLayout> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let (mut channels, mut sample_rate, mut bits) = (0u16, 0u32, 0u16);
    let mut data: Option<(usize, usize)> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let declared = u32_le(bytes, pos + 4)? as usize;
        let body = pos + 8;
        if id == b"fmt " {
            channels = u16_le(bytes, body + 2)?;
            sample_rate = u32_le(bytes, body + 4)?;
            bits = u16_le(bytes, body + 14)?;
        } else if id == b"data" {
            // Recorder quirk: a 0 (or oversized) declared length means "to EOF".
            let avail = bytes.len().saturating_sub(body);
            let len = if declared == 0 || declared > avail {
                avail
            } else {
                declared
            };
            data = Some((body, len));
            break; // samples follow; no chunks of interest after data
        }
        // Chunks are word-aligned (pad byte on odd sizes).
        pos = body + declared + (declared & 1);
    }
    let (data_start, data_len) = data?;
    if channels == 0 || sample_rate == 0 || bits == 0 {
        return None;
    }
    Some(WavLayout {
        channels,
        sample_rate,
        bits_per_sample: bits,
        data_start,
        data_len,
    })
}

fn write_wav(channels: u16, sample_rate: u32, bits: u16, samples: &[u8]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = sample_rate * u32::from(block_align);
    let data_len = samples.len() as u32;
    let mut out = Vec::with_capacity(44 + samples.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(samples);
    out
}

/// Extract `[start_ms, end_ms)` from a PCM WAV as a fresh, valid WAV. Returns
/// `None` for a non-PCM/malformed input or a degenerate/empty range. The window
/// is clamped to the available audio (a turn ending past EOF yields what exists).
/// Cut points snap to frame boundaries so channels never desync.
#[allow(dead_code)] // consumed by the get_speaker_snippet command (LUM-0034 phase E, next slice)
pub fn extract_wav_range_ms(bytes: &[u8], start_ms: u32, end_ms: u32) -> Option<Vec<u8>> {
    if end_ms <= start_ms {
        return None;
    }
    let l = parse_layout(bytes)?;
    let frame = usize::from(l.channels) * usize::from(l.bits_per_sample / 8);
    if frame == 0 {
        return None;
    }
    let ms_to_byte = |ms: u32| -> usize {
        let frames = (u64::from(ms) * u64::from(l.sample_rate) / 1000) as usize;
        (frames * frame).min(l.data_len)
    };
    let from = ms_to_byte(start_ms);
    let to = ms_to_byte(end_ms);
    if to <= from {
        return None;
    }
    let slice = bytes.get(l.data_start + from..l.data_start + to)?;
    Some(write_wav(
        l.channels,
        l.sample_rate,
        l.bits_per_sample,
        slice,
    ))
}

/// Decode a whole PCM-16 WAV into interleaved `i16` samples plus its
/// `(sample_rate, channels)`. Production counterpart of the eval-only tolerant
/// reader (`der_eval::read_wav_pcm16_tolerant`): reuses [`parse_layout`], so it
/// tolerates the recorder's zero-size `data`-chunk quirk (see module docs).
/// Returns `None` for non-16-bit/malformed input. Used by the LUM-0089
/// past-session re-embed path to rebuild a speaker's voiceprint from the
/// persisted recording when no live buffer exists.
#[allow(dead_code)] // wired into the enrollment else-branch in LUM-0089 slice B
pub fn read_wav_pcm16(bytes: &[u8]) -> Option<(Vec<i16>, u32, u16)> {
    let l = parse_layout(bytes)?;
    if l.bits_per_sample != 16 {
        return None;
    }
    let usable = l.data_len - (l.data_len % 2);
    let raw = bytes.get(l.data_start..l.data_start + usable)?;
    let samples: Vec<i16> = raw
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    Some((samples, l.sample_rate, l.channels))
}

/// Downmix interleaved multi-channel `i16` PCM to mono (arithmetic mean per
/// frame). Lumen recordings are already mono, but a stereo import must not
/// desync the embedder's frame clock. A single channel is returned unchanged.
#[allow(dead_code)] // wired into the enrollment else-branch in LUM-0089 slice B
pub fn downmix_to_mono(samples: &[i16], channels: u16) -> std::borrow::Cow<'_, [i16]> {
    let ch = channels.max(1) as usize;
    if ch == 1 {
        return std::borrow::Cow::Borrowed(samples);
    }
    let mono = samples
        .chunks(ch)
        .map(|f| (f.iter().map(|&s| s as i32).sum::<i32>() / ch as i32) as i16)
        .collect();
    std::borrow::Cow::Owned(mono)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a mono 16-bit PCM WAV where sample N == N, at 1 kHz (1 sample/ms).
    fn synth_wav(samples: u32, data_len_override: Option<u32>) -> Vec<u8> {
        let pcm: Vec<u8> = (0..samples)
            .flat_map(|n| (n as i16).to_le_bytes())
            .collect();
        let declared = data_len_override.unwrap_or(pcm.len() as u32);
        let mut w = write_wav(1, 1000, 16, &pcm);
        if let Some(d) = data_len_override {
            let _ = d;
            // overwrite the data-chunk length field (offset 40) to simulate the quirk
            w[40..44].copy_from_slice(&declared.to_le_bytes());
        }
        w
    }

    #[test]
    fn extracts_an_exact_frame_aligned_range() {
        let wav = synth_wav(1000, None); // 1000 samples = 1000 ms @1kHz
        let out = extract_wav_range_ms(&wav, 100, 110).expect("range");
        let l = parse_layout(&out).expect("valid out");
        assert_eq!(l.channels, 1);
        assert_eq!(l.sample_rate, 1000);
        assert_eq!(l.data_len, 20, "10 ms * 1 sample/ms * 2 bytes");
        // First sample of the slice is sample #100.
        assert_eq!(&out[l.data_start..l.data_start + 2], &100i16.to_le_bytes());
    }

    #[test]
    fn tolerates_a_zero_length_data_chunk_the_recorder_quirk() {
        let wav = synth_wav(500, Some(0)); // header claims 0 data bytes
        let out = extract_wav_range_ms(&wav, 0, 50).expect("range despite 0 header");
        assert_eq!(parse_layout(&out).unwrap().data_len, 100); // 50 ms * 2 bytes
    }

    #[test]
    fn clamps_a_range_past_end_of_audio() {
        let wav = synth_wav(200, None); // only 200 ms exist
        let out = extract_wav_range_ms(&wav, 150, 5000).expect("clamped");
        assert_eq!(parse_layout(&out).unwrap().data_len, 100); // 150..200 ms = 50 ms
    }

    #[test]
    fn rejects_degenerate_and_malformed_input() {
        let wav = synth_wav(100, None);
        assert!(extract_wav_range_ms(&wav, 50, 50).is_none());
        assert!(extract_wav_range_ms(&wav, 60, 50).is_none());
        assert!(extract_wav_range_ms(b"not a wav", 0, 10).is_none());
        assert!(extract_wav_range_ms(&wav, 9000, 9500).is_none()); // fully past EOF
    }

    #[test]
    fn read_wav_pcm16_decodes_samples_rate_and_channels() {
        let wav = synth_wav(500, None); // sample N == N, mono @1kHz
        let (samples, rate, channels) = read_wav_pcm16(&wav).expect("decode");
        assert_eq!(rate, 1000);
        assert_eq!(channels, 1);
        assert_eq!(samples.len(), 500);
        assert_eq!(samples[100], 100);
        assert_eq!(samples[499], 499);
    }

    #[test]
    fn read_wav_pcm16_tolerates_the_zero_length_data_quirk() {
        let wav = synth_wav(300, Some(0)); // header claims 0 data bytes
        let (samples, _, _) = read_wav_pcm16(&wav).expect("decode despite 0 header");
        assert_eq!(
            samples.len(),
            300,
            "reads to EOF regardless of the bogus size field"
        );
    }

    #[test]
    fn read_wav_pcm16_rejects_non_wav() {
        assert!(read_wav_pcm16(b"not a wav").is_none());
    }

    #[test]
    fn downmix_to_mono_averages_channels_and_passes_mono_through() {
        // Stereo interleaved L,R frames: (10,20),(30,50) → means 15, 40.
        let stereo = [10i16, 20, 30, 50];
        let mono = downmix_to_mono(&stereo, 2);
        assert_eq!(&*mono, &[15i16, 40]);
        // Mono is borrowed unchanged (no allocation).
        let m = [1i16, 2, 3];
        assert!(matches!(
            downmix_to_mono(&m, 1),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
