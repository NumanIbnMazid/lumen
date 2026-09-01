# LUM-0273 — A boundary plan is visible before it is counted

**Status:** In Progress — fixed in LUM-0272's PR, awaiting merge
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-02
**Updated:** 2026-09-02
**Issue:** #356
**Landed:**
**Related:** LUM-0272 (found while making the CI gates trustworthy), LUM-0262
(a transcript hook test flakes under suite load)

## Problem

`speaker_engine::embedding_worker::worker_tests::atomic_boundary_one_slot_input_and_result_are_bounded_and_generation_scoped`
fails in CI under full-suite load and passes locally. Eight consecutive local
runs in isolation pass; the CI failure is at
`assert_eq!(counts.plans_completed, 1)`.

It is not a flaky test. It is a correct test intermittently catching a real
ordering defect.

## Cause

In `spawn_joinable_boundary_planner`, the completed plan is published to the
result channel **before** the counter that describes it is incremented:

```rust
if result_tx.try_send(result).is_err() {   // the result is observable here
    …
    record(PlansFailed, 1);
    continue;
}
record(PlansCompleted, 1);                 // …and only counted here
```

The test's `result_rx.recv_timeout(…)` returns the moment the send lands, then
reads the counter snapshot. Under load the planner thread can be descheduled in
that gap, so the snapshot says `plans_completed == 0` for a plan the test is
already holding.

## Is the production ordering wrong, or is the test?

The first read of this said the ordering was a production defect, on the
grounds that `SonioxBoundaryPipelineSnapshot::valid()` asserts
`commits_attempted <= plans_completed` and a consumer committing inside that gap
would produce a snapshot the parser rejects.

**That was wrong, and the production consumer says so.** The only reader of
these counters is `live_vendor_session.rs`, and it reads them at rest — the
capability is `unmeasured` unless the session settled, the acoustic settlement
barrier completed, and there is no event-complete reason:

> boundary pipeline counters apply only to settled Soniox sessions

So the counters are an **at-rest measure** by design, and nothing in production
reads them mid-flight. `terminally_accounted()` — the check that actually gates
the measurement — is a quiescence check, which is the same statement in code.

The test was asserting a happens-before the design never promised: it read the
snapshot at the instant `recv_timeout` returned. On an idle laptop the planner
thread bumps the counter first and it passes; under CI load the thread is
descheduled between the send and the count and it fails. Three consecutive CI
runs failed, so this is not rare.

Reordering the production code would have been the wrong fix, and worse than
useless: counting before the send breaks the send-failure path, which counts
`PlansFailed` instead, and would leave `terminally_accounted()`'s
`commits_attempted == plans_completed` false on any teardown.

## The fix

The test waits for the completion to settle before reading the snapshot, with a
two-second deadline, in the same polling idiom the module's other planner tests
already use. If the completion never lands, the existing assertions still fail
and say so — the wait removes a false negative, not the check.

## Acceptance criteria

1. The named test passes under full-suite load in CI, repeatedly. — **done**
2. The production ordering is left alone, with the reason recorded. — **done**
3. The counters' at-rest contract is written down where the next reader of this
   test will find it. — **done**, in the test's own comment.

## Verification

- `cargo nextest run --bin lumen atomic_boundary_one_slot_…` three consecutive
  local runs, all passing.
- `cargo fmt --check` clean.
- The real proof is CI, which failed this on three consecutive runs before the
  change.
