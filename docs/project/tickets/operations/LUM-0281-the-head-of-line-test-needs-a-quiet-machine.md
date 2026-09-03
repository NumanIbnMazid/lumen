# LUM-0281 — The head-of-line test needs a quiet machine

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-03
**Updated:** 2026-09-03
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/387
**Landed:**

## Problem

`transcription::soniox::uplink_replay::persisted_timing_identifies_runtime_head_of_line_starvation`
fails at random in CI and passes locally. Measured 2026-09-03 it failed on three
consecutive pull requests, **two of which changed no Rust at all** — one was a
docs-only change. Every PR's red check therefore means "look at the log and
decide", which is how a real regression eventually gets waved through as "just
the flake".

## Cause

The test attributes a cause by comparing two measured durations: a 4 s
synchronous hog on the uplink's current-thread runtime must read as STARVED
rather than BLOCKED, asserted as `starved_ms > blocked_ms * 2`.

The harness already guards the obvious confound — the mock vendor gets its own
thread and its own runtime, with a comment saying co-scheduling it "would let
the harness's own mock compete for the thread under test and manufacture the
very starvation the test is trying to attribute".

That guard holds only while the OS can actually run that thread. Under a full
nextest runner every core is busy, the vendor stops draining the socket, real
socket backpressure appears, and the comparison inverts. In CI:

```
head-of-line blocking must read as STARVED, got blocked=8379ms starved=4061ms
```

So the premise "the socket cannot be the cause by construction" is true of the
harness's design and false of the machine it runs on.

## Fix

Reserve the runner for this one test (`threads-required = "num-test-threads"`)
and let retries cover the residue. `.config/nextest.toml` already carries this
repository's position on the class — *"Rather than weaken their assertions,
retry just those tests"* — and this extends it with the one thing retries alone
cannot supply, which is an idle machine.

The assertion is the point of the test and is unchanged.

## Out of scope

- `speaker_engine::embedding_worker::worker_tests::paused_boundary_planner_releases_session_and_exits_after_teardown`,
  which also flakes under load. #349 is already open against it and treats the
  cause (shared replay env vars under different locks, and a leak) rather than
  the symptom. Masking it with a retry here would hide work that is already
  done properly.

## Acceptance criteria

1. The test still runs by default and its assertion is untouched.
2. Consecutive full `cargo nextest run` invocations are clean.
3. A genuine break still fails, because all attempts fail.

## Verification

Three consecutive full `cargo nextest run --no-tests=pass` invocations, the
command CI uses.
