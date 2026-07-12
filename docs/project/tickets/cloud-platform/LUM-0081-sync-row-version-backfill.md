# LUM-0081 — Cloud sync: backfill `row_version` on any content table missing it

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md` (phase 1)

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
- [ ] Every table in the design doc's phase-2/3 list has `row_version`.
- [ ] Migration is additive, reversible (drop is safe pre-cutover).
- [ ] Relevant Rust tests + `cargo check` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] Schema inspection confirms the column on a fresh + migrated DB.
- [ ] Existing sync tests still green (no behavior change expected).
