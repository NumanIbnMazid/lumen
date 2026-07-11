# LUM-0052 — Conversation analytics (talk-time, speaker stats, trends)

**Status:** In Progress — metric computation core landed 2026-07-11 (`@lumen/core` `computeConversationAnalytics`): talk-time share, longest monologue, question + interruption counts over attributed turns, 10 unit tests (empty/single/overlap/degenerate/unsorted edge cases). Remaining: desktop meeting-detail panel (after LUM-0034 surfaces) + recompute-on-correction wiring + team roll-up + persisted-metric contracts.  
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `LUM-0031` (competitive synthesis), `LUM-0034` (desktop surfaces), `LUM-0045` (multi-meeting chat)

## Problem

Fireflies, tl;dv, and Fathom all surface conversation analytics — talk-time per speaker,
monologue lengths, question counts, topic trackers, and team trend dashboards. The 2026-07-05
coverage verification found this is the one major competitor capability with NO Lumen ticket.
Lumen's diarized, speaker-corrected transcripts make these metrics MORE trustworthy than
competitors' (corrected speakers → honest talk-time).

## Goals

- Per-meeting analytics: talk-time share per speaker, longest monologue, question count,
  interruption count — computed from the final transcript + speaker turns.
- Meeting-detail surface (desktop) + team roll-up later (dashboard).
- Metrics recompute when speaker corrections change attribution (the differentiator).

## Non-goals

- Sentiment analysis (fragile, later).
- Sales-coaching scorecards (fold into `LUM-0046` persona packs later).

## Scope

### In scope

- Pure metric computation over transcript turns (`packages/core` or a new `packages/analytics`),
  fully unit-tested (empty meeting, single speaker, overlapping turns).
- Desktop meeting-detail analytics panel (after `LUM-0034` surfaces exist).
- Contracts for persisted per-meeting metrics if cached.

### Out of scope

- Cross-org benchmarking.

## Acceptance criteria

- [ ] Talk-time shares sum to ≤100% and update after a speaker correction.
- [ ] Metrics computable offline from a local transcript.
- [ ] Unit tests cover empty/one-speaker/overlap edge cases.

## Notes / updates

- 2026-07-05 — Created from the coverage verification gap (analytics missing from the matrix).
