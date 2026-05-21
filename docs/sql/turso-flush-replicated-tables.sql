-- ============================================================================
-- !!!  DESTRUCTIVE: WIPES REMOTE ROWS FROM REPLICATED TABLES
-- ============================================================================
-- Do NOT run against production data without a Turso backup.
-- Development / test reset only. See docs/guides/04-DATABASE_MIGRATIONS.md
--
-- Wrapper: ./scripts/reset-cloud-db.sh
--
-- After this file, re-apply DDL:
--   ./scripts/reset-cloud-db.sh
-- or:
--   turso db shell YOUR_DB < docs/sql/turso-baseline-schema.sql
--
-- Local SQLite is unchanged — signed-in Lumen repushes pending rows on the next sync tick.

PRAGMA foreign_keys = OFF;

-- Child / leaf tables first
DROP TABLE IF EXISTS summary_timestamp;
DROP TABLE IF EXISTS summary_action_item;
DROP TABLE IF EXISTS summary_section;
DROP TABLE IF EXISTS summary;
DROP TABLE IF EXISTS private_note;
DROP TABLE IF EXISTS summary_custom_template;
DROP TABLE IF EXISTS user_preferences;
DROP TABLE IF EXISTS private_notes_document;
DROP TABLE IF EXISTS transcript_document;
DROP TABLE IF EXISTS recording;
DROP TABLE IF EXISTS voice_profile_identifier;
DROP TABLE IF EXISTS voice_profile;
DROP TABLE IF EXISTS device;
DROP TABLE IF EXISTS meeting;

-- Legacy tables (pre brief 0015 / 0017); safe if already absent
DROP TABLE IF EXISTS summary_document;
DROP TABLE IF EXISTS voice_embedding;
DROP TABLE IF EXISTS speaker_embedding;
DROP TABLE IF EXISTS transcript_segment;
DROP TABLE IF EXISTS speaker;

-- Optional migration bookkeeping (recreated by baseline)
DROP TABLE IF EXISTS _schema_version;

PRAGMA foreign_keys = ON;
