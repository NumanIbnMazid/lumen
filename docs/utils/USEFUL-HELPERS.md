# Useful Helpers

## Database

### Reset local SQLite (fresh library on this device)

Quit Lumen first.

./scripts/reset-local-db.sh              # backup + delete ~/.lumen/lumen.db
./scripts/reset-local-db.sh --full       # entire ~/.lumen (recordings too)

### Reset Turso cloud (flush + rebuild schema)

Uses `LUMEN_CLOUD_SYNC_URL` + `LUMEN_CLOUD_SYNC_AUTH_TOKEN` from `.env` (HTTP pipeline — no `turso auth login`):

./scripts/reset-cloud-db.sh --yes

Optional `LUMEN_TURSO_DB` only for `turso db shell` fallback when platform login is available.

### Regenerate remote schema manually (same DB name / URL)

cd /Users/numanibnmazid/Workspace/Personal/Projects/lumen

# Replace with your database name from `turso db list`
export LUMEN_TURSO_DB=lumenai

turso db shell "$LUMEN_TURSO_DB" < docs/sql/turso-flush-replicated-tables.sql
turso db shell "$LUMEN_TURSO_DB" < docs/sql/turso-baseline-schema.sql

### Nuclear option (new empty DB, new URL)

turso db destroy lumen-sync-dev   # name must exist; omit if first create
turso db create lumen-sync-dev
turso db show lumen-sync-dev --url   # put this in LUMEN_CLOUD_SYNC_URL
turso db tokens create lumen-sync-dev --expiration 90d   # optional: new LUMEN_CLOUD_SYNC_AUTH_TOKEN

turso db shell lumen-sync-dev < docs/sql/turso-baseline-schema.sql

## Others

### Windows ARM Dependencies

- Visual Studio Build Tools
- MSBuild Support for LLVM (clang-cl) toolset
- C++ Clang Compiler for Windows (20.1.8)
- MSVC Build Tools for ARM/ARM64EC (Latest)

### Github Workflow

- Run Github Workflow: gh workflow run release.yml --ref v0.1.0
