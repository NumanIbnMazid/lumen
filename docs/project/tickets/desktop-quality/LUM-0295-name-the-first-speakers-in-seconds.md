# LUM-0295 — Name the first speakers within seconds, not half a minute

**Status:** Todo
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

The run used a debug build, where the Rust code runs much slower than in the shipped app, so the
size of the problem in a shipped build is not yet known. That measurement comes first.

## Goals

The first speaker is named within a few seconds of having said enough to recognise, and a live
line never waits more than a few seconds for its speaker, in a build that performs like the shipped
one.

## Scope

### In scope

- Measure time-to-name natively in an optimized development build, and headlessly on the same
  fixture.
- Find what holds the live attributor back when it stalls (for example re-embedding every growing
  turn on each tick, or passes blocked behind other work) and fix it.

### Out of scope

- How captions are laid out while they wait (LUM-0294).
- Where turns begin and end (LUM-0292), unless the measurement shows that is the cause.

## Plan

1. Native interactive run with `CARGO_PROFILE_DEV_OPT_LEVEL=3` (still a development build, so the
   replay lane stays available) and the same fixture; record per-line time-to-name.
2. If the stall remains, time the attributor's work per tick (unit embedding, pass, apply) in
   `apps/desktop/src-tauri/src/speaker_engine/live_rows/runtime.rs` and fix what dominates.
3. Headless check on the speaker-harness legs that accuracy is unchanged.

## Acceptance criteria

1. In an optimized build, the first line of a meeting with nobody enrolled is named within 5 s of
   its speaker having spoken for 2 s, and no line waits longer than 5 s, on the registered fixture.
2. Harness legs unchanged.

## Verification

Native interactive run with per-line timing; speaker-harness legs; focused Rust suites.

## Notes

2026-09-26 — Opened from LUM-0287's native acceptance (run journal entry 16:50Z). Capabilities:
none selected yet.
