# LUM-0053 — Collaborative annotations (comments, highlights, action-item assignment)

**Status:** Ready  
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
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

- 2026-07-05 — Created from the coverage verification gap (in-transcript collaboration implicit only).
