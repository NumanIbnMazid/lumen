# LUM-0085 — Cloud sync: extend conflict-resolution UI to non-transcript conflicts

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-12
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

## Acceptance criteria
- [ ] A `voice_profile` (or another non-transcript) conflict renders correctly in the existing banner
      + resolve dialog, with a diff view appropriate to that table's content shape.
- [ ] Transcript conflict UX has zero regression.
- [ ] Relevant Vitest + `tsc` + `biome` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] Vitest coverage for the new per-table renderer path.
- [ ] Manual verification in the design-QA browser harness with a seeded non-transcript conflict.
