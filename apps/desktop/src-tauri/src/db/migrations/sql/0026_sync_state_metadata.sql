-- v25 → v26: sync queue metadata for FIFO ordering and structured failure UI.
ALTER TABLE sync_state ADD COLUMN pending_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_state ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_state ADD COLUMN first_failed_at INTEGER;
ALTER TABLE sync_state ADD COLUMN display_title TEXT;
CREATE INDEX IF NOT EXISTS idx_sync_state_pending_at
    ON sync_state(state, pending_at);
UPDATE sync_state
   SET pending_at = (strftime('%s','now') * 1000)
 WHERE pending_at = 0 AND state = 'pending_push';
