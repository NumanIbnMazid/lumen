# LUM-0327: The sealed-boundary allocation test fails rarely on unchanged code

**Status:** Done
**Issue:** #526
**Landed:** commit cb43f50a (PR #527)
**Created:** 2026-10-09
**Updated:** 2026-10-09
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P3
**Type:** bug
**Related:** LUM-0222, LUM-0323

## Problem

`live_transcript_buffer::tests::sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded`
asserts that the sealed boundary commit allocates nothing on the committing thread. It has failed
twice on unchanged code: in August it flaked about 1 run in 4 in parallel (recorded in LUM-0222),
and on 2026-10-08 it counted 4 allocations once in a local run of 560 tests, then passed on rerun.
The counter is per thread. Under nextest each test runs in its own process, so no other test can
reach the counter there. In one libtest process (plain `cargo test`) another test can: it fills the
process-wide `ATOMIC_COMMIT_PAUSE` slot that the measured commit checks, and taking that pause
sends on a channel inside the measured window.

**User impact:** none in the product. The gates run nextest, where this cannot happen; a red
one-process run (`cargo test`, as focused local checks often are) costs a rerun and suggests a
regression that is not there.

## What is known

- Not reproduced alone on 2026-10-09: 600 runs of this test (12 at a time, with 14 processes
  spinning the CPU) and 20 full nextest runs (10 quiet, 10 loaded) all passed.
- Reproduced on demand by the independent reviewer: run together with
  `stop_and_commit_have_one_atomic_winner_at_every_fixed_operation` in one test process, it fails
  almost every time (94 of 100 in the author's rerun), with the allocations at the commit's first
  pause point. The 2026-10-08 run was most likely a single libtest process (the run journal and
  that day's logs point to one).
- The commit path (`commit_soniox_boundary_plan`) has no time-based branch; its locks are taken in
  one fixed order. The panic message prints the allocation marks per phase; the 2026-10-08 output
  was lost before anyone recorded them. Any future failure should record the runner as well.

## Scope

### In scope

- `apps/desktop/src-tauri/src/live_transcript_buffer.rs`: key the test-only pause slot to the
  buffer it was installed for (by meeting id, as the planner barrier is keyed), so a commit only
  takes its own buffer's pause.

### Out of scope

- Deleting, ignoring or loosening the zero-allocation assertion.

## Acceptance criteria

1. The cause is named from a captured failure or a deliberate reproduction.
2. The fix keeps the zero-allocation contract, the pair in one process stops failing, and 10
   consecutive full runs pass.

## Verification

The pair in one process 100 times before and after, 10 consecutive full `cargo nextest run`
passes, gates.

## Notes

2026-10-09: Split out of LUM-0222, whose other members are fixed. Capabilities: none selected yet.

2026-10-09 (later): The independent reviewer of LUM-0222 reproduced the failure and named the
cause (above). Fixed in the same pull request as LUM-0222: the pause slot now records the meeting
id of the buffer that installed it, and `pause_atomic_commit_for_test` takes the pause only for
that buffer. The pair in one process: 94 failures in 100 before, 0 in 100 after. The
zero-allocation assertion is unchanged. Capabilities: the same as LUM-0222 (no skill applies; an
independent reviewer before merge).

2026-10-09: Landed and closed with LUM-0222 in PR #527 (commit cb43f50a, on recorded local
verification after the owner's "Merge it"). Acceptance: 1, the cause is named from a deliberate
reproduction; 2, the zero-allocation assertion is unchanged, the pair in one process passed 100 of
100 (the reviewer's own runs 200 of 200) and ten consecutive full runs passed.
