# LUM-0222 — Two `live_common` tests alternate pass and fail on an identical tree

**Status:** Done
**Track:** operations
**Priority:** P1
**Type:** quality
**Owner:** Unassigned
**Created:** 2026-08-12
**Updated:** 2026-10-09
**Issue:** #284
**Landed:** commit cb43f50a (PR #527)

## Problem

Two tests in `apps/desktop/src-tauri/src/transcription/live_common.rs` return different results on
the same source tree, with no change between runs:

- `transcription::live_common::tests::boundary_heal_retries_three_times_and_generation_rollover_drops_stale_retry`
- `transcription::live_common::tests::boundary_advisory_sidecar_is_two_slot_nonblocking_and_never_marks_incomplete`

Measured on 2026-08-12 at commit `4727659`, running only those two tests, three times in a row:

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

## 2026-08-12 — the rate was measured, and a third test joined

The original filing said "alternates". Measured properly since, the picture is worse.

**Rate at HEAD `497824cb`, in a clean detached worktree with no in-flight work present**, five full
`cargo nextest run --no-fail-fast` runs:

```
1250 passed  ·  1249 passed / 1 failed  ·  1249 passed / 1 failed  ·  1249 passed / 1 failed  ·  1250 passed
```

**It fails roughly three runs in five.** The same rate was observed on a working tree carrying
unrelated changes, which is how that work was exonerated rather than blamed. A gate that fails more
often than it passes is not a gate, and the first instinct on seeing it red is to assume a flake —
which is exactly how a real regression gets waved through. That nearly happened once already this
session.

**A third test belongs here**, same shape, different module:
`db::streaming_insert_tests::paged_name_sort_bounds_ten_thousand_maximum_expansion_titles`. It failed
once during a heavily loaded run and passed 3/3 in isolation and in two subsequent full runs. It is a
timing-bounded performance assertion over 10,000 titles, so it is load-sensitive by construction
rather than nondeterministic in the same way as the two `live_common` tests. Fixing it may mean
giving it headroom or making it measure work rather than wall-clock; it should not be fixed by
raising the bound to whatever the machine happened to produce, which this repository has recorded
as a mistake before.

Three load-sensitive tests in the default gate is a gate problem, not three coincidences. Priority
stays P1.

## Notes / updates

- 2026-08-12 — Opened after the third and fourth independent observations. Skills selected: none
  beyond the repository rule surface; this is a focused Rust concurrency investigation and the
  `debugger` agent role fits it better than any packaged skill.

## 2026-08-12 — the actual assertions, captured at last, and they are not nondeterminism

The plan's step 2 asked for the assertion text from a red run, because every observation so far had
recorded only *that* a test failed. Reproduced under full-suite load and captured:

```
db::streaming_insert_tests::paged_name_sort_bounds_ten_thousand_maximum_expansion_titles
  panicked at db/mod.rs:14747:
  10k maximum-expansion name page exceeded budget: 122.269708ms

db::streaming_insert_tests::paged_meeting_search_bounds_a_ten_thousand_meeting_library
  panicked at db/mod.rs:14404:
  filtered 10k page exceeded the 100 ms offline interaction budget: 141.702709ms
```

**Two of the three are wall-clock budget assertions, not nondeterministic logic.** They assert a
100 ms ceiling and measure the machine as much as the code. Under a loaded run they exceed it —
122 ms and 142 ms here — and on an idle machine they pass. Nothing about the code under test varied.

That reclassifies them. They are not flaky in the `live_common` sense of a shared timing or
task-ordering assumption; they are **performance assertions with no headroom**, which on a busy
developer machine or a shared CI runner will fail by construction.

**The fix is already visible in the tests' own output.** They print deterministic quantities beside
the timing:

```
meeting-library scale=10000: legacy_rows=10000 legacy=111.783583ms;
                             bounded_rows=50   bounded=86.215916ms; payload=9752B
```

`bounded_rows=50` and `payload=9752B` do not vary with machine load. The property these tests exist
to protect — that a 10,000-row library is paged rather than scanned — is fully expressed by those
two numbers. **Assert on the work done, not the time taken**, and report the timing without asserting
it. That keeps the guarantee, removes the false failures, and does not raise a bound to whatever the
machine happened to produce, which this ticket already forbids.

The third test, `boundary_heal_retries_three_times_and_generation_rollover_drops_stale_retry`, did
**not** reproduce in six consecutive two-test runs or in the first full run, and its assertion has
still not been captured. It may be genuinely different in kind from these two. Do not assume one fix
covers all three.

## 2026-08-12 — the third test's nondeterminism, found. Step 3 of this plan, done.

The plan's step 3 asked someone to read the test for shared mutable state, wall-clock timing and
task-join order. Doing that finds it immediately, in
`boundary_heal_retries_three_times_and_generation_rollover_drops_stale_retry`:

```rust
let dirty_deadline = Instant::now() + Duration::from_secs(1);
while !sidecar.heal_dirty_for_test() && Instant::now() < dirty_deadline {
    std::thread::yield_now();
}
assert!(sidecar.heal_dirty_for_test());
```

**A one-second busy-wait, then a hard assertion.** The test spins on `yield_now()` waiting for a
background worker to set a flag, and asserts unconditionally when the deadline passes.

That is nondeterministic by construction under CPU contention. Worse, `yield_now()` in a tight loop
does not idle — it *competes* for the very CPU the worker it is waiting for needs. With sixteen test
threads already running, the thread that must set `heal_dirty` may simply not be scheduled inside one
second of another thread spinning.

This is a different failure mode from its two siblings, exactly as suspected. They were wall-clock
*budget* assertions on work this thread did. This is a wall-clock *deadline* on work another thread
must do, and the waiting strategy actively starves it.

**The fix is a real signal, not a longer deadline.** Have the sidecar notify — a `Condvar`, a channel
send, or a `park`/`unpark` pair — and have the test block on it. Raising the timeout or spinning
longer only moves the failure to a busier machine, and this ticket already forbids raising a bound to
whatever the machine happened to produce.

**Note on reproduction:** after `5ff8c19` removed the two sibling wall-clock assertions, this test
went **11 consecutive runs green** (8 isolated at `-j 16`, 3 full-suite). That is consistent with the
mechanism above rather than evidence of a fix — fewer failing tests means a shorter, less contended
suite, which gives the worker a better chance inside its one second. It has not been fixed and should
not be closed on a green streak.

## 2026-08-12 (later) — the third test is racing to OBSERVE a transient, not waiting for a flag

My earlier reading here was wrong and is corrected. I proposed that the busy-wait starved the worker
and that sleeping instead of spinning would fix it. Measured: replacing `std::thread::yield_now()`
with a 1 ms `sleep`, deadline unchanged, makes the test fail **5 runs out of 5** — deterministically,
where before it was intermittent.

That inverts the diagnosis. If the loop were waiting for a flag to be *set*, sleeping would help,
because it hands the core to the worker. Failing every time when the poll gets slower means the test
is not waiting for a state to arrive — **it is racing to catch a state before something clears it
again.** Spinning wins that race by polling constantly; a 1 ms sleep misses the window.

So `heal_dirty` is transient by design, and the assertion at
`live_common.rs:2208` succeeds only if the poll happens to land inside a brief interval. That is
inherently racy and no amount of deadline tuning fixes it — the reverted attempt is the proof, in
both directions.

**The fix must remove the observation race, not adjust the waiting.** The sidecar needs to record
that a heal became dirty — a latch, a counter, or a completion signal the test can read after the
fact — rather than the test trying to catch the flag mid-flight. That is a small production change
(`BoundaryAdvisorySidecar` already exposes `heal_dirty_for_test` and `force_emit_success_for_test`,
so the seam exists) and it is the honest fix.

**Reverted**; nothing shipped. The test is back to its intermittent self and the suite is green.

This also supersedes the "11 consecutive green runs" note above as evidence of anything: a race that
is won more often on a quiet machine is exactly what that streak shows.

## 2026-08-13 — two more members of this class, measured

Found while verifying an unrelated branch. Both are in
`speaker_engine::embedding_worker::worker_tests`:

- `paused_boundary_planner_releases_session_and_exits_after_teardown`
- `paused_engine_row_and_timeline_planning_do_not_delay_real_tail_or_fifo`

Measured behaviour:

| condition | result |
| --- | --- |
| `cargo test --bin lumen -- --test-threads=1` | passes, 3 runs of 3 |
| full parallel suite, idle machine | 1 failure in 4 runs, alternating between the two |
| full parallel suite, load average ≈ 5.7 | fails 3 runs of 3 |

Proved pre-existing by stashing the branch's changes and running the full suite
on the clean tree: same failures, same alternation.

The failure is `recv_timeout(...).expect("production planner reached the bounded
pause")` returning **`Disconnected`, not `Timeout`**
(`embedding_worker.rs:4241`). That distinction matters: the planner thread ended
before it reached the test barrier, rather than being slow to get there. So this
is not a timeout that a longer deadline would fix — raising it would only hide
the race.

A third member of the same family, found in the same session:
`sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded` flakes
1 run in 4 in parallel and passes 3 of 3 serially. Its allocation counters are
thread-local, so the interference is cross-thread measurement rather than shared
state — a different mechanism from the two above, same symptom.

Not fixed here, deliberately. Diagnosing a race needs a quiet machine and a
measurement loop; patching a timing-sensitive concurrency test while the machine
is loaded is how a fake fix lands. What the next session needs: why the planner
thread exits before the barrier under load, starting from whether
`spawn_boundary_planner` can drain and exit between `try_submit` returning true
and the barrier being reached.

2026-10-08: `sealed_boundary_commit_is_zero_allocation_and_fixed_operation_bounded` failed again
once, counting 4 allocations in a local run of 560 tests while benches loaded the machine, and passed
on rerun. Same symptom as above; recorded from LUM-0323, which fixed a different load-sensitive
test (the Soniox head-of-line test) and does not touch this one.

2026-10-09: Started. Since August two of the causes above were fixed in the code: the heal test
now reads a latch (`heal_was_armed_for_test`) instead of racing to catch a transient flag, and the
two 10,000-row database tests report their timing (`report_perf_budget`) instead of asserting it.
The plan now: measure which tests still give different answers on the same code (ten full runs on
a quiet machine and ten with the machine loaded), capture each failure's assertion, then fix the
cause of each one found, test by test. Capabilities: no skill applies; an independent reviewer (a
general-purpose agent briefed with `.plumbline/agents/reviewer.md`) before merge; the
writing-for-humans skill for owner-facing text.

2026-10-09: Measured on main, then the remaining causes fixed.

- **What still flaked.** Ten full `cargo nextest run` passes on a quiet machine and ten with 14
  processes spinning the CPU: 19 of 20 passed. The one failure was a test not listed above,
  `transcription::soniox::uplink_replay::slow_vendor_cannot_grow_the_uplink_ring_without_bound`:
  "harness defect: the 30s preload never reached the ring (peak 1.00s)". Its sampler task reads the
  ring's depth every 20 ms to find the peak, but the send loop's first wake finds the ring above
  the 10 s ceiling, sheds it to 2 s (half the 4 s soft cap) and sends 1 s of that, so a sampler
  whose first read comes after that wake sees about 1 s. Fixed by reading the depth right after the
  preload push, before anything can drain the ring, and checking it there; the reported all-time
  peak starts from that reading. The test now also checks that the sampler took at least one
  steady-state reading; the old check only proved, as a side effect, that the sampler ran once
  early. With only 1 s pushed the test fails at once; with a sampler that never reads it fails at
  the end of the run.
- **Already fixed in the code since August** (no failures in the 20 runs): the heal test reads a
  latch instead of racing a flag that clears itself (commit 2d7e2655); the sidecar test, the second
  test in this ticket's title, retries its queue setup and keeps the fastest of five timings
  (commit e4c41c8a, LUM-0247); the two 10,000-row database tests report their timing instead of
  asserting it (commit 5ff8c190, and commit e4c41c8a for two more budgets in the meeting-library
  test); the two paused-planner tests hold a lock across their shared barrier slot, so a concurrent
  test can no longer overwrite it (commit ad262f6a).
- **The allocation test, split out as LUM-0327 and fixed here too.** It did not fail in 600 runs of
  it alone nor in the 20 full runs. The independent reviewer found the cause: in one test process
  (plain `cargo test`, not nextest), another test fills the process-wide pause slot that the
  measured commit checks, and taking that pause sends on a channel inside the measured window. The
  2026-10-08 failure was most likely in such a one-process run (the run journal and that day's
  logs point to a single libtest process). The pause is now keyed to the buffer it was
  installed for, so no other commit can take it; the pair in one process went from 94 failures in
  100 to none. Details in LUM-0327.
- **Acceptance.** 1: the original two-test filter passed 50 of 50. 2: ten consecutive full runs on
  the fixed tree passed 2210 of 2210 each. 3: no test deleted or ignored and no assertion weakened;
  the preload check moved to where it cannot race, and a check that the sampler ran was added.

2026-10-09: Landed and closed.

- PR #527 merged on main as commit cb43f50a, a squash of the reviewed and checked head,
  commit 4010ad86 (its tree is the head's tree), after an independent review that asked for
  changes and a follow-up review that approved with nits; all of it is in the merged change.
- **Hosted CI could not run:** GitHub Actions billing stopped every job before it started (zero
  steps). The owner chose "Merge it" for this pull request, so it merged on recorded local
  verification under `.rules/blocked-verification.mdc`: `pnpm ci:parity` gave `local-parity-pass`
  at the merged tree. The evidence and its coverage gaps are on the pull request. Follow-up:
  LUM-0243 re-runs PR Checks on commit cb43f50a when billing is back.
- **Acceptance:** 1, 2 and 3 hold as recorded above.
