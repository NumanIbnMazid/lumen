# LUM-0081 — Cloud sync: backfill `row_version` on any content table missing it

**Status:** Done
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #120
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md` (phase 1)

## Resolution (2026-07-12)

Audited both schema surfaces against the full table list (`meeting`, `recording`,
`transcript_document`, `private_notes_document`, `summary` family, `private_note`,
`session_chat_message`, `voice_profile`, `voice_profile_identifier`, `user_preferences`,
`summary_custom_template`):

- **Local SQLite** (`db/mod.rs` `SCHEMA`): every table has carried `row_version` since brief
  0018's forward-only-schema refactor (commit `265403f`), except `session_chat_message`
  (added later without it) — already backfilled via the `ALTER TABLE ... ADD COLUMN
  row_version` defensive migration at `db/mod.rs:1200`.
- **Turso remote** (`sync/turso_bootstrap.rs` `TURSO_SCHEMA`): identical history — every
  table has had `row_version` since its first appearance in `TURSO_SCHEMA`, with
  `session_chat_message` backfilled the same way via `REMOTE_COLUMN_MIGRATIONS`.

**No gap found — no new migration needed.** Added two regression tests
(`every_occ_guard_table_has_row_version_in_local_schema` in `db/mod.rs`,
`every_occ_guard_table_has_row_version_in_turso_schema` in `sync/turso_bootstrap.rs`) that
assert `row_version` presence across the full table list on both schemas, so a future table
added to the sync surface without it fails CI instead of silently falling back to
unconditional overwrite once LUM-0083 guards its push. `cargo test`/`cargo check`/`cargo fmt`
green (targeted + full suite, excluding 4 pre-existing unrelated flaky failures in
`audio::mixer::timeline_tests` and parallel-run `db::overlapping_schema_migration_tests`,
confirmed present on `HEAD~1` before this change).

LUM-0083 (OCC-guard generalization) is now unblocked on the row_version prerequisite.

## Problem

The OCC-guard rollout (LUM-0083) needs `row_version INTEGER NOT NULL DEFAULT 1` on every content
table. Most already have it (added incrementally, e.g. `session_chat_message`); this ticket audits
the full table set from the design doc (`meeting`, `voice_profile`, `voice_profile_identifier`,
`recording`, `summary` family, `private_note`, `user_preferences`, `summary_custom_template`) and adds
an additive Turso migration for any that are missing it.

## Scope

### In scope
- Audit `apps/desktop/src-tauri/src/db/mod.rs` schema constants for `row_version` presence per table.
- Additive migration(s) for any gaps, `DEFAULT 1`, backfilled on existing rows.
- No behavior change — column is unused until LUM-0083 lands per table.

### Out of scope
- Any push/pull code change (that's LUM-0082/0083).

## Acceptance criteria
- [x] Every table in the design doc's phase-2/3 list has `row_version`.
- [x] Migration is additive, reversible (drop is safe pre-cutover). _(N/A — audit found no gap; nothing to migrate.)_
- [x] Relevant Rust tests + `cargo check` pass.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification
- [x] Schema inspection confirms the column on a fresh + migrated DB. _(regression tests added, see Resolution.)_
- [x] Existing sync tests still green (no behavior change expected).
