-- Lumen Turso / libSQL baseline schema
-- Keep in sync with apps/desktop/src-tauri/src/sync/turso_bootstrap.rs (TURSO_SCHEMA).
-- Policy: docs/guides/04-DATABASE_MIGRATIONS.md
--
-- Apply to an empty remote DB, or after turso-flush-replicated-tables.sql:
--   ./scripts/reset-cloud-db.sh
--
-- Omitted on purpose (local-only on device):
--   app_meta, meeting_search (FTS5), sync_state, sync_pull_cursor, sync_conflict,
--   locally_purged_meeting, speaker, speaker_embedding, transcript_segment
-- Speaker `aliases` (brief 0024) lives in the local `speaker` table and inside
-- transcript_document JSON (doc_schema v2); it is not a replicated Turso column.

CREATE TABLE IF NOT EXISTS _schema_version (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL,
    filename TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS meeting (
    id                      TEXT PRIMARY KEY,
    title                   TEXT,
    status                  TEXT NOT NULL DEFAULT 'recording',
    created_at              INTEGER NOT NULL,
    started_at              INTEGER,
    ended_at                INTEGER,
    duration_ms             INTEGER,
    title_regen_after_stop  INTEGER NOT NULL DEFAULT 0,
    deleted_at              INTEGER,
    user_id                 TEXT,
    updated_at              INTEGER,
    origin_device_id        TEXT,
    row_version             INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS recording (
    id                  TEXT PRIMARY KEY,
    meeting_id          TEXT NOT NULL,
    status              TEXT NOT NULL DEFAULT 'recording',
    encrypted_path      TEXT,
    duration_ms         INTEGER,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    origin_device_id    TEXT,
    deleted_at          INTEGER,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS transcript_document (
    meeting_id          TEXT PRIMARY KEY,
    content             BLOB NOT NULL,
    content_size        INTEGER NOT NULL,
    segment_count       INTEGER NOT NULL,
    doc_schema          INTEGER NOT NULL DEFAULT 1,
    row_version         INTEGER NOT NULL DEFAULT 1,
    user_id             TEXT,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    created_at          INTEGER NOT NULL,
    model               TEXT
);

CREATE TABLE IF NOT EXISTS private_notes_document (
    meeting_id          TEXT PRIMARY KEY,
    content             BLOB NOT NULL,
    content_size        INTEGER NOT NULL,
    note_count          INTEGER NOT NULL,
    doc_schema          INTEGER NOT NULL DEFAULT 1,
    row_version         INTEGER NOT NULL DEFAULT 1,
    user_id             TEXT,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    created_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS summary (
    id                  TEXT PRIMARY KEY,
    meeting_id          TEXT NOT NULL,
    title               TEXT NOT NULL,
    template            TEXT NOT NULL,
    output_language     TEXT,
    detail_level        TEXT,
    provider            TEXT NOT NULL,
    model               TEXT,
    fallback_notice     TEXT,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_section (
    id                  TEXT PRIMARY KEY,
    summary_id          TEXT NOT NULL,
    position            INTEGER NOT NULL,
    title               TEXT NOT NULL,
    content             TEXT NOT NULL,
    speakers_json       TEXT,
    anchor_time_s       REAL,
    end_time_s          REAL,
    transcript_context  TEXT,
    original_content    TEXT,
    manually_edited_at  INTEGER,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_action_item (
    id                  TEXT PRIMARY KEY,
    summary_id          TEXT NOT NULL,
    position            INTEGER NOT NULL,
    text                TEXT NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_timestamp (
    id                  TEXT PRIMARY KEY,
    summary_id          TEXT NOT NULL,
    label               TEXT NOT NULL,
    time_s              REAL NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS private_note (
    id                      TEXT PRIMARY KEY,
    meeting_id              TEXT NOT NULL,
    timestamp_ms            INTEGER NOT NULL,
    transcript_segment_id   TEXT,
    text                    TEXT NOT NULL,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL,
    user_id                 TEXT,
    deleted_at              INTEGER,
    origin_device_id        TEXT,
    row_version             INTEGER NOT NULL DEFAULT 1
);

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

CREATE TABLE IF NOT EXISTS voice_profile (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS voice_profile_identifier (
    id                  TEXT PRIMARY KEY,
    voice_profile_id    TEXT NOT NULL,
    vendor              TEXT NOT NULL,
    identifier          TEXT NOT NULL,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS device (
    id              TEXT PRIMARY KEY,
    user_id         TEXT NOT NULL DEFAULT '',
    label           TEXT NOT NULL,
    platform        TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    last_seen_at    INTEGER NOT NULL,
    removed_at      INTEGER
);

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id         TEXT PRIMARY KEY,
    payload_json    TEXT NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,
    row_version     INTEGER NOT NULL DEFAULT 1
);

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

CREATE INDEX IF NOT EXISTS idx_recording_meeting          ON recording(meeting_id);
CREATE INDEX IF NOT EXISTS idx_summary_meeting_created    ON summary(meeting_id, created_at);
CREATE INDEX IF NOT EXISTS idx_summary_section_summary    ON summary_section(summary_id, position);
CREATE INDEX IF NOT EXISTS idx_summary_action_item_summary ON summary_action_item(summary_id, position);
CREATE INDEX IF NOT EXISTS idx_summary_timestamp_summary  ON summary_timestamp(summary_id, time_s);
CREATE INDEX IF NOT EXISTS idx_private_note_meeting       ON private_note(meeting_id, timestamp_ms);
CREATE INDEX IF NOT EXISTS idx_session_chat_meeting
    ON session_chat_message(meeting_id, created_at);
CREATE INDEX IF NOT EXISTS idx_session_chat_user_updated
    ON session_chat_message(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_meeting_user_updated       ON meeting(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_recording_user_updated     ON recording(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_transcript_document_user_updated
    ON transcript_document(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_private_notes_document_user_updated
    ON private_notes_document(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_user_preferences_user_updated
    ON user_preferences(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_summary_custom_template_user
    ON summary_custom_template(user_id, deleted_at);
CREATE INDEX IF NOT EXISTS idx_voice_profile_identifier_profile
    ON voice_profile_identifier(voice_profile_id);
