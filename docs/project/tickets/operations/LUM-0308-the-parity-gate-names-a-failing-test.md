# LUM-0308 — The local CI gate names the test that failed

**Status:** In Review
**Issue:** #464
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:** commit 5ebb9687867f4fab3cde3d83fb2fdee5776ca69d (PR #466)
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P2
**Type:** chore
**Related:** LUM-0282, LUM-0304

## Problem

`pnpm ci:parity` is the gate every merge relies on while hosted CI is billing-blocked
(`.rules/blocked-verification.mdc`). When a step fails, its report keeps one summary line. On
2026-09-30 the first run at PR #455's head failed in the Rust tests with only "error: test run
failed" recorded; the same command then passed twice by hand and on a full re-run at the same
commit, so the failing test — very likely a flaky one — could not be named, quarantined, or fixed.
A flaky failure that cannot be named will come back, and each time it costs a full re-run and an
unexplained red line in a merge record.

## Goals

A failed parity step records which tests failed, so a flaky failure is named the first time it
happens.

## Scope

### In scope

- `scripts/ci-parity.mjs`: on a failed step, keep the failing test names (nextest failure lines,
  retried tries included; `cargo test` `... FAILED` lines, vitest `FAIL`/`×` lines, `node --test`
  `not ok` lines) and a bounded tail of the output in the report, with the home directory shown as
  `~`.
- `scripts/ci-parity.test.mjs`: tests for each runner's failure shape and the bound.

### Out of scope

- Retrying failed steps automatically (a re-run stays a deliberate, recorded act).
- Changing which jobs run or how the verdict is decided.

## Plan

1. Parse failure lines per runner from the step's output; store `failures: string[]` (capped) and
   `outputTail` (last N lines, capped) on the step when its exit code is non-zero.
2. Print the failing names in the console summary.
3. Tests with recorded output samples of each runner.

## Acceptance criteria

1. A failed Rust, TypeScript or Node test step's report names the failing tests.
2. A passing step's report is unchanged.
3. The report stays bounded in size.

## Verification

`node --test scripts/ci-parity.test.mjs`; a deliberately failing local step; `pnpm ci:parity`
before merge; an independent review.

## Notes

2026-09-30 — Opened after PR #455's first parity run failed in the Rust tests with no test named
(recorded on the PR). Capabilities: none selected yet.

2026-09-30 — Implemented. A failed step now records `failures` (nextest `FAIL`/`TIMEOUT`/`SIG…`
lines, `cargo test` `… FAILED`, vitest `FAIL`/`×`, `node --test` `not ok`; at most 40) and
`outputTail` (the last 40 lines, each at most 300 characters); a passing step's record is unchanged.
The console summary prints the failing lines. The summary line also tolerates nextest's indented
`Summary [` line, which a failed run prints after its failure list — the likely reason the 2026-09-30
report kept only "error: test run failed". Tests: each runner's failure shape, the bounds, and a
real failing child process through `runCommand`; undo checks (the old summary pattern; no failure
recording) each fail a test. Capabilities: no skill loaded (a small change in an existing script
with its own tests); an independent reviewer before merge.

2026-09-30 — Review fixes. The independent review found that nextest spells a retried test's
failure differently (`TRY 3 FAIL`, `TRY 3 ABRT`), so the first version named nothing for exactly the
timing-sensitive tests this repository retries. Measured with cargo-nextest 0.9.143 on a throwaway
crate: one try prints `FAIL`, `FAIL + LEAK`, `LEAK-FAIL`, `TIMEOUT`, `SIGABRT`/`SIGKILL`/`SIGSEGV` or
`ABORT SIG 10`; a retried test prints `TRY n` with `FL+LK`, `LKFAIL`, `TMT`, `ABRT`, `KILL`, `SEGV` or
`SIG 10`; and a test that passes on a retry still prints its earlier `TRY 1 FAIL`. The parser now
accepts every one of those, reads nextest's final list after `Summary [` when the run printed one
(each failed test once, a test that passed on a retry not at all), and shows the home directory as
`~` in the failure lines, the tail and the summary, so a failing report can be pasted into a PR. On
the real captured output every failed test is named once and the flaky and leaky-but-passing tests
are not. New tests pin each spelling, the retry and flaky cases, a run cut off before its summary,
passing lines that mention a status, and the redaction; undo checks (no `TRY` prefix, no final-list
read, no start-of-line anchor, no leak statuses, no redaction) each fail at least one test.

2026-09-30 — Confirmation (APPROVE WITH NITS). One gap found by interrupting a real nextest run: it
prints its summary with no list after it, so no failure was read. When the list after the summary
holds no failing status, the parser now reads the whole output, as it already did without a
summary; a new test pins the interrupted shape, and undoing the fallback fails it.

2026-09-30 — PR #466 landed on main as commit 5ebb9687 under the recorded local-verification
protocol (`pnpm ci:parity` passed at the verified head, whose tree the squash commit matches; the
owner's written authorization is quoted on the PR). Every later merge that day ran the new gate.
In Review: what remains is the next real failing parity run naming its test in the report.
