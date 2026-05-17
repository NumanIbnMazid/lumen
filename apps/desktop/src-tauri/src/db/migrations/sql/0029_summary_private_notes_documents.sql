-- v28 → v29: document-model Phase 4 tables (brief 0015; gated by LUMEN_DOC_MODEL_PHASE4_ENABLED).
CREATE TABLE IF NOT EXISTS summary_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id) ON DELETE CASCADE,
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    section_count INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_summary_document_user_updated
    ON summary_document(user_id, updated_at);

CREATE TABLE IF NOT EXISTS private_notes_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id) ON DELETE CASCADE,
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    note_count    INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_private_notes_document_user_updated
    ON private_notes_document(user_id, updated_at);
