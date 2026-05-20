-- Local SQLite migration v30 → v31 (see `docs/guides/04-DATABASE_MIGRATIONS.md`).
-- Applied once per database via `PRAGMA user_version`; must be idempotent-friendly.
--
-- Purpose: prevent duplicate (`meeting_id`, `label`) rows in the `speaker`
-- table. Today the live-recording path does a SELECT-then-INSERT under
-- the global connection mutex, which is safe within a single process but
-- has always allowed duplicates when:
--   - two `transcript-segment` events for the same diarised speaker land
--     in quick succession across different IPC handlers,
--   - a transcript_document replay materialises rows on stop that already
--     exist from an earlier finalize attempt,
--   - cloud pull merges remote speaker rows that the local install also
--     just produced.
--
-- This migration:
--   1. Merges any existing duplicates by (`meeting_id`, `label`), keeping
--      the row with the earliest `created_at` and re-pointing every
--      transcript_segment / speaker_embedding / sync_state reference to it.
--   2. Adds `UNIQUE INDEX idx_speaker_meeting_label_unique` so future
--      `INSERT OR IGNORE` paths can collapse silently to the existing row.
--
-- The dedupe block mirrors the v11 → v12 migration but re-runs against
-- any duplicates that landed after that migration.

CREATE TEMP TABLE IF NOT EXISTS _speaker_dedupe_v31 (
    dup_id       TEXT PRIMARY KEY,
    canonical_id TEXT NOT NULL
);
DELETE FROM _speaker_dedupe_v31;

INSERT INTO _speaker_dedupe_v31(dup_id, canonical_id)
SELECT s.id AS dup_id, c.id AS canonical_id
FROM speaker s
JOIN (
    SELECT meeting_id, label, MIN(created_at) AS min_created_at
    FROM speaker
    GROUP BY meeting_id, label
    HAVING COUNT(*) > 1
) g
    ON g.meeting_id = s.meeting_id AND g.label = s.label
JOIN speaker c
    ON c.meeting_id = g.meeting_id
   AND c.label = g.label
   AND c.created_at = g.min_created_at
WHERE s.id <> c.id;

UPDATE transcript_segment
   SET speaker_id = (
       SELECT canonical_id FROM _speaker_dedupe_v31 m WHERE m.dup_id = transcript_segment.speaker_id
   )
 WHERE speaker_id IN (SELECT dup_id FROM _speaker_dedupe_v31);

INSERT OR IGNORE INTO speaker_embedding(speaker_id, embedding, created_at)
SELECT m.canonical_id, se.embedding, se.created_at
  FROM speaker_embedding se
  JOIN _speaker_dedupe_v31 m ON m.dup_id = se.speaker_id;
DELETE FROM speaker_embedding
 WHERE speaker_id IN (SELECT dup_id FROM _speaker_dedupe_v31);

DELETE FROM sync_state
 WHERE table_name = 'speaker'
   AND row_id IN (SELECT dup_id FROM _speaker_dedupe_v31);

DELETE FROM speaker
 WHERE id IN (SELECT dup_id FROM _speaker_dedupe_v31);

DROP TABLE IF EXISTS _speaker_dedupe_v31;

CREATE UNIQUE INDEX IF NOT EXISTS idx_speaker_meeting_label_unique
    ON speaker(meeting_id, label);
