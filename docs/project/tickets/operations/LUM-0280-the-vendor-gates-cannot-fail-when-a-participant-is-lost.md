# LUM-0280 — The vendor gates cannot fail when a participant is lost

**Status:** Todo
**Track:** operations
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-03
**Updated:** 2026-09-03
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/386
**Landed:**
**Related:** LUM-0279

## Problem

Every gate in the live vendor legs is deliberately one-sided in the direction
where undercounting helps. `live_vendor_session.rs` says so plainly:

> Every gate in these legs is one-sided in the direction undercounting helps
> (`engine_speakers == 0`, `durable_speakers <= truth`), so an unsettled buffer
> biases all of them toward passing.

That reasoning is sound for the hazard it was written against — an unsettled
buffer must not manufacture a failure. But it also means a run that **loses** a
participant passes. `durable_speakers <= truth` is satisfied by 3 of 4, by 1 of
4, and by 0 of 4.

The reported symptoms are exactly undercounts: a speaker who never gets a name,
and two people merged into one. So the legs that exist to catch vendor-side
speaker defects cannot fail on the defect that prompted them.

This is not hypothetical. Measured 2026-09-03 on the 32 s four-reader fixture,
every vendor returned `durable_speakers=3/4` and every leg passed.

## Scope

- A two-sided gate on a fixture whose truth speaker count is known and whose
  audio is long enough for every participant to be nameable.
- It must stay honest about the original hazard: an unsettled buffer must fail
  the run loudly rather than quietly under-count. The settle result is already
  `#[must_use]` and callers already fail on `false`, so the undercount bias the
  one-sided gates were protecting against is handled there instead.

## Out of scope

- The degenerate-audio legs. `quiet` and `near-silence` are supposed to yield
  zero speakers, and a two-sided gate must not be applied to them.
- The 32 s reader fixture's own 3/4 result, which may be a property of reader
  four speaking only in the last 8 s. Establish that separately before treating
  it as the defect; the AMI meeting returns 4/4 on all three vendors.

## Acceptance criteria

1. A leg whose durable speaker count is below its fixture's truth fails, on a
   fixture where every participant has enough speech to be nameable.
2. The degenerate legs keep their existing expectations.
3. An unsettled buffer still fails the run rather than passing on a low count.
