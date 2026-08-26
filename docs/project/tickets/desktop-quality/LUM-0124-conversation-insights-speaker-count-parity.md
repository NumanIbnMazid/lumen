# LUM-0124 — Conversation-insights speaker-count parity

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #165
**Related:** LUM-0118; `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

A fresh isolated Soniox replay showed `3 speakers` in the session header but
`10 speakers` in the collapsed Conversation insights summary on the same
Transcript screen. The analytics adapter counts every non-null internal
speaker ID. Seven provisional acoustic clusters are intentionally rendered as
`Unknown speaker` and hidden from the terminal speaker rail, but analytics
promotes them back into distinct people.

This contradiction makes users distrust both the speaker list and talk-time
analytics. It can also create misleading leadership/participation claims from
internal hypotheses that Lumen has not accepted as people.

## Goals

- Make Conversation insights use the same terminal-visible speaker projection
  as the session header and speaker rail.
- Keep unattributed and provisional speech out of named-speaker analytics
  instead of fabricating distinct people.

## Non-goals

- Assigning unresolved speech to a nearby speaker.
- Changing acoustic clustering or stop-time reconciliation.
- Treating all unknown fragments as one real person.

## User stories

- As a meeting reviewer, I want every speaker count on a screen to agree so
  that I can trust participation analytics.
- As an auditor, I want provisional clusters excluded from person-level
  metrics so that product analytics does not overstate certainty.

## Scope

### In scope

- Filter transcript turns by the terminal-visible speaker IDs already returned
  by `speakers_list`.
- Regression coverage for provisional/internal IDs and null attribution.
- Fresh bundled-app verification on the exact replay that exposed 3 versus 10.

### Out of scope

- Redistributing unresolved duration among visible speakers.
- Changing interruption heuristics.

## Implementation plan

- `apps/desktop/src/lib/conversationAnalyticsAdapter.ts` — accept the visible
  speaker-ID set and drop other internal IDs.
- `apps/desktop/src/pages/SessionDetail.tsx` — derive analytics from the same
  filtered speaker projection used by the rail.
- `apps/desktop/src/lib/conversationAnalyticsAdapter.test.ts` — prove that
  provisional/internal IDs cannot inflate speaker count or talk-time shares.

## Data model / migrations

None.

## Acceptance criteria

- [x] A transcript with 3 visible IDs and 7 provisional IDs reports 3 speakers,
      not 10.
- [x] Null and provisional speech is not assigned to a visible speaker.
- [x] Existing analytics behavior is unchanged when no visibility filter is
      supplied.
- [x] Session header, rail, and Conversation insights agree in a fresh bundled
      replay.

## Verification

- [x] Focused Vitest adapter suite: 5/5.
- [x] Desktop typecheck.
- [x] Native visual replay check.

## Risks / edge cases

- Excluding unresolved speech reduces the analytics talk-time denominator.
  This is more honest than attributing it to a person; the UI should not imply
  that visible shares cover the entire recording.

## Notes / updates

- 2026-07-26 — Opened from native LUM-0118 acceptance. Persisted state had 87
  transcript rows, 3 terminal-visible speakers, and 7 provisional cluster IDs;
  Conversation insights reported all 10 IDs as people.
- 2026-07-26 — Analytics now accepts the terminal-visible speaker-ID set and
  maps any other internal attribution to the same unattributed path as null
  speech. Full JS gates pass (1,502 tests; one credentialed provider test
  skipped normally), desktop typecheck and formatting pass, and a freshly
  rebuilt bundle reports `3 voices` on Home, `3 speakers` in detail, 3 speaker
  chips, and `3 speakers` in Conversation insights.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
