# LUM-0222 — Two `live_common` tests alternate pass and fail on an identical tree

**Status:** Todo
**Track:** operations
**Priority:** P1
**Type:** quality
**Owner:** Unassigned
**Created:** 2026-08-12
**Updated:** 2026-08-12
**Issue:** #284

## Problem

Two tests in `apps/desktop/src-tauri/src/transcription/live_common.rs` return different results on
the same source tree, with no change between runs:

- `transcription::live_common::tests::boundary_heal_retries_three_times_and_generation_rollover_drops_stale_retry`
- `transcription::live_common::tests::boundary_advisory_sidecar_is_two_slot_nonblocking_and_never_marks_incomplete`

Measured on 2026-08-12 at commit `2d1305c`, running only those two tests, three times in a row:

```
Summary  2 tests run: 1 passed, 1 failed, 1286 skipped
Summary  2 tests run: 2 passed,           1286 skipped
Summary  2 tests run: 1 passed, 1 failed, 1286 skipped
```

The full suite passed 1250/1250 immediately before and after. Each test also passes reliably when
run entirely on its own.

## User impact

Indirect but real: **it makes the repository's own verification gate untrustworthy.**

`cargo nextest run` is step 6 of `pnpm verify` and is the evidence behind every "the Rust side is
green" claim. While these two alternate, any single green run has a chance of having been red, and
any single red run invites the reader to assume a flake and move on. That is exactly how a genuine
regression gets waved through.

During the 2026-08-12 session this cost real time three separate ways: a plain `cargo nextest run`
died and was initially recorded as a transient; an independent reviewer wrote "flake contradicted"
after one lucky green run and had to withdraw it; and a later run failed on the *second* of the two,
which had not been seen before.

## What is known

- Both live in the same module and both concern boundary advisory/heal scheduling, so a shared
  timing or task-ordering assumption in that module's test setup is the obvious first suspect.
- It is **not** simply parallel load: the alternation reproduces with a two-test filter.
- It is pre-existing. It was not introduced by the speaker-engine work on this branch — the earliest
  observation on 2026-08-12 predates every commit made that session.
- Neither test is `#[ignore]`d, so both run in the default gate.

## Scope

- Find the shared nondeterminism in `live_common.rs`'s tests and remove it, so both tests give the
  same answer on the same tree every time.

### Out of scope

- Deleting, `#[ignore]`-ing, or weakening either test to make the suite green.
  `.plumbline/core/90-failure-playbook.md` forbids it: *"never delete the test to go green"*. If a
  quarantine is genuinely needed as a stopgap, it must be visible, time-boxed, and recorded here.
- Any change to the production code paths those tests cover, unless the investigation shows the
  nondeterminism is in the product rather than the test.

## Implementation plan

1. Reproduce deterministically: run the two-test filter in a loop and record the failure rate.
2. Capture the actual assertion failure from a red run — the observations so far recorded only that
   the test failed, not what it asserted and got.
3. Read both tests for shared mutable state, wall-clock or sleep-based timing, unbounded channel
   assumptions, and task-join order.
4. Fix the cause; prove it with the same loop showing a stable result across at least 50 runs.

## Acceptance criteria

1. Running the two-test filter 50 consecutive times gives the same result every time.
2. `cargo nextest run` gives the same result across 10 consecutive full runs on an unchanged tree.
3. Neither test was deleted, ignored, or had an assertion weakened; the diff shows why the old
   behaviour was nondeterministic.

## Verification

- The two loops in the acceptance criteria, with their output recorded on the ticket.
- `cargo nextest run`, `cargo fmt --check`, `cargo clippy -- -D warnings`.

## Notes / updates

- 2026-08-12 — Opened after the third and fourth independent observations. Skills selected: none
  beyond the repository rule surface; this is a focused Rust concurrency investigation and the
  `debugger` agent role fits it better than any packaged skill.
