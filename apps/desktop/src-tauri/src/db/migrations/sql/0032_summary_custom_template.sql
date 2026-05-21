-- Recap custom templates (local + Turso). Active template id lives in app_meta
-- (`summary_template_prefs:<user_id>`); synced settings JSON no longer carries templates.

CREATE TABLE IF NOT EXISTS summary_custom_template (
    id                  TEXT PRIMARY KEY,
    user_id             TEXT NOT NULL,
    name                TEXT NOT NULL DEFAULT '',
    icon                TEXT NOT NULL DEFAULT 'document-text',
    created_by          TEXT NOT NULL DEFAULT 'you',
    session_context     TEXT NOT NULL DEFAULT '',
    instructions        TEXT NOT NULL DEFAULT '',
    sections_json       TEXT NOT NULL DEFAULT '[]',
    position            INTEGER NOT NULL DEFAULT 0,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_summary_custom_template_user
    ON summary_custom_template(user_id, deleted_at);

DROP TABLE IF EXISTS voice_embedding;
DROP TABLE IF EXISTS speaker_embedding;
