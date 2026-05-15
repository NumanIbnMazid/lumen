# Useful Helpers

## Database

### Regenerate remote schema (same DB name / URL)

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