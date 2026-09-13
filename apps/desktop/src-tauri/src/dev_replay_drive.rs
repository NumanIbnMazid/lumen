//! LUM-0286 — drive one record → stop cycle in the real app, with no GUI and no
//! macOS Accessibility grant.
//!
//! # Why this module exists
//!
//! The native lane is the only one that can show the post-stop speaker pass
//! firing inside the real binary. Every other lane proves the code that pass
//! calls is correct, which is a different claim. But reaching Record needed
//! accessibility automation, and macOS Accessibility is a permission the
//! machine's owner grants — not something a harness, or an agent, may arrange
//! for itself. So the lane was unreachable for the exact verification it exists
//! to provide.
//!
//! The replay contract was already built for automation: a disposable data
//! root, a WAV standing in for the microphone, a window that takes no focus. It
//! was missing only the trigger. This is that trigger and nothing else — it
//! calls the same two functions the buttons reach, so entitlement, quota,
//! device selection, the voice-library seed and the whole finalize sequence run
//! exactly as they do for a person clicking.
//!
//! # Why it is its own file
//!
//! Because release safety should be a build failure, not a code review.
//!
//! The obvious shape is two `#[cfg(debug_assertions)]` items inside
//! `ipc/recording.rs`. That file *is* compiled into the shipped binary, so its
//! safety would rest on two attributes sitting in the middle of production
//! code, where a later refactor or a bad merge can move one item out from under
//! its gate and leak a headless auto-recorder into a release with no error at
//! all. Here the whole surface lives in a file that a release build never
//! compiles, and the [`compile_error!`] below turns any future mis-gating into
//! a failed release workflow rather than a shipped feature.
//!
//! # Three independent reasons it cannot ship
//!
//! 1. The module is declared `#[cfg(debug_assertions)] mod dev_replay_drive;`,
//!    so release builds never compile it — and the tripwire below fails the
//!    build if that ever stops being true.
//! 2. It returns immediately unless
//!    [`crate::sync::supabase_auth::isolated_debug_replay_active`] is true, and
//!    that is itself a pure `cfg` fork returning `false` in release. It demands
//!    the complete replay tuple — `LUMEN_TEST_REPLAY=1` plus data dir, token
//!    and test-user id — which is the same tuple that redirects the database
//!    away from `~/.lumen`.
//! 3. It returns immediately unless `LUMEN_TEST_DRIVE_MS` is a positive
//!    integer, which nothing but a harness sets.
//!
//! The consequence that matters: it cannot start a recording against the
//! owner's real library, because the switch that turns it on is the switch that
//! moves the database to a scratch directory.
//!
//! # What a driven run proves, and what it does not
//!
//! It proves the Rust chain: start → capture → stop → finalize → the post-stop
//! speaker pass, in the shipped code path.
//!
//! It does **not** prove the Record button, the Pulse window opening on start,
//! or the webview-driven post-meeting follow-up — on the fresh disposable root
//! this lane requires, the app sits on the first-run wizard and React has
//! mounted none of that. **UI screenshots are not evidence in this lane.** The
//! evidence is the log lines and the database. Reporting a driven run as
//! "native interactive" would be false; it is its own lane, and
//! `docs/guides/11-LIVE-DESKTOP-TESTING.md` names it as one.
//!
//! Two fidelity gaps, recorded because a reviewer should not have to find them:
//!
//! - **Thread of the caller differs.** Tauri dispatches a real click's
//!   `stop_recording` on the main thread; this calls it on its own. The body is
//!   thread-agnostic — mutex work, one `emit` already made from two other
//!   threads in that file, two thread spawns — and the finalize thread carrying
//!   the pass under test is spawned identically either way. `start_recording`
//!   has the smaller twin: async on a runtime worker in production, under
//!   `block_on` here.
//! - **The duration is not clip-aware.** `mic::start_file_stream` plays the
//!   fixture once and then parks with no signal, and the mixer keeps emitting
//!   silence. A drive longer than the clip appends a silent tail that the
//!   speaker pass will decode; shorter truncates it mid-utterance. Giving the
//!   stream an end-of-clip signal would mean changing `StreamHandle`, which the
//!   real microphone path shares — a production change this must not make. So
//!   the duration is the operator's arithmetic, and the fixture's true length
//!   belongs in the evidence beside it.

#[cfg(not(debug_assertions))]
compile_error!(
    "dev_replay_drive must never be compiled into a release build. If you are \
     seeing this, the `#[cfg(debug_assertions)]` on its `mod` declaration in \
     main.rs was removed or bypassed, and a headless auto-recorder was about to \
     ship. Restore the gate rather than deleting this tripwire."
);

use std::sync::Arc;
use std::time::Duration;

use tauri::Manager;

use crate::audio::RecordingHandle;
use crate::db::DbHandle;
use crate::transcription::TranscriptionHandle;

/// How long to let the app settle before the first command, when the operator
/// does not say. The webview and the audio stack are still coming up at the end
/// of `setup`.
const DEFAULT_SETTLE_MS: u64 = 4_000;

/// Arm the driver. Call once, at the end of the Tauri `setup` closure — after
/// `app.manage(db.clone())`, or the database state will not resolve.
///
/// Every refusal is logged. A silent no-op would send an operator hunting for a
/// broken feature when the real answer is a missing environment variable.
pub fn arm(app: tauri::AppHandle) {
    let requested = std::env::var("LUMEN_TEST_DRIVE_MS").ok();
    let Some(raw) = requested else {
        return; // not asked for; say nothing
    };

    // From here on the operator has asked for this, so every path that declines
    // explains itself.
    let Some(drive_ms) = raw.trim().parse::<u64>().ok().filter(|ms| *ms > 0) else {
        log::warn!("[drive] LUMEN_TEST_DRIVE_MS={raw:?} is not a positive integer — not arming");
        return;
    };

    if !crate::sync::supabase_auth::isolated_debug_replay_active() {
        log::warn!(
            "[drive] LUMEN_TEST_DRIVE_MS is set but the replay tuple is not active — not arming. \
             All four of LUMEN_TEST_REPLAY=1, LUMEN_TEST_DATA_DIR, LUMEN_TEST_API_TOKEN and \
             LUMEN_TEST_API_USER_ID are required, and they are also what keeps this off the \
             real ~/.lumen database."
        );
        return;
    }

    // A fixture microphone is not strictly required to drive the buttons, but a
    // run without one records the machine's real microphone — the operator's
    // room — into a test database. Refuse rather than capture somebody.
    match std::env::var("LUMEN_TEST_AUDIO_FILE") {
        Ok(path) if !path.trim().is_empty() => {}
        _ => {
            log::warn!(
                "[drive] LUMEN_TEST_DRIVE_MS is set but LUMEN_TEST_AUDIO_FILE is not — not \
                 arming. Driving without a fixture would record the real microphone."
            );
            return;
        }
    }

    // Never attach to, or race, a capture a person started.
    match app.try_state::<Arc<RecordingHandle>>() {
        Some(handle) if handle.is_active() => {
            log::warn!("[drive] a recording is already active — not arming");
            return;
        }
        None => {
            log::warn!("[drive] recording state is not managed yet — arm() called too early");
            return;
        }
        Some(_) => {}
    }

    let settle_ms = std::env::var("LUMEN_TEST_DRIVE_SETTLE_MS")
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_SETTLE_MS);

    if let Err(error) = std::thread::Builder::new()
        .name("lumen-replay-drive".into())
        .spawn(move || run(app, settle_ms, drive_ms))
    {
        log::error!("[drive] could not spawn the driver thread: {error}");
    }
}

fn run(app: tauri::AppHandle, settle_ms: u64, drive_ms: u64) {
    log::warn!("[drive] ARMED settle={settle_ms}ms record={drive_ms}ms");
    std::thread::sleep(Duration::from_millis(settle_ms));

    // `try_state` rather than `state`: `state` panics on a missing entry, and a
    // panic here would take down a thread inside the shipped app's process for
    // a test-only convenience.
    let (Some(handle), Some(transcription), Some(db)) = (
        app.try_state::<Arc<RecordingHandle>>(),
        app.try_state::<Arc<TranscriptionHandle>>(),
        app.try_state::<Arc<DbHandle>>(),
    ) else {
        log::error!("[drive] FAILED: managed state missing at drive time");
        return;
    };

    let started = tauri::async_runtime::block_on(crate::ipc::recording::start_recording(
        app.clone(),
        handle,
        transcription,
        db,
    ));
    let meeting_id = match started {
        Ok(response) => {
            // The marker a harness greps for, carrying the meeting id because
            // every later assertion is a query about that one row — a harness
            // that guessed which meeting it made would be one racing meeting
            // away from lying.
            log::warn!("[drive] STARTED meeting={}", response.meeting_id);
            response.meeting_id
        }
        Err(error) => {
            log::error!("[drive] FAILED to start: {error}");
            return;
        }
    };

    std::thread::sleep(Duration::from_millis(drive_ms));

    let (Some(handle), Some(db), Some(transcription)) = (
        app.try_state::<Arc<RecordingHandle>>(),
        app.try_state::<Arc<DbHandle>>(),
        app.try_state::<Arc<TranscriptionHandle>>(),
    ) else {
        log::error!("[drive] FAILED: managed state missing at stop time");
        return;
    };

    match crate::ipc::recording::stop_recording(app.clone(), handle, db, transcription) {
        // Phase 1 only. `recording-finalized` and, after it, the post-stop
        // speaker pass land later on the finalize thread — a harness that waits
        // on this line, or even on `recording-finalized`, truncates the exact
        // thing being verified, and the truncation looks identical to a pass.
        // Wait for `[lumen] post-stop speaker pass for <id>`.
        Ok(response) => log::warn!(
            "[drive] STOPPED meeting={} duration_ms={} — the post-stop speaker pass runs after \
             recording-finalized; wait for its own line, not this one",
            response.meeting_id,
            response.duration_ms
        ),
        Err(error) => log::error!("[drive] FAILED to stop {meeting_id}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    //! These do not drive a recording — that needs a real app, a fixture and a
    //! disposable data root, and it is what `scripts/` and the runbook cover.
    //! What they pin is the part a regression would silently break: the gate.

    /// The module cannot exist in a release build.
    ///
    /// Asserting `cfg!(debug_assertions)` inside a `#[cfg(test)]` block would be
    /// vacuous — tests are debug builds. The real enforcement is structural and
    /// has two independent halves, both checked here as source facts because
    /// there is no way to compile a release build from inside a test:
    ///
    /// 1. `main.rs` declares the module under `#[cfg(debug_assertions)]`.
    /// 2. this file opens with a `#[cfg(not(debug_assertions))] compile_error!`,
    ///    so if half 1 is ever removed the release build FAILS rather than
    ///    shipping a headless auto-recorder.
    ///
    /// A test that reads its own source looks unusual. It is here because the
    /// alternative — trusting that nobody deletes an attribute during a merge —
    /// is exactly the failure mode this module was restructured to remove.
    #[test]
    fn the_release_tripwire_and_its_gate_are_both_present() {
        let this = include_str!("dev_replay_drive.rs");
        assert!(
            this.contains("#[cfg(not(debug_assertions))]") && this.contains("compile_error!"),
            "the release tripwire was removed from dev_replay_drive.rs"
        );

        let main = include_str!("main.rs");
        let gated = main.split('\n').collect::<Vec<_>>().windows(2).any(|pair| {
            pair[0].trim() == "#[cfg(debug_assertions)]"
                && pair[1].trim() == "mod dev_replay_drive;"
        });
        assert!(
            gated,
            "main.rs must declare `mod dev_replay_drive;` immediately under \
             #[cfg(debug_assertions)] — without it the module compiles into release \
             and only the compile_error! stands between here and shipping it"
        );

        let armed = main.split('\n').collect::<Vec<_>>().windows(2).any(|pair| {
            pair[0].trim() == "#[cfg(debug_assertions)]"
                && pair[1].trim().starts_with("dev_replay_drive::arm(")
        });
        assert!(
            armed,
            "the arm() call site in main.rs must carry its own #[cfg(debug_assertions)]"
        );
    }

    /// `arm()` returns without spawning anything when the opt-in is absent.
    ///
    /// This is the case every normal `cargo test`, every developer's `tauri dev`
    /// and every user's app is in, so it is the one that must never do work.
    /// It is asserted through the public entry point rather than by reading the
    /// environment, because the entry point is what main.rs calls.
    #[test]
    fn arm_is_inert_without_the_opt_in() {
        // No AppHandle is constructible here, and none is needed: the first
        // thing `arm` does is read LUMEN_TEST_DRIVE_MS and return on absence,
        // before it touches `app`. Pin that ordering in the source, since
        // reordering it would make `arm` dereference state on every launch.
        let this = include_str!("dev_replay_drive.rs");
        let body = this
            .split("pub fn arm(app: tauri::AppHandle) {")
            .nth(1)
            .expect("arm() must exist with this signature");
        let first_env = body.find("LUMEN_TEST_DRIVE_MS").expect("reads the opt-in");
        let first_state = body.find("try_state").unwrap_or(usize::MAX);
        assert!(
            first_env < first_state,
            "arm() must check the LUMEN_TEST_DRIVE_MS opt-in BEFORE touching managed state, \
             so an app nobody asked to drive does no work at all"
        );
    }

    /// Every refusal path explains itself.
    ///
    /// A silent no-op sends an operator hunting for a broken feature when the
    /// real answer is one missing variable — which is precisely the debugging
    /// cost this whole lane exists to remove.
    #[test]
    fn every_refusal_after_the_opt_in_is_logged() {
        let this = include_str!("dev_replay_drive.rs");
        let body = this
            .split("pub fn arm(app: tauri::AppHandle) {")
            .nth(1)
            .and_then(|b| b.split("\nfn run(").next())
            .expect("arm() body");
        // The bare `return` before any logging is the intentional one: no
        // opt-in, no message. Every later return must be preceded by a warn.
        let returns = body.matches("return;").count();
        let warns = body.matches("log::warn!").count();
        assert!(
            warns >= returns - 1,
            "arm() has {returns} early returns but only {warns} warnings — a refusal \
             after the operator asked for a drive must say which precondition failed"
        );
    }
}
