# LUM-0273 — A boundary plan is visible before it is counted

**Status:** Todo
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

## Why this is not only a test problem

`SonioxBoundaryPipelineSnapshot::valid()` asserts
`commits_attempted <= plans_completed`, and `from_json_value` rejects a snapshot
that fails `valid()`. A consumer that acts on a received result and attempts its
commit inside that same gap produces a snapshot with `commits_attempted = 1` and
`plans_completed = 0` — a legitimate pipeline state the parser will discard as
invalid. The window is small, which is why it surfaces as a rare CI failure
rather than a reported bug.

## Approach — and why it needs care rather than a quick reorder

The obvious fix, counting before the send, is wrong as written: the send can
fail, and the failure path counts `PlansFailed` instead. Counting a completion
first and then failing would break `plan_results <= plans_accepted`.

Whoever picks this up should establish first whether a `try_send` failure on
this one-slot channel is actually reachable, given that `occupied` /
`helper_occupied` already serialise submissions so that a new result is only
produced after the previous one is released. If it is unreachable, the ordering
fix is trivial. If it is reachable, the outcome has to be decided before the
value becomes observable by some other means.

Deliberately not fixed as part of the merge sweep that found it. This is a
concurrency ordering in the boundary planner, it is pre-existing on `main`, and
it deserves its own focused change rather than being slipped into an unrelated
PR.

## Acceptance criteria

1. A received `BoundaryPlanningResult` is never observable before the counters
   that describe it.
2. The named test passes under full-suite load in CI, repeatedly.
3. `plan_results <= plans_accepted` still holds on the send-failure path.

## Verification

- `cargo nextest run` for the full binary, several consecutive runs.
- A deterministic pause between the send and the count would prove the gap
  directly; the module already has a test-barrier mechanism for exactly this
  kind of pause.
