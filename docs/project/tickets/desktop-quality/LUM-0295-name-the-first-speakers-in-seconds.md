# LUM-0295 — Name the first speakers within seconds, not half a minute

**Status:** In Progress
**Issue:** #430
**Created:** 2026-09-26
**Updated:** 2026-09-26
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287, LUM-0292, LUM-0294

## Problem

In the real app on 2026-09-26 (native run 4: the registered five-voice fixture played as the
microphone, Speechmatics, nobody enrolled), no caption line had a speaker until 25 seconds into the
meeting. Every line before that waited 6–25 seconds and then all of them were named at once. A
second stall came later: lines spoken between 39 s and 60 s waited 16–25 seconds and were again
named together. Between the stalls, a new line was named in about 1.5 seconds, which matches the
headless measurement recorded for LUM-0287.

So for the first half-minute of a meeting, and in bursts after that, the reader sees only
"Unknown speaker".

The run used a debug build, so the same fixture was run again in an optimized build (native run 5):
the first names still arrived 27 seconds in. The delay is not build speed.

**Measured cause.** Replaying run 5's exact lines, arrival times and turns offline through the same
speaker attributor names a new line in 0.85 s (median; 1.9 s at the 90th percentile), with 92.7% of
speech correct and five speakers for five voices. So the engine decides quickly; its answers do not
reach the screen. When the attributor gives a waiting line its first speaker, the backend announces
only that "speakers changed". While a recording is live the captions deliberately ignore that
announcement (it once caused flicker), and the incremental read they use instead can skip a line
whose speaker changed after newer lines arrived. The captions refresh everything only on a "speaker
heal", which the attributor sends when a line moves from one speaker to another. So first names
pile up unseen in the backend until some unrelated relabel forces a full refresh — the bursts at
27 s and 49 s in run 5 each coincide with one.

## Goals

The first speaker is named within a few seconds of having said enough to recognise, and a live
line never waits more than a few seconds for its speaker, in a build that performs like the shipped
one.

## Scope

### In scope

- Live captions pick up every speaker change the backend has made — first names included — within
  about a second, without re-reading the whole transcript.
- Measured natively in an optimized development build on the registered fixture.

### Out of scope

- How captions are laid out while they wait (LUM-0294).
- Where turns begin and end (LUM-0292), unless the measurement shows that is the cause.

## Plan

- `apps/desktop/src/hooks/useTranscript.ts`: while captions are live, answer "speakers changed" with
  one small read of the lines created or re-attributed in the last few seconds (the backend stamps a
  speaker change with the same wall clock it stamps new lines with, so an overlap below the newest
  cursor cannot miss one). Reads are coalesced — one in flight, at most one queued — and the merge
  keeps every unchanged line's object, so nothing else re-renders.
- Rejected: sending "speaker heal" on every attributor pass. That makes the captions re-read the
  whole transcript every second, a cost that grows with the meeting.
- Tests in `useTranscript` for the live path: a first attribution arriving after newer lines is
  picked up; reads coalesce; a saved (not live) transcript behaves as before.

## Acceptance criteria

1. On the registered fixture in an optimized build with nobody enrolled, the live captions show a
   line's speaker within 3 s of the backend deciding it, and the first names of the meeting appear
   within 10 s of the start.
2. No full-transcript re-read per attributor pass; unchanged lines keep their rendered objects.
3. Existing transcript-store tests pass.

## Verification

Focused vitest on the transcript store; desktop suite; native interactive run with per-line
timing (temporary logging, never committed).

## Notes

2026-09-26 — Opened from LUM-0287's native acceptance (run journal entry 16:50Z). Capabilities:
none selected yet.

2026-09-26 — Root cause measured (run journal 17:35Z). In Progress on branch
`fix/lum-0295-live-names-arrive`, stacked on LUM-0294's branch. Capabilities: no skill loaded
(a change inside an existing store); the same independent reviewer process as LUM-0294.
