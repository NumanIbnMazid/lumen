# LUM-0030 — Lumen 2.0 redesign program command center

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-08-19
**Issue:** #70
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The app redesign is a cross-app program that can span many agent sessions and providers. Without a command center, decisions, tickets, and handoffs will drift.

## Goals

- Create durable program plan and handoff docs.
- Map the redesign into executable tickets.
- Keep the status board and roadmap aligned.

## Non-goals

- Implementing production UI/code beyond planning artifacts.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Create durable program plan and handoff docs.
- Map the redesign into executable tickets.
- Keep the status board and roadmap aligned.

### Out of scope

- Implementing production UI/code beyond planning artifacts.

## Implementation plan

- `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md` — primary program plan.
- `docs/project/redesign/agent-handoff.md` — resumable handoff protocol.
- `docs/project/status-board.md` — board entries for redesign tickets.
- `docs/project/ROADMAP.md` — add Lumen 2.0 phase.
- `docs/project/redesign/gstack-workflow.md` — workflow sequence from plan to ship.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [x] Program plan exists and names product thesis, phases, non-negotiables, and first tickets.
- [x] Handoff file explains how another agent/model resumes work.
- [x] Status board includes all redesign tickets.
- [x] Roadmap references the new redesign phase.
- [x] gstack workflow sequence is documented for future agents.

## Verification

- [x] Reviewed linked docs/tickets for consistency on 2026-07-05.
- [x] Not applicable; planning/docs-only command-center ticket.
- [x] Confirmed `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: ticket/status-board/handoff only.
  - Verification run: reviewed `2026-lumen-ai-meeting-platform-redesign.md`, `agent-handoff.md`, `gstack-workflow.md`, `ROADMAP.md`, and `status-board.md` references.
  - Result: all command-center acceptance criteria are represented in durable docs; moved to `In Review`.
  - Remaining work: review/approval, then `Done`; implementation continues in child tickets.
  - Blockers: none.

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Initial program artifacts created:
  - `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`
  - `docs/project/redesign/agent-handoff.md`
  - `docs/project/redesign/research-notes.md`
  - `docs/project/redesign/ai-loop-engineering.md`
  - `docs/project/redesign/gstack-workflow.md`
  - `docs/project/status-board.md` updated with LUM-0030 through LUM-0042
  - `docs/project/ROADMAP.md` updated with Phase F

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
