# Desktop SQLite migrations

> Lumen v100+ uses a **single forward-only schema**. There are no
> incremental migration files anymore.

## How schema changes work now

The cumulative schema lives in `apps/desktop/src-tauri/src/db/mod.rs`
as the `SCHEMA` constant and is tagged by `LUMEN_SCHEMA_VERSION`. On
launch:

1. `DbHandle::open()` reads `PRAGMA user_version` from the on-disk DB.
2. If it doesn't match `LUMEN_SCHEMA_VERSION`, the file is copied to
   `<path>.legacy-<unix-ts>.sqlite.bak` and removed (along with its
   `-wal` / `-shm` / `-journal` sidecars).
3. A new connection is opened, `SCHEMA` runs, and `user_version` is
   stamped.

## When you change the schema

1. Edit `SCHEMA` in `db/mod.rs` to the new desired final state.
2. Bump `LUMEN_SCHEMA_VERSION` (every release that changes shape gets
   a new integer).
3. **Do not** add an `ALTER TABLE` migration file. Existing users
   have their DB backed up and recreated on first launch.

The forward-only rule is intentional: we never carry the cumulative
maintenance burden of an `ALTER` chain, and we never silently destroy
user data (the `.bak` copy is always there for inspection / recovery).

For the cloud-side (Turso) schema, see
`apps/desktop/src-tauri/src/sync/turso_bootstrap.rs` and
`docs/sql/turso-baseline-schema.sql` (keep both in lock-step).

**Local-only columns (not replicated to Turso):** `speaker.aliases`
(brief 0024) and the entire `speaker` / `transcript_segment` materialised
views. Speaker aliases sync inside `transcript_document` JSON
(`doc_schema` v2), not as a remote table column.
