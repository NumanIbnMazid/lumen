# LUM-0031 — Competitive product research and feature synthesis

> **SUPERSEDED (2026-07-08)** by LUM-0056 + competitive-feature-deep-dive.md (research delivered). GitHub issue closed. Kept for history.

**Status:** Deferred (superseded by LUM-0056 + competitive-feature-deep-dive.md (research delivered), 2026-07-08)
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #71
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The user wants Lumen to absorb the best useful ideas from Jamie, Fireflies, Fathom, tl;dv, Otter, Granola, and Krisp without blindly cloning them.

## Goals

- Research public product, pricing, integrations, language, admin, and landing-page patterns.
- Decide which features Lumen should borrow, adapt, or reject.
- Convert findings into product requirements for desktop, dashboard, and landing.

## Non-goals

- Copying competitor UI or proprietary assets.
- Using inaccessible admin dashboards without authorized accounts.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Research public product, pricing, integrations, language, admin, and landing-page patterns.
- Decide which features Lumen should borrow, adapt, or reject.
- Convert findings into product requirements for desktop, dashboard, and landing.

### Out of scope

- Copying competitor UI or proprietary assets.
- Using inaccessible admin dashboards without authorized accounts.

## Implementation plan

- `docs/project/redesign/research-notes.md` — source list and research method.
- `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md` — synthesis update.
- `briefs/0009-app-redesign.md` — mark superseded or update if needed.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [x] A competitive matrix exists with at least the 7 named competitors.
- [x] Findings distinguish public claims from tested/verified behavior.
- [x] Borrow/adapt/reject decisions are recorded with rationale.
- [x] Follow-up implementation tickets are created for accepted/later features (`LUM-0045` through `LUM-0048`).

## Verification

- [x] Reviewed linked docs/tickets for consistency on 2026-07-05.
- [x] Not applicable; research/planning docs-only ticket.
- [x] Confirmed `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: competitive matrix, status board, handoff, and new tickets `LUM-0045` through `LUM-0048`.
  - Verification run: linked-doc consistency review; GitHub mirror sync for changed/new tickets.
  - Result: future-ticket placeholders now have durable backlog owners; moved to `In Review`.
  - Remaining work: review/approval; implementation continues in child tickets.
  - Blockers: none.

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Loop checkpoint (Fugu/Codex): initial competitive research recorded in `docs/project/redesign/research-findings-2026-07-05.md`. Identified 4 market axes (bot vs bot-free, personal vs team archive, post-meeting execution, multilingual depth) and Lumen's wedge. Remaining: build full feature-requirement matrix and spawn per-feature implementation tickets.
- 2026-07-05 — Feature-requirement matrix written to `docs/project/redesign/competitive-feature-matrix.md` with must-match/differentiate/later/reject decisions and first IA for desktop, dashboard, and landing. Remaining: create per-feature implementation tickets after the `/autoplan` gate.
