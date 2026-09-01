# LUM-0275 — A starvation test encodes a macOS socket buffer as a general truth

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Issue:** #358
**Landed:**
**Created:** 2026-09-02
**Updated:** 2026-09-02
**Related:** LUM-0272, LUM-0273, LUM-0274 (the other three reasons PR CI was red
regardless of the change under review)

## Problem

`transcription::soniox::uplink_replay::persisted_timing_identifies_runtime_head_of_line_starvation`
fails on Linux CI and passes on macOS. It is **not** flaky — two CI runs
produced numbers within one millisecond of each other:

```text
head-of-line blocking must read as STARVED, got blocked=8380ms starved=4064ms
head-of-line blocking must read as STARVED, got blocked=8379ms starved=4063ms
```

The assertion is `starved_ms > blocked_ms * 2`. On macOS it holds comfortably.
On Linux the classification inverts: blocked is roughly twice starved. Each
machine is stable and they disagree, so this blocks every pull request and
cannot be re-run away.

It is the last of four checks that were failing on every PR for reasons
unrelated to the change under review. The other three are fixed in LUM-0272's
PR; this one is left because the fix is not obvious and shipping a guess that
can only be tested by pushing to CI is worse than naming the cause.

## Cause, as far as it is traced

The arm's stated premise is in its own comment:

> Vendor reads as fast as it can, so the socket cannot be the cause by
> construction

That premise is genuinely built for: `consume_rate = 0.0` means unthrottled, and
`run_stall_arm` gives the mock vendor its own thread and its own runtime
precisely so it cannot compete with the thread under test.

The premise still fails on Linux, because the socket is **bidirectional**. The
mock vendor emits a final roughly every second of consumed audio, and it does so
with `ws.send(...).await` *inside its own read loop*. The uplink under test is
being deliberately hogged for 4 s at a time, so it is not reading those finals.
The vendor's write buffer fills, its send blocks, and a blocked send inside the
read loop means **the vendor stops reading audio**. The uplink's next write then
blocks for real — and is correctly measured as blocked rather than starved.

macOS never sees this because its loopback buffers are auto-tuned large enough
to absorb the whole short test. The file already knows this and says so:

> Loopback TCP socket buffers are large enough to absorb a whole short test, so
> a merely slow peer never blocks the client.

That sentence is a macOS observation written as a general one. Linux's default
loopback buffers are far smaller, the finals back up, and the arm measures the
interaction of the hog with bidirectional backpressure instead of the scheduler
starvation it means to attribute.

## Approach

Restore the premise on every platform rather than tuning the threshold. A
threshold that is loosened until Linux passes would stop the test distinguishing
starvation from blocking, which is the only thing it exists to do.

The most likely shape: make the mock vendor's finals emission unable to block
its read loop — split the websocket and drive the sink from a separate task on
the vendor's own runtime, so a peer that is not reading finals cannot stop the
vendor reading audio. Check what else uses `run_mock_vendor` before changing it;
several tests do, and some may depend on finals arriving in step with reads.

Explicitly sizing the socket buffers is an alternative, but it makes the test
depend on a number rather than on the property it is asserting.

## Acceptance criteria

1. The test passes on Linux CI and on macOS, repeatedly.
2. It still fails if the classification genuinely inverts — the threshold is not
   loosened to make the symptom go away.
3. The premise is enforced by construction rather than by the host's socket
   buffer sizes, and the comment claiming a general truth is corrected.

## Verification

- CI on Linux, several runs.
- `cargo nextest run --bin lumen persisted_timing_identifies_runtime_head_of_line_starvation`
  on macOS, several runs.
- Worth building: a way to reproduce the Linux behaviour on macOS by explicitly
  shrinking the loopback buffer, so this is fixable without a push-to-CI loop.
