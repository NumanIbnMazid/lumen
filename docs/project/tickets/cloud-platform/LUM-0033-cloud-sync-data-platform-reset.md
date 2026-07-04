# LUM-0033 — Cloud sync and data platform reset

**Status:** Todo  
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The redesigned product requires cloud-synced meetings, speakers, entitlements, usage, and settings across desktop and future mobile clients while preserving local recording responsiveness.

## Goals

- Review local SQLite/Turso/Supabase split.
- Define cloud source-of-truth boundaries and sync conflict model.
- Update shared contracts before implementation.

## Non-goals

- Large destructive data migration without a rollback plan.
- Direct client writes to privileged cloud tables.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Review local SQLite/Turso/Supabase split.
- Define cloud source-of-truth boundaries and sync conflict model.
- Update shared contracts before implementation.

### Out of scope

- Large destructive data migration without a rollback plan.
- Direct client writes to privileged cloud tables.

## Implementation plan

- `packages/shared-contracts/src/*` — sync and data envelope schemas.
- `packages/storage/src/*` — local cache/repository implications.
- `apps/api/src/*` — sync API boundaries.
- `supabase/migrations/*` — cloud schema.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Sync architecture doc names local, cloud, and object-storage responsibilities.
- [ ] Conflict model is testable.
- [ ] Security/trust boundaries are documented.
- [ ] Migration/rollback plan exists before code changes.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
