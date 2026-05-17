-- v26 → v27: device-local OCC conflict records (brief 0015 §4.3).
CREATE TABLE IF NOT EXISTS sync_conflict (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    meeting_id      TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
    table_name      TEXT NOT NULL,
    local_version   INTEGER NOT NULL,
    remote_version  INTEGER NOT NULL,
    local_blob      BLOB NOT NULL,
    remote_blob     BLOB NOT NULL,
    observed_at     INTEGER NOT NULL,
    resolved_at     INTEGER,
    resolution      TEXT
);
CREATE INDEX IF NOT EXISTS idx_sync_conflict_meeting
    ON sync_conflict(meeting_id, resolved_at);
