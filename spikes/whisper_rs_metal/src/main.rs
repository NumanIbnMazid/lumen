//! Spike: prove `whisper-rs` engages Metal on this Apple Silicon box and
//! measure ms-per-chunk for live-transcription-sized inputs.
//!
//! Per brief `briefs/0007-whisper-rs-live.md` step 1. Throwaway code; do not
//! depend on it from the main app.
//!
//! Usage:
//!   ./fetch.sh          # one-time: downloads ggml-tiny-q5_1.bin + jfk.wav
//!   cargo run --release
//!
//! Output looks like:
//!   [spike] backend init log (look for "Metal" in lines below)
//!   whisper_init_with_params_no_state: using Metal backend
//!   …
//!   [spike] cold-start full() = 412 ms over 11.0s audio (RTF 0.037)
//!   [spike] warm 1.5s chunk   = 96 ms (RTF 0.064)
//!   [spike] warm 1.5s chunk   = 88 ms (RTF 0.058)
//!   …
//!   [spike] OK — Metal acceleration confirmed via above whisper.cpp init log.

use std::time::Instant;

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

const MODEL_PATH: &str = "ggml-tiny-q5_1.bin";
const WAV_PATH: &str = "jfk.wav";
const CHUNKS: usize = 5;
const CHUNK_SECS: f32 = 1.5;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if !std::path::Path::new(MODEL_PATH).exists() {
        eprintln!("[spike] missing {MODEL_PATH} — run ./fetch.sh first");
        std::process::exit(1);
    }

    println!("[spike] loading {MODEL_PATH} …");
    let mut ctx_params = WhisperContextParameters::default();
    ctx_params.use_gpu(true); // explicit; default is true when _gpu feature is on
    let ctx = WhisperContext::new_with_params(MODEL_PATH, ctx_params)?;
    let mut state = ctx.create_state()?;

    println!("[spike] loading {WAV_PATH} …");
    let reader = hound::WavReader::open(WAV_PATH)?;
    let spec = reader.spec();
    println!(
        "[spike] WAV: {} Hz, {} ch, {} bits, {} samples ({:.1} s)",
        spec.sample_rate,
        spec.channels,
        spec.bits_per_sample,
        reader.len(),
        reader.len() as f32 / spec.sample_rate as f32 / spec.channels as f32
    );

    let samples_i16: Vec<i16> = reader.into_samples::<i16>().collect::<Result<_, _>>()?;
    let mut samples_f32 = vec![0.0_f32; samples_i16.len()];
    whisper_rs::convert_integer_to_float_audio(&samples_i16, &mut samples_f32)?;

    // Down-mix to mono if needed.
    let mono: Vec<f32> = if spec.channels == 1 {
        samples_f32
    } else {
        let mut out = vec![0.0; samples_f32.len() / 2];
        whisper_rs::convert_stereo_to_mono_audio(&samples_f32, &mut out)?;
        out
    };

    // Resample to 16 kHz if the WAV isn't already (jfk.wav is 16k mono — happy path).
    if spec.sample_rate != 16_000 {
        eprintln!(
            "[spike] WARNING: WAV is {} Hz, not 16 kHz; spike doesn't resample, results invalid",
            spec.sample_rate
        );
    }

    // Cold-start: full audio, captures init + first inference cost.
    let cold = run_once(&mut state, &mono, "en")?;
    println!(
        "[spike] cold-start full() = {} ms over {:.1}s audio (RTF {:.3})",
        cold.as_millis(),
        mono.len() as f32 / 16_000.0,
        cold.as_secs_f32() / (mono.len() as f32 / 16_000.0)
    );

    // Warm chunks: 1.5 s slices repeated (mimics our live pipeline).
    let chunk_samples = (CHUNK_SECS * 16_000.0) as usize;
    if mono.len() < chunk_samples {
        eprintln!("[spike] WAV shorter than chunk size; skipping warm chunks");
    } else {
        for i in 0..CHUNKS {
            let chunk = &mono[..chunk_samples.min(mono.len())];
            let dur = run_once(&mut state, chunk, "en")?;
            println!(
                "[spike] warm {:.1}s chunk #{:>2} = {:>4} ms (RTF {:.3})",
                CHUNK_SECS,
                i + 1,
                dur.as_millis(),
                dur.as_secs_f32() / CHUNK_SECS
            );
        }
    }

    println!("[spike] DONE — search the lines above for 'Metal' in whisper.cpp's init log to confirm GPU.");
    Ok(())
}

fn run_once(
    state: &mut whisper_rs::WhisperState,
    samples: &[f32],
    lang: &str,
) -> Result<std::time::Duration, Box<dyn std::error::Error>> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(lang));
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);

    let t0 = Instant::now();
    state.full(params, samples)?;
    let elapsed = t0.elapsed();

    // Optional: print first segment so we can sanity-check the output.
    if let Some(seg) = state.as_iter().next() {
        let text = seg.to_string();
        let snippet = text.chars().take(60).collect::<String>();
        println!("    → {snippet}{}", if text.chars().count() > 60 { "…" } else { "" });
    }

    Ok(elapsed)
}
