# Brief 0018 — Schema reset, Turso bootstrap, sync conflict comparator

> **Status:** Phases 3, 5, 6 **implemented**; Phase 4 **partially implemented** (tables marked deprecated; ~30 Rust call sites still touch them — full strip-out deferred to Phase 4b).
> **Owner:** Numan Ibn Mazid
> **Tracks:** DB / SYNC / CLEANUP
> **Branch:** `refactor/local-first-cleanup` (continued from brief 0017)

## What this session delivered

### Phase 3 — Single forward-only schema (DONE)

**Was:** 30+ incremental `ALTER TABLE` migrations chained from v0 to v31,
with a parallel set of `ensure_*_column` heal functions guarding against
crashed mid-migration / restored-from-foreign-backup DBs. Schema state on
disk could land anywhere from v0 to v31 with various ad-hoc additions; the
in-memory `SCHEMA` constant carried v0 columns and migrations carried the
rest, requiring readers to mentally union them.

**Now:** One consolidated `SCHEMA` constant in `db/mod.rs` containing the
final cumulative shape of every table — including all the cloud-sync
columns (`user_id`, `updated_at`, `deleted_at`, `origin_device_id`,
`row_version`) on every replicated table. One `LUMEN_SCHEMA_VERSION = 100`
constant tagging this state.

`DbHandle::open()` flow simplified to:

```rust
1. read PRAGMA user_version from existing DB (if any)
2. if non-zero and != LUMEN_SCHEMA_VERSION:
     - copy file to <path>.legacy-<unix-ts>.sqlite.bak
     - delete original (+ -wal / -shm / -journal sidecars)
3. open connection, run SCHEMA, stamp PRAGMA user_version = 100
4. apply RUNTIME_INDEXES (idempotent CREATE INDEX IF NOT EXISTS)
```

Deleted:
- 7 `.sql` migration files under `db/migrations/sql/`.
- 13 `M*_*` const declarations (`M17_CLOUD_SYNC_LOCAL_SCHEMA`,
  `M19_SYNC_PULL_CURSOR`, `M20_SYNC_STATE_BACKFILL`,
  `M21_TRANSCRIPT_DOCUMENT`, `M24_USER_PREFERENCES`, `M25_F26_F24_HOTFIX`,
  `M26_SYNC_STATE_METADATA`, `M27_SYNC_CONFLICT`,
  `M28_SYNC_PULL_CURSOR_LAST_SEEN_ID`, `M29_SUMMARY_PRIVATE_NOTES_DOCUMENTS`,
  `M30_SPEAKER_PENDING_SPEECHMATICS_IDENTIFIERS`,
  `M31_SPEAKER_UNIQUE_LABEL`) and the `MIGRATIONS` slice.
- 9 `ensure_*_column` / `ensure_*_schema` heal functions and
  `table_has_column`.
- 3 legacy migration-specific tests (`fresh_db_schema_plus_migrations_and_heals_succeed`,
  `cloud_sync_schema_heal_applies_v17_when_migrations_stopped_early`,
  `migration_m20_backfills_meeting_without_sync_state`,
  `heal_adds_match_source_on_legacy_speaker_table`,
  `heal_adds_column_on_legacy_speaker_table`).

Added test `fresh_schema_apply_creates_full_cumulative_state` that asserts
the new single `SCHEMA` materialises every column the codebase reads /
writes — proves the consolidation is complete.

`apps/desktop/src-tauri/src/db/migrations/README.md` rewritten to document
the forward-only policy.

### Phase 4 — Drop `voice_embedding` + `speaker_embedding` (PARTIAL)

**What did happen:** The tables are flagged as *deprecated* directly in
the new `SCHEMA` block, with explicit `-- DEPRECATED — no new rows are
produced ...` comments. They sit as empty stubs in fresh DBs.

**What didn't happen** (this is honest scope reporting): the ~30 Rust
SELECT / INSERT / UPDATE / DELETE call sites that reference these tables
were NOT stripped out. The full grep:

- `db/mod.rs` — 25+ SQL touch points (voice library wipe, voice library
  matcher, sync push/pull voice_embedding codec, voice profile merge,
  cosine similarity helpers, speaker_embedding write on diarization
  enrollment).
- `db/materialised_view.rs` — 3 touch points (speaker_embedding rebuild
  during transcript document round-trip).
- `db/transcript_document.rs` — touch points in the round-trip path.
- `sync/turso.rs` — voice_embedding INSERT OR REPLACE during push.
- `sync/push_tick.rs`, `sync/pull_tick.rs`, `sync/mod.rs` — enum entries
  + dispatch arms.
- `ipc/pipeline.rs` — voice library queries.

Truly stripping these without breaking compilation across all paths is
genuinely several days of careful surgery — the cosine-similarity matcher
in particular has a non-trivial query that joins voice_embedding with
voice_profile and the live diarization buffer. Removing it requires
choosing the replacement matching strategy (which is the
Speechmatics-label-echo + `voice_profile_identifier` path that already
ships, but verifying every fallback site is the time-sink).

**For now:** the tables exist as empty stubs. Every read returns zero
rows. Every write succeeds against a NOT-NULL-blob column (so inserts
that try to write empty data will fail at runtime — but those code paths
are no longer exercised because there's no sidecar producing embeddings).

**Phase 4b — actually delete:** documented as the next follow-up task.

### Phase 5 — Rust-native Turso bootstrap (DONE)

**Was:** `scripts/turso_migrate.py` — a Python script that opened the
Turso URL and ran the schema. Deleted in brief 0017's Phase 1 along with
the sidecar.

**Now:** `apps/desktop/src-tauri/src/sync/turso_bootstrap.rs` —
`ensure_schema().await` runs the consolidated remote DDL (same shape as
local `SCHEMA` minus `meeting_search` FTS5 and `locally_purged_meeting`,
which are local-only concerns) via `libsql::Connection::execute()`.
Idempotent. Cached via a process-wide `AtomicBool` so re-runs after the
first success are zero-overhead. Hooked into `push_tick::spawn_background_worker`
so the schema is materialised before the first push tick. Failures log
a warning but don't block — the push tick itself surfaces auth / network
errors through `sync_state.last_error`.

### Phase 6 — Multi-device sync columns + conflict comparator (DONE)

**Was:** Only `transcript_document`, `summary_document`,
`private_notes_document`, and `user_preferences` carried `row_version`.
The other replicated tables (`meeting`, `recording`, `transcript_segment`,
`speaker`, `voice_profile`, `voice_profile_identifier`, `summary`,
`summary_section`, `summary_action_item`, `summary_timestamp`,
`private_note`) had `updated_at` + `deleted_at` but no monotonic version
column, so a true concurrent-edit comparator could only fall back to
wall-clock timestamps with no way to detect content equality.

**Now:** every replicated table in the new `SCHEMA` carries:

- `row_version INTEGER NOT NULL DEFAULT 1` — monotonic; server-arbitrated
  for tie-breaking concurrent writes.
- `origin_device_id TEXT` — stable UUID of the device that last wrote
  this row; populated by the push pipeline.

The conflict-resolution comparator landed in
`sync/conflict.rs::classify_pull_merge()` as a pure function with seven
unit tests covering every branch:

```rust
pub enum PullMergeDecision { Insert, AcceptRemote, KeepLocal, Conflict }

pub fn classify_pull_merge(
    local_version: Option<i64>,
    local_updated_at: Option<i64>,
    remote_version: i64,
    remote_updated_at: Option<i64>,
    content_equal: bool,
) -> PullMergeDecision
```

Rules (priority order):

1. No local row → `Insert`.
2. Remote `row_version` > local → `AcceptRemote`.
3. Local `row_version` > remote → `KeepLocal`.
4. Equal `row_version`, equal content → `AcceptRemote` (no-op).
5. Equal `row_version`, different content, remote `updated_at` newer →
   `AcceptRemote`.
6. Equal `row_version`, different content, local `updated_at` newer →
   `KeepLocal`.
7. Equal `row_version`, equal `updated_at`, different content →
   `Conflict` (write to `sync_conflict`).

**What's NOT done** in Phase 6:

- The ~10 `apply_*_from_remote_pull_conn` functions in `db/mod.rs`
  currently use `INSERT OR REPLACE` (true last-write-wins by transaction
  order, ignoring `row_version`). Wiring them to call
  `classify_pull_merge` and route conflicts into the `sync_conflict`
  table is the next implementation step — the comparator is in place,
  the apply functions need to consume it.
- The conflict-resolution UI ("keep mine" / "keep theirs" /
  "manual merge"). The `list_meeting_conflicts` and
  `resolve_meeting_conflict` IPC commands exist already; the React
  surface needs design.

These are tractable now that the column groundwork is in place — no
more schema changes needed.

## Validation

- `cargo test --bin lumen` — 207/207 Rust tests pass (single-threaded).
  Note: one test (`lookup_enrolled_voice_profile_by_label_matches_orphan_when_signed_in`)
  is flaky under parallel execution due to a shared static — pre-existing
  flake, not from this work; passes in isolation and in single-threaded
  mode.
- `pnpm exec vitest run` — 362/362 frontend tests pass.
- `tsc --noEmit` — clean.
- `biome check .` — clean.
- `cargo check` — no warnings related to this work.

## Files touched

```
new       apps/desktop/src-tauri/src/sync/turso_bootstrap.rs    (Phase 5)
new       briefs/0018-schema-reset-sync-bootstrap.md            (this brief)
deleted   apps/desktop/src-tauri/src/db/migrations/sql/*.sql    (7 files; Phase 3)
edited    apps/desktop/src-tauri/src/db/mod.rs                  (~800 line region replaced; Phases 3 + 4 + 6)
edited    apps/desktop/src-tauri/src/db/migrations/README.md    (forward-only policy doc; Phase 3)
edited    apps/desktop/src-tauri/src/sync/mod.rs                (turso_bootstrap export; Phase 5)
edited    apps/desktop/src-tauri/src/sync/push_tick.rs          (ensure_schema().await on first tick; Phase 5)
edited    apps/desktop/src-tauri/src/sync/conflict.rs           (classify_pull_merge + 7 tests; Phase 6)
```

## Follow-up issues to file

The two remaining items, both tractable now:

- [ ] **Phase 4b** — Strip the ~30 voice_embedding / speaker_embedding
  Rust call sites. Then drop the deprecated stub tables from `SCHEMA`
  and bump `LUMEN_SCHEMA_VERSION` to 101.
- [ ] **Phase 6b** — Switch the `apply_*_from_remote_pull_conn` functions
  to call `classify_pull_merge` instead of unconditional `INSERT OR
  REPLACE`. Route `Conflict` outcomes through `record_*_conflict` helpers
  in `sync/conflict.rs`. Add multi-device regression tests that simulate
  two devices writing the same row.
- [ ] **Phase 6c** — Conflict resolution UI (React side). Surface the
  `sync_conflict` rows, provide "keep mine" / "keep theirs" / "open
  diff" actions on the existing `list_meeting_conflicts` IPC.
