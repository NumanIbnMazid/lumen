-- =====================================================================
-- Turso cleanup — legacy per-row transcript tables (brief 0015 phase 5)
-- =====================================================================
--
-- DESTRUCTIVE: drops `transcript_segment`, `speaker_embedding`, and `speaker`
-- from the **remote** Turso database. Cloud transcript sync now uses
-- `transcript_document` only; these tables are dead weight once every client
-- in the tenant runs a 0015-or-newer build.
--
-- Preconditions (operator):
--   1. Grace period (30 days recommended) after all devices ship document sync.
--   2. Verify `transcript_document` has rows for meetings that matter.
--   3. Take a Turso backup or snapshot before running.
--
-- Apply (requires explicit confirmation — see scripts/turso_migrate.py):
--   python3 scripts/turso_migrate.py docs/sql/turso-cleanup-0015.sql \
--     --require-confirmation I_UNDERSTAND_DROP_LEGACY_TRANSCRIPT_TABLES
--
-- FK-safe order: segments first, then embeddings, then speakers.
--
BEGIN;

DROP TABLE IF EXISTS transcript_segment;
DROP TABLE IF EXISTS speaker_embedding;
DROP TABLE IF EXISTS speaker;

COMMIT;
