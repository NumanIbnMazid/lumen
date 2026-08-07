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
//! Every leg is `#[ignore]`d, because each run spends the owner's money. Spend
//! needs a positive signal from the operator ([`vendor_key`]); a leg that was
//! asked for and cannot find its key **panics**, because at that point the run
//! was requested explicitly and a green summary that measured nothing is worse
//! than a red one.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::audio::AudioRingBuffer;
use crate::cloud::types::LiveCredentialRenewal;
use crate::db::DbHandle;
use crate::ipc::settings::LiveTranscriptUplinkSettings;
use crate::live_transcript_buffer::LiveTranscriptBuffer;

pub(super) const RATE: u32 = 16_000;
/// The whole labelled fixture: four readers of 8.000 s each. [`fixture_seconds`]
/// asserts the fixture is at least as long as it is asked for, so this constant
/// cannot drift away from the audio without a failure.
const SESSION_SECONDS: usize = 32;

/// What production waits for between "the streamer stopped" and "read the
/// roster": `ipc/recording.rs:424-430`. Same value, because the harness claims
/// to report what the product would have shown. Cited again on
/// [`settle_acoustic`], which must stay the same span.
const ACOUSTIC_DRAIN_TIMEOUT: Duration = Duration::from_secs(45);

pub(super) fn uplink() -> LiveTranscriptUplinkSettings {
    LiveTranscriptUplinkSettings {
        skip_to_live_enabled: false,
        max_ring_seconds: 4.0,
        skip_after_seconds: 1.0,
        skip_keep_ms: 2_000,
    }
}

/// Opt-in for the dotenv fallback. Spending the owner's money is an
/// entitlement, and an entitlement needs a positive signal — not the mere
/// presence of a file that every populated dev tree has.
const SPEND_OPT_IN: &str = "LUMEN_LIVE_VENDOR_LEGS";

/// The dotenv files this repository already loads, in the order
/// `scripts/lib/load-dotenv.sh` loads them: later files override earlier ones.
const DOTENV_FILES: [&str; 3] = [".env", "apps/desktop/.env", "apps/desktop/src-tauri/.env"];

/// The vendor key for `name`, from the process environment or — only when the
/// paid legs have been explicitly enabled — from this repository's dotenv files.
///
/// The thin wrapper: it supplies the real environment and the real file paths to
/// [`resolve_vendor_key`], which holds the decision and is what the tests drive.
/// Keeping the two apart is deliberate — the rule below decides whether money is
/// spent, and a rule that can only be exercised by mutating the process
/// environment is a rule nothing tests.
///
/// The value is returned, never printed, and never put into the process
/// environment, so it cannot leak into a child's `/proc` view. Vendor text that
/// might quote it back is scrubbed before printing —
/// [`super::live_vendor_conditions`].
pub(super) fn vendor_key(name: &str) -> Option<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files: Vec<PathBuf> = DOTENV_FILES
        .iter()
        .map(|relative| root.join(relative))
        .collect();
    resolve_vendor_key(|key| std::env::var(key).ok(), &files, name)
}

/// The spend rule itself: environment first, dotenv files only on an explicit
/// opt-in.
///
/// Precedence, and why each step is what it is:
///
/// * A non-empty `name` in `env_lookup` wins: that is the operator speaking
///   directly.
/// * An **empty** `name` in `env_lookup` means *this vendor is off*, and stops
///   there. `LUMEN_SONIOX_API_KEY= cargo test … -- --ignored` is the ordinary
///   way to disable one vendor, and a fallback that read the file anyway would
///   spend money against an explicit instruction not to.
/// * **Every** source requires `LUMEN_LIVE_VENDOR_LEGS=1`, the exported
///   environment included, so a bare `cargo test -- --ignored` on a dev machine
///   cannot bill the owner unprompted however their shell is set up. Gating the
///   files alone left the commoner path open: a key exported for a probe or by
///   a shell rc was consent enough, and nothing on the command line said money
///   was about to be spent.
/// * The file fallback exists at all because the documented procedure ("with
///   the three vendor keys already loaded securely in the environment") assumes
///   a shell that can export them, and a session whose permission layer refuses
///   shell substitution cannot.
/// * Among the files, the last one that assigns `name` wins, and a final
///   assignment to nothing disables the key rather than falling back to an
///   earlier file.
///
/// Each file is *parsed* exactly as `scripts/lib/load-dotenv.sh` parses it —
/// `export KEY=value` accepted, exactly one surrounding quote pair stripped,
/// comments and blank lines skipped, the last assignment in a file winning even
/// when it is blank — and the files are read in the same order. A harness that
/// authenticates with a different value than every other tool here is a trap:
/// its only symptom is an auth rejection.
///
/// Precedence against the environment is **not** the shell loader's, and the
/// difference is intentional. The script `export`s every assignment
/// unconditionally (`load-dotenv.sh:37-38`), so a file overwrites a variable the
/// operator had already exported; here the environment wins and an empty
/// environment value stops the lookup dead. A tool that loads a dotenv file is
/// doing what it was asked to do; a test harness that spends money must not
/// override the operator's own instruction not to.
fn resolve_vendor_key(
    env_lookup: impl Fn(&str) -> Option<String>,
    files: &[PathBuf],
    name: &str,
) -> Option<String> {
    let from_env = match env_lookup(name) {
        // Set but empty: explicitly disabled. Do not fall through to the file,
        // and do not let the opt-in below revive it.
        Some(value) if value.is_empty() => return None,
        other => other,
    };
    // The opt-in gates *every* source, not only the files. It used to gate the
    // files alone, which meant an operator who had exported a vendor key for
    // some other reason — a probe, a previous session, a shell rc — billed all
    // twelve legs from a bare `cargo test -- --ignored` with no statement of
    // intent anywhere on the command line. Two independent switches must be
    // thrown to spend money: `--ignored`, and this.
    if env_lookup(SPEND_OPT_IN).as_deref() != Some("1") {
        return None;
    }
    if let Some(from_env) = from_env {
        return Some(from_env);
    }
    let mut resolved: Option<String> = None;
    for path in files {
        if let Some(value) = dotenv_value(path, name) {
            resolved = Some(value);
        }
    }
    resolved.filter(|value| !value.is_empty())
}

/// The last assignment of `name` in one dotenv file, or `None` when the file
/// has none (or does not exist).
///
/// An assignment to nothing returns `Some("")` rather than `None`, so that a
/// blanked last line overrides both an earlier line and an earlier file — the
/// shell loader's behaviour, and the one an operator disabling a key expects.
fn dotenv_value(path: &Path, name: &str) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut found = None;
    // Line by line rather than `read_to_string`: every other secret in the file
    // is none of this process's business and need not be resident in its heap.
    for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // `export KEY=value` is an assignment to `KEY`, not to `export KEY`.
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != name {
            continue;
        }
        // No early exit on an empty value: the last assignment wins even when
        // it is blank, because blanking the last line is how a key is disabled.
        found = Some(strip_one_quote_pair(value.trim()).to_string());
    }
    found
}

/// Strip exactly one matching pair of surrounding quotes, as the shell loader
/// does. `trim_matches` would take any number of either quote from either end,
/// so it truncates a secret that legitimately ends in `"` or `'`.
fn strip_one_quote_pair(value: &str) -> &str {
    for quote in ['"', '\''] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

/// The key for a leg that has already been asked for by name.
///
/// These legs are `#[ignore]`d, so reaching this function means an operator
/// typed `--ignored`. A missing key is then operator error, not a reason to
/// succeed: printing `skip:` and returning leaves cargo exiting zero on a run
/// that measured nothing, which is the exact shape of false evidence this
/// harness exists to remove.
pub(super) fn require_vendor_key(name: &str) -> String {
    vendor_key(name).unwrap_or_else(|| {
        panic!(
            "{}",
            missing_key_message(name, std::env::var(SPEND_OPT_IN).ok().as_deref())
        )
    })
}

/// Why the key could not be found, in the operator's own terms.
///
/// `opt_in` is what the process environment holds for [`SPEND_OPT_IN`] —
/// `None` for unset, `Some(value)` otherwise — and the message quotes it back.
/// The rule accepts the exact string `1` and nothing else, so
/// `LUMEN_LIVE_VENDOR_LEGS=true` disables the file fallback while looking to the
/// operator like it enabled it. A panic that names only the variable sends them
/// to check a file that was never read; one that names the value they set ends
/// the search on the first line.
///
/// Separate from the panic so it can be read by a test without mutating the
/// process environment every other test in this binary shares.
fn missing_key_message(name: &str, opt_in: Option<&str>) -> String {
    let opt_in_state = match opt_in {
        Some("1") => format!(
            "{SPEND_OPT_IN}=1, so the environment and the {DOTENV_FILES:?} fallback were both \
             consulted and neither held a value"
        ),
        Some(other) => format!(
            "{SPEND_OPT_IN} is set to {other:?}, which is not the exact string \"1\", so no \
             source was consulted — not the dotenv files, and not an exported key either"
        ),
        None => format!(
            "{SPEND_OPT_IN} is unset, so no source was consulted — an exported key is not \
             consent to spend on its own"
        ),
    };
    format!(
        "{name} is not available, so this paid leg cannot run. Set {SPEND_OPT_IN}=1 and either \
         export {name} or put it in one of {DOTENV_FILES:?} — {opt_in_state}. An empty {name} in \
         the environment means the vendor is deliberately disabled; deselect the leg instead of \
         running it."
    )
}

/// Four committed CC BY 4.0 readers in turn — a labelled multi-speaker meeting
/// with exact truth, not a single continuous voice.
fn fixture() -> (Vec<i16>, usize) {
    fixture_seconds(SESSION_SECONDS)
}

/// The same labelled fixture, truncated to `seconds`. Vendor spend scales with
/// session length, so the condition legs buy a shorter slice of the identical
/// audio rather than a different recording — same truth, same readers, same
/// turn order, so their numbers stay comparable with the baseline legs.
///
/// A fixture shorter than `seconds` is a failure, not a shorter session:
/// `truncate` is a no-op on a vector that is already short, so without the
/// assertion below a leg asking for more audio than exists would quietly stream
/// less and report the length it asked for.
///
/// The truth count is derived from where the truncation lands, not from the
/// number of files read. The readers are concatenated, so a slice shorter than
/// the whole fixture simply does not contain the later ones — returning 4 for a
/// 20 s slice would hand every gate a truth it can never reach and make
/// `durable <= truth` pass on a roster that is one participant too large.
pub(super) fn fixture_seconds(seconds: usize) -> (Vec<i16>, usize) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/audio/librispeech");
    let readers = ["1089.wav", "1188.wav", "121.wav", "1221.wav"];
    let mut pcm: Vec<i16> = Vec::new();
    let mut reader_starts: Vec<usize> = Vec::with_capacity(readers.len());
    for name in readers {
        reader_starts.push(pcm.len());
        let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
        assert_eq!(reader.spec().sample_rate, RATE, "fixture rate");
        pcm.extend(reader.samples::<i16>().map(|s| s.expect("pcm")));
    }
    let wanted = seconds * RATE as usize;
    assert!(
        pcm.len() >= wanted,
        "the fixture holds {:.1}s of audio but {seconds}s was asked for; a session cannot be \
         longer than its recording, and reporting the requested length would be a lie",
        pcm.len() as f64 / f64::from(RATE),
    );
    pcm.truncate(wanted);
    let truth_speakers = reader_starts
        .iter()
        .filter(|start| **start < wanted)
        .count();
    (pcm, truth_speakers)
}

/// Feed the ring at true realtime pace, exactly as the mixer would.
///
/// Bursting would let a vendor batch the whole meeting and report numbers no
/// user will ever see; the point of this harness is the timing.
pub(super) fn feed_realtime(ring: &Arc<AudioRingBuffer>, pcm: &[i16]) {
    feed_realtime_observed(ring, pcm, |_| {});
}

/// As [`feed_realtime`], calling `observe` every 250 ms of fed audio.
///
/// The final state of a session cannot show the defect users actually report:
/// words appearing under one speaker and moving to another line once
/// attribution resolves. That is a property of the *sequence* of snapshots, so
/// capturing it needs a hook while the audio is still being fed (LUM-0202).
pub(super) fn feed_realtime_observed(
    ring: &Arc<AudioRingBuffer>,
    pcm: &[i16],
    mut observe: impl FnMut(Duration),
) {
    let tick = RATE as usize / 50; // 20 ms, the mixer's cadence
    let started = Instant::now();
    for (index, chunk) in pcm.chunks(tick).enumerate() {
        ring.push(chunk);
        if index % 12 == 11 {
            observe(started.elapsed());
        }
        let target = Duration::from_millis(((index + 1) * 20) as u64);
        if let Some(wait) = target.checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    observe(started.elapsed());
}

/// Wait for the acoustic queue exactly as production does before reading the
/// roster (`ipc/recording.rs:424-430`), and report whether it settled.
///
/// A buffer that is still working reads low: queued embedding jobs are not yet
/// applied, `acoustic_finalized` stays false, which keeps the
/// `settled_before_ms` watermark active in `snapshot_speakers_for_ui_limited`
/// and discards evidence near the end of the session. Every gate in these legs
/// is one-sided in the direction undercounting helps
/// (`engine_speakers == 0`, `durable_speakers <= truth`), so an unsettled buffer
/// biases all of them toward passing.
///
/// Which is why the return value is not advisory. A timeout re-enters that bias
/// through the back door — the numbers below become a lower bound, every gate
/// passes more easily on a lower bound, and the leg reports `ok` having measured
/// nothing. Callers must fail on `false`; a printed warning beside a green leg
/// is exactly the shape of false evidence this harness exists to remove.
#[must_use]
pub(super) fn settle_acoustic(live_buffer: &Arc<LiveTranscriptBuffer>) -> bool {
    let settled = live_buffer.drain_embedding_pipeline(ACOUSTIC_DRAIN_TIMEOUT);
    if !settled {
        println!(
            "[live-drain] acoustic pipeline did not settle within {ACOUSTIC_DRAIN_TIMEOUT:?}; \
             the speaker numbers below are a lower bound and this leg measured nothing"
        );
    }
    settled
}

/// What the product would have shown, summarised.
pub(super) struct SessionOutcome {
    pub(super) rows: usize,
    pub(super) characters: usize,
    pub(super) unattributed_rows: usize,
    pub(super) durable_speakers: usize,
    /// Clusters the **engine** holds, before the UI projection drops the ones
    /// that own no committed row (`snapshot_speakers` vs
    /// `snapshot_speakers_for_ui`). On a session that commits nothing the
    /// projected count is zero by construction, so this is the only number that
    /// can see a participant minted from noise.
    pub(super) engine_speakers: usize,
    /// Audio the send loop **took from the ring**, from the turn tap
    /// (`live_transcript_buffer.rs:759-771`). Zero means the send loop never
    /// ran, which every "nothing was invented" claim here depends on not being
    /// the case.
    ///
    /// This is the tap clock, and production's own field docs say what it
    /// cannot do: it advances when a chunk leaves the ring, *before* it is
    /// written, so on its own it cannot separate "the send loop never read from
    /// the ring" from "the send loop read from the ring and the socket refused
    /// the bytes". Read it as evidence the harness reached the uplink, not as
    /// evidence the vendor received anything. For that, see
    /// [`Self::uplink_wire_audio_ms`].
    pub(super) sent_audio_ms: i64,
    /// Audio the vendor socket **accepted**, counted after the flush that
    /// carried it returned Ok (`live_transcript_buffer.rs:77-88`). This is the
    /// wire clock, and the only number in this struct that can say the bytes
    /// left the machine.
    ///
    /// `None` means no uplink reported one, which is not the same as zero: only
    /// `soniox.rs:824` (direct) and `relay.rs:657` (managed) record it.
    /// Speechmatics and ElevenLabs never populate it, so a leg on those vendors
    /// has the tap clock and nothing better.
    pub(super) uplink_wire_audio_ms: Option<i64>,
    /// Audio the send loop could not hand to the vendor in time. Printed on
    /// every leg because `sent_audio_ms` says nothing about it, and a leg that
    /// lost a third of its audio measured a third less than it claims.
    pub(super) dropped_audio_ms: i64,
    /// Whether the embedding worker thread started and whether it actually
    /// loaded the ONNX model (`embedding_worker.rs:533`, `:556`).
    ///
    /// `worker_loop` acquires the model at startup and, when the download or the
    /// load fails, logs a warning and **returns** — the session then runs with
    /// no acoustic speaker evidence at all. Every speaker gate in these legs
    /// reads zero in that state and passes vacuously, so these two flags are
    /// what separates "the engine invented nobody" from "there was no engine".
    pub(super) worker_started: bool,
    pub(super) embedder_loaded: bool,
    /// Whether [`settle_acoustic`] drained the pipeline within its timeout. When
    /// false every speaker number below is a lower bound.
    pub(super) acoustic_settled: bool,
    /// Wall clock from the first sample entering the ring to the streamer having
    /// stopped, sampled by the caller.
    ///
    /// **Not first-row latency.** Nothing in this harness timestamps a row at
    /// arrival, so no reading of it can be reported as one; the direct protocol
    /// probe is what measures vendor partial/final timing. It is here because a
    /// session that ended far short of the audio it fed is otherwise invisible.
    /// Sampled by the caller so that the acoustic drain and the error-settle
    /// wait — harness bookkeeping — stay outside the reported duration.
    pub(super) session_elapsed: Duration,
}

/// Read what the product would have shown.
///
/// `session_elapsed` and `acoustic_settled` are passed in rather than measured
/// here: the caller is the only one that knows when the session stopped and
/// whether the drain it ran came back clean, and everything between that moment
/// and this call — the acoustic drain, the error-settle wait — is harness
/// bookkeeping that has no business inside a reported duration.
pub(super) fn observe(
    live_buffer: &Arc<LiveTranscriptBuffer>,
    session_elapsed: Duration,
    acoustic_settled: bool,
) -> SessionOutcome {
    let acoustic = live_buffer.acoustic_diagnostics();
    let evidence = live_buffer.stream_evidence_snapshot();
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
        engine_speakers: live_buffer.snapshot_speakers().len(),
        sent_audio_ms: evidence.sent_audio_ms.unwrap_or(0),
        uplink_wire_audio_ms: evidence.uplink_wire_audio_ms,
        dropped_audio_ms: evidence.dropped_audio_ms,
        worker_started: acoustic.worker_started,
        embedder_loaded: acoustic.embedder_loaded,
        acoustic_settled,
        rows: segments.len(),
        // Row count alone cannot show whether the tail of a session survived:
        // vendors segment at very different granularities, and losing the last
        // seconds of speech can leave the count unchanged (LUM-0201). Characters
        // are what the user actually loses.
        characters: segments.iter().map(|row| row.text.chars().count()).sum(),
        unattributed_rows,
        durable_speakers,
        session_elapsed,
    }
}

/// The numbers, then the evidence that they mean anything.
///
/// The second line is not decoration. `engine_speakers=0` reads identically on a
/// machine whose embedding model never loaded and on a machine whose engine
/// correctly declined to invent anyone; `sent_audio_ms=30000` reads identically
/// on a socket that accepted every byte and on one that refused them all. The
/// flags and the wire clock are what separate those pairs, so they are printed
/// beside every leg's numbers whether the leg gates on them or not.
pub(super) fn report(vendor: &str, outcome: &SessionOutcome, truth_speakers: usize) {
    println!(
        "[live {vendor}] rows={} characters={} unattributed={} durable_speakers={}/{} \
         engine_speakers={} sent_audio_ms={} session_elapsed={:?}",
        outcome.rows,
        outcome.characters,
        outcome.unattributed_rows,
        outcome.durable_speakers,
        truth_speakers,
        outcome.engine_speakers,
        outcome.sent_audio_ms,
        outcome.session_elapsed,
    );
    println!(
        "[live-evidence {vendor}] worker_started={} embedder_loaded={} acoustic_settled={} \
         uplink_wire_audio_ms={} dropped_audio_ms={}",
        outcome.worker_started,
        outcome.embedder_loaded,
        outcome.acoustic_settled,
        // "not reported" and "zero" are different facts: Speechmatics and
        // ElevenLabs never record a wire clock, so printing 0 for them would
        // read as a delivery failure that did not happen.
        outcome
            .uplink_wire_audio_ms
            .map_or_else(|| "not-reported".to_string(), |ms| ms.to_string()),
        outcome.dropped_audio_ms,
    );
}

/// The two facts that decide whether a leg's speaker numbers mean anything at
/// all. Every leg in both files calls this, before reading any gate.
///
/// * **The acoustic engine was alive.** `worker_loop` acquires the ONNX model at
///   startup and, if the download or the load fails, logs a warning and returns
///   (`embedding_worker.rs:536-554`). On a fresh machine, on a metered network,
///   or on any run where that download times out, the session then holds no
///   embedder — `engine_speakers` is 0 and `durable_speakers` is 0, every gate
///   in these legs passes, and nine paid sessions certify nothing. The warning
///   goes to a `log` facade that has no sink in a test binary, so nothing else
///   would ever mention it.
/// * **The pipeline settled.** An unsettled drain leaves the same numbers as a
///   lower bound, and every gate here passes more easily on a lower bound.
///
/// `worker_started` is printed but not asserted: `embedder_loaded` implies it
/// (the flag is set later in the same function), so asserting both would only
/// duplicate the failure. It is on the line because a `worker_started=false`
/// beside `embedder_loaded=false` says the thread never spawned, which is a
/// different repair from a model that failed to download.
pub(super) fn assert_acoustic_engine_was_alive(label: &str, outcome: &SessionOutcome) {
    assert!(
        outcome.acoustic_settled,
        "{label}: the acoustic pipeline did not settle within {ACOUSTIC_DRAIN_TIMEOUT:?}, so every \
         speaker number this leg reports is a lower bound and each of its gates passes more easily \
         on one — this leg measured nothing"
    );
    assert!(
        outcome.embedder_loaded,
        "{label}: the embedding model never loaded (worker_started={}), so the local acoustic \
         engine could not originate a speaker however it behaved. engine_speakers={} and \
         durable_speakers={} are properties of a missing model, not of the product — check the \
         model download in ~/.lumen/models before reading anything else in this run",
        outcome.worker_started, outcome.engine_speakers, outcome.durable_speakers,
    );
}

pub(super) fn session_scaffold(
    meeting: &str,
) -> (
    Arc<AudioRingBuffer>,
    Arc<LiveTranscriptBuffer>,
    Arc<DbHandle>,
) {
    let ring = Arc::new(AudioRingBuffer::new());
    // `LUMEN_ACOUSTIC_MATCH_THRESHOLD` reaches a real recording through
    // `audio::mod`, which these legs bypass — so the harness could not measure
    // the one number it was being used to argue about. Every published claim
    // about a threshold came from the offline sweep, which has no promotion or
    // durability gate, and the live path's asymmetry between merging (visible:
    // "15 readers became 13") and over-splitting (assumed hidden, actually
    // rendered as "Unknown speaker" rows) is exactly what made 0.55 look safe.
    // Same variable, same precedence, so a leg can be re-run at any candidate.
    let live_buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        meeting.into(),
        std::env::var("LUMEN_ACOUSTIC_MATCH_THRESHOLD")
            .ok()
            .and_then(|raw| raw.trim().parse::<f32>().ok())
            .unwrap_or(crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH),
        crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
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

// ---------------------------------------------------------------------------
// Offline guards for the harness itself — cheap, non-ignored, no vendor.
//
// Every value below is synthetic. A real key is never written to a temp file,
// never printed, and never asserted against.
// ---------------------------------------------------------------------------

/// A synthetic dotenv file that removes itself, readable only by its owner.
///
/// Two properties, and neither is about today's contents — every value written
/// here is synthetic and no real key is ever put in one. This is the helper the
/// next person reaches for when a dotenv case needs covering, and that case may
/// not be synthetic:
///
/// * **0600.** `fs::write` creates at the process umask (0644 on a normal box)
///   in a directory that is world-traversable on Linux, so the file is readable
///   by every account on the machine for as long as it exists.
/// * **Cleanup on the failure path.** Removal in `Drop` runs when an assertion
///   panics, which is precisely the run that used to leave the file behind.
struct SyntheticDotenv {
    path: PathBuf,
}

impl SyntheticDotenv {
    fn path(&self) -> &PathBuf {
        &self.path
    }
}

impl Drop for SyntheticDotenv {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn write_dotenv(body: &str) -> SyntheticDotenv {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("lumen-dotenv-{}.env", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Set at creation, not after: a chmod afterwards leaves a window in
        // which the file exists at the umask and already holds its contents.
        options.mode(0o600);
    }
    let mut file = options.open(&path).expect("create synthetic dotenv");
    file.write_all(body.as_bytes())
        .expect("write synthetic dotenv");
    SyntheticDotenv { path }
}

#[test]
fn fixture_is_exactly_as_long_as_the_session_claims_to_be() {
    let (pcm, truth_speakers) = fixture();
    assert_eq!(
        pcm.len(),
        SESSION_SECONDS * RATE as usize,
        "SESSION_SECONDS must describe the audio these legs actually stream"
    );
    assert_eq!(truth_speakers, 4);
}

#[test]
#[should_panic(expected = "a session cannot be longer than its recording")]
fn asking_for_more_audio_than_the_fixture_holds_is_a_failure_not_a_short_session() {
    let _ = fixture_seconds(SESSION_SECONDS + 1);
}

#[test]
fn truth_speakers_counts_only_the_readers_a_slice_actually_contains() {
    // The readers are 8.000 s each and concatenated, so a 20 s slice ends inside
    // the third and the fourth reader is simply not in the audio. Reporting 4
    // there would hand `durable_speakers <= truth_speakers` a ceiling one
    // participant above the truth, which is the shape of the defect that gate
    // exists to catch.
    assert_eq!(fixture_seconds(8).1, 1);
    assert_eq!(fixture_seconds(20).1, 3);
    assert_eq!(fixture_seconds(24).1, 3, "reader four starts at 24.0s");
    assert_eq!(fixture_seconds(25).1, 4);
    assert_eq!(fixture_seconds(SESSION_SECONDS).1, 4);
}

/// Environment stub for [`resolve_vendor_key`]: `Some("")` is a variable that is
/// set and empty, `None` is one that is not set at all. The distinction is the
/// whole spend rule, and `std::env` cannot express it in a test without mutating
/// state every other test in this binary shares.
fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    move |wanted| {
        pairs
            .iter()
            .find(|(key, _)| key == wanted)
            .map(|(_, value)| value.clone())
    }
}

#[test]
fn an_empty_vendor_variable_disables_the_vendor_and_the_file_is_not_consulted() {
    // `LUMEN_SONIOX_API_KEY= cargo test … -- --ignored` is how one vendor is
    // deselected. Falling through to a populated .env would bill the owner for
    // the one leg they explicitly turned off.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    let resolved = resolve_vendor_key(
        env_of(&[("LUMEN_TEST_KEY", ""), (SPEND_OPT_IN, "1")]),
        std::slice::from_ref(dotenv.path()),
        "LUMEN_TEST_KEY",
    );
    assert_eq!(
        resolved, None,
        "an empty vendor variable means off, whatever the file holds"
    );
}

#[test]
fn without_the_spend_opt_in_the_dotenv_files_are_never_read() {
    // Every populated dev tree has these files. Their presence is not consent to
    // spend, so a bare `cargo test -- --ignored` must find no key.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        ),
        None,
        "the file must not be read without {SPEND_OPT_IN}=1"
    );
    assert_eq!(
        resolve_vendor_key(
            env_of(&[(SPEND_OPT_IN, "1")]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-from-file"),
        "with the opt-in, the same file is the fallback it exists to be"
    );
}

#[test]
fn an_exported_key_still_needs_the_spend_opt_in() {
    // The gap this closes: a key exported for some other reason — a probe, an
    // earlier session, a shell rc — used to be sufficient on its own, so a bare
    // `cargo test -- --ignored` billed every leg with no statement of intent
    // anywhere. Delete the opt-in check and this is the assertion that fails.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[("LUMEN_TEST_KEY", "synthetic-from-env")]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        ),
        None,
        "an exported key without {SPEND_OPT_IN}=1 must not start a paid session"
    );
    assert_eq!(
        resolve_vendor_key(
            env_of(&[
                ("LUMEN_TEST_KEY", "synthetic-from-env"),
                (SPEND_OPT_IN, "1")
            ]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-from-env"),
        "with both switches thrown, the exported key is the one used"
    );
}

#[test]
fn a_later_dotenv_file_overrides_an_earlier_one() {
    // The shell loader's order, and the one an operator expects when the desktop
    // .env is there to override the repo root's.
    let earlier = write_dotenv("LUMEN_TEST_KEY=synthetic-root\n");
    let later = write_dotenv("LUMEN_TEST_KEY=synthetic-desktop\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[(SPEND_OPT_IN, "1")]),
            &[earlier.path().clone(), later.path().clone()],
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-desktop"),
    );
    // And a blanked assignment in the later file disables the key rather than
    // resurrecting the earlier file's value.
    let blanked = write_dotenv("LUMEN_TEST_KEY=\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[(SPEND_OPT_IN, "1")]),
            &[earlier.path().clone(), blanked.path().clone()],
            "LUMEN_TEST_KEY"
        ),
        None,
    );
}

#[test]
fn a_non_empty_environment_value_wins_over_the_files() {
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[
                ("LUMEN_TEST_KEY", "synthetic-from-env"),
                (SPEND_OPT_IN, "1")
            ]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-from-env"),
        "the operator speaking directly outranks a file"
    );
}

#[test]
fn dotenv_reader_accepts_export_and_strips_one_quote_pair() {
    let dotenv = write_dotenv(concat!(
        "# a comment mentioning LUMEN_TEST_KEY=not-this\n",
        "LUMEN_TEST_KEY_SUFFIX=wrong-key\n",
        "PREFIX_LUMEN_TEST_KEY=wrong-key\n",
        "export LUMEN_TEST_KEY=\"synthetic-value\"\n",
    ));
    assert_eq!(
        dotenv_value(dotenv.path(), "LUMEN_TEST_KEY").as_deref(),
        Some("synthetic-value"),
        "`export KEY=` and one quote pair are what the shell loader accepts"
    );
}

#[test]
fn dotenv_reader_keeps_a_value_that_ends_in_a_quote() {
    // `trim_matches(['"', '\''])` ate every quote at both ends, silently
    // truncating any secret whose own last character is a quote.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=\"'synthetic'\"\n");
    assert_eq!(
        dotenv_value(dotenv.path(), "LUMEN_TEST_KEY").as_deref(),
        Some("'synthetic'"),
        "exactly one pair comes off, as in scripts/lib/load-dotenv.sh"
    );
}

#[test]
fn dotenv_reader_honours_a_blanked_last_assignment() {
    // Blanking the last line is how an operator disables a key. Resurrecting the
    // earlier line would authenticate with a value the operator just revoked.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-old\nLUMEN_TEST_KEY=\n");
    assert_eq!(
        dotenv_value(dotenv.path(), "LUMEN_TEST_KEY").as_deref(),
        Some(""),
        "the last assignment wins even when it is empty"
    );
}

#[test]
fn dotenv_reader_returns_none_for_an_absent_key_or_file() {
    let dotenv = write_dotenv("OTHER_KEY=synthetic-value\n");
    let path = dotenv.path().clone();
    assert_eq!(dotenv_value(&path, "LUMEN_TEST_KEY"), None);
    drop(dotenv);
    assert_eq!(dotenv_value(&path, "LUMEN_TEST_KEY"), None);
}

#[test]
fn a_synthetic_dotenv_is_owner_only_and_does_not_outlive_a_failing_test() {
    // The file is a stand-in for one holding a real key: readable by every
    // account on the box until it is removed, and removed only if the test that
    // wrote it reached its last line.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-value\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dotenv.path())
            .expect("stat synthetic dotenv")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "a synthetic dotenv must not be group- or world-readable, got {mode:o}"
        );
    }
    drop(dotenv);

    // The leak is a *failing* test, not a passing one: cleanup that sits after
    // the assertions never runs on the path that matters.
    let mut probe: Option<PathBuf> = None;
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let guard = write_dotenv("LUMEN_TEST_KEY=synthetic-value\n");
        probe = Some(guard.path().clone());
        assert!(guard.path().exists(), "the probe file was never written");
        panic!("synthetic failure while a dotenv is on disk");
    }));
    assert!(unwound.is_err(), "the probe was supposed to panic");
    let probe = probe.expect("the probe wrote a file before panicking");
    assert!(
        !probe.exists(),
        "a panicking test left a dotenv behind: {}",
        probe.display()
    );
}

#[test]
fn the_missing_key_panic_names_the_opt_in_value_it_saw() {
    // `=true` is the plausible wrong value: it disables every source while
    // reading, to whoever typed it, like it enabled them.
    let truthy = missing_key_message("LUMEN_TEST_KEY", Some("true"));
    assert!(
        truthy.contains("\"true\"") && truthy.contains("no source was consulted"),
        "the panic must name the value it saw and say nothing was read: {truthy}"
    );
    let unset = missing_key_message("LUMEN_TEST_KEY", None);
    assert!(
        unset.contains("is unset") && unset.contains("no source was consulted"),
        "an unset opt-in is a different repair from a wrong one: {unset}"
    );
    let enabled = missing_key_message("LUMEN_TEST_KEY", Some("1"));
    assert!(
        enabled.contains("neither held a value"),
        "with the opt-in on, the files were read and the key is genuinely absent: {enabled}"
    );
    // The value is quoted back, so a key must never be passed as one.
    assert!(enabled.contains("LUMEN_TEST_KEY"));
}

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_live_session() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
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
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);

    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("soniox", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("soniox", &outcome);
    assert!(
        outcome.rows > 0,
        "Soniox produced no transcript rows at all"
    );
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_live_session() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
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
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);

    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("speechmatics", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("speechmatics", &outcome);
    assert!(
        outcome.rows > 0,
        "Speechmatics produced no transcript rows at all"
    );
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_live_session() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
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
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);

    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("elevenlabs", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("elevenlabs", &outcome);
    // Deliberately not asserted on row count: ElevenLabs commits on detected
    // pauses, and this fixture is near-continuous read speech, so an empty
    // transcript here is a property of the fixture as much as the vendor. The
    // number is the point; a false gate would not be.
}

/// LUM-0202, against real vendors rather than the simulator.
///
/// The defect is not visible in a session's final state. It is that words appear
/// under one speaker and then move to the line above once attribution resolves —
/// a property of the *sequence* of snapshots, which is why every green result
/// before this one failed to contradict the report.
///
/// **One leg per vendor, because "fixed on Speechmatics" is not "fixed".** The
/// three commit on unrelated rules — Speechmatics settles a final about 2 s
/// behind the audio, Soniox about 6 s, ElevenLabs only on a detected pause — so
/// identical audio produces three different row sequences and the caption path
/// meets a different problem in each.
///
/// This records the row list every ~250 ms of a real session and writes it where
/// the frontend suite can replay it. Row *placement* is a frontend question and
/// `apps/desktop/src/lib/realVendorReflow.test.ts` answers it from these
/// captures; what is asserted here is what the Rust side can see without the
/// grouping rules.
fn run_row_sequence_leg(
    vendor: &str,
    ring: &Arc<AudioRingBuffer>,
    pcm: &[i16],
    live_buffer: &Arc<LiveTranscriptBuffer>,
    handle: &Arc<super::TranscriptionHandle>,
    truth_speakers: usize,
) {
    // Each frame is the whole row list as the UI would poll it.
    let frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::TranscriptSegmentRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    // The roster AS IT WAS at each frame, not just at the end. Resolving a
    // caption label needs to know which clusters were promoted *then*: with only
    // the final roster, every frame gets labelled with end-of-meeting knowledge,
    // so a row that read "Unknown speaker" for ninety seconds scores clean. That
    // is the gap the owner's Soniox session found and this capture could not.
    let speaker_frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::SpeakerRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let capture = Arc::clone(&frames);
    let capture_speakers = Arc::clone(&speaker_frames);
    let buffer_for_capture = Arc::clone(live_buffer);
    let started = Instant::now();
    feed_realtime_observed(ring, pcm, move |_elapsed| {
        capture
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_segments());
        capture_speakers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_speakers_for_ui());
    });
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(live_buffer);
    let mut frames = std::mem::take(&mut *frames.lock().unwrap_or_else(|error| error.into_inner()));
    frames.push(live_buffer.snapshot_segments());

    let outcome = observe(live_buffer, session_elapsed, acoustic_settled);
    report(vendor, &outcome, truth_speakers);
    // The same liveness proof every other leg takes before reading a gate. A
    // session whose embedder never loaded resolves no speaker at all, and a
    // capture holding no speaker resolution cannot contradict the report however
    // clean its replay looks.
    assert_acoustic_engine_was_alive(vendor, &outcome);

    let resolutions = count_speaker_changes(&frames);
    println!(
        "[live {vendor} sequence] frames={} final_rows={} speaker_resolutions={}",
        frames.len(),
        frames.last().map_or(0, Vec::len),
        resolutions,
    );

    // Written before the assertions on purpose: this is a paid session, and a
    // red leg is exactly when someone needs to look at what the vendor actually
    // sent.
    write_sequence_capture(vendor, &frames);
    assert_no_committed_row_was_rewritten(vendor, &frames);
    assert_capture_can_answer_the_question(vendor, &frames, resolutions);
}

/// A committed row's words are permanent. Its *speaker* may still resolve
/// afterwards — that is the event the capture exists to contain — so only the
/// text is compared here.
fn assert_no_committed_row_was_rewritten(
    vendor: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
) {
    for pair in frames.windows(2) {
        for (index, before) in pair[0].iter().enumerate() {
            let Some(after) = pair[1].iter().find(|row| row.id == before.id) else {
                panic!(
                    "{vendor}: row {} disappeared from the transcript",
                    before.id
                );
            };
            assert_eq!(
                before.text, after.text,
                "{vendor}: row {index} ({}) had its words rewritten after commit",
                before.id
            );
        }
    }
}

/// A clean sequence proves nothing unless the sequence contains the events that
/// produce the reported defect: at least two rows for words to move between, and
/// at least one row whose speaker resolved after it was drawn.
///
/// Failing here is the honest reading of "this leg measured nothing". The
/// alternative — passing on a one-row capture — is a paid session that certifies
/// the fixture rather than the product, which is the failure this harness has
/// hit repeatedly.
fn assert_capture_can_answer_the_question(
    vendor: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
    resolutions: usize,
) {
    let rows = frames.last().map_or(0, Vec::len);
    assert!(
        rows > 1 && resolutions > 0,
        "{vendor}: the capture holds {rows} row(s) and {resolutions} speaker resolution(s), so it \
         cannot contain the reported jump and a clean replay of it would certify nothing. A vendor \
         that commits only on a detected pause produces exactly this on near-continuous read \
         speech — the fixture is the first suspect, not the caption path"
    );
}

/// How many rows changed speaker between consecutive frames — the event that
/// makes the reported jump possible at all. Zero would mean the capture cannot
/// answer the question, so the leg says so rather than passing quietly.
fn count_speaker_changes(frames: &[Vec<crate::db::TranscriptSegmentRow>]) -> usize {
    let mut changes = 0;
    for pair in frames.windows(2) {
        for before in &pair[0] {
            if let Some(after) = pair[1].iter().find(|row| row.id == before.id) {
                if before.speaker_id != after.speaker_id {
                    changes += 1;
                }
            }
        }
    }
    changes
}

/// Write the capture where the frontend suite can replay it, one file per
/// vendor. Ignored by git — it is evidence for one run, not a committed fixture.
fn write_sequence_capture(vendor: &str, frames: &[Vec<crate::db::TranscriptSegmentRow>]) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dir = root.join(".qa-fixtures/live-sequence");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let json = serde_json::to_string(frames).unwrap_or_default();
    let path = dir.join(format!("{vendor}-rows.json"));
    if std::fs::write(&path, json).is_ok() {
        println!(
            "[live {vendor} sequence] capture written to {}",
            path.display()
        );
    }
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_row_sequence_never_rewrites_a_committed_row() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-speechmatics-sequence");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "live-speechmatics-sequence".to_string(),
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

    run_row_sequence_leg(
        "speechmatics",
        &ring,
        &pcm,
        &live_buffer,
        &handle,
        truth_speakers,
    );
}

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_row_sequence_never_rewrites_a_committed_row() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-soniox-sequence");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "live-soniox-sequence".to_string(),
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

    run_row_sequence_leg("soniox", &ring, &pcm, &live_buffer, &handle, truth_speakers);
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_row_sequence_never_rewrites_a_committed_row() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-elevenlabs-sequence");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "live-elevenlabs-sequence".to_string(),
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

    run_row_sequence_leg(
        "elevenlabs",
        &ring,
        &pcm,
        &live_buffer,
        &handle,
        truth_speakers,
    );
}

/// The AMI meeting slice, and why the reader fixture cannot replace it.
///
/// `fixture()` concatenates four LibriSpeech readers end to end: one voice at a
/// time, long turns, a clean boundary between each. Every caption capture in
/// this run used it, and it is structurally incapable of showing what the owner
/// kept reporting — a speaker change mishandled, or an opening left
/// unattributed — because it barely has speaker changes and has no short turns
/// at all.
///
/// This slice has 36 segments across 4 speakers in 120 s: **23 speaker changes,
/// and 21 of the 36 turns under two seconds**. Attribution needs one to two
/// seconds of a new voice (LUM-0192), so most of these turns are shorter than
/// the engine's own latency. That is the shape LUM-0206 lives in.
///
/// Built by `scripts/speaker-harness.sh`, which downloads and cuts it. Absent
/// means "run the harness first", not "skip quietly".
pub(super) fn ami_meeting_fixture() -> (Vec<i16>, usize) {
    let path = std::env::temp_dir()
        .join("lumen-speaker-harness")
        .join("ami-es2004a-720-840.wav");
    assert!(
        path.is_file(),
        "the AMI meeting slice is missing at {}. Run `bash scripts/speaker-harness.sh` once to \
         build it — this leg deliberately refuses to fall back to the reader fixture, which cannot \
         show the defect it exists to measure.",
        path.display()
    );
    let mut reader = hound::WavReader::open(&path).expect("open AMI fixture");
    assert_eq!(reader.spec().sample_rate, RATE, "AMI fixture rate");
    let pcm: Vec<i16> = reader.samples::<i16>().map(|s| s.expect("pcm")).collect();
    (pcm, 4)
}

/// LUM-0206: what happens to a new speaker's opening words in a real meeting.
///
/// Records the row list every ~250 ms while feeding the AMI slice, then reports
/// the thing the owner sees: rows that are still unattributed when the session
/// ends, and rows whose speaker never resolved after first appearing.
///
/// Measurement, not a gate. The number it prints is the size of the defect, and
/// a fix has to move it.
#[test]
#[ignore = "real Speechmatics session on the AMI meeting slice — set LUMEN_SPEECHMATICS_API_KEY and LUMEN_LIVE_VENDOR_LEGS=1"]
fn speechmatics_meeting_attribution_of_turn_openings() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (pcm, truth_speakers) = ami_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-speechmatics-meeting");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "live-speechmatics-meeting".to_string(),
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

    let frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::TranscriptSegmentRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let speaker_frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::SpeakerRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let capture = Arc::clone(&frames);
    let capture_speakers = Arc::clone(&speaker_frames);
    let buffer_for_capture = Arc::clone(&live_buffer);
    let started = Instant::now();
    feed_realtime_observed(&ring, &pcm, move |_| {
        capture_speakers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_speakers_for_ui());
        capture
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_segments());
    });
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);
    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("speechmatics-meeting", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("speechmatics-meeting", &outcome);

    let frames = frames.lock().unwrap_or_else(|error| error.into_inner());
    let final_rows = live_buffer.snapshot_segments();
    let unattributed = final_rows
        .iter()
        .filter(|row| row.speaker_id.is_none())
        .count();

    // A row that arrived without a speaker and still has none: the words a
    // reader watched appear under "Unknown speaker" and never saw resolve.
    let mut never_resolved = 0;
    for row in &final_rows {
        let arrived_unattributed = frames
            .iter()
            .flatten()
            .find(|seen| seen.id == row.id)
            .is_some_and(|seen| seen.speaker_id.is_none());
        if arrived_unattributed && row.speaker_id.is_none() {
            never_resolved += 1;
        }
    }

    println!(
        "[live speechmatics meeting] rows={} unattributed_at_end={} never_resolved={} \
         durable_speakers={}/{} frames={}",
        final_rows.len(),
        unattributed,
        never_resolved,
        outcome.durable_speakers,
        truth_speakers,
        frames.len(),
    );
    assert!(
        final_rows.len() > 1,
        "the meeting produced no transcript to measure"
    );
    write_meeting_capture(
        "speechmatics",
        &frames,
        &speaker_frames
            .lock()
            .unwrap_or_else(|error| error.into_inner()),
        &live_buffer,
    );
}

/// Capture for the frontend replay: the rows a reader saw, and the speaker list
/// that decides what each row is *called*.
///
/// One writer, because two drifted. The Speechmatics leg had its own copy of
/// this — the sibling comment below says so, and predicted the drift — so when
/// the speaker list was added to the shared helper, the Speechmatics capture
/// silently kept writing rows only, and a paid run produced a file that still
/// could not answer the question it was run to answer.
///
/// The speaker list is the point. Rows alone cannot express the reported
/// defect: a row whose cluster was never promoted carries a perfectly ordinary
/// `speaker_id` and still renders "Unknown speaker", because
/// `speakerCaptionName` resolves an unpromoted cluster to that sentinel. A
/// replay holding only segments can measure "no row has a null speaker" — which
/// is a different claim from "no reader sees Unknown", and the second one is
/// the report.
fn write_meeting_capture(
    vendor: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
    speaker_frames: &[Vec<crate::db::SpeakerRow>],
    live_buffer: &Arc<LiveTranscriptBuffer>,
) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dir = root.join(".qa-fixtures/live-sequence");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{vendor}-meeting-rows.json"));
    if std::fs::write(&path, serde_json::to_string(frames).unwrap_or_default()).is_ok() {
        println!(
            "[live {vendor} meeting] capture written to {}",
            path.display()
        );
    }

    // Per-frame roster: what a reader could have been told at each moment.
    let path = dir.join(format!("{vendor}-meeting-speaker-frames.json"));
    if std::fs::write(
        &path,
        serde_json::to_string(speaker_frames).unwrap_or_default(),
    )
    .is_ok()
    {
        println!(
            "[live {vendor} meeting] {} speaker frame(s) written to {}",
            speaker_frames.len(),
            path.display()
        );
    }

    let speakers = live_buffer.snapshot_speakers_for_ui();
    let path = dir.join(format!("{vendor}-meeting-speakers.json"));
    if std::fs::write(&path, serde_json::to_string(&speakers).unwrap_or_default()).is_ok() {
        println!(
            "[live {vendor} meeting] {} speaker row(s) written to {}",
            speakers.len(),
            path.display()
        );
    }
}

/// The meeting-capture body, shared by the Soniox and ElevenLabs legs.
///
/// Speechmatics has its own copy above because it was written first and proved
/// the shape; these two must measure identically to be comparable with it, so
/// they share one implementation rather than three that drift.
fn meeting_capture_after_start(
    vendor: &str,
    handle: &Arc<super::TranscriptionHandle>,
    ring: &Arc<AudioRingBuffer>,
    pcm: &[i16],
    live_buffer: &Arc<LiveTranscriptBuffer>,
    truth_speakers: usize,
) {
    let frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::TranscriptSegmentRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    // The roster AS IT WAS at each frame, not just at the end. Resolving a
    // caption label needs to know which clusters were promoted *then*: with only
    // the final roster, every frame gets labelled with end-of-meeting knowledge,
    // so a row that read "Unknown speaker" for ninety seconds scores clean. That
    // is the gap the owner's live Soniox session found and this capture could
    // not — the gate was measuring the end of a meeting, not the experience of
    // sitting through one.
    let speaker_frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::SpeakerRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let capture = Arc::clone(&frames);
    let capture_speakers = Arc::clone(&speaker_frames);
    let buffer_for_capture = Arc::clone(live_buffer);
    let started = Instant::now();
    feed_realtime_observed(ring, pcm, move |_| {
        capture
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_segments());
        capture_speakers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_speakers_for_ui());
    });
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(live_buffer);
    let outcome = observe(live_buffer, session_elapsed, acoustic_settled);
    let label = format!("{vendor}-meeting");
    report(&label, &outcome, truth_speakers);
    assert_acoustic_engine_was_alive(&label, &outcome);

    let frames = frames.lock().unwrap_or_else(|error| error.into_inner());
    let final_rows = live_buffer.snapshot_segments();
    let unattributed = final_rows
        .iter()
        .filter(|row| row.speaker_id.is_none())
        .count();
    let clusters = final_rows
        .iter()
        .filter_map(|row| row.speaker_id.as_deref())
        .collect::<std::collections::HashSet<_>>()
        .len();

    println!(
        "[live {vendor} meeting] rows={} unattributed={} distinct_clusters={} \
         durable_speakers={}/{} frames={}",
        final_rows.len(),
        unattributed,
        clusters,
        outcome.durable_speakers,
        truth_speakers,
        frames.len(),
    );
    assert!(
        final_rows.len() > 1,
        "{vendor} produced no meeting transcript to measure"
    );

    write_meeting_capture(
        vendor,
        &frames,
        &speaker_frames
            .lock()
            .unwrap_or_else(|error| error.into_inner()),
        live_buffer,
    );
}

/// LUM-0206 on Soniox. The owner asked for all three vendors and only
/// Speechmatics had been driven against meeting audio.
#[test]
#[ignore = "real Soniox session on the AMI meeting slice — set LUMEN_SONIOX_API_KEY and LUMEN_LIVE_VENDOR_LEGS=1"]
fn soniox_meeting_attribution_of_turn_openings() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let (pcm, truth_speakers) = ami_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-soniox-meeting");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "live-soniox-meeting".to_string(),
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
    meeting_capture_after_start("soniox", &handle, &ring, &pcm, &live_buffer, truth_speakers);
}

/// LUM-0206 on ElevenLabs. It commits on detected pauses, so a meeting with 23
/// speaker changes is a far better test of it than the reader fixture, which
/// has almost none.
#[test]
#[ignore = "real ElevenLabs session on the AMI meeting slice — set LUMEN_ELEVENLABS_API_KEY and LUMEN_LIVE_VENDOR_LEGS=1"]
fn elevenlabs_meeting_attribution_of_turn_openings() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    let (pcm, truth_speakers) = ami_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-elevenlabs-meeting");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "live-elevenlabs-meeting".to_string(),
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
    meeting_capture_after_start(
        "elevenlabs",
        &handle,
        &ring,
        &pcm,
        &live_buffer,
        truth_speakers,
    );
}
