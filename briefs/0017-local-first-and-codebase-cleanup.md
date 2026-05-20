# Brief 0017 — Local-first cleanup: Python removal, schema sanity, multi-device sync design

> **Status:** Phase 1 (Python sidecar removal) **implemented**; Phase 2 (duplicate-speaker fix) **implemented**; Phases 3–6 (schema reset, voice_embedding removal, multi-device sync) **deferred — design captured here.**
> **Owner:** Numan Ibn Mazid
> **Tracks:** DESKTOP / DB / SYNC / CLEANUP
> **Branch:** `refactor/local-first-cleanup`

## Problem

The codebase carried two large pieces of legacy that no longer earned
their keep:

1. **Python sidecar.** `apps/sidecar/` shipped a FastAPI service for
   pyannote diarization. The Rust host still spawned it and tracked its
   port via `SidecarState`, but nothing on the frontend or backend
   actually dispatched any IPC work to it — every live transcription,
   diarization, summarization, and recap path now flows through
   Speechmatics / AssemblyAI directly from Rust. The sidecar was strictly
   a build-time burden (Python + uv + PyInstaller) for zero runtime
   value.
2. **Local + cloud database schema drift.** Local SQLite carried 30
   sequential migrations with vestigial tables (`voice_embedding`,
   `speaker_embedding` from the pyannote era), no UNIQUE constraint on
   `speaker(meeting_id, label)` (so the live path produced duplicate
   rows in races), and a sync data model that did not encode the
   information a real multi-device merge would need (vector clock,
   tombstones, device origin, per-row write epoch).

Goal in this work was a single coordinated cleanup that:

- Removes Python from the codebase entirely (dependency lockfiles,
  Dockerfile, scripts, Tauri sidecar config, prompt files relocated
  to Rust crate).
- Establishes a single forward-only migration story.
- Makes local and cloud schemas identical.
- Stops producing duplicate speaker rows.
- Embraces a **local-first** architecture where every user action
  writes to the local DB synchronously, and cloud sync is a strictly
  background, never-blocks-the-UI replication pipeline that handles
  multi-device deletions / edits intelligently.

## What this session delivered

### Phase 1 — Sidecar fully removed (commit `e5489d2`)

- **`apps/sidecar/` deleted** — Python package, FastAPI app, Dockerfile,
  PyInstaller spec, uv lockfile, tests, build scripts.
- **Prompt library relocated** to `apps/desktop/src-tauri/prompts/`
  (21 `.md` files + `recap_builtin_manifest.json`); `recap_prompt.rs`
  and `recap_summary.rs` embed them via `include_str!` at compile time.
- **Sidecar spawn path stripped** from `main.rs`: removed
  `SidecarState`, `get_sidecar_port`, `check_sidecar_health`,
  `launch_sidecar`, `find_bundled_sidecar`, `python_executable`,
  `spawn_and_read_port`, the `bundle.externalBin` entry in
  `tauri.conf.json`, the `Child`/`Command`/`Stdio`/`BufRead` imports,
  and the `Mutex<Option<Child>>` field.
- **Module rename**: `ipc::sidecar_summarize` → `ipc::recap_summary`;
  `sidecar_builtin_template_id` → `recap_builtin_template_id`. Every
  caller updated (`assemblyai_gateway_recap`, `post_meeting`,
  `speechmatics_batch`).
- **Dev tooling cleanup**: `scripts/start.sh`, `scripts/start.ps1`,
  `scripts/verify.sh` no longer reference the sidecar or run Python
  lint/test/install stages. `scripts/decrypt-recording.py` replaced
  with `scripts/decrypt-recording.mjs` (zero-dependency Node port
  using built-in `crypto`). `scripts/turso_migrate.py` /
  `scripts/turso-migrate.sh` removed (will be replaced by an
  in-Rust runner — see Phase 5 below).
- **Workspace files**: `docker-compose.yml`, `package.json`'s
  `sidecar:install` script, the `socket2` sidecar-flavoured comment
  in `Cargo.toml`.
- **`hf_token` Settings field kept** for back-compat deserialisation
  of existing `~/.lumen/config.json` files; documented as legacy and
  no longer read anywhere in the codebase.
- **README rewritten** to drop the sidecar diagram, the
  `pnpm sidecar:install` step, the Python prerequisite row, the
  `LUMEN_SIDECAR_*` environment variables, and the `apps/sidecar/`
  entry in the project-structure block.

Code paths that still reference the *concept* (e.g. brief 0007
"Whisper-RS live") were left untouched — those are historical briefs
documenting decisions, not live code.

**Verification:** `cargo check` clean, `cargo test --bin lumen` 202/202
pass, `tsc --noEmit` clean.

### Phase 2 — Stop producing duplicate speaker rows (this branch)

The live-recording path was the most user-visible source of duplicate
data. Before this change, `insert_speaker_streaming_inner` did a
SELECT-then-INSERT under the global connection mutex (safe within one
caller) but produced races when two `transcript-segment` events for the
same diarised speaker landed in quick succession across IPC handlers,
or when `transcript_document` replay materialised rows that already
existed from an earlier finalize attempt.

This change:

- Adds **migration `0031_speaker_unique_label.sql`** which:
  1. De-duplicates existing `speaker` rows by `(meeting_id, label)`,
     keeping the row with the earliest `created_at`. Every
     `transcript_segment.speaker_id`, `speaker_embedding.speaker_id`,
     and `sync_state` reference to a duplicate is re-pointed at the
     canonical row, then the duplicates are deleted. This mirrors
     migration v11 → v12 but re-runs against any duplicates that landed
     since.
  2. Creates `UNIQUE INDEX idx_speaker_meeting_label_unique ON
     speaker(meeting_id, label)`.
- **Fixes `insert_speaker_streaming_inner`** so that when
  `INSERT OR IGNORE` collapses to a no-op (because the unique index now
  matched an existing row), the function re-reads the canonical row via
  `get_speaker_by_label` and returns *that* — not the unused
  just-generated UUID, which was the silent corruption that would have
  followed otherwise.
- **Regression test**:
  `insert_speaker_streaming_does_not_create_duplicates` calls
  `insert_speaker_streaming` twice in a row with the same label and
  asserts: (a) both calls return the same `id`, and (b) only one row
  exists on disk for that `(meeting_id, label)`.

**Verification:** 203/203 Rust tests pass (202 prior + 1 new).

## What this session explicitly deferred — and the design

The user's full request was much larger than one session can absorb
without producing a broken codebase. Below is the design we'll execute
in follow-up phases.

### Phase 3 — Single forward-only schema (DEFERRED)

**Why deferred:** The current `apps/desktop/src-tauri/src/db/mod.rs` is
~10,000 lines with hundreds of queries that touch specific column
shapes from the v1–v31 cumulative schema. Replacing the migration list
with one `CREATE TABLE` block is the *easy* 100 lines. Rewriting every
call site to match a freshly designed schema — without breaking
existing users' data — is multi-day surgical work.

**Plan when we execute:**

1. Define a new `SCHEMA_V100` constant containing the final
   consolidated `CREATE TABLE` for every domain entity, with all the
   columns existing code reads/writes (i.e. *byte-compatible* with the
   v31 cumulative state, just collapsed). No more `MIGRATIONS` array.
2. Replace `DbHandle::open()`'s migration loop with:
   ```rust
   const LUMEN_SCHEMA_VERSION: i64 = 100;
   // On launch:
   //   if file exists AND user_version != 0 AND != LUMEN_SCHEMA_VERSION
   //   → copy file to {path}.legacy-{unix_ts}.sqlite.bak
   //   → delete original (+ -wal / -shm sidecars)
   //   open fresh, apply SCHEMA_V100, set user_version = 100
   ```
   First launch on the new build backs up the legacy DB into the user's
   `~/.lumen/` directory (we never silently destroy data) and the user
   starts from a clean schema. Future schema changes go in numbered SQL
   files under `db/migrations/sql/` and bump the constant.
3. Delete all `0024_*` through `0031_*` `.sql` files. Future
   migrations restart numbering at `0001_` against the new
   `LUMEN_SCHEMA_VERSION = 100` baseline.
4. Delete the `ensure_*_column` heal functions — fresh DBs never need
   them, and legacy DBs are wiped (with backup), so they're
   load-bearing for zero call paths.

### Phase 4 — Remove `voice_embedding` and `speaker_embedding` (DEFERRED)

**Why deferred:** 133 Rust call sites reference these two tables today
— index definitions, Turso push/pull handlers, cosine-similarity match
queries, voice library wipe, sync_state backfill, the materialised-view
recomputer, and ~6 IPC commands.

**Plan when we execute:**

1. Drop both tables from `SCHEMA_V100` in Phase 3.
2. Delete the Rust functions that touch them (`insert_voice_embedding`,
   `insert_speaker_embedding`, the cosine match query, the Turso codec
   `read_voice_embedding_row` / `apply_voice_embedding_row_upsert`,
   etc.).
3. Strip the entries from `SyncPushTable` / `SyncPullTable` enums.
4. Migrate any test that asserts on cosine matches to use the new
   Speechmatics label-echo flow instead (which already works without
   embeddings — see `live_rename_then_replay_links_profile_and_enrolls`
   etc.).
5. Update voice-library matching UX so the cosine sensitivity slider in
   Settings stops being shown; speaker matching now relies entirely on
   the Speechmatics `voice_profile_identifier` enrollment table.

### Phase 5 — Local ⇄ Cloud schema parity (DEFERRED)

**Why deferred:** The Turso (cloud) schema lives separately from the
local SQLite schema; today it's bootstrapped by `scripts/turso_migrate.py`
(which we deleted in Phase 1 because it was Python). We need to replace
it with an in-process Rust runner before we can confidently align the
two schemas.

**Plan when we execute:**

1. Add a `turso_bootstrap` Rust module under
   `apps/desktop/src-tauri/src/sync/` that runs `CREATE TABLE IF NOT
   EXISTS` for every Phase 3 table against the configured Turso URL on
   first sync start. Idempotent — re-runs are no-ops.
2. Add a startup check: on sign-in (or `LUMEN_CLOUD_SYNC_AUTH_TOKEN`
   set headless), call `turso_bootstrap::ensure_schema()`. Failures are
   non-fatal — they just keep the sync queue paused with a clear
   `last_error`.
3. Add a `pnpm cloud:bootstrap` CLI alias that exposes the same code
   path standalone for ops use (replaces the `turso-migrate.sh`).

### Phase 6 — Multi-device sync conflict resolution (DEFERRED — most important design call)

**Why deferred:** This isn't a code task, it's an architecture call
with many right answers. Doing it right requires picking a strategy,
documenting it, and only then implementing.

**Constraints the user stated:**

- Local-first: every user action writes locally and returns
  immediately. Cloud sync is a strictly background pipeline that never
  blocks the UI.
- Multi-device: edits / deletes on Device A must reach Device B (and
  vice-versa) when both come online.
- Two devices may have divergent local state at the same time — that
  must converge to one consistent state without losing user intent.

**Proposed design (last-write-wins + tombstones + device origin):**

Every replicated row carries:

- `user_id` (sync partition; already present)
- `updated_at` — wall-clock ms since epoch, set on every write
- `deleted_at` — NULL = live, non-NULL ms = tombstone (already
  present)
- `origin_device_id` — the install-device that last wrote this row
- `row_version` — monotonic integer the server arbitrates so two
  devices writing at the same wall-clock instant deterministically
  resolve (already present on `transcript_document` etc.; add to all
  replicated tables in Phase 3).

**Pull merge rule** (per row):

1. If local has no row with this id → insert remote verbatim.
2. If `remote.row_version > local.row_version` → remote wins; replace
   local. Tombstones (non-NULL `deleted_at`) are stored, not physically
   removed — they suppress the row from queries and let a re-creation
   on another device be detected as a separate event.
3. If `local.row_version > remote.row_version` → keep local; mark
   `sync_state.state = 'pending_push'`.
4. If equal versions, different content → **conflict**. Write a
   `sync_conflict` row (table already exists from v26 → v27); UI
   surfaces it for manual resolution. We never silently lose either
   side. The "rename Alice on Device A" vs "delete Alice on Device B"
   case lands here.

**Deletion sync:**

- Hard `DELETE FROM …` is never allowed on replicated tables. Soft
  delete sets `deleted_at = now_ms()`, bumps `row_version`. Pull merge
  treats tombstone like any other write — a tombstone with a higher
  version overwrites a live row on the other device.
- The `locally_purged_meeting` table (which already exists for the
  "user permanently removed from this device" case) becomes the
  *only* path that hard-deletes, and that table itself is **never**
  pushed to the cloud — it's a per-device opt-out.

**Push pipeline:**

- The local `sync_state` queue (`(table_name, row_id, state,
  pending_at)`) already exists. We keep it. It's the in-flight
  durable record that a row needs to go to Turso.
- A single background tokio task drains the queue with a small batch
  size and a per-row attempt counter; failures get exponential backoff
  and write a `last_error` so the UI can surface them.
- The push tick never holds the global SQLite mutex for longer than a
  single row's serialisation. UI IPC handlers always see a fast lock.

**Concurrent live recording:**

- Live transcription writes `transcript_segment` / `speaker` rows
  locally synchronously on every Speechmatics event. The push enqueue
  fires asynchronously after the local commit completes — it never
  blocks the live path.
- The Pulse / overlay / main windows all read from the live in-memory
  buffer (`LiveTranscriptBuffer`) until the meeting finalizes; cloud
  state never enters the live read path.

**What's already in place** (so the gap is implementation, not design):

- `user_id`, `updated_at`, `deleted_at`, `origin_device_id`, and the
  `sync_state` / `sync_conflict` / `sync_pull_cursor` tables all exist.
- The push and pull background workers exist (`sync/push_tick.rs`,
  `sync/pull_tick.rs`).
- The IPC commands are non-blocking already (they hit the local DB
  only).

**What needs to be built**:

- `row_version` on every replicated table (some have it, some don't —
  audit + extend).
- The conflict-resolution comparator (currently last-write-wins by
  `updated_at` only; needs the version + content-equality check).
- The conflict UI (the table exists; `list_meeting_conflicts` and
  `resolve_meeting_conflict` IPCs exist; the React surface to pick
  "keep mine" / "keep theirs" / "manual merge" is a bigger UX task).
- Regression tests that prove the merge rule under two-device
  simulated load.

## Files touched in this session

```
deleted   apps/sidecar/                              (entire tree)
deleted   docker-compose.yml
deleted   scripts/decrypt-recording.py
deleted   scripts/turso_migrate.py
deleted   scripts/turso-migrate.sh
moved     apps/sidecar/lumen_ai/prompt_library/     → apps/desktop/src-tauri/prompts/
moved     ipc::sidecar_summarize                    → ipc::recap_summary
new       apps/desktop/src-tauri/src/db/migrations/sql/0031_speaker_unique_label.sql
new       scripts/decrypt-recording.mjs
new       briefs/0017-local-first-and-codebase-cleanup.md
edited    apps/desktop/src-tauri/src/main.rs        (removed ~280 lines of sidecar bootstrap)
edited    apps/desktop/src-tauri/src/db/mod.rs       (added M31 migration + insert race fix)
edited    apps/desktop/src-tauri/src/ipc/mod.rs
edited    apps/desktop/src-tauri/src/ipc/recap_prompt.rs
edited    apps/desktop/src-tauri/src/ipc/settings.rs
edited    apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs
edited    apps/desktop/src-tauri/src/post_meeting.rs
edited    apps/desktop/src-tauri/src/speechmatics_batch.rs
edited    apps/desktop/src-tauri/tauri.conf.json
edited    apps/desktop/src-tauri/Cargo.toml
edited    apps/desktop/src/hooks/useSettings.tsx
edited    apps/desktop/src/components/ThemeProvider.test.tsx
edited    apps/desktop/src/lib/summaryBuiltinTemplates.ts
edited    scripts/start.sh
edited    scripts/start.ps1
edited    scripts/verify.sh
edited    package.json
edited    README.md
```

## Validation

- `cargo test --bin lumen` — 203/203 Rust tests pass (202 pre-existing
  + 1 new `insert_speaker_streaming_does_not_create_duplicates`).
- `cargo check` clean.
- `tsc --noEmit` clean.
- Tauri config / Rust crate / Node scripts no longer reference the
  Python sidecar.
- README, scripts, and the dev convenience commands are sidecar-free.

## Follow-up issues to file

When picking up Phases 3–6:

- [ ] Phase 3 — schema reset + backup-on-launch.
- [ ] Phase 4 — strip `voice_embedding` / `speaker_embedding` from
      Rust call sites and the sync codec.
- [ ] Phase 5 — port Turso bootstrap to Rust (`turso_bootstrap.rs`).
- [ ] Phase 6 — write conflict comparator + UI; add multi-device
      regression tests.
