//! Test-only, free current-engine replay. This is never live vendor/native evidence.
use crate::live_transcript_buffer::{
    LiveTranscriptBuffer, TurnEvidence, DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
};
use crate::speaker_engine::embedding_worker::{spawn_embedding_worker, LocalContextClock};
use crate::speaker_engine::turn_audio::TurnAudioTap;
use crate::speaker_engine::{embedder, gates, segmentation};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PCM_SHA256: &str = "e7bdcba69cb93fda0af8cbe38bdcb5738472efc3dd244837b5cf5e9affd881a3";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplayInput {
    vendor: String,
    source_manifest_sha256: String,
    finals: Vec<ReplayFinal>,
    frames: Vec<ReplayFrame>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplayFinal {
    sequence: usize,
    source_elapsed_ms: u64,
    before_frame: usize,
    provider_token: Option<String>,
    row: InputRow,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InputRow {
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: Option<String>,
    confidence: Option<f64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplayFrame {
    source_elapsed_ms: u64,
    input_ms: i64,
    source_sequence: usize,
}
fn bounded_read(path: &Path, maximum: u64) -> Vec<u8> {
    assert!(
        !path
            .symlink_metadata()
            .expect("replay input metadata")
            .file_type()
            .is_symlink(),
        "symlink input refused"
    );
    let mut file = std::fs::File::open(path).expect("open replay input");
    let metadata = file.metadata().expect("replay input metadata");
    assert!(
        metadata.is_file() && metadata.len() > 0 && metadata.len() <= maximum,
        "unsafe or oversized replay input"
    );
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).expect("read replay input");
    assert_eq!(
        bytes.len() as u64,
        metadata.len(),
        "replay input changed while reading"
    );
    bytes
}
fn write_new(path: &Path, value: &impl Serialize) {
    let bytes = serde_json::to_vec(value).expect("serialize replay artifact");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .expect("replay artifact destination already exists or cannot be created");
    file.write_all(&bytes).expect("write replay artifact");
    file.sync_all().expect("sync replay artifact");
}
fn validate_input(input: &ReplayInput) {
    assert_eq!(
        input.vendor, "speechmatics",
        "only proven original-final reconstruction is supported"
    );
    assert_eq!(input.frames.len(), 502, "original frame ledger required");
    assert!(!input.finals.is_empty() && input.finals.len() <= 20_000);
    assert_eq!(input.source_manifest_sha256.len(), 64);
    for (index, frame) in input.frames.iter().enumerate() {
        assert_eq!(frame.input_ms, (((index + 1) * 240) as i64).min(120_000));
        if index > 0 {
            assert!(frame.source_elapsed_ms >= input.frames[index - 1].source_elapsed_ms);
            assert!(frame.source_sequence > input.frames[index - 1].source_sequence);
        }
    }
    for (index, final_event) in input.finals.iter().enumerate() {
        assert!(final_event.before_frame < input.frames.len());
        let frame = &input.frames[final_event.before_frame];
        assert!(
            final_event.sequence < frame.source_sequence
                && final_event.source_elapsed_ms <= frame.source_elapsed_ms
        );
        if final_event.before_frame > 0 {
            assert!(
                final_event.sequence > input.frames[final_event.before_frame - 1].source_sequence
            );
        }
        if index > 0 {
            assert!(final_event.sequence > input.finals[index - 1].sequence);
            assert!(final_event.before_frame >= input.finals[index - 1].before_frame);
        }
        assert!(
            final_event.row.start_ms >= 0
                && final_event.row.end_ms >= final_event.row.start_ms
                && final_event.row.end_ms <= 120_000
        );
        assert!(!final_event.row.text.is_empty() && final_event.row.text.len() <= 64 * 1024);
        assert!(final_event
            .provider_token
            .as_ref()
            .is_none_or(|token| token.starts_with('p')
                && token[1..].bytes().all(|byte| byte.is_ascii_digit())
                && token.len() <= 16));
    }
}

#[test]
#[ignore = "requires verified public AMI input and local ONNX models; no network/API"]
fn faithful_meeting_evidence_capture_replay() {
    let out = PathBuf::from(
        std::env::var("LUMEN_MEETING_CAPTURE_OUT_DIR").expect("fresh prepared output required"),
    );
    let bytes = bounded_read(&out.join("input.json"), 32 * 1024 * 1024);
    let input_hash = sha256_hex(&bytes);
    assert_eq!(
        input_hash,
        std::env::var("LUMEN_MEETING_REPLAY_INPUT_SHA256").expect("prepared input digest required")
    );
    let input: ReplayInput =
        serde_json::from_slice(&bytes).expect("verified original finals input");
    validate_input(&input);
    assert_eq!(
        sha256_hex(&bounded_read(
            &out.join("source_manifest.json"),
            32 * 1024 * 1024
        )),
        input.source_manifest_sha256
    );
    let wav = PathBuf::from(
        std::env::var("LUMEN_MEETING_REPLAY_WAV").expect("registered AMI WAV required"),
    );
    let (pcm, rate, channels) = read_replay_wav(&wav).expect("registered PCM read");
    assert_eq!((rate, channels, pcm.len()), (16_000, 1, 1_920_000));
    let pcm_bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
    assert_eq!(
        sha256_hex(&pcm_bytes),
        PCM_SHA256,
        "registered conversion hash differs"
    );
    let model_hashes = json!({
        "embedding": sha256_hex(&bounded_read(&embedder::embedding_model_path().expect("model path"), 1024 * 1024 * 1024)),
        "segmentation": sha256_hex(&bounded_read(&segmentation::segmentation_model_path().expect("model path"), 1024 * 1024 * 1024)),
    });
    let started = Instant::now();
    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "speechmatics-headless-replay".into(),
        gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    buffer.set_local_first(true);
    buffer.activate_audio_clock_contexts();
    // A fresh replay domain preserves scoped-token equality only. Missing original
    // epoch boundaries must never become a claimed reconnect test.
    let epoch = buffer.begin_vendor_epoch("speechmatics");
    let tap = Arc::new(TurnAudioTap::new(16_000, 180));
    buffer.attach_turn_tap(Arc::clone(&tap));
    let sender = spawn_embedding_worker(Arc::downgrade(&buffer), Arc::clone(&tap));
    buffer.attach_embedding_pipeline(sender.clone());
    let mut clock = LocalContextClock::new(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
    let mut audio_cursor = 0;
    let mut final_cursor = 0;
    let mut next_heartbeat = 10_000;
    let mut rows_out = Vec::new();
    let mut rosters_out = Vec::new();
    let mut frames_out = Vec::new();
    let mut final_receipts = Vec::new();
    for (index, frame) in input.frames.iter().enumerate() {
        // Finals precede this source frame in the original event ledger; do not
        // let them observe a future simulated audio chunk.
        while final_cursor < input.finals.len() && input.finals[final_cursor].before_frame == index
        {
            let final_event = &input.finals[final_cursor];
            let row = &final_event.row;
            let evidence = TurnEvidence {
                epoch: epoch.clone(),
                provider_token: final_event
                    .provider_token
                    .as_ref()
                    .map(|token| format!("lumen-{token}")),
                local_evidence: buffer.local_range_evidence(row.start_ms, row.end_ms),
                continues_previous_word: false,
            };
            let (inserted, _) = buffer.push_final_segment_with_turn_evidence(
                row.start_ms,
                row.end_ms,
                row.text.clone(),
                row.language.clone(),
                row.confidence,
                None,
                Vec::new(),
                Some(&evidence),
            );
            final_receipts.push(json!({
                "source_sequence": final_event.sequence,
                "source_elapsed_ms": final_event.source_elapsed_ms,
                "insertion_index": final_cursor,
                "before_frame": index,
                "source_row": row,
                "inserted_row": inserted,
                "replay_row_id": inserted.id,
                "input_ms": audio_cursor as i64 / 16,
                "provider_token": final_event.provider_token
            }));
            final_cursor += 1;
        }
        let target = frame.input_ms as usize * 16;
        tap.push(&pcm[audio_cursor..target]);
        audio_cursor = target;
        for due in clock.due_through(frame.input_ms) {
            if buffer.enqueue_local_context_at(due) {
                assert!(
                    sender.drain(Duration::from_secs(30)),
                    "bounded replay context drain failed"
                );
            }
        }
        if frame.input_ms >= next_heartbeat {
            buffer.finalize_adjacent_unattributed_fragments();
            next_heartbeat += 10_000;
        }
        if index + 1 == input.frames.len() {
            assert_eq!(final_cursor, input.finals.len());
            assert!(
                buffer.drain_embedding_pipeline(Duration::from_secs(30)),
                "terminal acoustic drain failed"
            );
            buffer.finalize_provider_correlated_fragments();
            buffer.finalize_adjacent_unattributed_fragments();
        }
        let rows = buffer.snapshot_segments();
        let receipts: Vec<_> = rows.iter().map(|row| {
            let evidence = buffer.local_range_evidence(row.start_ms, row.end_ms);
            json!({"row_id": row.id, "speaker_id": row.speaker_id, "speaker_update_reason": row.speaker_update_reason, "turn_key": row.turn_key,
                "local_candidate_result": evidence.candidate_result(), "local_candidate_token": buffer.local_candidate_evidence_token(evidence.candidate_id()),
                "assignment_reason": row.turn_key.as_deref().and_then(|key| buffer.turn_assignment_reason_for_key(key))})
        }).collect();
        frames_out.push(json!({"input_ms": frame.input_ms, "source_elapsed_ms": frame.source_elapsed_ms, "wall_elapsed_ms": started.elapsed().as_millis() as u64, "receipts": receipts}));
        rows_out.push(rows);
        rosters_out.push(buffer.snapshot_speakers_for_ui());
    }
    let trace = json!({"input_sha256": input_hash, "pcm_sha256": PCM_SHA256, "model_sha256": model_hashes,
        "frames": frames_out, "final_receipts": final_receipts,
        "barrier": {"kind": "headless-input-and-acoustic-drained-v1", "acoustic_drained": true, "finals_consumed": final_cursor}});
    write_new(&out.join("rows.json"), &rows_out);
    write_new(&out.join("speaker_frames.json"), &rosters_out);
    write_new(
        &out.join("speakers.json"),
        rosters_out.last().expect("terminal roster"),
    );
    write_new(&out.join("trace.json"), &trace);
    println!(
        "Headless replay completed: {} finals, {} frames, {} ms execution; no live vendor/UI claim",
        final_cursor,
        rows_out.len(),
        started.elapsed().as_millis()
    );
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

// Container allowance: exact 3,840,000-byte PCM plus at most 64 KiB of WAV metadata.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const MAX_REPLAY_WAV_BYTES: u64 = 1_920_000 * 2 + 64 * 1024;
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn read_replay_wav(path: &Path) -> Result<(Vec<i16>, u32, usize), String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path)
    };
    for component in absolute.ancestors() {
        if std::fs::symlink_metadata(component)
            .map_err(|error| error.to_string())?
            .file_type()
            .is_symlink()
        {
            return Err("replay WAV symlink traversal refused".into());
        }
    }
    let before = std::fs::symlink_metadata(&absolute).map_err(|error| error.to_string())?;
    // Refuse devices/FIFOs before open can block; recheck the actual descriptor below.
    if !before.is_file() || before.len() < 44 || before.len() > MAX_REPLAY_WAV_BYTES {
        return Err("replay WAV size/type exceeds registered container allowance".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    // Kernel no-follow flags, from the respective OS fcntl headers. This free
    // Bash replay lane supports macOS/Linux; no new application dependency.
    #[cfg(target_os = "macos")]
    options.custom_flags(0x2000_0000); // O_NOFOLLOW_ANY (mutually exclusive with O_NOFOLLOW)
    #[cfg(target_os = "linux")]
    options.custom_flags(0x0002_0000); // O_NOFOLLOW
    let file = options
        .open(&absolute)
        .map_err(|error| format!("open no-follow replay WAV: {error}"))?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() < 44 || metadata.len() > MAX_REPLAY_WAV_BYTES {
        return Err("replay WAV size/type exceeds registered container allowance".into());
    }
    if (metadata.dev(), metadata.ino(), metadata.len())
        != (before.dev(), before.ino(), before.len())
    {
        return Err("replay WAV changed while opening".into());
    }
    // take also caps a concurrent append; never allocate an unbounded corpus file.
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_REPLAY_WAV_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 != metadata.len() {
        return Err("replay WAV size changed while reading".into());
    }
    let mut reader = hound::WavReader::new(std::io::Cursor::new(bytes))
        .map_err(|error| format!("replay WAV header: {error}"))?;
    let spec = reader.spec();
    // Check layout and declared sample count before allocating decoded samples.
    if spec.channels != 1
        || spec.sample_rate != 16_000
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
        || reader.len() != 1_920_000
    {
        return Err("replay WAV header does not describe registered mono 16kHz s16 PCM".into());
    }
    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("replay WAV decode: {error}"))?;
    Ok((samples, spec.sample_rate, usize::from(spec.channels)))
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn read_replay_wav(_path: &Path) -> Result<(Vec<i16>, u32, usize), String> {
    Err("strict free replay WAV ingestion supports macOS and Linux only".into())
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn replay_wav_refuses_oversize_before_decode() {
    let path = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "lumen-replay-oversize-{}.wav",
            uuid::Uuid::new_v4()
        ));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    file.set_len(MAX_REPLAY_WAV_BYTES + 1).unwrap();
    let result = read_replay_wav(&path);
    std::fs::remove_file(&path).unwrap();
    assert!(result.unwrap_err().contains("size"));
}
#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn replay_wav_refuses_symlink_before_decode() {
    let root = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("lumen-replay-symlink-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let target = root.join("target.wav");
    std::fs::write(&target, b"invalid WAV; never decode through alias").unwrap();
    let alias = root.join("alias.wav");
    std::os::unix::fs::symlink(&target, &alias).unwrap();
    let result = read_replay_wav(&alias);
    std::fs::remove_dir_all(&root).unwrap();
    assert!(result.unwrap_err().contains("symlink"));
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn replay_wav_accepts_exact_pcm_layout_and_refuses_wrong_header() {
    let path = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("lumen-replay-layout-{}.wav", uuid::Uuid::new_v4()));
    let _cleanup = super::TmpFile(path.clone());
    for rate in [8_000, 16_000] {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..1_920_000 {
            writer.write_sample(0_i16).unwrap();
        }
        writer.finalize().unwrap();
        let result = read_replay_wav(&path);
        if rate == 8_000 {
            assert!(result.unwrap_err().contains("header"));
        } else {
            let (pcm, actual_rate, channels) = result.unwrap();
            assert_eq!((pcm.len(), actual_rate, channels), (1_920_000, 16_000, 1));
        }
    }
}
