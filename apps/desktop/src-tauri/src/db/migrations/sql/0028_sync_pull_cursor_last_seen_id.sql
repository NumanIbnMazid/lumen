-- v27 → v28: composite pull cursor tie-breaker (audit F2).
ALTER TABLE sync_pull_cursor ADD COLUMN last_seen_id TEXT NOT NULL DEFAULT '';
