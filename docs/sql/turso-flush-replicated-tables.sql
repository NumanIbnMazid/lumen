-- ============================================================================
-- !!!  DESTRUCTIVE: WIPES REMOTE ROWS FROM REPLICATED TABLES
-- ============================================================================
-- Do NOT run against production data without a Turso backup.
-- This is for development resets, test environment cleanup,
-- or recovery from severe drift only.
-- See: docs/guides/04-DATABASE_MIGRATIONS.md for safer procedures.
-- ============================================================================
--
-- Lumen Turso / libSQL — drop all cloud-replicated tables (brief 0014 / 0015)
--
-- Use when you want an **empty** remote library while keeping the same Turso database
-- name and URL (so you do not have to rotate `LUMEN_CLOUD_SYNC_URL` in `.env`).
--
-- After this file, re-apply the full DDL (indexes + tables) in one shot:
--   turso db shell YOUR_DB < docs/sql/turso-baseline-schema.sql
--
-- **Local data:** The desktop app does not read Turso as source-of-truth for your
-- library. Your SQLite file keeps meetings, transcripts, etc. Rows in local
-- `sync_state` with `pending_push` / `in_flight` are pushed on the next successful
-- sync tick after you sign in (Supabase session or `LUMEN_CLOUD_SYNC_AUTH_TOKEN`) and
-- Turso ping succeeds — so the cloud repopulates from the device that still has data.
-- If you had previously marked rows `clean`, run a build that re-enqueues changed rows
-- or touch data as needed; most installs after development already have `pending_push`
-- for dirty rows. Restarting the app after a schema upgrade is a good idea.
--
-- **Nuclear alternative** (new empty DB, new URL/token): skip this file and run:
--   turso db destroy YOUR_DB && turso db create YOUR_DB
--   turso db shell YOUR_DB < docs/sql/turso-baseline-schema.sql
-- Then update `LUMEN_CLOUD_SYNC_URL` / token in `.env` if the URL changed.
--
-- Turso / libSQL: disable FK checks so drop order is simple.

PRAGMA foreign_keys = OFF;

DROP TABLE IF EXISTS summary_timestamp;
DROP TABLE IF EXISTS summary_action_item;
DROP TABLE IF EXISTS summary_section;
DROP TABLE IF EXISTS summary;
DROP TABLE IF EXISTS private_note;
DROP TABLE IF EXISTS user_preferences;
-- Legacy per-row transcript tables (brief 0015 phase 5). Already dropped from
-- production by docs/sql/turso-cleanup-0015.sql; kept here so older clones still flush cleanly.
DROP TABLE IF EXISTS speaker_embedding;
DROP TABLE IF EXISTS transcript_segment;
DROP TABLE IF EXISTS speaker;
DROP TABLE IF EXISTS transcript_document;
DROP TABLE IF EXISTS recording;
DROP TABLE IF EXISTS voice_profile_identifier;
DROP TABLE IF EXISTS voice_embedding;
DROP TABLE IF EXISTS voice_profile;
DROP TABLE IF EXISTS device;
DROP TABLE IF EXISTS meeting;

PRAGMA foreign_keys = ON;
