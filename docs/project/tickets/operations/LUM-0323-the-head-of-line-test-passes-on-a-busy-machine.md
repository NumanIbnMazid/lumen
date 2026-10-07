# LUM-0323: The head-of-line test passes on a busy machine

**Status:** Todo
**Issue:** #511
**Created:** 2026-10-07
**Updated:** 2026-10-07
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P3
**Type:** bug
**Related:** LUM-0281, LUM-0275, LUM-0322

## Problem

`transcription::soniox::uplink_replay::persisted_timing_identifies_runtime_head_of_line_starvation`
checks that a single-thread hog in the runtime starves the Soniox uplink. Its last assertion asks the
runtime arm to drain below 0.6 times realtime. On 2026-10-07 a full local `cargo nextest run --bin
lumen` failed on it with "the RUNTIME arm did not reproduce a sub-realtime tap (drain 0.68x)" while
other builds and benches were loading the machine. Run alone right after, it passed 3 of 3, and the
full suite passed on the same commit when rerun. The change under test (LUM-0322) did not touch the
transcription code.

So a busy machine can turn the local gate red with no code change, and a red gate that is "probably
load" is how a real regression gets waved through. CI has not shown this failure. LUM-0281 fixed a
different, deterministic failure of the same test on Linux (its STARVED assertion), whose cause
LUM-0275 also describes; neither covers machine load.

**User impact:** none in the product. It costs reruns and attention when the local gate goes red on
a loaded machine.

## Goals

The test still proves that the runtime hog starves the uplink, without depending on how busy the
machine is.

## Scope

### In scope

- `apps/desktop/src-tauri/src/transcription/soniox.rs` (the `uplink_replay` test): make the drain
  check hold under load, for example by comparing the runtime arm with a control arm measured in the
  same run instead of a fixed 0.6, or by asserting what the hog causes (starved time) rather than an
  absolute rate.

### Out of scope

- The uplink code itself and the other `uplink_replay` tests.

## Acceptance criteria

1. The test passes in 10 of 10 local runs with a CPU-heavy job running alongside it.
2. It still fails when the runtime hog is removed (undo check).
3. It still passes on Linux CI and macOS.

## Verification

Local runs with and without a parallel CPU load, an undo check, CI.

## Notes

2026-10-07: Opened during LUM-0322's gates as the failure playbook asks for a test that passes and
fails on the same tree. Evidence: the failing run's log line above (drain 0.68x against 0.6), then
3 of 3 passes alone and a clean full rerun (2168 passed) on the same commit. Not started.
Capabilities: none selected yet.
