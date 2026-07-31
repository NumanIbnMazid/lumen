# LUM-0196 — The caption hint tells you to open what you are already reading

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #257
**Landed:**
**Related:** LUM-0174 (Pulse asserts live captions are coming after the backend refused them),
LUM-0175 (live-transcript waiting copy), LUM-0164 (live-transcript accessibility)

## Problem

While a meeting is being recorded with the Captions pane open and captions visibly scrolling past,
the status line above them reads:

> Captions are coming through — open Captions to read them.

It instructs the user to do the one thing they have already done, and it keeps saying it for the
rest of the meeting. Observed directly in the running app with the pane open and three named
speakers on screen.

The cause is that `captureProgressState` has no idea whether the pane is open. Once `finalCount`
goes above zero it returns that sentence unconditionally, so the copy is right exactly once — the
moment before the user opens the pane — and wrong from then on.

The surrounding logic is careful about this class of mistake elsewhere: `blockedMessage` takes
precedence precisely so the app cannot claim captions are coming after the stream was refused
(LUM-0174). The same standard was not applied to the pane's own state.

## Goals

- The status line never issues an instruction the user has already carried out.
- The state is still reported when the pane is open — "captions are coming through" is useful; the
  instruction attached to it is not.

## Non-goals

- Redesigning the Pulse status line or the collapsed-by-default behaviour of the Captions pane.
  Whether captions should be collapsed by default is a separate question, noted below.

## Scope

`apps/desktop/src/lib/captureProgress.ts`, `apps/desktop/src/components/PulseCaptureProgress.tsx`,
`apps/desktop/src/windows/Pulse.tsx`.

## Acceptance criteria

1. With the pane open, the hint reads "Captions are coming through." and contains no instruction.
2. With the pane closed, the existing invitation is unchanged.
3. Regression tests cover both, and fail without the fix.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify`
- Observation in the running app with the pane open

## Risks / edge cases

- The pane state is passed from Pulse; any other surface embedding this component must pass it too
  or it falls back to the invitation, which is the safe direction.

## Notes / updates

- 2026-07-31 — Found while observing a live simulated session in the browser for LUM-0191.
  A related observation, **not** filed as a defect because it is a design decision rather than a
  bug: the Captions pane is **collapsed by default**, so a live meeting opens on an empty black
  window and the user must discover the toggle before seeing any of their transcript. That is worth
  the owner's judgement rather than a unilateral change.
