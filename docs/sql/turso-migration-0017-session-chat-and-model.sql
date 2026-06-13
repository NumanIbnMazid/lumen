-- Session chat sync + model columns on summary / transcript_document.
-- Apply to an existing Turso database created from baseline ≤ 0016:
--   python3 scripts/lib/turso-pipeline-exec.py --file docs/sql/turso-migration-0017-session-chat-and-model.sql
--
-- Idempotent: CREATE TABLE / CREATE INDEX use IF NOT EXISTS.
-- ALTER TABLE may return "duplicate column name" when the desktop app has
-- already run turso_bootstrap REMOTE_COLUMN_MIGRATIONS — that is expected.
--
-- Note: speaker.aliases (brief 0024) is local-only — the cloud stores speaker
-- aliases inside transcript_document JSON (doc_schema v2), not as a table column.

CREATE TABLE IF NOT EXISTS session_chat_message (
    id               TEXT PRIMARY KEY,
    meeting_id       TEXT NOT NULL,
    role             TEXT NOT NULL,
    content          TEXT NOT NULL,
    model            TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL DEFAULT 0,
    user_id          TEXT,
    deleted_at       INTEGER,
    origin_device_id TEXT,
    row_version      INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_session_chat_meeting
    ON session_chat_message(meeting_id, created_at);

CREATE INDEX IF NOT EXISTS idx_session_chat_user_updated
    ON session_chat_message(user_id, updated_at);

ALTER TABLE summary ADD COLUMN model TEXT;

ALTER TABLE transcript_document ADD COLUMN model TEXT;

INSERT OR IGNORE INTO _schema_version (version, applied_at, filename)
VALUES (
    17,
    CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER),
    'turso-migration-0017-session-chat-and-model.sql'
);
