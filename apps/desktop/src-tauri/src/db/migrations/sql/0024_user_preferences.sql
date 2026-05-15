-- Local SQLite migration v23 → v24 (see `docs/guides/04-DATABASE_MIGRATIONS.md`).
-- Applied once per database via `PRAGMA user_version`; must be idempotent-friendly.

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_user_preferences_user_updated
    ON user_preferences(user_id, updated_at);
