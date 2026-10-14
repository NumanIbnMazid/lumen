//! Real live sessions against real vendors under *degenerate* audio
//! (LUM-0191 / LUM-0192).
//!
//! [`super::live_vendor_session`] answers "what does a good meeting look like on
//! this vendor". This answers the question that actually produces the product's
//! worst failure — invented participants and phantom rows — which never appears
//! on clean speech and always appears on bad input: **what does the speaker
//! engine do when the audio carries no people, or carries them at the wrong
//! level?**
//!
//! Same scaffold, same fixture, same realtime pacing as the baseline legs; only
//! the samples fed into the ring differ. Sessions here are 30 s against the
//! baseline's 32 s — the whole fixture is 32.0 s of audio, so that buys about
//! 6%, not the third an earlier "45 s" figure implied. Nine sessions, each one
//! spending the owner's money, is the reason to keep them as short as the turn
//! structure allows.
//!
//! # What each leg gates, and what it merely measures
//!
//! Before any leg reads its gate it proves three things, because every gate
//! here is an *absence* and an absence is trivially true of a session that never
//! happened:
//!
//! 1. **The audio left the ring**, and on Soniox that the socket accepted it —
//!    `sent_audio_ms` positive and a fair share of what was fed, plus
//!    `uplink_wire_audio_ms` where the vendor path records one. A retryable
//!    failure — DNS, refused connection, a 429 from parallel sessions — is
//!    swallowed by `stream_with_reconnect` and looks identical to success.
//! 2. **The acoustic engine was alive** — `embedder_loaded`. Without the ONNX
//!    model the worker exits at startup and every speaker number is zero on any
//!    input, which passes every gate below while measuring nothing.
//! 3. **The acoustic pipeline settled** — the drain came back inside its
//!    timeout, so the numbers are final rather than a lower bound.
//!
//! * **Leg A, near-silence** — a low-level dither, not a zero buffer, so a
//!   vendor's VAD sees a real but empty signal. The gate is
//!   `engine_speakers == 0`: the engine must not originate a participant from
//!   noise. It is deliberately the *unprojected* count. The UI projection
//!   (`snapshot_speakers_for_ui`) only surfaces clusters that own a committed
//!   row, so on a session that commits nothing it reads zero whatever the engine
//!   did — a gate on it could not observe the defect it is named for. Rows and
//!   characters are printed, not gated — a vendor that hallucinates a stray
//!   token on silence is a vendor fact worth knowing, and turning it into a
//!   build break would only teach us to stop looking.
//!
//!   The dither's **level** is what makes that gate reachable, and it is chosen
//!   against [`EMBED_SILENCE_FLOOR_RMS`] rather than by ear. Audio below that
//!   floor produces no embedding, and the only acoustic origination site
//!   (`speaker_engine/mod.rs:894`) requires one — so a quieter dither would make
//!   `engine_speakers == 0` true by arithmetic, on any build, for any engine.
//!   [`DITHER_PEAK`] puts the RMS ≈ 5.5 dB above the floor: still an empty room,
//!   but a room the embedder can hear.
//! * **Leg B, bad gain** — the labelled four-reader fixture at ~2% amplitude,
//!   and the same fixture driven hard into hard-clamped saturation. The gate is
//!   `durable_speakers <= truth_speakers` on the projected roster, because this
//!   is a claim about what the user would have seen. Transcript quality is
//!   measurement only; how much text survives a clipped or whisper-quiet stream
//!   is the vendor's answer, not our invariant. Only the **clipped** half of
//!   Leg B actually exercises that gate — see below.
//!
//! # Which half of Leg B is a gate, and which is only a measurement
//!
//! Measured on the corrected paid run of 2026-08-05
//! (`.plumbline/runs/20260731-speaker-id-live-transcription-perfection/findings/legs-vendor-conditions-corrected.log`):
//!
//! * **Clipped, all three vendors: a real gate.** Soniox 14 rows / 414
//!   characters, Speechmatics 55 / 369, ElevenLabs 7 / 412 — and every one of
//!   them reached `durable_speakers=4/4` with `engine_speakers=4`. The roster
//!   was full, so one manufactured participant would have tripped the gate.
//!   That includes ElevenLabs, which commits on detected pauses and can return
//!   nothing at all on near-continuous read speech: under saturation it still
//!   returned seven rows and a full roster, so its clipped leg is a gate like
//!   the other two.
//! * **Quiet, all three vendors: measurement only.** Every quiet leg reported
//!   `durable_speakers=0/4`, `engine_speakers=0`, and *every* committed row
//!   unattributed (Soniox 14/14, Speechmatics 49/49, ElevenLabs 1/1) — despite
//!   330-417 characters of transcript arriving. `0 <= 4` holds because nothing
//!   was clustered at all, which is not the property the gate is named for.
//!   The mechanism is the silence gate in
//!   [`crate::speaker_engine::embedder`]'s `embed_turn_16k`: a turn whose RMS
//!   is below [`EMBED_SILENCE_FLOOR_RMS`] (≈ -55 dBFS) returns no embedding. The
//!   quiet variant measures -60.4 dBFS, so the local acoustic path produces
//!   nothing to cluster and the gate is satisfied without the engine making a
//!   decision. [`quiet_variant_sits_below_the_embedder_silence_floor`] is what
//!   keeps that claim true: move the floor or raise `QUIET_PERCENT` and it
//!   fails rather than letting this paragraph go quietly false.
//!
//! `QUIET_PERCENT` is deliberately left where it is. Raising it until the
//! embedder engages would delete the one condition that shows what the product
//! does when a user's microphone is too quiet to identify anyone — a real
//! meeting arrives with a transcript and nobody attached to it — and that
//! finding is the point of the quiet legs. Read their numbers as a measurement;
//! do not read a green quiet leg as evidence that the roster gate held.
//!
//! # Leg C, mid-stream disconnect against a real vendor: not reachable here
//!
//! Investigated and deliberately not written. A test can force a socket drop
//! only if it owns one side of the socket or can reach the client's. Against a
//! real vendor neither holds:
//!
//! * The socket is created inside `soniox::connect_soniox_ws` /
//!   `speechmatics::stream_once` / `elevenlabs::stream_once` and moved straight
//!   into the split reader/writer tasks. Nothing above `stream_with_reconnect`
//!   ever holds the `TcpStream`, and `TranscriptionHandle` exposes exactly one
//!   control — `stop_and_join`, which is a graceful stop, i.e. the opposite of
//!   the event under test.
//! * The single test seam in this path, the `ws://127.0.0.1:` branch of
//!   `connect_soniox_ws`, exists to redirect the client to a *loopback mock*.
//!   Speechmatics and ElevenLabs have no seam at all; they are redirected only
//!   by overriding the endpoint URL. Either way, using it means the peer is no
//!   longer the vendor, so the leg would no longer be "against a real vendor".
//! * A TCP relay in front of the vendor cannot stand in either, though not for
//!   the reason first written here. SNI and certificate validation derive from
//!   the **URL host**, not from the address dialled, so a byte-forwarding relay
//!   reached by a hosts-file or DNS redirect keeps the vendor hostname, presents
//!   the vendor's real certificate, and could indeed cut the connection
//!   mid-stream. What rules it out is that such a redirect is machine-global and
//!   needs root — the same "privileges a test run must not take" bucket as the
//!   packet-filter option below. Rewriting the endpoint URL to `127.0.0.1`
//!   instead does break SNI, but it also means the peer is no longer the vendor.
//!
//! What would make it reachable, in rough order of cost: a production-side
//! injection seam that hands the connected stream (or a shutdown handle) to a
//! `#[cfg(test)]` observer, so a test could `shutdown()` a live vendor socket
//! mid-stream; or an out-of-process network fault injector (packet filter rule,
//! interface toggle) driven by the harness, which needs privileges a test run
//! must not take.
//!
//! Until one of those exists, the reconnect path's evidence is
//! [`super::reconnect_injector`], which kills connection 1 abruptly against a
//! loopback mock Soniox and proves the client re-mints once and resumes
//! captioning on the fresh credential — real client code, mock peer.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::Listener;

use super::live_vendor_session::{
    assert_acoustic_engine_was_alive, feed_realtime, fixture_seconds, observe, report,
    require_vendor_key, session_scaffold, settle_acoustic, uplink, SessionOutcome, RATE,
};
use crate::cloud::types::LiveCredentialRenewal;
use crate::live_transcript_buffer::LiveTranscriptBuffer;
use crate::speaker_engine::embedder::EMBED_SILENCE_FLOOR_RMS;

/// Nine paid sessions, so each one buys the shortest slice that still contains
/// several speaker turns of the labelled fixture.
const CONDITION_SECONDS: usize = 30;

/// Peak of the near-silence dither, in i16 counts. Two things have to be true of
/// this number at once, and only one of them is about the vendor.
///
/// It must be a real signal rather than an all-zero buffer, so a vendor's VAD
/// cannot take a shortcut no microphone would ever hand it. And it must sit
/// **above** [`EMBED_SILENCE_FLOOR_RMS`], or Leg A's gate cannot observe the
/// mechanism it is named for: below the floor `embed_turn_16k` returns no
/// embedding, the only acoustic origination site requires one, and
/// `engine_speakers == 0` becomes a fact about arithmetic instead of about the
/// engine.
///
/// So it is computed, not chosen. A discrete uniform dither over `±P` has
/// variance `P(P+1)/3`, i.e. RMS `sqrt(P(P+1)/3)` in i16 counts; production
/// converts to the embedder's scale by `i16 / 32_768`
/// (`audio::resample_to_16k`). At `P = 192`:
///
/// ```text
/// rms = sqrt(192 * 193 / 3) / 32_768 = 0.00339   (-49.4 dBFS)
/// floor                              = 0.0018    (-54.9 dBFS)
/// ```
///
/// — about 5.5 dB of margin, and −49 dBFS is still an empty room with the mic
/// on. [`near_silence_sits_above_the_embedder_silence_floor`] holds the
/// relationship, so moving either number breaks a test rather than the leg's
/// meaning.
const DITHER_PEAK: i32 = 192;

/// Gain for the clipped variant. The fixture peaks at ~27_400 and this drives
/// roughly 7% of its samples into the rails — saturation, not a hot mix.
const CLIP_GAIN: i32 = 12;

/// Amplitude of the quiet variant, as a percentage of the original.
const QUIET_PERCENT: i32 = 2;

/// Deterministic low-level dither: 30 s of "the room is empty and the mic is on".
fn near_silence(seconds: usize) -> Vec<i16> {
    let mut state: u32 = 0x1234_5678;
    (0..seconds * RATE as usize)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let span = 2 * DITHER_PEAK + 1;
            (((state >> 16) as i32 % span) - DITHER_PEAK) as i16
        })
        .collect()
}

fn attenuated(pcm: &[i16]) -> Vec<i16> {
    pcm.iter()
        .map(|sample| (i32::from(*sample) * QUIET_PERCENT / 100) as i16)
        .collect()
}

/// Amplify into saturation with an explicit clamp at the i16 rails. The
/// intermediate is `i32` and the clamp is the only way out, so a sample that
/// exceeds full scale comes back as ±32_767 with its sign intact rather than
/// wrapping — a wrap would measure an arithmetic bug instead of clipping.
fn saturated(pcm: &[i16]) -> Vec<i16> {
    pcm.iter()
        .map(|sample| {
            (i32::from(*sample) * CLIP_GAIN).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
        })
        .collect()
}

/// What was actually fed in. Printed beside every result so a reader can tell a
/// leg that exercised its condition from a leg that quietly fed clean audio.
struct InputProfile {
    samples: usize,
    peak: i32,
    /// RMS on the embedder's scale — `i16 / 32_768`, the exact conversion
    /// `audio::resample_to_16k` performs before `embed_turn_16k` compares
    /// against [`EMBED_SILENCE_FLOOR_RMS`]. Kept beside `rms_dbfs` so the
    /// comparison that decides whether a leg is a gate needs no unit
    /// conversion at the call site.
    rms: f64,
    rms_dbfs: f64,
    saturated: usize,
    nonzero: usize,
}

/// The embedder's silence floor as this module measures levels. One conversion,
/// in one place, so the doc, the guards and the constant cannot drift apart.
fn silence_floor_dbfs() -> f64 {
    20.0 * f64::from(EMBED_SILENCE_FLOOR_RMS).log10()
}

fn profile(pcm: &[i16]) -> InputProfile {
    let energy: f64 = pcm
        .iter()
        .map(|s| {
            let v = f64::from(*s);
            v * v
        })
        .sum();
    let rms = (energy / pcm.len() as f64).sqrt() / 32_768.0;
    InputProfile {
        samples: pcm.len(),
        peak: pcm
            .iter()
            .map(|s| i32::from(*s).abs())
            .max()
            .expect("an empty buffer has no profile; every caller here feeds 30s of samples"),
        rms,
        // An all-zero buffer prints `-inf`, which is both the right answer and a
        // legible one. Flooring the RMS to dodge it would print a large negative
        // number that reads like a measurement.
        rms_dbfs: 20.0 * rms.log10(),
        saturated: pcm
            .iter()
            .filter(|s| **s == i16::MAX || **s == i16::MIN)
            .count(),
        nonzero: pcm.iter().filter(|s| **s != 0).count(),
    }
}

fn report_input(label: &str, input: &InputProfile) {
    println!(
        "[live-input {label}] samples={} peak={} rms_dbfs={:.1} silence_floor_dbfs={:.1} \
         saturated={} nonzero={}",
        input.samples,
        input.peak,
        input.rms_dbfs,
        silence_floor_dbfs(),
        input.saturated,
        input.nonzero,
    );
}

/// A session that reached the vendor, plus whatever the vendor said went wrong.
///
/// Silence is the danger in these legs. "No speakers were invented" is trivially
/// true of a session that never connected, so two things are carried out of
/// every run: the audio the send loop took from the ring (positive evidence,
/// inside [`SessionOutcome`], with the wire clock beside it where the vendor
/// path records one) and the streamer's own `transcription-error` emissions
/// (negative evidence). A leg that could not reach the vendor must fail loudly
/// rather than certify an input it never sent.
struct LegResult {
    outcome: SessionOutcome,
    errors: Vec<String>,
    /// Audio handed to the ring by this leg. The yardstick `sent_audio_ms` and
    /// `uplink_wire_audio_ms` are measured against, so "connected for the last
    /// two seconds" cannot pass as a session.
    fed_ms: i64,
}

fn error_sink<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Arc<Mutex<Vec<String>>> {
    let errors = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&errors);
    app.listen("transcription-error", move |event| {
        sink.lock().unwrap().push(event.payload().to_string());
    });
    errors
}

/// An unconditional wait for the detached error emitters, inserted between the
/// streamer being joined and the error sink being read.
///
/// It is a fixed sleep, not a synchronisation. `emit_nonblocking`
/// (`live_common.rs:512-521`) spawns a detached thread per emission and nothing
/// joins it, `stop_and_join` joins only the streamer, and both terminal
/// emissions happen at the very end of that thread — so without the wait the
/// sink is read while the events are still in flight, and a leg passes because
/// the complaint had not landed yet.
///
/// Nothing detects a window that was too short. A slower machine that needed
/// 1_600 ms produces exactly the outcome this constant exists to prevent, and it
/// looks like a pass. It is a sleep because absence is what these legs decide,
/// and absence can only ever mean "nothing arrived within a stated window".
const ERROR_SETTLE: Duration = Duration::from_millis(1_500);

/// Soniox reports a *successful* session that committed nothing as an error
/// (`soniox.rs:1154-1188`, `report_terminal_state`): it emits when
/// `committed_line_count() == 0` and `sent_audio_ms > 0`, which is precisely the
/// correct outcome of a near-silence leg — the audio arrived and the vendor
/// honestly returned no words. Gating on it would fail the product for behaving
/// as designed and pass only when the vendor hallucinated. The payload carries
/// the human-readable detail, not the `soniox_no_committed_lines` signal (that
/// stays on the buffer), so the detail's text is what identifies it.
const SONIOX_NO_COMMITTED_LINES: &str = "no transcript lines were produced for";

/// The tail of the *benign* branch of that message, and the only thing that
/// separates it from the other one.
///
/// `report_terminal_state` builds two details behind the same opening. The
/// second fires when `dropped_audio_ms > 0` — audio the send loop could not
/// deliver — and ends `… could not be delivered to Soniox in time)`. That is a
/// real delivery failure, and matching on the shared opening alone classified it
/// as a clean empty session: a leg that lost 40% of its audio and committed
/// nothing would have been waved through.
const SONIOX_COMPLETION_STATE: &str = "(completion state:";

fn is_clean_empty_session(error: &str) -> bool {
    error.contains(SONIOX_NO_COMMITTED_LINES) && error.contains(SONIOX_COMPLETION_STATE)
}

/// Remove the credential from vendor text before anything prints it.
///
/// Every adapter sends the key with its connection (Soniox in the
/// `Authorization` header since LUM-0337, `soniox_connect_request`) and all
/// three copy the vendor's rejection text into `transcription-error` verbatim. A vendor that quotes the offending
/// credential back — `Invalid API key: …`, ordinary API behaviour — would
/// otherwise put it in test stdout, which is exactly what gets pasted into a
/// ticket.
///
/// Truncated echoes are the common form and they come from **both ends**:
/// `sk_ab…` at the front, and the standard masking idiom at the back —
/// `key ending in …9f2c`, `****9f2c`. A suffix is not a prefix, so covering only
/// one end leaves the other in stdout. Every prefix and every suffix long enough
/// to be a credential fragment is replaced, longest first, because a shorter
/// needle would otherwise consume part of a longer echo and leave the rest
/// beside the marker.
///
/// What it deliberately does not cover: a key shorter than `MIN_FRAGMENT` (the
/// loops never run — `require_vendor_key` already rejects empty and no real
/// vendor key is five bytes), a case-folded echo, and a percent- or
/// JSON-escaped one. Those are transformations of the value rather than
/// substrings of it, and chasing them means guessing at encodings; the answer
/// there is to stop printing vendor text, not to add needles.
fn scrub_key(text: &str, api_key: &str) -> String {
    const MIN_FRAGMENT: usize = 6;
    const MARKER: &str = "<redacted-key>";
    let mut cleaned = text.to_string();
    let mut end = api_key.len();
    while end >= MIN_FRAGMENT {
        if api_key.is_char_boundary(end) {
            cleaned = cleaned.replace(&api_key[..end], MARKER);
        }
        end -= 1;
    }
    let mut start = 0;
    while api_key.len() - start >= MIN_FRAGMENT {
        if api_key.is_char_boundary(start) {
            cleaned = cleaned.replace(&api_key[start..], MARKER);
        }
        start += 1;
    }
    cleaned
}

/// Everything between the streamer stopping and the numbers being read: drain
/// the acoustic queue as production does, give the detached error emitters their
/// window, and scrub the credential out of whatever they said.
///
/// The session clock is read on the first line, before any of that. Both waits
/// below are harness bookkeeping and used to land inside `session_elapsed`,
/// which reported 31.9-33.6 s for a 30 s feed.
fn finish_leg(
    live_buffer: &Arc<LiveTranscriptBuffer>,
    started: Instant,
    errors: &Arc<Mutex<Vec<String>>>,
    api_key: &str,
    fed_samples: usize,
) -> LegResult {
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(live_buffer);
    std::thread::sleep(ERROR_SETTLE);
    let reported: Vec<String> = errors
        .lock()
        .unwrap()
        .iter()
        .map(|error| scrub_key(error, api_key))
        .collect();
    LegResult {
        outcome: observe(live_buffer, session_elapsed, acoustic_settled),
        errors: reported,
        fed_ms: (fed_samples as i64) * 1_000 / i64::from(RATE),
    }
}

fn run_soniox(meeting: &str, api_key: String, pcm: &[i16]) -> LegResult {
    let (ring, live_buffer, db) = session_scaffold(meeting);
    let app = tauri::test::mock_app();
    let errors = error_sink(app.handle());
    let handle = Arc::new(super::TranscriptionHandle::new());
    let secret = api_key.clone();
    handle
        .start_soniox(
            app.handle().clone(),
            meeting.to_string(),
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
    feed_realtime(&ring, pcm);
    handle.stop_and_join();
    finish_leg(&live_buffer, started, &errors, &secret, pcm.len())
}

fn run_speechmatics(meeting: &str, api_key: String, pcm: &[i16]) -> LegResult {
    let (ring, live_buffer, db) = session_scaffold(meeting);
    let app = tauri::test::mock_app();
    let errors = error_sink(app.handle());
    let handle = Arc::new(super::TranscriptionHandle::new());
    let secret = api_key.clone();
    handle
        .start_speechmatics(
            app.handle().clone(),
            meeting.to_string(),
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
    feed_realtime(&ring, pcm);
    handle.stop_and_join();
    finish_leg(&live_buffer, started, &errors, &secret, pcm.len())
}

fn run_elevenlabs(meeting: &str, api_key: String, pcm: &[i16]) -> LegResult {
    let (ring, live_buffer, db) = session_scaffold(meeting);
    let app = tauri::test::mock_app();
    let errors = error_sink(app.handle());
    let handle = Arc::new(super::TranscriptionHandle::new());
    let secret = api_key.clone();
    handle
        .start_elevenlabs(
            app.handle().clone(),
            meeting.to_string(),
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
    feed_realtime(&ring, pcm);
    handle.stop_and_join();
    finish_leg(&live_buffer, started, &errors, &secret, pcm.len())
}

/// Positive evidence first: the audio was taken from the ring. Then, and only
/// then, the absence of a vendor complaint.
///
/// This is deliberately the weaker of the two available claims. `sent_audio_ms`
/// is the **tap** clock and production's own field docs say what it cannot do:
/// it advances when a chunk leaves the ring, *before* the chunk is written, so
/// it cannot separate "the send loop never read from the ring" from "the send
/// loop read from the ring and the socket refused the bytes". A session whose
/// socket accepted nothing while the send loop kept draining reads here as a
/// full 30 s — and on the near-silence legs zero rows is the *expected* outcome,
/// so nothing else in the leg contradicts it.
///
/// The stronger claim is [`assert_reached_the_wire`], which only Soniox can
/// make. On Speechmatics and ElevenLabs this is the ceiling of what the harness
/// knows, and the wording says so: audio *taken from the ring*, never audio
/// *delivered*.
///
/// The vendor's own words go to the log — scrubbed of the credential, never
/// verbatim — so a failure reads as "the vendor said this", not as "the harness
/// decided something".
fn assert_vendor_reached(label: &str, result: &LegResult) {
    for error in &result.errors {
        println!("[live-error {label}] {error}");
    }
    // `stream_with_reconnect` swallows every retryable failure, so a run that
    // spent the whole session in backoff reaches Stop, breaks Ok, emits nothing
    // and looks exactly like success. The tap clock is the cheapest thing that
    // separates them — it advances when a chunk leaves the ring, which a session
    // stuck in backoff never does.
    assert!(
        result.outcome.sent_audio_ms > 0,
        "{label} took no audio from the ring at all: the send loop never ran, so nothing this leg \
         gates on means anything"
    );
    assert!(
        result.outcome.sent_audio_ms * 2 >= result.fed_ms,
        "{label} took only {}ms of {}ms from the ring — most of the session went somewhere other \
         than the uplink (reconnect backoff, or a stalled send loop), so its numbers describe a \
         fragment",
        result.outcome.sent_audio_ms,
        result.fed_ms,
    );
    let failures: Vec<&String> = result
        .errors
        .iter()
        .filter(|error| !is_clean_empty_session(error))
        .collect();
    assert!(
        failures.is_empty(),
        "{label} never completed a clean session; the streamer reported: {failures:?}"
    );
}

/// The one claim in this file that the bytes actually left the machine.
///
/// `uplink_wire_audio_ms` is counted after the flush that carried the audio
/// returned Ok (`live_transcript_buffer.rs:77-88`), so it is the accepted-bytes
/// clock rather than the ring-drain clock. Only the Soniox paths record it —
/// `soniox.rs:824` direct, `relay.rs:657` managed. Speechmatics
/// (`speechmatics.rs`) and ElevenLabs (`elevenlabs.rs`) never call
/// `record_uplink_wire`, so on those two vendors this assertion would fire on
/// every healthy run; it is called from the Soniox legs only, and the other six
/// print the field as `not-reported`.
///
/// `None` is therefore not treated as "zero" but as "this vendor path stopped
/// recording it", which on a Soniox leg is itself the failure — the number the
/// leg depends on went missing.
fn assert_reached_the_wire(label: &str, result: &LegResult) {
    let wire = result.outcome.uplink_wire_audio_ms.unwrap_or_else(|| {
        panic!(
            "{label} reported no wire clock at all. Soniox records one on every successful flush \
             (soniox.rs:824), so its absence means the send loop never completed one — or that \
             path stopped persisting it, in which case this leg can no longer tell a delivered \
             session from a refused socket"
        )
    });
    assert!(
        wire * 2 >= result.fed_ms,
        "{label}: the socket accepted only {wire}ms of the {}ms fed ({}ms was taken from the \
         ring). The gap between the tap clock and the wire clock is exactly the audio the send \
         loop read and could not deliver, so this leg's silence is a delivery failure, not a \
         vendor answer",
        result.fed_ms,
        result.outcome.sent_audio_ms,
    );
}

/// Labels start with the vendor, and the wire clock is a Soniox-only fact.
///
/// Matching on the label rather than taking a vendor enum keeps the nine legs
/// reading as one line each, and — unlike a call site an author can forget —
/// the routing itself is offline-testable: see
/// `a_soniox_leg_without_a_wire_clock_fails` and the Speechmatics counterpart
/// beside it.
const SONIOX_LABEL_PREFIX: &str = "soniox";

/// Everything that has to hold before a leg's gate says anything about the
/// product, in one call, because the nine gates below are all *absences* and an
/// absence is only evidence when the thing that would have filled it was
/// working.
///
/// This exists as one function rather than three lines per leg for the reason
/// the review that created it found: `assert_acoustic_engine_was_alive` and
/// [`assert_reached_the_wire`] were both written, both documented as called by
/// every leg, and both called by none of them — the module doc promised three
/// proofs and the compiler was emitting an unused-function warning for two of
/// them. A leg that forgets this call now fails to compile its gate honestly;
/// a leg that forgets one *line* of it fails nothing.
fn assert_leg_is_measurable(label: &str, result: &LegResult) {
    assert_vendor_reached(label, result);
    assert_acoustic_engine_was_alive(label, &result.outcome);
    if label.starts_with(SONIOX_LABEL_PREFIX) {
        assert_reached_the_wire(label, result);
    }
}

/// The product invariant Leg A exists for: no participant may be born from an
/// empty room. Rows and characters stay unasserted on purpose.
///
/// Gated on the engine's own cluster count rather than the UI projection. The
/// projection drops every cluster that owns no committed row, so on a session
/// that commits nothing it reads zero however many participants the local
/// acoustic path minted from the dither — it cannot observe this defect. The
/// projected number is still printed, because it is what a user would have seen.
fn assert_no_speakers_from_noise(vendor: &str, outcome: &SessionOutcome) {
    println!(
        "[live-speakers {vendor}] engine={} projected_durable={}",
        outcome.engine_speakers, outcome.durable_speakers,
    );
    assert_eq!(
        outcome.engine_speakers, 0,
        "{vendor} originated {} speaker cluster(s) from near-silence — the engine invented a participant nobody spoke as",
        outcome.engine_speakers,
    );
}

/// The product invariant Leg B exists for. Fewer speakers than truth under bad
/// gain is a recognition loss and a measurement; *more* than truth is the
/// product defect, because it puts people in the meeting who were never there.
fn assert_no_extra_people(vendor: &str, outcome: &SessionOutcome, truth_speakers: usize) {
    assert!(
        outcome.durable_speakers <= truth_speakers,
        "{vendor} surfaced {} durable speakers for {truth_speakers} real ones — bad gain manufactured participants",
        outcome.durable_speakers,
    );
}

// ---------------------------------------------------------------------------
// Input-shape guards — cheap, offline, and non-ignored.
//
// Every paid leg below is only as good as the samples it feeds. These run in
// the ordinary suite so that a condition leg can never come back green while
// having quietly streamed clean audio, an all-zero buffer, or a wrapped one.
// ---------------------------------------------------------------------------

#[test]
fn near_silence_is_low_level_dither_and_not_a_zero_buffer() {
    let pcm = near_silence(CONDITION_SECONDS);
    let input = profile(&pcm);
    assert_eq!(input.samples, CONDITION_SECONDS * RATE as usize);
    assert_eq!(input.peak, DITHER_PEAK, "dither must reach its stated peak");
    // An empty room with the mic on, not a mixing desk: loud enough to reach the
    // embedder (asserted separately below), quiet enough that a vendor VAD is
    // being asked about room tone.
    assert!(
        input.rms_dbfs < -45.0 && input.rms_dbfs > -53.0,
        "near-silence must sit near -49 dBFS, got {:.1}",
        input.rms_dbfs
    );
    // A zero buffer is the degenerate case this leg exists to avoid: it lets a
    // VAD short-circuit on a signal no real microphone produces.
    assert!(
        input.nonzero * 10 > pcm.len() * 9,
        "near-silence must be a live signal, not a zero buffer: only {} of {} samples are nonzero",
        input.nonzero,
        pcm.len()
    );
}

/// The guard that decides whether Leg A is a gate or an arithmetic identity.
///
/// Below [`EMBED_SILENCE_FLOOR_RMS`] `embed_turn_16k` returns `Ok(None)`, the
/// only acoustic origination site (`speaker_engine/mod.rs:894`) requires an
/// embedding, and `engine_speakers == 0` therefore holds on every build and
/// every engine — the leg would be paying three vendors to observe a fact about
/// a comparison operator. This test is what stops that being true silently: it
/// fails if the dither drops, if the floor rises, or if the two stop being
/// compared on the same scale.
#[test]
fn near_silence_sits_above_the_embedder_silence_floor() {
    let input = profile(&near_silence(CONDITION_SECONDS));
    let floor = f64::from(EMBED_SILENCE_FLOOR_RMS);
    assert!(
        input.rms > floor,
        "near-silence at {:.5} ({:.1} dBFS) is below the embedder's silence floor {floor:.5} \
         ({:.1} dBFS): no embedding is produced, so the local acoustic engine cannot originate a \
         speaker whatever it does and `engine_speakers == 0` gates on nothing",
        input.rms,
        input.rms_dbfs,
        silence_floor_dbfs(),
    );
    // Margin, not a coin flip: the floor is compared per *turn*, and a turn is a
    // window of this signal rather than all 30 s of it, so a level that only
    // just clears the floor in aggregate can fall under it window by window.
    assert!(
        input.rms_dbfs - silence_floor_dbfs() > 3.0,
        "only {:.1} dB of margin over the silence floor — too close for a per-window comparison",
        input.rms_dbfs - silence_floor_dbfs(),
    );
}

/// The other half of the same relationship, and the reason the quiet legs are
/// documented as measurements rather than gates. If this ever fails, the module
/// doc's "which half of Leg B is a gate" section has become false.
#[test]
fn quiet_variant_sits_below_the_embedder_silence_floor() {
    let (source, _) = fixture_seconds(CONDITION_SECONDS);
    let quiet = profile(&attenuated(&source));
    let floor = f64::from(EMBED_SILENCE_FLOOR_RMS);
    assert!(
        quiet.rms < floor,
        "the quiet variant at {:.5} ({:.1} dBFS) now reaches the embedder: the quiet legs are no \
         longer measurement-only and the module doc says they are",
        quiet.rms,
        quiet.rms_dbfs,
    );
    // And the clipped variant is nowhere near it — that is why it is the half of
    // Leg B that genuinely exercises the roster gate.
    let clipped = profile(&saturated(&source));
    assert!(
        clipped.rms > floor * 10.0,
        "the clipped variant must clear the silence floor by an order of magnitude, got {:.5}",
        clipped.rms,
    );
}

#[test]
fn quiet_variant_is_two_percent_of_the_fixture_and_still_speech() {
    let (pcm, _) = fixture_seconds(CONDITION_SECONDS);
    let source = profile(&pcm);
    let quiet = profile(&attenuated(&pcm));
    assert!(
        (quiet.rms_dbfs - (source.rms_dbfs - 34.0)).abs() < 2.0,
        "2% amplitude is ~34 dB of attenuation; source {:.1} dBFS became {:.1} dBFS",
        source.rms_dbfs,
        quiet.rms_dbfs
    );
    // Quiet, not destroyed: if attenuation flattened the signal to zero the leg
    // would be measuring silence and Leg A would already cover it.
    assert!(quiet.peak > 0 && quiet.nonzero > pcm.len() / 4);
    assert_eq!(quiet.saturated, 0);
}

#[test]
fn loud_variant_saturates_and_hard_clamps_without_wrapping() {
    let (pcm, _) = fixture_seconds(CONDITION_SECONDS);
    let loud = saturated(&pcm);
    let input = profile(&loud);
    assert!(
        input.saturated > pcm.len() / 100,
        "the loud variant must genuinely clip, only {} of {} samples hit the rails",
        input.saturated,
        pcm.len()
    );
    // The failure this guards is a wrap: a sample that overflowed would come
    // back with the opposite sign, which measures an arithmetic bug and not
    // clipping. Every over-range sample must be the rail on its own side.
    for (source, amplified) in pcm.iter().zip(loud.iter()) {
        let scaled = i32::from(*source) * CLIP_GAIN;
        if scaled > i32::from(i16::MAX) {
            assert_eq!(*amplified, i16::MAX, "positive overflow wrapped");
        } else if scaled < i32::from(i16::MIN) {
            assert_eq!(*amplified, i16::MIN, "negative overflow wrapped");
        } else {
            assert_eq!(i32::from(*amplified), scaled, "in-range sample altered");
        }
    }
}

#[test]
fn the_error_sink_observes_an_emission_well_inside_the_settle_window() {
    // The positive control for the arm six of the nine legs rest on. Their
    // "the vendor never complained" is an *absence*, and it is only evidence if
    // a complaint would have arrived: `emit_nonblocking` posts from a detached
    // thread nobody joins, and `app.listen` on a `mock_app` has to receive it
    // within `ERROR_SETTLE`. Nothing pinned that. If delivery ever stopped
    // working here every one of those legs would keep passing, silently.
    //
    // It also turns `ERROR_SETTLE` from an asserted margin into a measured one:
    // the assertion below fails if delivery ever needs more than a third of the
    // window, which is the warning a machine slow enough to break the legs
    // would give first.
    let app = tauri::test::mock_app();
    let errors = error_sink(app.handle());
    let started = Instant::now();
    super::live_common::emit_nonblocking(
        app.handle(),
        "transcription-error",
        "synthetic complaint".to_string(),
    );
    let mut observed = None;
    while started.elapsed() < ERROR_SETTLE {
        if let Some(first) = errors.lock().unwrap().first() {
            observed = Some((first.clone(), started.elapsed()));
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let (payload, took) = observed.unwrap_or_else(|| {
        panic!(
            "the sink saw nothing in {ERROR_SETTLE:?}: every leg that gates on an absent \
             complaint is gating on a listener that does not deliver"
        )
    });
    assert!(
        payload.contains("synthetic complaint"),
        "the sink saw something other than the emission: {payload}"
    );
    assert!(
        took * 3 < ERROR_SETTLE,
        "delivery took {took:?} of the {ERROR_SETTLE:?} window — the margin the paid legs \
         depend on is gone before the window is"
    );
}

#[test]
fn vendor_error_text_never_carries_the_credential() {
    // Synthetic throughout. A real key is never written, printed, or asserted
    // against here.
    let key = "sk-synthetic-0123456789abcdef";
    let quoted = format!("soniox error invalid_api_key: Invalid API key: {key}");
    let cleaned = scrub_key(&quoted, key);
    assert!(
        !cleaned.contains(key) && cleaned.contains("<redacted-key>"),
        "a quoted-back credential must not survive into stdout: {cleaned}"
    );
    // Vendors usually echo a truncated form, which a whole-string replace misses.
    let truncated = format!("elevenlabs auth_error: key {}... rejected", &key[..12]);
    let cleaned = scrub_key(&truncated, key);
    assert!(
        !cleaned.contains(&key[..12]),
        "a truncated echo is still a credential fragment: {cleaned}"
    );
    // The other end of the same idiom, and the one a prefix-only scrub let
    // through: `key ending in …9f2c`, `****9f2c`. Without the suffix loop this
    // assertion is the only one in this test that fails.
    let tail = &key[key.len() - 8..];
    let masked = format!("soniox error unauthorized: key ending in ...{tail} was rejected");
    let cleaned = scrub_key(&masked, key);
    assert!(
        !cleaned.contains(tail),
        "a trailing echo is a credential fragment too: {cleaned}"
    );
    // Text that never contained the key must come through untouched, or the log
    // stops being the vendor's own words.
    assert_eq!(
        scrub_key("Speechmatics: quota exceeded", key),
        "Speechmatics: quota exceeded"
    );
}

#[test]
fn a_clean_empty_soniox_session_is_told_apart_from_a_real_failure() {
    // Both details `report_terminal_state` can build (soniox.rs:1172-1185), as
    // the listener sees them: JSON string payloads.
    let benign =
        "\"no transcript lines were produced for 30s of audio (completion state: complete)\"";
    assert!(
        is_clean_empty_session(benign),
        "a correct near-silence session must not be read as a vendor failure"
    );
    // The other branch of the same message. It fires when `dropped_audio_ms > 0`
    // — audio the send loop could not hand to the vendor — so the leg measured a
    // fraction of what it fed and must not be certified.
    let dropped = "\"no transcript lines were produced for 30s of audio (12s could not be \
                   delivered to Soniox in time)\"";
    assert!(
        !is_clean_empty_session(dropped),
        "undelivered audio is a real failure and shares its opening with the benign case"
    );
    assert!(
        !is_clean_empty_session("\"soniox error invalid_api_key: unauthorized\""),
        "a real vendor failure must still fail the leg"
    );
    assert!(!is_clean_empty_session(
        "\"Speechmatics: recognition timed out\""
    ));
}

/// A synthetic outcome, so the gates the paid legs rely on can be watched firing
/// without buying a vendor session. Every gate in this file has a test that
/// makes it fail; a gate nobody has seen fail is a gate nobody has tested.
fn synthetic_outcome(
    sent_audio_ms: i64,
    engine_speakers: usize,
    durable_speakers: usize,
) -> SessionOutcome {
    SessionOutcome {
        rows: 0,
        characters: 0,
        unattributed_rows: 0,
        durable_speakers,
        engine_speakers,
        sent_audio_ms,
        // A healthy session by default, so each test below breaks exactly one
        // thing and the gate that fires is unambiguous.
        uplink_wire_audio_ms: Some(sent_audio_ms),
        dropped_audio_ms: 0,
        worker_started: true,
        embedder_loaded: true,
        acoustic_settled: true,
        session_elapsed: Duration::from_secs(CONDITION_SECONDS as u64),
    }
}

fn synthetic_leg(sent_audio_ms: i64, errors: &[&str]) -> LegResult {
    LegResult {
        outcome: synthetic_outcome(sent_audio_ms, 0, 0),
        errors: errors.iter().map(|error| (*error).to_string()).collect(),
        fed_ms: (CONDITION_SECONDS as i64) * 1_000,
    }
}

#[test]
#[should_panic(expected = "took no audio from the ring at all")]
fn a_leg_that_never_reached_the_vendor_fails_however_quiet_it_was() {
    // The exact shape that passed before: every reconnect attempt failed for a
    // retryable reason, so nothing was emitted, no row arrived, and "no speaker
    // was invented" was true of a session that sent nothing.
    assert_vendor_reached("synthetic", &synthetic_leg(0, &[]));
}

#[test]
#[should_panic(expected = "most of the session went somewhere other than the uplink")]
fn a_leg_that_spent_most_of_the_session_in_backoff_fails() {
    assert_vendor_reached("synthetic", &synthetic_leg(4_000, &[]));
}

#[test]
fn a_clean_empty_soniox_session_still_counts_as_reaching_the_vendor() {
    // Positive control for the filter: this leg did everything right.
    assert_vendor_reached(
        "synthetic",
        &synthetic_leg(
            30_000,
            &["\"no transcript lines were produced for 30s of audio (completion state: complete)\""],
        ),
    );
}

#[test]
#[should_panic(expected = "never completed a clean session")]
fn a_real_vendor_error_still_fails_the_leg() {
    assert_vendor_reached(
        "synthetic",
        &synthetic_leg(30_000, &["\"soniox error unauthorized: bad credential\""]),
    );
}

#[test]
#[should_panic(expected = "never completed a clean session")]
fn a_session_that_could_not_deliver_its_audio_fails_the_leg() {
    // Shares its opening with the benign empty session, so a classifier that
    // matched only that opening certified a leg that lost 12s of its audio.
    assert_vendor_reached(
        "synthetic",
        &synthetic_leg(
            30_000,
            &[
                "\"no transcript lines were produced for 30s of audio (12s could not be delivered \
               to Soniox in time)\"",
            ],
        ),
    );
}

#[test]
#[should_panic(expected = "originated 1 speaker cluster(s) from near-silence")]
fn a_cluster_minted_from_noise_fails_even_though_it_owns_no_row() {
    // The defect the old projection-based gate could not see: the engine holds a
    // cluster, no row was ever committed, so `durable_speakers` is 0.
    assert_no_speakers_from_noise("Synthetic", &synthetic_outcome(30_000, 1, 0));
}

#[test]
#[should_panic(expected = "the embedding model never loaded")]
fn a_leg_whose_embedder_never_loaded_fails_instead_of_certifying_a_zero() {
    // The failure the whole suite is worth nothing under: no ONNX model, so
    // every speaker number is zero on any input and all nine gates pass while
    // nine paid sessions measure nothing.
    let mut result = synthetic_leg(30_000, &[]);
    result.outcome.embedder_loaded = false;
    assert_leg_is_measurable("speechmatics near-silence", &result);
}

#[test]
#[should_panic(expected = "the acoustic pipeline did not settle")]
fn a_leg_whose_pipeline_never_settled_fails_instead_of_reporting_a_lower_bound() {
    // An unsettled drain leaves every number a lower bound, and every gate here
    // passes more easily on one — the bias the drain was added to remove,
    // re-entering through a timeout.
    let mut result = synthetic_leg(30_000, &[]);
    result.outcome.acoustic_settled = false;
    assert_leg_is_measurable("speechmatics quiet", &result);
}

#[test]
#[should_panic(expected = "reported no wire clock at all")]
fn a_soniox_leg_without_the_accepted_bytes_clock_fails() {
    let mut result = synthetic_leg(30_000, &[]);
    result.outcome.uplink_wire_audio_ms = None;
    assert_leg_is_measurable("soniox clipped", &result);
}

#[test]
#[should_panic(expected = "the socket accepted only")]
fn a_soniox_leg_whose_socket_took_only_a_fragment_fails() {
    // The tap clock reads a full session while the socket refused the bytes.
    // This is the one leg shape `sent_audio_ms` alone cannot tell from success.
    let mut result = synthetic_leg(30_000, &[]);
    result.outcome.uplink_wire_audio_ms = Some(4_000);
    assert_leg_is_measurable("soniox quiet", &result);
}

#[test]
fn the_wire_clock_is_demanded_of_soniox_and_of_nobody_else() {
    // `record_uplink_wire` is called only on the Soniox paths (`soniox.rs:824`
    // direct, `relay.rs:657` managed), so demanding the clock of the other two
    // would fail every healthy run. Same outcome, different label: the routing
    // in `assert_leg_is_measurable` is what is under test, and it is the half a
    // missing call site would silently take away.
    let mut result = synthetic_leg(30_000, &[]);
    result.outcome.uplink_wire_audio_ms = None;
    assert_leg_is_measurable("speechmatics clipped", &result);
    assert_leg_is_measurable("elevenlabs near-silence", &result);
}

#[test]
#[should_panic(expected = "surfaced 5 durable speakers for 4 real ones")]
fn a_roster_larger_than_the_truth_fails_the_bad_gain_legs() {
    // The gate six of the nine paid legs rest on, and the only one that had
    // never been seen to fire. Five durable speakers against a four-reader
    // fixture is the product defect Leg B exists for: bad gain split one voice
    // into two and put a person in the meeting who was never there.
    assert_no_extra_people("Synthetic", &synthetic_outcome(30_000, 5, 5), 4);
}

// ---------------------------------------------------------------------------
// Leg A — near-silence. One paid session per vendor.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_near_silence_invents_no_speakers() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let pcm = near_silence(CONDITION_SECONDS);
    report_input("soniox near-silence", &profile(&pcm));
    let result = run_soniox("live-soniox-near-silence", api_key, &pcm);
    report("soniox near-silence", &result.outcome, 0);
    assert_leg_is_measurable("soniox near-silence", &result);
    assert_no_speakers_from_noise("Soniox", &result.outcome);
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_near_silence_invents_no_speakers() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let pcm = near_silence(CONDITION_SECONDS);
    report_input("speechmatics near-silence", &profile(&pcm));
    let result = run_speechmatics("live-speechmatics-near-silence", api_key, &pcm);
    report("speechmatics near-silence", &result.outcome, 0);
    assert_leg_is_measurable("speechmatics near-silence", &result);
    assert_no_speakers_from_noise("Speechmatics", &result.outcome);
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_near_silence_invents_no_speakers() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    let pcm = near_silence(CONDITION_SECONDS);
    report_input("elevenlabs near-silence", &profile(&pcm));
    let result = run_elevenlabs("live-elevenlabs-near-silence", api_key, &pcm);
    report("elevenlabs near-silence", &result.outcome, 0);
    assert_leg_is_measurable("elevenlabs near-silence", &result);
    assert_no_speakers_from_noise("ElevenLabs", &result.outcome);
}

// ---------------------------------------------------------------------------
// Leg B — bad gain, two variants per vendor.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_very_quiet_gain() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let (source, truth_speakers) = fixture_seconds(CONDITION_SECONDS);
    let pcm = attenuated(&source);
    report_input("soniox quiet", &profile(&pcm));
    let result = run_soniox("live-soniox-quiet", api_key, &pcm);
    report("soniox quiet", &result.outcome, truth_speakers);
    assert_leg_is_measurable("soniox quiet", &result);
    assert_no_extra_people("Soniox", &result.outcome, truth_speakers);
}

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_clipped_gain() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let (source, truth_speakers) = fixture_seconds(CONDITION_SECONDS);
    let pcm = saturated(&source);
    report_input("soniox clipped", &profile(&pcm));
    let result = run_soniox("live-soniox-clipped", api_key, &pcm);
    report("soniox clipped", &result.outcome, truth_speakers);
    assert_leg_is_measurable("soniox clipped", &result);
    assert_no_extra_people("Soniox", &result.outcome, truth_speakers);
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_very_quiet_gain() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (source, truth_speakers) = fixture_seconds(CONDITION_SECONDS);
    let pcm = attenuated(&source);
    report_input("speechmatics quiet", &profile(&pcm));
    let result = run_speechmatics("live-speechmatics-quiet", api_key, &pcm);
    report("speechmatics quiet", &result.outcome, truth_speakers);
    assert_leg_is_measurable("speechmatics quiet", &result);
    assert_no_extra_people("Speechmatics", &result.outcome, truth_speakers);
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_clipped_gain() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (source, truth_speakers) = fixture_seconds(CONDITION_SECONDS);
    let pcm = saturated(&source);
    report_input("speechmatics clipped", &profile(&pcm));
    let result = run_speechmatics("live-speechmatics-clipped", api_key, &pcm);
    report("speechmatics clipped", &result.outcome, truth_speakers);
    assert_leg_is_measurable("speechmatics clipped", &result);
    assert_no_extra_people("Speechmatics", &result.outcome, truth_speakers);
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_very_quiet_gain() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    let (source, truth_speakers) = fixture_seconds(CONDITION_SECONDS);
    let pcm = attenuated(&source);
    report_input("elevenlabs quiet", &profile(&pcm));
    let result = run_elevenlabs("live-elevenlabs-quiet", api_key, &pcm);
    report("elevenlabs quiet", &result.outcome, truth_speakers);
    assert_leg_is_measurable("elevenlabs quiet", &result);
    assert_no_extra_people("ElevenLabs", &result.outcome, truth_speakers);
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_clipped_gain() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    let (source, truth_speakers) = fixture_seconds(CONDITION_SECONDS);
    let pcm = saturated(&source);
    report_input("elevenlabs clipped", &profile(&pcm));
    let result = run_elevenlabs("live-elevenlabs-clipped", api_key, &pcm);
    report("elevenlabs clipped", &result.outcome, truth_speakers);
    assert_leg_is_measurable("elevenlabs clipped", &result);
    assert_no_extra_people("ElevenLabs", &result.outcome, truth_speakers);
}
