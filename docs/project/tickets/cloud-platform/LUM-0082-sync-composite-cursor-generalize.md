# LUM-0082 — Cloud sync: generalize `meeting`'s composite pull cursor to the other 11 tables (fixes F2)

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P1

## Progress — Slice 1: voice_profile + voice_profile_identifier (loopdriver iter 11)

Landed the composite (keyset) pull cursor for the first two tables (the LUM-0057-prep, smallest blast
radius), flag-gated per the design. New `composite_cursor_enabled(table)` mirrors `occ_guard_enabled`
(env `LUMEN_SYNC_COMPOSITE_CURSOR` allowlist, `*`/`all` or comma-separated names, **default OFF** so
landing this is byte-identical). When a table is opted in, its pull uses
`WHERE (watermark > ?1 OR (watermark = ?1 AND id > ?2)) ORDER BY watermark, id` — matching `meeting`'s
proven shape — reusing `since_last_id` (already tracked by `pull_tick::advance_cursor`). Regression test
(`composite_cursor_does_not_skip_rows_tied_at_a_limit_boundary`, rusqlite == SQLite semantics): 3 rows
tied at one millisecond, LIMIT 2 → the composite cursor returns the 3rd row on the next tick while the
plain `updated_at > ?1` cursor permanently skips it (the F2 bug). turso 21 + sync 85 green.

**Remaining:** the other 8 tables (`private_note`, summary family, `session_chat_message`,
`user_preferences`, `recording`, `device`) — same mechanical change; enable per-table via the flag after
an owner skim.
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md` (phase 2),
`docs/audits/cloud-sync-feature-audit-2026-05-17.md` F2, `apps/desktop/src-tauri/src/sync/turso.rs`

## Problem

`fetch_meetings_changed_since_remote` (`turso.rs:1065-1072`) already uses a collision-safe composite
cursor: `WHERE (updated_at > ?1 OR (updated_at = ?1 AND id > ?2)) ORDER BY updated_at, id`. Every other
fetch function (`device`, `voice_profile`, `voice_profile_identifier`, `recording`,
`transcript_document`, `summary` family, `private_note`, `session_chat_message`) takes a
`_since_last_id` parameter that is declared but never used — still a plain `WHERE updated_at > ?1
ORDER BY updated_at LIMIT N`, which can permanently skip rows sharing a millisecond at a `LIMIT`
boundary.

## Scope

### In scope
- Thread `_since_last_id` into the `WHERE`/`ORDER BY` of each remaining fetch function, matching
  `meeting`'s shape exactly.
- Wire each table's pull loop to call `pull_tick.rs`'s existing composite `advance_cursor` the same
  way `meeting`'s does (already supports this; not new code).
- Order: `voice_profile` / `voice_profile_identifier` first (LUM-0057 prep, smallest blast radius),
  then `private_note`, then `summary` family, then `session_chat_message` / `user_preferences` /
  `recording` / `device`.
- Per-table flag `LUMEN_SYNC_COMPOSITE_CURSOR` (or a shared flag with per-table allowlist) so rollout
  is independently reversible per table.

### Out of scope
- OCC guard on push (LUM-0083) — this ticket is pull-cursor-only.
- `transcript_document`/`meeting` — already done.

## Acceptance criteria
- [ ] Each of the 10 remaining tables' pull uses the composite cursor.
- [ ] Regression test per table: fixture with 2+ rows sharing an `updated_at` millisecond at a `LIMIT`
      boundary — assert neither row is permanently skipped across ticks.
- [ ] Flag flip reverts to today's `_since_last_id`-ignoring behavior with zero code change needed.
- [ ] Relevant Rust tests + `cargo check`/`cargo fmt` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] Fixture-based regression test per table (see acceptance criteria).
- [ ] Manual two-tick pull against a local Turso replica confirms no gaps.
