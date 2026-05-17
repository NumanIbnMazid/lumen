-- Lumen Turso / libSQL baseline (brief 0014, document model after brief 0015 phase 5)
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
--   app_meta, meeting_search (FTS5), sync_state, sync_cursor,
--   speaker, speaker_embedding, transcript_segment
--     ^ derived from `transcript_document` on the device; never written to the cloud.
--       Brief 0015 phase 4 replaced per-row transcript sync with the document blob.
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

-- `transcript_segment`, `speaker`, and `speaker_embedding` were removed in brief 0015 phase 5
-- (see docs/sql/turso-cleanup-0015.sql). Cloud transcript sync now goes through
-- `transcript_document` only; the device rebuilds the relational tables locally.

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

-- `UNIQUE (voice_profile_id, vendor, identifier)` (NOT `UNIQUE (vendor, identifier)`):
-- per-profile uniqueness so two distinct profiles — typically belonging to
-- different users on cross-device sync — can each independently claim the same
-- Speechmatics opaque speaker_identifier. The previous global constraint
-- silently no-oped `INSERT OR IGNORE` whenever user A had already enrolled the
-- same voice, leaving user B's profile permanently un-enrolled. Local v31
-- migration applies the same change to existing Turso instances; see
-- apps/desktop/src-tauri/src/db/migrations/sql/0031_voice_profile_identifier_per_profile_unique.sql.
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
    UNIQUE (voice_profile_id, vendor, identifier)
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
    -- Stable id from the local transcript document; no FK because `transcript_segment` is local-only.
    transcript_segment_id TEXT,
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
CREATE INDEX IF NOT EXISTS idx_device_user_last ON device (user_id, last_seen_at);
CREATE INDEX IF NOT EXISTS idx_device_active_last_seen ON device (last_seen_at) WHERE removed_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_user_preferences_user_updated
    ON user_preferences (user_id, updated_at);
