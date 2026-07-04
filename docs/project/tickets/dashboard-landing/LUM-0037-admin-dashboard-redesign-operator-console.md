# LUM-0037 — Admin dashboard redesign as operator console

**Status:** Todo  
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The admin dashboard must manage users, subscriptions, plans, usage, vendors, margins, support, audit logs, and launch operations at professional SaaS quality.

## Goals

- Redesign dashboard IA and core surfaces.
- Include vendor routing, utilization, COGS/margins, usage, audit, support export, and config studio.
- Benchmark against competitor/admin SaaS expectations where visible.

## Non-goals

- Public customer billing portal implementation unless part of a separate ticket.
- Manual production data edits without audit trails.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Redesign dashboard IA and core surfaces.
- Include vendor routing, utilization, COGS/margins, usage, audit, support export, and config studio.
- Benchmark against competitor/admin SaaS expectations where visible.

### Out of scope

- Public customer billing portal implementation unless part of a separate ticket.
- Manual production data edits without audit trails.

## Implementation plan

- `apps/dashboard/src/*` — dashboard UI/routes.
- `packages/shared-contracts/src/*` — admin API shapes.
- `apps/api/src/*` — admin endpoints.
- `packages/billing-core/src/*` — economics.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Dashboard IA covers operator workflows.
- [ ] Every privileged action has audit/error states.
- [ ] Usage and COGS views are backed by shared contracts.
- [ ] Performance and cancellation requirements are specified.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Cross-link: dashboard must expose the Vendor Registry + Routing Policy UI from `LUM-0043` (hot-swap vendors per capability with margin-impact preview, pricing pull, and canary rollout).
