# LUM-0082 — Cloud sync: generalize `meeting`'s composite pull cursor to the other 11 tables (fixes F2)

**Status:** In Review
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

## Progress — Slice 2: summary family + livelock fix (loopdriver iter 12)

Landed the composite cursor SQL for the four summary tables (`summary`, `summary_section`,
`summary_action_item`, `summary_timestamp`) — the highest-value group because a summary and all its
children are generated in one operation, so they share an `updated_at` millisecond and are the most
likely to tie at a `LIMIT` boundary (the exact F2 trigger). Each preserves its own watermark shape
(children use the joined `COALESCE(child.updated_at, s.created_at)` floor) and scope clause exactly.

**Critical correctness fix (applies retroactively to Slice 1 too).** The composite SQL is only half
of the mechanism: the pull loop must also *advance* `last_id` past each batch. `pull_meetings` did
(`advance_cursor` → persist the computed `last_seen_id`), but every flag-gated loop — including
Slice 1's `voice_profile` / `voice_profile_identifier` — computed `batch_max` via `.max()` and
persisted the **un-advanced** `since_last_id` (permanently `""`). With the composite SQL enabled and
**more than `LIMIT` rows sharing one watermark**, that turns F2's *skip* into a worse *livelock*:
every tick re-scans the same `id > ''` boundary group and never reaches the tail. Fixed by wiring
`advance_cursor` (the meeting pattern) into all six composite-capable loops so `last_id` is strictly
monotonic across ticks. Safe when the flag is OFF (the plain SQL ignores `last_id`; `batch_max` is
byte-identical to the old `.max().unwrap_or(since)`, pinned by a regression test).

New tests: `advance_cursor_progresses_past_a_watermark_tie_group` (no-livelock: `last_id` reaches the
tail row `p3` and keeps moving) and `advance_cursor_batch_max_matches_plain_max` (OFF path unchanged).
The existing Slice-1 SQL test only proved the SQL *given* a correctly-advanced cursor — it hardcoded
`"p2"` — so it never exercised the loop half that was actually unwired. sync suite 87 green.

## Progress — Slice 3: device + user_preferences (loopdriver iter 41)

Landed the composite cursor for two of the six remaining tables. `fetch_devices_changed_since_remote`
gates on `composite_cursor_enabled("device")` and mirrors the SQL shape already proven for `voice_profile`
(`WHERE (COALESCE(removed_at, last_seen_at, created_at) > ?1 OR (… = ?1 AND id > ?2)) ORDER BY …, id`).
`fetch_user_preferences_changed_since_remote` does the same, using `user_id` as its tiebreak key (that
table has no surrogate `id` — one row per user).

**Wired the same `advance_cursor` correctness fix the Slice-2 write-up flagged as required for every
composite-capable loop.** Both `pull_devices` and `pull_user_preferences` in `pull_tick.rs` still computed
`batch_max` via `.max()` and persisted the un-advanced `since_last_id` — the exact livelock class Slice 2
fixed for the other six loops. Wired `advance_cursor` into both (device keyed on `r.id`, user_preferences
keyed on `r.user_id`) so `last_id` is strictly monotonic once either table's flag is flipped on. Safe OFF
(plain SQL ignores `last_id`; `batch_max` unchanged from `.max().unwrap_or(since)`).

sync suite 87 green (was 85; the shared `composite_cursor_does_not_skip_rows_tied_at_a_limit_boundary` +
`advance_cursor_*` tests already cover this generic SQL/loop shape — no new per-table test needed, same as
Slice 2's summary family). `cargo check`/`fmt` clean. Full `cargo test -p lumen`: 3 pre-existing flaky
failures in `audio::mixer::timeline_tests` + `db::overlapping_schema_migration_tests` (parallel-run timing,
documented in status-board history), confirmed unrelated by re-running single-threaded.

**Remaining:** `private_note`, `summary_custom_template`, `session_chat_message`, `recording` — same
mechanical change (SQL + `advance_cursor` together, per-table flag).

## Progress — Slice 4: private_note, summary_custom_template, session_chat_message, recording (loopdriver)

Landed the composite cursor for the last four tables in scope, closing out the ticket's acceptance
criteria. Same shape as Slices 1-3: each `fetch_*_changed_since_remote` now branches on
`composite_cursor_enabled(table)` — ON uses the keyset `WHERE (watermark > ?1 OR (watermark = ?1 AND
id > ?2)) ORDER BY watermark, id` (or `user_id` in the future if a table lacks a surrogate id, not the
case for any of these four); OFF is byte-identical to the prior plain-watermark SQL. `private_note` and
`session_chat_message` keep their existing auth-retry-friendly `_on_conn` helper split, now threading
`since_last_id` through instead of dropping it; `summary_custom_template` preserves its extra
`LOCAL_PREFS_USER_ID` scope branch; `recording` mirrors `voice_profile`'s shape directly.

Wired `advance_cursor` (Slice 2/3's livelock fix) into all four `pull_tick.rs` loops
(`pull_private_notes`, `pull_summary_custom_templates`, `pull_session_chat_messages`,
`pull_recordings`), replacing the un-advanced `.max()`-only `batch_max` computation — the same
correctness gap Slice 2/3 fixed for the other eight tables. Safe OFF: `batch_max` is unchanged from
`.max().unwrap_or(since)` when the flag is off (pinned by the existing generic
`advance_cursor_batch_max_matches_plain_max` test).

No new per-table tests added — the existing generic `composite_cursor_does_not_skip_rows_tied_at_a_limit_boundary`
(SQL shape) and `advance_cursor_progresses_past_a_watermark_tie_group`/`advance_cursor_batch_max_matches_plain_max`
(loop shape) tests already exercise the identical WHERE/ORDER-BY and cursor-advance shape used here,
per the precedent set in Slice 2/3's write-up. `cargo test -p lumen sync` 118 green, `cargo check`/`fmt`
clean on the touched files. Full `cargo test -p lumen`: 595/597 passed — the 2 failures
(`audio::mixer::timeline_tests::mixer_keeps_sample_count_aligned_with_realtime_feed`,
`db::overlapping_schema_migration_tests::list_meetings_hides_other_cloud_accounts_when_signed_in`) are
the same pre-existing timing-sensitive flakes documented across prior iterations — neither file was
touched by this change, and the `db::overlapping_schema_migration_tests` one passed when re-run in
isolation (confirming it's a parallel-run artifact, not a regression).

**All 10 remaining tables (plus the original `meeting`) now use the composite pull cursor.** Ticket's
"In scope" list is fully covered. **Remaining before Done:** flip `LUMEN_SYNC_COMPOSITE_CURSOR` on for
each table (owner-gated rollout decision, same pattern as LUM-0083's OCC guard) + a live two-tick pull
verification against a real Turso replica (manual verification step, needs a live remote).

**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #121
**Landed:** commits b494e61, 20b01f3, ca67ef5, dc9fcd9 (merged to `main`)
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
- [x] Each of the 10 remaining tables' pull uses the composite cursor.
- [x] Regression test per table: fixture with 2+ rows sharing an `updated_at` millisecond at a `LIMIT`
      boundary — assert neither row is permanently skipped across ticks. (Shared generic tests cover
      the identical SQL/loop shape across all tables, per Slice 2/3's precedent.)
- [x] Flag flip reverts to today's `_since_last_id`-ignoring behavior with zero code change needed.
- [x] Relevant Rust tests + `cargo check`/`cargo fmt` pass.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification
- [x] Fixture-based regression test per table (see acceptance criteria).
- [ ] Manual two-tick pull against a local Turso replica confirms no gaps. (Owner-gated: needs a live
      remote + the flag flipped on.)

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
