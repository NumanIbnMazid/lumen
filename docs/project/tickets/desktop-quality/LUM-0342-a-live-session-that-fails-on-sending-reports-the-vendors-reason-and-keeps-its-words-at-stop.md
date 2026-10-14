# LUM-0342: A live session that fails on sending reports the vendor's reason and keeps its words at Stop

**Status:** Todo
**Issue:** #553
**Created:** 2026-10-14
**Updated:** 2026-10-14
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0336, LUM-0338

## Problem

When the app can no longer send audio to Soniox in the middle of a meeting (a write that fails
or times out, often because the network stalled), two things still go wrong after LUM-0336:

- The vendor's own reason is not what the reconnect loop sees. LUM-0336 gives the receive side
  half a second to save what it holds; in that time it can read a frame the vendor sent, for
  example a refused key. But its result is dropped, and the loop classifies the send error
  ("uplink write timed out") instead, so a refusal that should end the stream is retried, and
  the log names the wrong cause. Before LUM-0336 that frame was never read at all.
- A Stop pressed while the send side is stuck (a natural reaction to frozen captions) loses the
  last words. When the stuck write fails after Stop, the send side ends before it could send the
  finalize, so there is no drain, and the receive side is aborted at once with the confirmed
  words not yet on a line and the ones Soniox had not confirmed. `main` does the same.

Both were found by LUM-0336's independent reviews (its first review's F3 and its second
review's R2-2) and left out of that change on purpose.

## Goals

- When the send side fails first, a refusal the vendor sent is what decides the reconnect.
- A Stop during a stalled send keeps the words the receive side holds, inside Stop's bound.

## Scope

In scope:

- `apps/desktop/src-tauri/src/transcription/soniox.rs`: `end_receive_side` returns the receive
  side's result, and `stream_once` prefers a vendor's own error over the send error; the grace of
  `end_receive_side` also for a Stop whose send side failed first, capped by the time left before
  the hard stop so `WORST_CASE_STOP_HOLD_MS` still holds.
- Tests with a vendor of controlled timing, through `stream_with_reconnect` for the first point.

Out of scope:

- Vendors other than Soniox.

## Acceptance criteria

1. A vendor refusal read after the send side failed decides the reconnect, and a test shows it
   through the reconnect loop.
2. A Stop during a stalled send keeps the held words, and Stop stays inside
   `WORST_CASE_STOP_HOLD_MS`; tests show both.
3. Rust gates pass and an independent review approves.

## Verification

- Loop tests with a local vendor, as in LUM-0336.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-14: opened from LUM-0336's two reviews, whose change leaves both points as they were.
