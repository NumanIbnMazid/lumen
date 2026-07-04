# LUM-0035 — Meeting calendar and app integrations

**Status:** Todo  
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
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
