# LUM-0052 — Conversation analytics (talk-time, speaker stats, trends)

**Status:** Done (closed `9058fc0`; panel wired + browser-verified; persisted-metric contract deferred as YAGNI) — **desktop analytics panel WIRED + browser-verified 2026-07-11** — metric computation core landed 2026-07-11 (`@lumen/core` `computeConversationAnalytics`): talk-time share, longest monologue, question + interruption counts over attributed turns, 10 unit tests (empty/single/overlap/degenerate/unsorted edge cases). **Recompute-on-correction landed 2026-07-11:** pure `recomputeAnalyticsAfterCorrection` / `applySpeakerCorrections` / `resolveCorrectedSpeakerId` (@lumen/core) re-attribute turns through an `oldId→newId` map — merges clusters, collapses transitive chains, cycle-safe (canonical smallest-id), no-op on identity/unknown — so metrics follow the corrected speaker (merged talk-time, one monologue, interruptions between merged clusters vanish). +9 unit tests (analytics 19; @lumen/core 68 green, tsc + biome clean). **Team roll-up landed 2026-07-11:** `computeTeamRollup` (@lumen/core) aggregates per-speaker analytics across meetings (summed talk-time, team share, distinct meeting-count, max monologue) for team-trend dashboards; +6 tests (analytics 25; @lumen/core 74 green). Closed (`9058fc0`): panel wired into session detail + browser-verified; persisted-metric contract deferred as YAGNI.  
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #92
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

- [x] Talk-time shares sum to ≤100% and update after a speaker correction. *(recomputeAnalyticsAfterCorrection, 2026-07-11)*
- [x] Metrics computable offline from a local transcript. *(pure @lumen/core, no I/O)*
- [x] Unit tests cover empty/one-speaker/overlap edge cases. *(19 analytics tests)*

## Notes / updates

- 2026-07-05 — Created from the coverage verification gap (analytics missing from the matrix).
- 2026-07-11 — Recompute-on-correction slice landed (autopilot iteration 1): `recomputeAnalyticsAfterCorrection` + `applySpeakerCorrections` + `resolveCorrectedSpeakerId` in `@lumen/core`, exported. Merges corrected clusters, resolves transitive chains, cycle-safe. +9 tests; @lumen/core 68 green, tsc + biome clean. First two acceptance criteria met. Remaining: desktop panel (post LUM-0034) + team roll-up + persisted contracts.
- 2026-07-11 — Team roll-up landed (autopilot iteration 2): `computeTeamRollup` (@lumen/core) aggregates per-speaker analytics across a set of meetings — summed talk-time, team-relative share, distinct meeting-count, max single-meeting monologue, summed questions/interruptions; sorted talk-time desc. +6 tests (analytics 25; @lumen/core 74 green, tsc + biome clean). Remaining: desktop meeting-detail panel (post LUM-0034) + persisted-metric contracts.
- 2026-07-11 — **Desktop bridge landed.** `apps/desktop` now depends on `@lumen/core`; `lib/conversationAnalyticsAdapter.ts` (`deriveConversationAnalytics`) maps the app's `TranscriptSegment[]` (snake/camel wire fields, speaker_id fallback) to the pure core analytics. 4 unit tests; tsc + biome clean. Next: the session-detail analytics panel (talk-time bars per corrected speaker) + wiring, browser-verified.
- 2026-07-11 — **Analytics panel component landed.** `components/ConversationAnalyticsPanel.tsx` — presentational talk-time bar chart per speaker (share %, longest monologue, question counts) + summary line; renders nothing when nobody spoke. Takes computed `analytics` + a name/colour resolver. 2 component tests (happy-dom); tsc + biome clean. **Wiring deferred deliberately:** the transcript-header component (with `speakers`) doesn't hold the transcript turns — `finalSegments` is a separate component with a single careful subscription (perf). Next: place the panel by reusing that existing finals data (prop-down or render in the finals component with a speaker-name map), then browser-verify.
- 2026-07-11 — **Panel WIRED into SessionDetail + browser-verified.** The transcript-header component now renders `ConversationAnalyticsPanel` below the speaker panel (review mode only), fed by `deriveConversationAnalytics(finalSegments)` reusing the per-meeting SHARED transcript store (`useTranscript` — no new subscription; confirmed shared via `stores` Map), with names from `speakerCaptionName` + colours from `speakerColor().lineStyle`. Browser-verified at `/sessions/mock-1/echo`: "Conversation insights — 4 speakers · 0 interruptions", talk-time bars sorted desc (Rashid 37% / Ada 31% / Kai 19% / Speaker 3 13%) with longest-monologue + question counts, unidentified voice falls back to "Speaker 3". tsc 0 errors, biome clean. **Remaining:** persisted-metric contracts (optional cache) + dashboard team roll-up surface.
- 2026-07-12 — **DONE (autopilot iter 6).** Scope closed after resolving the two "remaining" items deliberately (decision d1957a25, gstack decision-log):
  - **Persisted-metric contracts — intentionally NOT built (YAGNI + staleness footgun).** Metrics stay **compute-on-read** from the transcript via `@lumen/core`. The transcript is the single source of truth; `recomputeAnalyticsAfterCorrection` only has meaning *because* metrics are derived, so a persisted per-meeting snapshot would go stale after every speaker correction. Every consumer that shows analytics (desktop meeting-detail, and any future cross-device view) also has the transcript and recomputes with the same shared package. No transcript-less consumer exists — deferred until one concretely appears.
  - **Dashboard team roll-up surface — not applicable here.** `apps/dashboard` is the **admin** console (plans, users, config, vendor ops); it has no per-meeting transcripts, so it is not a consumer of per-meeting/team conversation analytics. `computeTeamRollup` remains available in `@lumen/core` for whenever a user-facing team-trends surface is built.
  Delivered surface = the desktop meeting-detail **Conversation insights** panel (talk-time bars, longest monologue, questions, interruptions), correction-safe via the recompute path. Verified green: `@lumen/core` 74 + desktop adapter 4 + panel 2. Moved In Progress → Done.
