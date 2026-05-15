-- brief 0015 phase 4: add `transcript_document` for cloud transcript sync (document model).
-- Run against Turso / libSQL databases that were created from an older baseline without this table.
-- Idempotent: safe to re-run.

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
