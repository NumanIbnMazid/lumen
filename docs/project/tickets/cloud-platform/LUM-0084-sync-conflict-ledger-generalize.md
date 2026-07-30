# LUM-0084 — Cloud sync: generalize `sync_conflict` ledger beyond `transcript_document` (fixes F50 for remaining tables)

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #123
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

## ⚠️ Schema blocker — not a pure parameterization (found 2026-07-12)

Inspecting the `sync_conflict` schema (`db/mod.rs:505`) shows it is **not** as generic as the
design doc assumed: the key column is `meeting_id TEXT NOT NULL REFERENCES meeting(id) ON DELETE
CASCADE`, plus `local_blob`/`remote_blob BLOB NOT NULL`. That shape is transcript-specific:
- `voice_profile` / `voice_profile_identifier` conflicts have **no meeting** — the `NOT NULL`
  meeting FK rejects them outright, and there is no column for the conflicting row's own key.
- `voice_profile` has no blob content — `local_blob`/`remote_blob NOT NULL` don't fit a
  narrow-row rename/delete conflict.

So LUM-0084 needs a **schema migration first**, not just function parameterization: make
`meeting_id` nullable, add a generic `row_key TEXT` (the conflicting row's PK) + `row_key` to the
uniqueness/scoping, and make the blob columns nullable (or store a small JSON snapshot for
non-transcript rows). This is a deliberate design call — **run `/plan-eng-review` before
implementing** (per the multi-skill discipline; architecture change in the active sync lane). The
`record_*`/`auto_resolve_*`/`try_suppress_*` fns and the `WHERE … table_name='transcript_document'`
filters (`conflict.rs:87,148,218,233`) all then key on `(table_name, meeting_id-or-row_key)`.
Recommend re-scoping this ticket to "conflict-ledger schema generalization" and keeping the
transcript path byte-identical (regression-gated).

## Progress — slice 1 landed (2026-07-12, autopilot)

Safe, additive foundation (no recreation, no version bump, transcript path byte-identical):
- `sync_conflict` gains a nullable `row_key TEXT` (SCHEMA + defensive `ALTER` + idempotent
  backfill `row_key = meeting_id`).
- `record_transcript_conflict` now delegates its storage write to a new table-agnostic
  `record_sync_conflict_row(conn, table_name, meeting_id, row_key, …)` that upserts the single
  unresolved row keyed on `(table_name, row_key)`. Its transcript-specific pre-processing
  (semantic-equal skip, recurrence suppression, byte alignment) stays put.
- `auto_resolve_unresolved_conflicts_conn(conn, table_name, row_key, …)` generalizes the resolve;
  `auto_resolve_unresolved_transcript_conflicts_conn` is a thin wrapper (row_key == meeting_id).
- Test `record_sync_conflict_row_keys_on_table_and_row_key` proves the generic keying with
  `row_key != meeting_id` + dedup + generic resolve. Conflict/sync suites green single-threaded.

## Slice 2 progress

**B + C-2 LANDED (2026-07-12, autopilot) — the OCC-guard activation code is complete.**
The push-tick `voice_profile` `Conflict` arm no longer bare-reverts (which would loop). It now:
fetches the remote row (`fetch_voice_profile_by_id_remote`), and — if the synced fields already
agree (`voice_profile_synced_fields_equal`; the pull path applied remote via C-1) — **acks/clears
pending** (loop broken); if they genuinely diverge, **records a `sync_conflict`**
(`DbHandle::record_voice_profile_conflict` → `record_sync_conflict_row` with `meeting_id = NULL`,
`row_key = id`, and JSON-snapshot blobs of the synced fields) then accepts remote (already applied
locally) and acks; only a failed remote fetch reverts-to-retry. `record_sync_conflict_row`'s
`meeting_id` is now `Option<&str>` (transcript passes `Some`, voice_profile `None`). New/updated
tests: NULL-meeting ledger row, the `record_voice_profile_conflict` wrapper, snapshot determinism,
synced-fields-equality (ignores row_version). Transcript path byte-identical; db 134 + sync 81 green.

**Status: the guard is now safe to enable** — schema generic (A), pull converges (C-1), push loop
broken + divergences recorded (C-2/B) for **both** `voice_profile` AND `voice_profile_identifier`
(the identifier `Conflict` arm got the same fetch→converged?→ack/record treatment 2026-07-12, with
`fetch_voice_profile_identifier_by_id_remote` + `record_voice_profile_identifier_conflict` +
snapshot/equality helpers + tests). **The activation CODE is complete.** Remaining is only:
1. **OWNER-GATED:** enable `LUMEN_SYNC_OCC_GUARD=voice_profile,voice_profile_identifier` in
   production + the owner skim, and live two-device end-to-end verification (needs a real remote —
   the async push/fetch glue mirrors the proven `transcript_document` path but can't run in CI here).
2. LUM-0085: resolution UI for the non-transcript `sync_conflict` rows now being recorded.



**C-1. Voice_profile pull-apply is now OCC-aware — LANDED (2026-07-12, autopilot).**
`apply_voice_profile_from_remote_pull_conn` splits into an inner fn taking the resolved
`occ_guard_enabled("voice_profile")` gate. OFF → byte-identical unconditional upsert (row_version
untouched). ON → `classify_pull_merge` decides: older remote = KeepLocal (skip, so an unpushed local
edit isn't clobbered), newer/insert = apply **and set `row_version = remote`** so a device that lost
a push converges. Test `pull_apply_voice_profile_is_occ_aware_when_guarded` (KeepLocal skip /
AcceptRemote advances version / OFF unconditional). db 133 + sync 79 green.

**C-2 still needed to fully break the loop (refined finding):** C-1 converges a loser's *content +
row_version* to the remote's, but its still-pending push then has `local_version == remote_version`,
so the guard's `remote < threshold` is false → it Conflicts again. So the push-tick voice_profile
`Conflict` arm needs a **semantic-equal short-circuit** (fetch remote row, compare synced fields
name/deleted_at/user_id; if equal → clear pending instead of revert-to-retry) — exactly what
`record_transcript_conflict`'s `transcript_blobs_semantically_equal` does. Needs a
`fetch_voice_profile_by_id_remote` helper. **This (C-2) + B (record genuine divergences via
`record_sync_conflict_row`) + enabling the flag are one coordinated flag-ON activation** — do them
together, tested with the guard forced ON, then owner skim.

**A. `meeting_id`-nullable recreation — LANDED (2026-07-12, autopilot).**
`migrate_sync_conflict_meeting_id_nullable` (`db/mod.rs`) runs in `open()` after the defensive
ALTERs: guarded on `PRAGMA table_info` (`meeting_id.notnull == 1`), it recreates the table nullable
(FK toggled OUTSIDE the txn, ROLLBACK on error), preserving every row; fresh installs get the nullable
shape straight from SCHEMA. Test `migrate_sync_conflict_meeting_id_nullable_recreates_and_preserves`:
old-shape → migrate → nullable + FK re-enabled + rows preserved + a NULL-`meeting_id` (voice_profile)
row now inserts + idempotent second run. db 132 + sync 79 green single-threaded, fmt clean. **The
ledger schema is now fully generic.** Remaining: B (voice_profile conflict wiring + JSON content) and
C (pull-side convergence) below.

### Original design (B + C still to implement; A done above)

**A. Make `meeting_id` nullable via a guarded, idempotent, data-preserving recreation** (SQLite can't
`ALTER` away a `NOT NULL`/FK). Run in `DbHandle::open()` after the defensive ALTERs, guarded on
`PRAGMA table_info(sync_conflict)` reporting `meeting_id.notnull == 1`:
```
PRAGMA foreign_keys=OFF;   -- must be outside a txn
BEGIN;
CREATE TABLE sync_conflict_new ( … meeting_id TEXT NULL REFERENCES meeting(id) ON DELETE CASCADE, row_key TEXT, … );
INSERT INTO sync_conflict_new SELECT id, meeting_id, table_name, row_key, local_version, remote_version, local_blob, remote_blob, observed_at, resolved_at, resolution FROM sync_conflict;
DROP TABLE sync_conflict; ALTER TABLE sync_conflict_new RENAME TO sync_conflict;
COMMIT;
PRAGMA foreign_keys=ON;
```
Fresh installs already get the nullable shape from SCHEMA (update the CREATE). Test in-memory:
seed an old-shape row → run migration → assert nullable + rows preserved. Consumers to keep working
(inventoried): `sync/conflict.rs`, `db/mod.rs`, `db/transcript_document.rs`, `ipc/cloud_sync.rs`,
`sync/push_tick.rs`, `main.rs` — all filter by `meeting_id`/`table_name`, unaffected by a nullable col.

**B. Content model for narrow-row tables.** `voice_profile` has no blob; store a small JSON snapshot
of the synced fields (`{name, deleted_at, user_id}`) as `local_blob`/`remote_blob`. No new columns —
reuse the BLOBs. Define a tiny per-table "conflict shape" (a `ConflictPolicy`-style fn set: serialize
row → bytes, semantic-equal(bytes,bytes)) so `record_*` stays generic. Transcript keeps its existing
blob + `transcript_blobs_semantically_equal`; voice_profile gets JSON-eq. Skip the recurrence-ledger
for voice_profile initially (log-and-record).

**C. Pull-side convergence (fixes the LUM-0083 infinite-loop, REQUIRED before enabling the guard).**
`apply_voice_profile_from_remote_pull_conn` must (1) set local `row_version = excluded.row_version`
so a losing device advances after pulling the winner, and (2) the push-tick `Conflict` arm must
converge-or-ledger (semantic-equal → clear pending; else record via `record_sync_conflict_row` +
`auto_resolve`-on-delete) instead of the bare revert-to-pending that would loop.

**D. Carry delete-wins.** Extend `auto_resolve_conflicts_for_deleted_meetings`' behavior to the new
tables' rows (resolve on soft-delete) — no new precedence rule (design doc Decision 3).

Sequence: A (recreation+test) → B+wiring voice_profile OCC-reject → C (pull convergence) → then
LUM-0083's flag can be enabled + owner skim. UI rendering of non-transcript conflicts is LUM-0085.

## Scope

### In scope
- **Schema migration** (see blocker above): nullable `meeting_id`, generic `row_key`, nullable/JSON
  content columns — additive + reversible.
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
