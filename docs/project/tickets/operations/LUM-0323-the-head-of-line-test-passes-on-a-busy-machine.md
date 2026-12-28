# LUM-0323: The head-of-line test passes on a busy machine

**Status:** Done
**Issue:** #511
**Landed:** commit 61c5f870 (PR #524)
**Created:** 2026-10-07
**Updated:** 2026-10-09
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

2026-10-08: Started (the next item after LUM-0326; local checks stand in for hosted CI while
billing is blocked, so a check that fails on a busy machine now blocks merges). Plan: time the test
alone and with the machine busy to find which part of its timing depends on load, then make the
drain check hold under load while the hog still has to show. Capabilities: no skill applies to a
test timing fix; an independent reviewer (a general-purpose agent briefed with
`.plumbline/agents/reviewer.md`) before merge; the writing-for-humans skill for owner-facing text.

2026-10-08: Cause found and fixed.

- **Cause.** The failing run's own line shows the hog behaved the same as in a passing run (starved
  8.2 s of a 12.6 s run, the same wall time); only the audio on the wire differed, 8.6 s instead of
  6.6 s. That 2.0 s is one shed. After the first stall nothing is shed, because the drain rate is
  not measured yet. After the second, the rate is about 0.28x, so the shed rule (decision 0001)
  drops 2 s only if the backlog is above the 4 s soft cap. The backlog is then 4.00 s plus whatever
  20 ms feeder pushes had not yet filled a 100 ms frame, so it sits on the cap or just above it,
  depending on where the feeder's pushes fall against the hog's stalls. The failing run's numbers
  match the case where it sat exactly on the cap and nothing was shed. The independent reviewer
  showed this in a scratch copy: starting the feeder 10 ms later reproduced that run's line (wire
  8.60 s, drain 0.68x) in 2 of 3 runs with the rate unchanged, and stubbing the rate to unmeasured
  reproduced it every time. The uplink code has not changed since 2026-10-06, so this was the same
  code passing and failing.
- **Fix.** The runtime arm now asserts what the hog causes: for at least half of the run the send
  loop had a frame waiting and was not scheduled, and its longest stall is longer than one wake can
  send (10 frames of 100 ms, taken from the product constants). The second check is what tells this
  hog from a short one: a 500 ms hog also starves most of a run, but one wake clears each of its
  stalls. The STARVED classification check is unchanged. The stale estimate in the comments (a
  0.24x tap) is gone; the arm measures 0.52x or 0.68x, depending on whether the shed fires after
  the second stall.
- **Acceptance.** 1: 10 of 10 runs passed with 14 processes spinning the CPU alongside (load
  average 13 to 15); every run starved about 8.2 s of 12.6 s with a longest stall of about 4.0 s.
  The recorded failing run passes the starved-share check (8,205 ms of 12,610 ms; its longest stall
  was not printed then). 2: with the hog removed the test fails (starved 1.9 s of 10.0 s); with a
  500 ms hog, whose stalls one wake clears (drain 1.00x), it fails on the longest stall (521 ms)
  although 77% of that run was starved, so both new checks are needed. The reviewer's own undo
  checks agree (a hog that yields instead of holding the thread fails, and so does a missing peak).
  3: macOS here; Linux CI when billing is back (LUM-0243).
- **Not covered here:** `sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded` in
  the transcript buffer counted 4 allocations once on 2026-10-08 under load and passed on rerun.
  That test is already tracked by LUM-0222 (#284, recorded there on 2026-08-12 as failing 1 run in
  4); the new occurrence is added to its notes. Also left as it is: the comment in
  `audio/buffer.rs` and the LUM-0165 text still describe this test as reproducing the slow tap,
  which no test pins now.

2026-10-09: Landed and closed.

- PR #524 merged on main as commit 61c5f870, a squash of the reviewed and checked head,
  commit 55ca0acd (its tree is the head's tree), after an independent review that asked for text
  changes (the cause had named the wrong mechanism) and a follow-up review that approved with
  nits; all of it is in the merged change.
- **Hosted CI could not run:** GitHub Actions billing stopped every job before it started (zero
  steps). The owner chose "Merge it" for this pull request, so it merged on recorded local
  verification under `.rules/blocked-verification.mdc`: `pnpm ci:parity` gave `local-parity-pass`
  at the merged tree. The evidence and its coverage gaps are on the pull request. Follow-up:
  LUM-0243 re-runs PR Checks on commit 61c5f870 when billing is back.
- **Acceptance:** 1 (10 of 10 runs under load) and 2 (fails with the hog removed or shortened)
  hold, as recorded above; 3 holds on macOS, and Linux follows with the hosted re-run.
