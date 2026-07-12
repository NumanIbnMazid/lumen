# LUM-0083 — Cloud sync: generalize `transcript_document`'s OCC-guarded push to the other 10 tables (fixes F1)

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P0

## Progress (2026-07-12, autopilot)

**Slice 1 landed (flag-gated OFF): `voice_profile` + `voice_profile_identifier` guarded push.**
- `row_version` plumbed through `VoiceProfile{,Identifier}PushRow` + both local (`db/mod.rs`)
  and remote (`turso.rs`) readers.
- `upsert_voice_profile_remote` / `upsert_voice_profile_identifier_remote` now return
  `UpsertOutcome` and, when guarded, do `UPDATE … WHERE row_version < ?` + `INSERT OR IGNORE`
  fallback → `Conflict` (copies `transcript_document`'s shape exactly). Guarded SQL is shared
  with the tests via `const`s (no drift).
- New per-table gate `occ_guard_enabled(table)` reads `LUMEN_SYNC_OCC_GUARD` (comma allowlist,
  `*`/`all`), **defaults OFF**, AND is subordinate to the existing `LUMEN_CLOUD_SYNC_OCC_ENABLED`
  global kill-switch. Landing changes zero production behavior until a table is opted in.
- Push-tick callers handle `Conflict` by reverting-to-pending (retry after pull rebase); no
  silent clobber. Ledgering deferred to LUM-0084 as scoped.
- Tests (rusqlite in-memory, driving the exact guarded SQL consts — libSQL-local can't run
  in-process, its bundled SQLite fights rusqlite over `sqlite3_config`): stale-push-over-
  tombstone → Conflict + tombstone survives (the LUM-0057 fix), newer-wins, equal=Conflict,
  new-inserts, identifier parity, + pure allowlist parser. `cargo test` sync suite 79 green,
  LUM-0081 schema guards green, fmt clean.

### ⚠️ BLOCKER to *enabling* the flag (owner-skim gate) — companion change required first

Adversarial self-review surfaced a landmine: **no local `voice_profile`/`voice_profile_identifier`
write bumps `row_version`** (every UPDATE in `db/mod.rs` — name/user_id/deleted_at edits at
lines 2186, 5627, 6092, 7248, 7340, … — leaves it at DEFAULT 1). So if `LUMEN_SYNC_OCC_GUARD`
is switched on for these tables *as-is*, the second and every later push conflicts
(`row_version 1 < 1` is false → `UPDATE` 0 rows → `INSERT OR IGNORE` 0 rows → `Conflict`),
which the retry path would then loop on. **The guard is correct given a maintained `row_version`
(proven by tests); wiring the local bump is the missing companion.** Do NOT flip the flag on
until a follow-up makes local voice_profile/identifier content writes do `row_version =
row_version + 1` (mirroring `transcript_document`'s local bump). Filed as the immediate next
step; this is the owner-skim checkpoint the design doc called for before the remaining 8 tables.
Original priority note preserved below.
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md`
(phase 3), `docs/audits/cloud-sync-feature-audit-2026-05-17.md` F1, LUM-0057 (this ticket's
`voice_profile`/`voice_profile_identifier` slice directly fixes LUM-0057's stated delete-resurrection
blocker), `apps/desktop/src-tauri/src/sync/turso.rs`, `apps/desktop/src-tauri/src/sync/conflict.rs`

## Problem

`upsert_transcript_document_remote` (`turso.rs:555-654`) does a real guarded `UPDATE ... WHERE
row_version < ?` behind `occ_enabled()`, falling back to `INSERT OR IGNORE` for new rows, returning
`UpsertOutcome::Conflict` on a zero-row update. Every other `upsert_*_remote` function is still an
unconditional `INSERT OR REPLACE` / unconditional `ON CONFLICT DO UPDATE` — a stale device's push can
silently clobber a newer row, including a newer *tombstoned* (deleted) row, which is what LUM-0057
flagged as "upsert-only sync resurrecting deleted voiceprints from another device."

**Highest blast-radius ticket in this design** — an OCC guard that's subtly wrong is worse than the
unconditional-upsert status quo (silent data loss vs. today's known-bad-but-understood behavior). Ship
`voice_profile` / `voice_profile_identifier` first (directly unblocks LUM-0057) with an owner skim
before continuing to the remaining tables, per the design doc's review-report concern.

## Scope

### In scope
- Copy `upsert_transcript_document_remote`'s guarded-write shape into each of: `voice_profile`,
  `voice_profile_identifier`, `private_note`, `summary`, `summary_section`, `summary_action_item`,
  `summary_timestamp`, `session_chat_message`, `user_preferences`, `summary_custom_template`.
- Depends on LUM-0081 (row_version present) and pairs naturally with LUM-0082 per table, but is
  independently flaggable (`LUMEN_SYNC_OCC_GUARD`, per-table).
- Order: `voice_profile` / `voice_profile_identifier` first; owner skim checkpoint before the rest.

### Out of scope
- Conflict ledger generalization (LUM-0084) — conflicts detected here can log-and-drop until that
  ticket lands, or ship together if convenient.

## Acceptance criteria
- [ ] Each of the 10 remaining tables' push is OCC-guarded, matching `transcript_document`'s pattern.
- [ ] Regression test per table: stale-device push after a newer remote write (including a newer
      tombstone) is rejected, not silently applied — this is the LUM-0057 delete-resurrection fix.
- [ ] Flag flip reverts to today's unconditional-upsert behavior with zero code change needed.
- [ ] Owner skim recorded before the second table (post `voice_profile`) ships, per the design doc's
      DONE_WITH_CONCERNS note.
- [ ] Relevant Rust tests + `cargo check`/`cargo fmt` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] Fixture: device A deletes/tombstones a row; device B, holding a stale pre-delete copy, pushes a
      non-deleted version at an old `row_version`. Assert the push is rejected/rebased, tombstone
      survives.
- [ ] `cargo test -p lumen sync` green.
