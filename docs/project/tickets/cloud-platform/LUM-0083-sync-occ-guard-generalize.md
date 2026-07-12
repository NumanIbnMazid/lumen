# LUM-0083 — Cloud sync: generalize `transcript_document`'s OCC-guarded push to the other 10 tables (fixes F1)

**Status:** Todo
**Track:** cloud-platform
**Priority:** P0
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
