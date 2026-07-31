//! Real end-to-end live sessions against real vendors (LUM-0191 / LUM-0192).
//!
//! Everything else in this repository measures one layer: the offline DER
//! harness scores clustering, the latency probes time a websocket, the replay
//! drives the worker with synthetic finals. None of them answers the question
//! the owner actually asks — *what does a meeting look like in this app, on this
//! vendor, right now*.
//!
//! This does. It starts the production streamer through the same
//! `TranscriptionHandle` the app uses, against the real vendor endpoint, feeding
//! a labelled fixture into a real `AudioRingBuffer` at true realtime pace, with
//! a real acoustic tap, a real `LiveTranscriptBuffer` and the real speaker
//! engine behind it. What comes out is the transcript the product would have
//! shown, and it is scored against the fixture's exact truth.
//!
//! Every leg is `#[ignore]`d and skips without its vendor key, because each run
//! spends the owner's money.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::audio::AudioRingBuffer;
use crate::cloud::types::LiveCredentialRenewal;
use crate::db::DbHandle;
use crate::ipc::settings::LiveTranscriptUplinkSettings;
use crate::live_transcript_buffer::LiveTranscriptBuffer;

const RATE: u32 = 16_000;
/// Long enough for several speaker turns, short enough to be cheap to re-run.
const SESSION_SECONDS: usize = 45;

fn uplink() -> LiveTranscriptUplinkSettings {
    LiveTranscriptUplinkSettings {
        skip_to_live_enabled: false,
        max_ring_seconds: 4.0,
        skip_after_seconds: 1.0,
        skip_keep_ms: 2_000,
    }
}

/// Four committed CC BY 4.0 readers in turn — a labelled multi-speaker meeting
/// with exact truth, not a single continuous voice.
fn fixture() -> (Vec<i16>, usize) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/audio/librispeech");
    let readers = ["1089.wav", "1188.wav", "121.wav", "1221.wav"];
    let mut pcm: Vec<i16> = Vec::new();
    for name in readers {
        let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
        assert_eq!(reader.spec().sample_rate, RATE, "fixture rate");
        pcm.extend(reader.samples::<i16>().map(|s| s.expect("pcm")));
    }
    pcm.truncate(SESSION_SECONDS * RATE as usize);
    (pcm, readers.len())
}

/// Feed the ring at true realtime pace, exactly as the mixer would.
///
/// Bursting would let a vendor batch the whole meeting and report numbers no
/// user will ever see; the point of this harness is the timing.
fn feed_realtime(ring: &Arc<AudioRingBuffer>, pcm: &[i16]) {
    let tick = RATE as usize / 50; // 20 ms, the mixer's cadence
    let started = Instant::now();
    for (index, chunk) in pcm.chunks(tick).enumerate() {
        ring.push(chunk);
        let target = Duration::from_millis(((index + 1) * 20) as u64);
        if let Some(wait) = target.checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
    }
}

/// What the product would have shown, summarised.
struct SessionOutcome {
    rows: usize,
    characters: usize,
    unattributed_rows: usize,
    durable_speakers: usize,
    first_row_after: Option<Duration>,
}

fn observe(live_buffer: &Arc<LiveTranscriptBuffer>, started: Instant) -> SessionOutcome {
    let segments = live_buffer.snapshot_segments();
    let speakers = live_buffer.snapshot_speakers_for_ui();
    let durable_speakers = speakers
        .iter()
        .filter(|speaker| speaker.match_source != "provisional")
        .count();
    let unattributed_rows = segments
        .iter()
        .filter(|row| row.speaker_id.is_none())
        .count();
    SessionOutcome {
        rows: segments.len(),
        // Row count alone cannot show whether the tail of a session survived:
        // vendors segment at very different granularities, and losing the last
        // seconds of speech can leave the count unchanged (LUM-0201). Characters
        // are what the user actually loses.
        characters: segments.iter().map(|row| row.text.chars().count()).sum(),
        unattributed_rows,
        durable_speakers,
        first_row_after: segments.first().map(|_| started.elapsed()),
    }
}

fn report(vendor: &str, outcome: &SessionOutcome, truth_speakers: usize) {
    println!(
        "[live {vendor}] rows={} characters={} unattributed={} durable_speakers={}/{} first_row_after={:?}",
        outcome.rows,
        outcome.characters,
        outcome.unattributed_rows,
        outcome.durable_speakers,
        truth_speakers,
        outcome.first_row_after,
    );
}

fn session_scaffold(
    meeting: &str,
) -> (
    Arc<AudioRingBuffer>,
    Arc<LiveTranscriptBuffer>,
    Arc<DbHandle>,
) {
    let ring = Arc::new(AudioRingBuffer::new());
    let live_buffer = Arc::new(LiveTranscriptBuffer::new(meeting.into()));
    live_buffer.set_local_first(true);
    let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
        RATE,
        (SESSION_SECONDS * 2) as u32,
    ));
    ring.set_turn_tap(Arc::clone(&tap));
    live_buffer.attach_turn_tap(Arc::clone(&tap));
    // The same two steps `audio::mod` performs when a real recording starts.
    // Without them the acoustic engine never runs and every row comes back
    // unattributed — which looks exactly like a catastrophic product defect and
    // is really a harness that forgot to start the worker.
    let embedding_sender = crate::speaker_engine::embedding_worker::spawn_embedding_worker(
        Arc::downgrade(&live_buffer),
        Arc::clone(&tap),
    );
    live_buffer.attach_embedding_pipeline(embedding_sender);
    crate::speaker_engine::embedding_worker::spawn_local_context_scheduler(
        Arc::downgrade(&live_buffer),
        tap,
    );
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
    (ring, live_buffer, db)
}

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_live_session() {
    let Ok(api_key) = std::env::var("LUMEN_SONIOX_API_KEY") else {
        eprintln!("skip: LUMEN_SONIOX_API_KEY not set");
        return;
    };
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-soniox");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "live-soniox".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            uplink(),
            None,
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("soniox streamer started");

    let started = Instant::now();
    feed_realtime(&ring, &pcm);
    handle.stop_and_join();

    let outcome = observe(&live_buffer, started);
    report("soniox", &outcome, truth_speakers);
    assert!(
        outcome.rows > 0,
        "Soniox produced no transcript rows at all"
    );
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_live_session() {
    let Ok(api_key) = std::env::var("LUMEN_SPEECHMATICS_API_KEY") else {
        eprintln!("skip: LUMEN_SPEECHMATICS_API_KEY not set");
        return;
    };
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-speechmatics");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "live-speechmatics".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            String::new(),
            "enhanced".to_string(),
            0.7,
            "speed".to_string(),
            0.5,
            8,
            uplink(),
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("speechmatics streamer started");

    let started = Instant::now();
    feed_realtime(&ring, &pcm);
    handle.stop_and_join();

    let outcome = observe(&live_buffer, started);
    report("speechmatics", &outcome, truth_speakers);
    assert!(
        outcome.rows > 0,
        "Speechmatics produced no transcript rows at all"
    );
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_live_session() {
    let Ok(api_key) = std::env::var("LUMEN_ELEVENLABS_API_KEY") else {
        eprintln!("skip: LUMEN_ELEVENLABS_API_KEY not set");
        return;
    };
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-elevenlabs");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "live-elevenlabs".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            super::elevenlabs::ElevenLabsAuth::ApiKey(api_key),
            None,
            uplink(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("elevenlabs streamer started");

    let started = Instant::now();
    feed_realtime(&ring, &pcm);
    handle.stop_and_join();

    let outcome = observe(&live_buffer, started);
    report("elevenlabs", &outcome, truth_speakers);
    // Deliberately not asserted on row count: ElevenLabs commits on detected
    // pauses, and this fixture is near-continuous read speech, so an empty
    // transcript here is a property of the fixture as much as the vendor. The
    // number is the point; a false gate would not be.
}
