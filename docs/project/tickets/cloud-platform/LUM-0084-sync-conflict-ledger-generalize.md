# LUM-0084 — Cloud sync: generalize `sync_conflict` ledger beyond `transcript_document` (fixes F50 for remaining tables)

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md`
(phase 4), depends on LUM-0083, `apps/desktop/src-tauri/src/sync/conflict.rs`

## Blocks enabling LUM-0083 (added 2026-07-12)

LUM-0083 slice 1+2 landed the `voice_profile`/`voice_profile_identifier` OCC guard + local
`row_version` maintenance, but the guard **cannot be safely enabled** until this ticket lands.
Reason: with the guard on, a losing device pushes → `Conflict` → reverts to pending → pulls (the
pull-apply does NOT advance local `row_version`, and there's no semantic-equality short-circuit) →
pushes → `Conflict` → … infinite loop on already-converged content. Enabling convergence for these
tables **is** this ticket's job — generalizing `transcript_document`'s ledger + auto-resolve +
`transcript_blobs_semantically_equal`-style short-circuit. So this ticket should also: (a) make the
non-transcript pull-apply paths propagate the winning `row_version` into local, and (b) give the
push-tick `Conflict` arms a converge-or-ledger resolution instead of the current bare
revert-to-pending. Until then LUM-0083's `LUMEN_SYNC_OCC_GUARD` flag stays OFF.

## Problem

`sync_conflict`'s schema already has a generic `table_name` column, but `record_transcript_conflict`
and `auto_resolve_unresolved_transcript_conflicts_conn` hardcode `table_name = 'transcript_document'`.
Once LUM-0083 lands OCC guards on the other 10 tables, their conflicts have nowhere to land unless
these functions are parameterized.

## Scope

### In scope
- Parameterize `record_transcript_conflict` → `record_sync_conflict(table_name, ...)` (or equivalent),
  same for the auto-resolve helper.
- Reuse the existing `classify_pull_merge` pure function as-is (no new merge logic — see design doc
  Decision 2).
- Carry `auto_resolve_conflicts_for_deleted_meetings`'s existing delete-wins behavior through to the
  newly-ledgered tables (no new precedence rule — see design doc Decision 3).

### Out of scope
- UI rendering of non-transcript conflicts (LUM-0085).

## Acceptance criteria
- [ ] `sync_conflict` rows are written for each LUM-0083'd table on OCC rejection.
- [ ] Delete-wins-over-conflict behavior verified for at least one non-`meeting` parent relationship
      (e.g. a `voice_profile` conflict whose profile gets soft-deleted mid-flight).
- [ ] Existing `transcript_document` conflict tests still pass unchanged (no regression on the
      original table).
- [ ] Relevant Rust tests + `cargo check` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] `cargo test -p lumen sync::conflict` green, extended with per-table cases.
