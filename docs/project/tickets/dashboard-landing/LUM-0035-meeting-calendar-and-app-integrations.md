# LUM-0035 — Meeting calendar and app integrations

**Status:** Todo
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-08-28  
**Issue:** #75
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

Lumen needs calendar notifications and meeting app integrations for Google Meet, Zoom, Teams, and related workflows, including mute-state awareness where APIs allow.

## Goals

- Evaluate Google Calendar/Microsoft Calendar integration.
- Evaluate Zoom/Meet/Teams capabilities and API limits.
- Design integration settings and permission flows.
- Document what mute reflection can and cannot do per platform.

## Non-goals

- Undocumented scraping or ToS-violating meeting control.
- Shipping integrations without revocation and privacy UX.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Evaluate Google Calendar/Microsoft Calendar integration.
- Evaluate Zoom/Meet/Teams capabilities and API limits.
- Design integration settings and permission flows.
- Document what mute reflection can and cannot do per platform.

### Out of scope

- Undocumented scraping or ToS-violating meeting control.
- Shipping integrations without revocation and privacy UX.

## Implementation plan

- `apps/api/src/*` — OAuth and integration token handling.
- `packages/shared-contracts/src/*` — integration schemas.
- `apps/desktop/src/*` — notification and live state UX.
- `apps/dashboard/src/*` — admin/integration observability if needed.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Integration capability matrix exists.
- [ ] OAuth scopes and token storage model are documented.
- [ ] Mute-state behavior is explicitly scoped per app/platform.
- [ ] Implementation tickets are split by provider.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.

## Notes / updates (2026-07-25)

- **Requirements delivered, moved In Review** on `feat/board-batch-todos`:
  `docs/project/research/calendar-meeting-app-integrations-requirements-2026-07-25.md`.
  C1 local-first + OAuth-free calendar awareness (macOS EventKit + universal ICS subscription):
  meeting-start prompts, session pre-titling, local attendee-name suggestions. C2 direct
  Google/Graph OAuth deferred + owner-gated (OAuth app, restricted-scope audit, token custody).
  Meeting apps: detection + deep links only; per-platform mute table documents that Meet/Teams
  offer no local mute API and Zoom needs SDK/ToS review — actual mute behavior stays with
  LUM-0108. Bot-join services rejected. All ACs (evaluate calendars, evaluate Zoom/Meet/Teams,
  settings/permission flows, mute documentation) satisfied by the doc.

- 2026-07-25 — **Owner reviewed → Done.** Delivered via PR #152 (merged `fee67d5`).


## Status corrected, 2026-08-28

This ticket read **Done**. Nothing here was built.

Searching `eventkit`, `caldav`, `calendar` and `attendees` across `apps/desktop/src` and
`apps/desktop/src-tauri/src` finds only date-label formatting, a template emoji id, and a Gregorian
date helper. There is no event table in the schema, no EventKit binding in `Cargo.toml`, and no ICS
reader. What was merged in PR #152 was the *requirements document*, not the feature.

This is the exact failure LUM-0147 exists to catch — a ticket marked done-but-unshipped — so the
status is now Todo. The work itself, and the argument for why it is worth doing, is in LUM-0259.
