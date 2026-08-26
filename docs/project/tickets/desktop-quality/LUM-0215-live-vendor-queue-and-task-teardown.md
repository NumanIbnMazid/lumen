# LUM-0215 — Bound live vendor queues and join receive tasks on stop or reconnect

**Status:** Ready
**Issue:** #277
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0157 (wedged socket), LUM-0138 (reconnect slot), LUM-0214 (freshness)

## Problem

A stalled vendor path can accumulate audio/events or leave an old receive task alive across stop and
reconnect. Aborting without joining permits a prior generation to commit after its epoch closes,
while an unbounded queue turns provider delay into desktop memory and latency.

## Goals

- Bound every audio uplink, receive, planning, and UI-delivery queue.
- Make stop, error, and reconnect teardown deterministic and join-safe.
- Prevent every old-generation event from committing after replacement.

## Non-goals

- Changing speaker thresholds or paragraph presentation.
- Hiding vendor failures through silent route fallback.
- Using paid/private meetings for regressions.

## Scope

### In scope

- Speechmatics, Soniox direct/relay, and ElevenLabs send/receive lifecycles.
- Queue capacities, overflow policy, counters, terminal drain, cancellation, and joins.
- Session/epoch generation checks at downstream commit boundaries.
- Synthetic stall, burst, disconnect, stop, reconnect, and terminal races.

### Out of scope

- Cloud live-slot accounting beyond the local teardown signal.
- Unsupported vendor protocol changes.

## Implementation plan

1. Inventory spawned tasks/channel owners and define one lifecycle/join order.
2. Replace detached aborts with cancellation plus bounded await/join and generation retirement.
3. Apply finite capacities and a safe overflow policy that preserves control/terminal events.
4. Add paused-task and saturated-queue replays for every route shape.

## Acceptance criteria

- [ ] Every live queue has a documented finite capacity and content-free overflow count.
- [ ] Stop/error/reconnect closes admission, drains required terminal work, and joins every task
  within a fixed test deadline.
- [ ] No old generation can reserve, emit, plan, persist, or render after replacement.
- [ ] Overflow never drops terminal barriers or rewrites transcript order silently.
- [ ] Resource counts return to baseline after 100 start/stop/reconnect cycles.
- [ ] All route shapes pass the same offline lifecycle mutation suite.

## Verification

- [ ] Locked/offline Rust task/channel tests with paused workers and deterministic clocks.
- [ ] Cross-vendor terminal/reconnect permutations and resource counters.
- [ ] Cargo check, production Clippy, rustfmt, privacy, and dependency/scope checks.
- [ ] Native disposable-root replay after deterministic proof.

## Risks / edge cases

- Joining in the wrong order deadlocks when a producer still owns admission; drop owners first.
- Drop-oldest can invalidate ordered evidence; control/terminal messages need protection or a
  fail-closed stop.

## Owner review / decision

None needed. Adapter-specific bounds may differ, but terminal and generation guarantees may not.

## Notes / updates

- 2026-08-11 — Skill selected: `ai-regression-testing` for paused-task, saturation, terminal-order,
  and stale-generation mutations.
- 2026-08-11 — Unit E review identified byte-unchanged unawaited receive-task abort races and
  deferred them to the route/backpressure work now captured here.
