# LUM-0033 — Cloud sync and data platform reset

> **SUPERSEDED (2026-07-08)** by LUM-0058 (cloud sync redesign from scratch). GitHub issue closed. Kept for history.

**Status:** Deferred (superseded by LUM-0058 (cloud sync redesign from scratch), 2026-07-08)
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #73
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

## Decision — source-of-truth boundary RESOLVED (2026-07-05, CEO review, decision 9b2ff08e)

**One cloud data plane.** The redesign's Postgres / `apps/api` control plane becomes the single
cloud source of truth for content sync (speakers, meetings, transcripts, summaries), **retiring the
existing desktop Turso/libSQL sync** (`apps/desktop/src-tauri/src/sync/`, briefs 0014/0017).

Rationale: a future mobile/web client has no Turso replica and must use the Postgres plane, so
content sync gravitates there regardless; two content-sync backends is the exact split this ticket
calls debt. The desktop's live Turso path and the new `apps/api` `/sync/*` endpoints (LUM-0025)
currently DUPLICATE voice-profile sync with two different conflict models (`row_version` vs
`revision`-OCC) — a data-corruption hazard if both write the same table.

**Executed as a phased, flag-gated, rollback-safe migration** (honors the "no destructive migration
without rollback" non-goal — NOT a big-bang):

1. New clients (mobile/web) use the Postgres `/sync/*` plane from day one.
2. Desktop, per table (start with `voice_profile`, the smallest): add a flag-gated Postgres sync
   path, **dual-write + read-verify** against Turso, cut reads over once verified, keep Turso as
   fallback, then retire the Turso path for that table.
3. `packages/shared-contracts` is the single wire schema for both planes (already true for `/sync/*`).
4. Conflict model unifies on the `/sync/*` per-row `revision`-OCC (server 409 → last-write-wins
   rebase, per decision 52ff7fd5); Turso's `row_version` is dropped as tables migrate.

**Interim (now):** do NOT connect `/sync/*` to the desktop Turso-backed tables — the correction leg
is already cross-device on desktop via Turso today. See
`docs/project/redesign/desktop-sync-integration-design.md` (CRITICAL FINDING) and the LUM-0025
reconciler (`apps/desktop/src-tauri/src/cloud/sync.rs`), which is the go-forward merge logic.

**Follow-up implementation tickets to split out (each ≤1-3 days):** (a) desktop `voice_profile`
dual-write + read-verify behind `LUMEN_SYNC_PLANE=postgres`; (b) per-table cutover for meetings /
transcripts / summaries; (c) Turso retirement + config cleanup; (d) mobile/web client on `/sync/*`.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Source-of-truth boundary decided (see Decision section). Status Todo → Ready; the
  phased migration is now spec'd; split follow-up (a)-(d) before coding.
