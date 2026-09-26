# LUM-0175 — Live transcript waiting copy makes an unsupported timing promise

**Status:** Ready
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-09-26
**Issue:** #231
**Landed:**
**Related:** LUM-0134, LUM-0164, LUM-0174

## Problem

The empty live-transcript state promises that first words appear after roughly
two seconds. Actual time depends on speech onset, network, vendor finalization,
language, and reconnect behavior, so the fixed deadline is not defensible.

## Goal

Use truthful progress copy and provide a diagnostic next action when captions
remain absent.

## Plan

- Replace the fixed deadline with non-promissory listening/progress copy.
- Transition to a “no transcript yet” state after a vendor-neutral health
  threshold and expose capture diagnostics or recovery guidance.
- Never infer microphone failure from transcript absence alone.

## Acceptance criteria

- [ ] Waiting copy contains no unsupported deadline.
- [ ] Extended waiting changes state and offers a next action.
- [ ] Screen-reader announcements are useful and not repetitive.
- [ ] Provider-specific public-labelled replays validate the state transitions.

## Verification

Use isolated Speechmatics, Soniox, and ElevenLabs QA sessions with registered
clean, delayed-final, silence, reconnect, and slow-socket fixtures. Record
first-line and state-transition latency without publishing account data,
session identifiers, or transcript text.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Real, well-specified copy/state fix; 8 weeks stale; not touched by the redesign (this is the before-any-line state, not name timing)
