# LUM-0175 — The live transcript promises first words in ~2 s; the measured median is 7.1 s

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #231
**Landed:**
**Related:** LUM-0164 (live-transcript a11y; this was found while measuring the commit rate for its
live region), LUM-0134, LUM-0174 (the same honesty class on the Pulse capture-status region)

## Problem

While a recording is running and no transcript has arrived yet, the live transcript's empty state
says:

> Listening…
> **First words appear after ~2 s of speech.**

That second line is a promise about timing, and it is measurably wrong. Measured on **179 real
live sessions** (the owner's own store, read from a copy; method in
`docs/project/handoffs/session8/W38-a11y-interaction.md` §1), time from `meeting.started_at` to
the first committed transcript line:

| p5 | p10 | p25 | **p50** | p75 | p90 | p95 | p99 | max |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4.2 s | 4.4 s | 4.8 s | **7.1 s** | 10.0 s | 17.1 s | 21.2 s | 40.8 s | **98.4 s** |

- **65.4%** of sessions wait longer than 5 s.
- **24.6%** wait longer than 10 s — 5x the promise.
- **1.7%** wait longer than 30 s.
- The floor is ~4.2 s at p5, so **~2 s is not even the best case**; it is below the fastest
  session measured.

The user impact is not cosmetic. This string is the only thing on screen during the exact window
where the user is deciding whether capture is working. A promise of 2 s that is wrong two-thirds
of the time trains the user to conclude, at second 3, that the app is broken — and the app's
worst failure mode (LUM-0174, W32 §4.4) is precisely that it *looks* like it is working when it
is not. Understating the wait makes the honest case indistinguishable from the broken one.

## Goals

- The waiting copy is true for the large majority of sessions, and does not read as a promise
  that a specific short deadline will be met.
- A user who waits longer than typical gets a next action rather than a repeated promise.

## Non-goals

- Reducing the actual latency. That is a pipeline question (vendor connect, first-final
  emission), not a copy question, and it is not in scope here.
- The Pulse capture-status region, which is LUM-0174's surface.

## User stories

- As someone who just pressed record, I want the waiting message to match what actually happens,
  so that a normal 8-second wait does not read as a failure.

## Scope

### In scope

- The waiting copy on the live transcript empty state.
- A longer-wait affordance once the wait exceeds the measured p90.

### Out of scope

- Latency work, vendor selection, the capture-status region.

## Implementation plan

- `apps/desktop/src/components/LiveTranscript.tsx` — the empty state rendered while
  `listIsEmpty && isFollowingLiveRecording`. Replace the fixed "~2 s" claim with copy that does
  not name a deadline, e.g. "The first lines usually appear within about ten seconds." (p75 is
  10.0 s, so that sentence is true for three quarters of sessions and is not framed as a
  guarantee). Then, once the wait passes the measured p90 of ~17 s, swap to a state that names
  the situation and offers the existing recovery path rather than repeating the promise.
- The exact diff is written up in `docs/project/handoffs/session8/W38-a11y-interaction.md` §5.
  It was **not applied** in W38: the "Listening…" block was under another agent's file ownership
  in that round.

## Data model / migrations

None. Copy and one elapsed-time branch.

## Acceptance criteria

- [ ] The waiting copy names no deadline shorter than the measured p75 (10.0 s), or names no
      deadline at all.
- [ ] After the measured p90 (~17 s) with no transcript, the surface changes state and offers a
      next action instead of repeating the same sentence.
- [ ] The figures above are re-derived from the persisted corpus, not restated from this ticket.

## Verification

- [ ] Re-run the first-line-latency measurement against the persisted segments and confirm the
      distribution still supports whatever number the copy commits to.
- [ ] Observe the real app through a recording start with the waiting state visible.

## Risks / edge cases

- A longer stated wait makes the product look slower. That is the honest trade: the current
  number is not achievable and the cost of understating it is that a working capture reads as a
  broken one.
- The p90 threshold must not become a second false promise — the longer-wait state should say
  what is known ("no transcript yet"), not diagnose a cause it cannot observe.

## Notes / updates

- 2026-07-29 (W38) — Found while measuring the committed-line rate for LUM-0164's live region.
  Not fixed in that round: file ownership. Measurement and proposed diff in
  `docs/project/handoffs/session8/W38-a11y-interaction.md`.
