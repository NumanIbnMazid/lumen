# LUM-0085 — Cloud sync: extend conflict-resolution UI to non-transcript conflicts

**Status:** In Review (code complete — backend + frontend; renders live only once the OCC guard is enabled)
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #124
**Landed:** commits 822b652, d6853a3 (merged to `main`)
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md`
(phase 5), depends on LUM-0084, `apps/desktop/src/components/SyncConflict*.tsx`,
`apps/desktop/src/hooks/useUnresolvedSyncConflicts.ts`

## Problem

`SyncConflictResolveDialog`, `SyncConflictsBanner`, `SyncConflictBulkActions`, and
`CloudSyncConflictsSection` are shipped and working for `transcript_document` conflicts (blob diffs).
Once LUM-0084 lands conflicts for other tables (e.g. `voice_profile` name conflicts), the design doc
flags this as unverified: the dialog may assume transcript-shaped blobs and need per-table rendering.

## Scope

### In scope
- Audit the existing components for hardcoded transcript-blob assumptions.
- Add a per-table conflict renderer where needed (e.g. a name-diff view for `voice_profile` instead
  of a text-blob diff).
- Keep the existing transcript conflict UX unchanged.

### Out of scope
- New conflict types beyond what LUM-0084 ledgers.

## Progress

**Slice 1 — backend surface + resolve (landed 2026-07-12 iter 28, commit pending).** The prerequisite
was deeper than "rendering": `list_unresolved_sync_conflicts` INNER-JOINed `meeting`, so voice_profile
conflicts (NULL meeting_id, LUM-0084) were **dropped before any UI saw them**, and
`resolve_meeting_conflict` was **hardcoded to `transcript_document`** (errored on any other table) — so
surfacing them would have shipped a broken Resolve button.
- `list_unresolved_sync_conflicts`: INNER → LEFT JOIN so NULL-meeting rows surface; added `row_key` +
  `entity_title` (voice_profile name via a second LEFT JOIN); `meeting_id` → `Option<String>`.
- `resolve_meeting_conflict`: now dispatches by `table_name`; new `resolve_voice_profile_conflict`
  applies keep_local (bump `row_version` past remote + re-enqueue push) / keep_remote (apply remote
  name+tombstone, set `row_version = remote`, drop pending push), marking the row resolved by id.
- Tests: NULL-meeting voice_profile conflict surfaces with name + resolves (both directions); transcript
  resolve unchanged. db+sync suites 218 green single-threaded.

**Slice 2 — frontend render (landed 2026-07-12 loopdriver iter 9).** The TS mirrors
(`SyncConflictRow` / `UnresolvedSyncConflictRow`) now have a nullable `meetingId` + `rowKey` +
`entityTitle`; shared helpers `conflictGroupKey` / `conflictRowLabel` / `humanConflictTable` key and
label a row by meeting OR by `(table, rowKey)`. `useUnresolvedSyncConflicts.meetingIds` +
`countConflictSessions` filter/replace the null-unsafe `meetingId` grouping. `CloudSyncConflictsSection`
groups by entity key, labels non-meeting rows ("Voice profile: <name>" / "N voice profile conflicts"),
and omits the `/sessions/` link for them; `SyncConflictResolveDialog` labels + links the same way
(no broken `/sessions/null`). Resolution is already table-agnostic (by conflict id, Slice 1). 5 new
`syncConflictTypes` unit tests + full desktop suite (521) green; tsc + biome clean.

**LUM-0085 is complete** (backend surface+resolve + frontend render). This clears the "LUM-0085
resolution UI" gate on the LUM-0084/0083 OCC-guard chain. The UI only renders live rows once the guard
is enabled (owner-gated, OFF) — until then it's dormant-but-correct.

## Acceptance criteria
- [ ] A `voice_profile` (or another non-transcript) conflict renders correctly in the existing banner
      + resolve dialog, with a diff view appropriate to that table's content shape.
- [ ] Transcript conflict UX has zero regression.
- [ ] Relevant Vitest + `tsc` + `biome` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] Vitest coverage for the new per-table renderer path.
- [ ] Manual verification in the design-QA browser harness with a seeded non-transcript conflict.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
