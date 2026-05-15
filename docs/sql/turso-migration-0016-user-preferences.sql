-- Add `user_preferences` for cross-device synced UI / recap settings (no API keys).
-- Apply to an existing Turso database that was created from an older baseline:
--   turso db shell YOUR_DB < docs/sql/turso-migration-0016-user-preferences.sql

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_user_preferences_user_updated
    ON user_preferences (user_id, updated_at);
