//! LUM-0224 option A — drive one **real saved meeting** through the production
//! replay, on a copy of a database, and print what changed.
//!
//! The ticket's verification plan asks for a real before/after: the sibling
//! `tests.rs` proves everything *around* the engine against a scripted replay,
//! and cannot show that the engine actually changes its mind about a recording
//! it has already heard. This is the entry point that can, and it is the only
//! one — nothing in the shipping surface can be driven from a terminal.
//!
//! It is `#[ignore]`d, so `cargo test` never runs it. It does nothing at all
//! unless a meeting id is handed to it, and it refuses to run against the
//! owner's live store: see [`refuse_the_live_store`]. The intended shape is a
//! `sqlite3 .backup` copy under a scratch directory, selected with the debug
//! replay contract:
//!
//! ```text
//! LUMEN_TEST_REPLAY=1 LUMEN_TEST_DATA_DIR=<scratch> \
//! LUMEN_TEST_API_TOKEN=harness LUMEN_TEST_API_USER_ID=harness \
//! LUMEN_REDERIVE_MEETING_ID=<id> \
//!   cargo test --bin lumen \
//!   speaker_rederivation::real_meeting_harness::rederive_one_saved_meeting \
//!   -- --ignored --nocapture --exact
//! ```
//!
//! The recording is only ever read, and the key and the voice model resolve to
//! the real `~/.lumen` either way — `crypto::dev_key_path` and
//! `speaker_engine::embedder::embedding_model_path` both go through
//! `dirs::home_dir` rather than the redirected data root, which is why the copy
//! needs neither of them beside it.
//!
//! Nothing here prints transcript text, a speaker name, or a meeting id. What
//! it prints is a status, five counts, and — on a failure — the machine-readable
//! code. Every other question is answered with SQL against the copy.

use super::engine_replay::EngineReplay;
use super::row_replay::RowAnchoredReplay;
use super::run_rederivation;
use crate::db::DbHandle;

/// The one thing this harness must never do.
///
/// `.rules/security-and-privacy.mdc` makes `~/.lumen` a read-only diagnostic
/// source. A re-derivation writes, so pointing this at the live store would
/// rewrite the owner's real transcripts. The check is on the resolved data
/// root rather than on an environment variable, because that is the value
/// `db_path()` will actually open.
fn refuse_the_live_store() {
    let resolved = crate::runtime_paths::lumen_data_dir();
    let live = dirs::home_dir().expect("home directory").join(".lumen");
    assert_ne!(
        resolved, live,
        "this harness writes; it must run against a copy of the database, never the live store. \
         Set LUMEN_TEST_REPLAY=1 with LUMEN_TEST_DATA_DIR, LUMEN_TEST_API_TOKEN and \
         LUMEN_TEST_API_USER_ID so the data root is a scratch directory."
    );
}

#[test]
#[ignore = "real saved meeting — needs a database copy, its recording, and the on-disk voice model"]
fn rederive_one_saved_meeting() {
    let Ok(meeting_id) = std::env::var("LUMEN_REDERIVE_MEETING_ID") else {
        println!("[harness] LUMEN_REDERIVE_MEETING_ID unset; nothing to do");
        return;
    };
    refuse_the_live_store();

    let db = DbHandle::open().expect("open the database copy");

    // Which replay to drive. `row` is what production runs (LUM-0286); `grid`
    // is the live-engine replay it replaced. Both are offered here because the
    // only way to compare them on the owner's *own* recording is to run each on
    // a copy and diff the result — no fixture can stand in for a real room.
    let grid = std::env::var("LUMEN_REDERIVE_SOURCE").as_deref() == Ok("grid");
    let expected_speaker_count = std::env::var("LUMEN_REDERIVE_SPEAKER_COUNT")
        .ok()
        .map(|value| value.parse::<usize>().expect("numeric speaker count"));
    assert!(expected_speaker_count.is_none_or(|count| (1..=64).contains(&count)));
    let row = RowAnchoredReplay {
        expected_speaker_count,
    };
    let source: &dyn super::SpeakerReplaySource = if grid { &EngineReplay } else { &row };
    println!(
        "[harness] replay source: {}",
        if grid {
            "grid (live engine)"
        } else {
            "row-anchored"
        }
    );

    let started = std::time::Instant::now();
    let result = run_rederivation(&db, &meeting_id, source);
    let elapsed = started.elapsed();

    match result {
        Ok(outcome) => println!(
            "[harness] status={} examined={} rewritten={} protected={} speakers_created={} \
             elapsed_ms={}",
            outcome.status,
            outcome.rows_examined,
            outcome.rows_rewritten,
            outcome.rows_protected,
            outcome.speakers_created,
            elapsed.as_millis()
        ),
        Err(error) => println!(
            "[harness] failed code={} elapsed_ms={} message={}",
            error.code,
            elapsed.as_millis(),
            error.message
        ),
    }
}
