-- Lumen Turso / libSQL baseline (brief 0014)
-- Migration policy and Turso pairing: docs/guides/04-DATABASE_MIGRATIONS.md
--
-- Matches the desktop SQLite schema through migration v18 (user_version 18),
-- plus `transcript_document` (brief 0015 phase 4) and optional `row_version` on replicated tables for future conflict
-- handling (defaults to 1; current meeting upserts omit it).
--
-- **Full flush + regenerate** (same DB name / URL; wipes remote rows only):
--   turso db shell YOUR_DB < docs/sql/turso-flush-replicated-tables.sql
--   turso db shell YOUR_DB < docs/sql/turso-baseline-schema.sql
--
-- Local SQLite is unchanged; after sign-in, the next sync **pushes** pending local
-- rows back to Turso. See comments in `turso-flush-replicated-tables.sql`.
--
-- Apply once to an empty Turso database (replace YOUR_DB):
--   turso db shell YOUR_DB < docs/sql/turso-baseline-schema.sql
--
-- If `turso` is not installed:
--   curl -sSfL https://get.tur.so/install.sh | bash
--   source ~/.zshrc   # or open a new terminal (~/.turso/ on PATH)
-- Or use the Turso web dashboard SQL editor: paste this entire file and execute.
--
-- Omitted on purpose (local-only or rebuilt client-side):
--   app_meta, meeting_search (FTS5), sync_state, sync_cursor
--
-- Turso hosted libSQL does not allow `PRAGMA journal_mode` / similar on remote
-- connections; omit PRAGMAs here. The desktop app still sets them locally.

-- Tracks which `turso-migration-NNNN-*.sql` files have been applied to this
-- remote. Populated by `scripts/turso_migrate.py` after each successful apply;
-- inspect with `python3 scripts/turso_migrate.py --check`.
CREATE TABLE IF NOT EXISTS _schema_version (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL,
    filename TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS meeting (
    id TEXT PRIMARY KEY,
    title TEXT,
    status TEXT NOT NULL DEFAULT 'recording',
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    ended_at INTEGER,
    duration_ms INTEGER,
    title_regen_after_stop INTEGER NOT NULL DEFAULT 0,
    deleted_at INTEGER,
    user_id TEXT,
    updated_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS recording (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting (id),
    status TEXT NOT NULL DEFAULT 'recording',
    encrypted_path TEXT,
    duration_ms INTEGER,
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    origin_device_id TEXT,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS transcript_document (
    meeting_id TEXT PRIMARY KEY REFERENCES meeting (id) ON DELETE CASCADE,
    content BLOB NOT NULL,
    content_size INTEGER NOT NULL,
    segment_count INTEGER NOT NULL,
    doc_schema INTEGER NOT NULL DEFAULT 1,
    row_version INTEGER NOT NULL DEFAULT 1,
    user_id TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_transcript_document_user_updated
    ON transcript_document (user_id, updated_at);

CREATE TABLE IF NOT EXISTS transcript_segment (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting (id),
    start_ms INTEGER NOT NULL,
    end_ms INTEGER NOT NULL,
    text TEXT NOT NULL,
    language TEXT,
    confidence REAL,
    speaker_id TEXT,
    speaker_updated_at INTEGER,
    speaker_update_reason TEXT,
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS speaker (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting (id),
    label TEXT NOT NULL,
    name TEXT,
    voice_profile_id TEXT,
    match_source TEXT NOT NULL DEFAULT 'unknown',
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS speaker_embedding (
    speaker_id TEXT PRIMARY KEY REFERENCES speaker (id),
    embedding BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS voice_profile (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS voice_embedding (
    id TEXT PRIMARY KEY,
    voice_profile_id TEXT NOT NULL REFERENCES voice_profile (id),
    embedding BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS voice_profile_identifier (
    id TEXT PRIMARY KEY,
    voice_profile_id TEXT NOT NULL REFERENCES voice_profile (id),
    vendor TEXT NOT NULL,
    identifier TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1,
    UNIQUE (vendor, identifier)
);

CREATE TABLE IF NOT EXISTS summary (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting (id),
    title TEXT NOT NULL,
    template TEXT NOT NULL,
    output_language TEXT,
    detail_level TEXT,
    provider TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    fallback_notice TEXT,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_section (
    id TEXT PRIMARY KEY,
    summary_id TEXT NOT NULL REFERENCES summary (id),
    position INTEGER NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    speakers_json TEXT,
    anchor_time_s REAL,
    transcript_context TEXT,
    end_time_s REAL,
    original_content TEXT,
    manually_edited_at INTEGER,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_action_item (
    id TEXT PRIMARY KEY,
    summary_id TEXT NOT NULL REFERENCES summary (id),
    position INTEGER NOT NULL,
    text TEXT NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_timestamp (
    id TEXT PRIMARY KEY,
    summary_id TEXT NOT NULL REFERENCES summary (id),
    label TEXT NOT NULL,
    time_s REAL NOT NULL,
    user_id TEXT,
    updated_at INTEGER,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS private_note (
    id TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting (id) ON DELETE CASCADE,
    timestamp_ms INTEGER NOT NULL,
    transcript_segment_id TEXT REFERENCES transcript_segment (id),
    text TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    user_id TEXT,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS device (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL DEFAULT '',
    label TEXT NOT NULL,
    platform TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    removed_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_ts_meeting_start ON transcript_segment (meeting_id, start_ms);
CREATE INDEX IF NOT EXISTS idx_ts_meeting_created ON transcript_segment (meeting_id, created_at);
CREATE INDEX IF NOT EXISTS idx_ts_meeting_speaker_updated
    ON transcript_segment (meeting_id, speaker_updated_at);
CREATE INDEX IF NOT EXISTS idx_ts_speaker ON transcript_segment (speaker_id);
CREATE INDEX IF NOT EXISTS idx_speaker_meeting ON speaker (meeting_id);
CREATE INDEX IF NOT EXISTS idx_speaker_voice_profile ON speaker (voice_profile_id);
CREATE INDEX IF NOT EXISTS idx_recording_meeting ON recording (meeting_id);
CREATE INDEX IF NOT EXISTS idx_summary_meeting_created ON summary (meeting_id, created_at);
CREATE INDEX IF NOT EXISTS idx_summary_section_summary ON summary_section (summary_id, position);
CREATE INDEX IF NOT EXISTS idx_summary_action_item_summary ON summary_action_item (summary_id, position);
CREATE INDEX IF NOT EXISTS idx_summary_timestamp_summary ON summary_timestamp (summary_id, time_s);
CREATE INDEX IF NOT EXISTS idx_private_note_segment ON private_note (transcript_segment_id);
CREATE INDEX IF NOT EXISTS idx_private_note_meeting ON private_note (meeting_id, timestamp_ms);
CREATE INDEX IF NOT EXISTS idx_voice_embedding_profile ON voice_embedding (voice_profile_id);
CREATE INDEX IF NOT EXISTS idx_voice_profile_identifier_profile
    ON voice_profile_identifier (voice_profile_id);
CREATE INDEX IF NOT EXISTS idx_meeting_created ON meeting (created_at);
CREATE INDEX IF NOT EXISTS idx_meeting_deleted_at ON meeting (deleted_at);
CREATE INDEX IF NOT EXISTS idx_meeting_user_updated ON meeting (user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_recording_user_updated ON recording (user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_ts_user_updated ON transcript_segment (user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_device_user_last ON device (user_id, last_seen_at);
CREATE INDEX IF NOT EXISTS idx_device_active_last_seen ON device (last_seen_at) WHERE removed_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_user_preferences_user_updated
    ON user_preferences (user_id, updated_at);
