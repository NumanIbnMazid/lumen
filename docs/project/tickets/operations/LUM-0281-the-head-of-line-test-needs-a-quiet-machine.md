# LUM-0281 — The head-of-line test fails deterministically on Linux

**Status:** Done
**Track:** operations
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-03
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/387
**Landed:** commit 22f96fb1

## Problem

`transcription::soniox::uplink_replay::persisted_timing_identifies_runtime_head_of_line_starvation`
fails in CI and passes on macOS. It reddened three consecutive pull requests,
**two of which changed no Rust at all** — one was docs-only. So every red check
means "read the log and decide", which is how a real regression eventually gets
waved through.

**It is not flaky.** That was the first diagnosis here and it was wrong. Three
retries in one CI run:

```
TRY 1 FAIL  head-of-line blocking must read as STARVED, got blocked=8381ms starved=4062ms
TRY 2 FAIL  head-of-line blocking must read as STARVED, got blocked=8381ms starved=4063ms
TRY 3 FAIL  head-of-line blocking must read as STARVED, got blocked=8382ms starved=4062ms
```

Repeatable to the millisecond. This is a platform difference, and no amount of
retrying or scheduling isolation can touch it.

## Cause

`run_mock_vendor` sets a deliberately tiny receive window on **every** arm:

```rust
let _ = socket2::SockRef::from(&stream).set_recv_buffer_size(4 * 1_024);
```

That window exists for a good reason, and its comment says so: it "makes the
slow-consumer condition deterministic". But it is applied to the greedy arms
too — the ones that pass `consume_rate == 0.0` precisely so the socket is *not*
the bottleneck. The head-of-line arm's own documentation states the premise:

> Vendor reads as fast as it can, so the socket cannot be the cause by
> construction.

A 4 KiB receive window makes it the cause anyway. However fast the peer reads,
the writer stalls waiting for window updates, and `blocked_ms` — the quantity
the test compares against `starved_ms` to attribute a cause — is dominated by
an artefact of the harness.

The platform split is the last piece. macOS clamps that call away, so the window
stays OS-sized, the writer never blocks, and the arm passes. Linux honours it,
the writer blocks for 8.4 s of a 10 s run, and the comparison inverts. So the
test has been passing on macOS **for the wrong reason** and failing on Linux for
the right one.

## Fix

Apply the small window only when the vendor is deliberately slow
(`consume_rate > 0.0`). A greedy peer gets the OS default, which makes "the
socket cannot be the cause" true by construction on every platform instead of
by accident on one.

The assertion is untouched. `slow_vendor_cannot_grow_the_uplink_ring_without_bound`
still gets its 4 KiB window, because that test *is* the slow-consumer condition.

## Rejected: retry it, or reserve the runner

The first attempt here added `retries = 2` and
`threads-required = "num-test-threads"` for this test, on the theory that CPU
contention on a shared runner was starving the mock vendor's thread. Reverted.
The CI evidence above refutes it: three attempts produced the same number to the
millisecond, and a genuinely contended machine does not do that. Retrying a
deterministic failure only buys two more of it.

## Out of scope

- `speaker_engine::embedding_worker::worker_tests::paused_boundary_planner_releases_session_and_exits_after_teardown`,
  which is separately unreliable under load. #349 is already open against it and
  treats its cause.

## Acceptance criteria

1. The head-of-line arm passes on Linux CI, with its assertion unchanged.
2. It still passes on macOS.
3. `slow_vendor_cannot_grow_the_uplink_ring_without_bound` and
   `a_bounded_ring_is_drained_faster_than_realtime_through_the_real_uplink`
   still pass, the first still exercising a constrained window.

## Verification

- macOS, locally: all three `uplink_replay` tests pass.
- Linux: CI is the only available Linux here — there is no container runtime on
  this machine — so criterion 1 is proven by the check on this pull request and
  not by a local run.
