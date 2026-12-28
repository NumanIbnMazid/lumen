# LUM-0304 — A recording-start test no longer depends on state other tests leave behind

**Status:** Done
**Issue:** #449
**Created:** 2026-09-30
**Updated:** 2026-12-28
**Landed:** commit 0535f9e4252fc32384a9109b99d86a6385206cc0 (PR #456)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0299

## Problem

`ipc::recording::start_recording_logging_tests::a_bad_replay_audio_file_fails_start_recording_and_now_logs_it`
fails intermittently when the `ipc::` tests run together in one threaded `cargo test` process: it
checks sign-in state that other tests in the same process change. During PR #447's review it failed
in 6 of 10 alternating runs on main and 7 of 10 on the PR branch; it always passes alone, and under
nextest (which the CI parity runner uses), because nextest isolates each test.

A red local run that has nothing to do with the change under test costs review time and can hide a
real failure beside it.

## Goals

- The test passes or fails on its own merits, whatever else runs in the same process.

## Scope

### In scope

- The test and the sign-in state it reads (`apps/desktop/src-tauri/src/ipc/recording.rs` and its
  test module): set and restore the state it needs under the lock other tests use, or inject it.

### Out of scope

- Other suites' shared-state issues (for example the libsql sync tests that need nextest's
  isolation).

## Plan

1. Find the global the test reads and every test that writes it.
2. Give the test its own state, with a regression loop that fails before the change.

## Acceptance criteria

1. 20 consecutive threaded runs of `cargo test --bin lumen ipc::` pass.
2. The test still fails when start-recording stops logging a bad replay audio file.

## Verification

The 20-run loop; the undo check in criterion 2; `pnpm ci:parity`.

## Notes

2026-09-30 — Opened from PR #447's independent review (the reviewer's 10-run comparison of saved
test binaries). Capabilities: none selected yet.

2026-09-30 — In Progress, fixed on its branch. Cause: the test asserts that no sign-in session
exists (`cloud_session_active()` is false) but read that process-wide session without the lock
the crate gives tests that touch it (`supabase_auth::test_session_guard`), so a concurrent test's
seeded session made it fail. Fix: the test takes the session lock after the env lock (the crate's
documented order) and clears the session (`test_reset_session_and_disk`). Measured: before, 8 of 10
threaded `cargo test --bin lumen ipc::` runs failed; after, 0 of 20 (criterion 1). Undo check:
changing the "start_recording failed" wording of the error log still fails the test (criterion 2).
Capabilities: none selected (a one-test change).

2026-09-30 — PR #456 landed on main as commit 0535f9e4 under the recorded local-verification
protocol (`pnpm ci:parity` passed at the verified head, whose tree the squash commit matches; the
owner's written authorization is quoted on the PR); its independent review approved it (0 of 20
threaded `ipc::` runs failed after the change, 11 of 20 before). In Review until the hosted re-run
of the landed commit (LUM-0282) agrees.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. This ticket was waiting for a hosted run of the landed change, and that run now passes. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.
