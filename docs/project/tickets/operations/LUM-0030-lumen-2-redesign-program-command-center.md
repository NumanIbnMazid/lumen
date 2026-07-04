# LUM-0030 — Lumen 2.0 redesign program command center

**Status:** In Progress  
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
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

- [ ] Program plan exists and names product thesis, phases, non-negotiables, and first tickets.
- [ ] Handoff file explains how another agent/model resumes work.
- [ ] Status board includes all redesign tickets.
- [ ] Roadmap references the new redesign phase.
- [ ] gstack workflow sequence is documented for future agents.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Initial program artifacts created:
  - `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`
  - `docs/project/redesign/agent-handoff.md`
  - `docs/project/redesign/research-notes.md`
  - `docs/project/redesign/ai-loop-engineering.md`
  - `docs/project/redesign/gstack-workflow.md`
  - `docs/project/status-board.md` updated with LUM-0030 through LUM-0042
  - `docs/project/ROADMAP.md` updated with Phase F
