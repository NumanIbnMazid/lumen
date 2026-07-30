# LUM-0053 — Collaborative annotations (comments, highlights, action-item assignment)

**Status:** Done
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #93
**Related:** `LUM-0031` (competitive synthesis), `LUM-0033` (cloud data plane), `LUM-0034` (desktop surfaces), `LUM-0047` (clips)

## Problem

Otter, tl;dv, and Fathom let teams work INSIDE the transcript: comment on a passage, highlight
moments, and assign action items to people. The 2026-07-05 coverage verification found Lumen has
search/archive tickets but no explicit in-transcript collaboration ticket — it was only implicit
in "team searchable archive."

## Goals

- Anchored annotations on transcript ranges: comment, highlight, action-item (assignee + due).
- Synced via the Postgres data plane (per the LUM-0033 one-plane decision), per-row OCC like
  speaker corrections.
- Highlights become the natural source for clips (`LUM-0047`) later.

## Non-goals

- Real-time cursors/presence (later).
- External task-tool sync (Jira/Asana) — that is `LUM-0046` territory.

## Scope

### In scope

- `shared-contracts`: `TranscriptAnnotation` (id, meetingId, range anchor, kind
  comment|highlight|action, body, assignee?, resolvedAt?, deviceId, revision).
- API: `GET/PUT /sync/annotations` mirroring the speaker-correction OCC endpoints.
- Desktop/dashboard surfaces after `LUM-0034` (annotation rail on the transcript).

### Out of scope

- Mobile.

## Acceptance criteria

- [ ] Annotation roundtrip + OCC conflict tests (mirror the speaker-correction matrix).
- [ ] Range anchors survive transcript re-render (anchor by segment id + offsets, not char index).
- [ ] Action items listable across meetings (feeds `LUM-0045` chat/search).

## Notes / updates

- 2026-07-25 — **Sync backbone In Review on `feat/board-batch-todos`** (batch branch, owner
  reviews/merges). Landed the contracts + API + OCC legs; desktop/dashboard surfaces stay gated on
  LUM-0034 per the original scope:
  - `packages/shared-contracts/src/transcript-annotation.ts` — `TranscriptAnnotation` (anchor by
    segment id + word offsets, never char index, per AC 2), kinds comment|highlight|action,
    assignee/dueAt/resolvedAt, soft-delete tombstone `deletedAt`, server-owned `revision` +
    `baseRevision` writes — mirrors the named-speaker/speaker-correction OCC contract exactly.
  - API `GET/PUT /sync/annotations` in `apps/api/src/app.ts`, mirroring the speaker-correction
    endpoints (401/400/409-partial/200 shapes). GET filters: `meetingId`, `kind`, `openOnly` —
    `?kind=action&openOnly=1` is the cross-meeting action-item list (AC 3).
  - Store port + both adapters: `InMemoryStore` and Postgres (`ensureSchemaPatches` creates
    `transcript_annotation` with (user_id,id) PK + meeting index + partial open-action index; OCC
    split create/update, idempotent content-equal retry, revision-0 missing-row sentinel,
    `isPersistableUserId` dev-auth gate — all matching the speaker-correction precedent).
  - Tests: 5-test OCC matrix (roundtrip, conflict+rebase, idempotent re-put, cross-meeting
    open-action filter incl. invalid-kind 400, per-user scoping + anon 401) + a contract-parity
    case parsing live responses through the published zod schemas. AC 1 (roundtrip + conflict
    matrix) and AC 3 (cross-meeting action list) are covered; AC 2 is enforced by the anchor schema.
  - **Verified:** api project 279/279, packages 285/285, tsc clean (api + contracts), Biome clean.
  - **Remaining (follow-up, after LUM-0034):** desktop/dashboard annotation rail surfaces; desktop
    Rust sync client for `/sync/annotations`; Postgres-adapter integration test against a real DB
    (the in-memory adapter carries the OCC tests today, matching the speaker-correction precedent).

- 2026-07-05 — Created from the coverage verification gap (in-transcript collaboration implicit only).

- 2026-07-25 — **Owner reviewed → Done.** Delivered via PR #152 (merged `3424542`).
