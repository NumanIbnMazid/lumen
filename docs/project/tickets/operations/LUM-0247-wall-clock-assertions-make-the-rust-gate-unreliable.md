# LUM-0247 — Wall-clock assertions make the Rust gate unreliable

**Status:** Done
**Track:** operations
**Priority:** P1
**Type:** quality
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-12-28
**Landed:** commit e4c41c8a
**Issue:** #311
**Related:** LUM-0187, LUM-0246

## What happens

`cargo nextest run` fails intermittently on a clean tree with no code change. Two consecutive full
runs gave `1436 passed; 2 failed` and then `1438 passed; 0 failed`.
A `pnpm ci:parity` run at commit `a6ac436a` reported **Test (Rust) passed, 1438/1438**;
the next run, at commit `2ab38881`, reported **Test (Rust) failed** — same tree, different verdict.

That makes the gate unusable for its one job. While hosted CI is blocked (LUM-0187), the parity
report is the *only* evidence standing behind a merge, and a gate that answers differently on
identical input cannot distinguish a real regression from noise. It also silently teaches everyone
to re-run until green, which is how a genuine failure gets merged.

## The mechanism, measured

Two unrelated causes, both consequences of `nextest` running ~14 test processes at once.

### 1. Perf budgets asserted against wall clock

Three paging tests in `db/mod.rs` asserted a 100 ms "offline interaction budget" against
`Instant::elapsed()`. Measured on the same machine:

| measurement | runner to itself | ~14 sibling processes |
| --- | ---: | ---: |
| 10k bounded page | 31 ms | **341 ms** |
| name-sorted 10k page | 65 ms | **374 ms** |

The query did not change. The reading did. Asserted this way the budget grades the runner's load.

This file had already decided the right answer and only applied it in one place:
`report_perf_budget` prints the number, does not fail, and enforces under
`LUMEN_ASSERT_PERF_BUDGETS=1`. Three hard asserts had never been converted to it. They are now, so
all four page budgets in the file are treated alike and the budget is still enforceable on demand.

### 2. A setup step that was never guaranteed

`boundary_advisory_sidecar_is_two_slot_nonblocking_and_never_marks_incomplete` filled the queue with
three bare `assert!(sidecar.try_submit(...))` calls. But `try_submit` takes the state lock with
`try_lock` and answers `false` rather than wait — which is the exact property the test exists to
check. A paused worker still re-takes that lock on every pass of its loop, so a setup submit loses
the race: **7 runs in 10** on a loaded machine.

The test asserted its setup could not fail, against a function documented to decline. The setup now
retries until the queue accepts, with a 5 s deadline and a message naming what went wrong. Nothing
is weakened — the rejection actually under test is a **stale generation** (6 against a current 7),
which is checked before any lock is taken and which no amount of retrying would ever accept.

That test also had a 5 ms bound on how long a rejected submit may take. Instrumented, the call costs
**41–166 ns** — the bound is thirty thousand times the real cost, so it could only ever be tripped
by this thread being descheduled mid-measurement. Preemption is a one-sided error: it can inflate a
reading, never shrink one. The test now takes the smallest of five readings, which a genuinely
blocking or sleeping implementation still fails in every sample.

## Evidence

Before: 1 failure in 6 full runs, then 7 flaky and 1 hard failure in 10 once the machine was warm.

After: **12 consecutive full runs, 1438 passed / 0 failed / 0 flaky**, with no retry override added
— the `.config/nextest.toml` retry list is unchanged from before this ticket.

`cargo clippy --all-targets` reports 0 errors and no unused imports.

## Not fixed here, and known

- Two tests flake under **`cargo test`** (shared-process, threads) but never under `nextest`, whose
  process-per-test isolation removes the cause: `ipc::cloud_sync::tests::
  unconfigured_url_reports_fully_disabled_and_calm` and `speaker_engine::embedding_worker::
  worker_tests::paused_max_boundary_planner_is_cancelled_by_stop_and_reconnect_while_pause_is_held`.
  Both pass alone. The gate uses `nextest`, so neither blocks it. Almost certainly a shared global
  (an env var or static) that one test mutates while another reads.
- Three further wall-clock bounds of the same family exist and have **not** been observed to fail:
  `live_common.rs:2351` (5 ms), `live_common.rs:2355` (250 ms), `embedding_worker.rs:4579`
  (200 ms). Left alone deliberately — rewriting a test that has never failed is a guess, not a fix.
  The 5 ms one is the same shape as the bound corrected above and is the likeliest to surface next.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. The hosted Rust tests have now passed on three commits in a row. The bounds listed under "Not fixed here" have still never failed. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.
