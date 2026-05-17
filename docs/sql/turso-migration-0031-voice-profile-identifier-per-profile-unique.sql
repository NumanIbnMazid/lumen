-- Turso / libSQL migration: replace the global `UNIQUE (vendor, identifier)`
-- constraint on `voice_profile_identifier` with per-profile uniqueness
-- `UNIQUE (voice_profile_id, vendor, identifier)`.
--
-- Why: Speechmatics enrollment is meant to be **per user**. Under the old
-- global constraint, when user A had already enrolled a voice with a given
-- Speechmatics opaque speaker_identifier, user B's device would silently
-- no-op (`INSERT OR IGNORE`) when trying to enroll the same physical voice
-- against their own profile — leaving user B's profile permanently un-
-- enrolled, and breaking auto-recognition on every one of their subsequent
-- sessions. The per-profile constraint lets each user's voice library hold
-- its own copy of the identifier independently.
--
-- This file mirrors local SQLite migration v30 → v31
-- (`apps/desktop/src-tauri/src/db/migrations/sql/0031_voice_profile_identifier_per_profile_unique.sql`).
-- The two schemas must stay in lock-step or remote `INSERT OR REPLACE` from
-- the push worker will start failing.
--
-- Apply with `scripts/turso_migrate.py` (records `_schema_version`):
--   python3 scripts/turso_migrate.py docs/sql/turso-migration-0031-voice-profile-identifier-per-profile-unique.sql
--
-- Or against a single DB via the Turso CLI:
--   turso db shell YOUR_DB < docs/sql/turso-migration-0031-voice-profile-identifier-per-profile-unique.sql
--
-- Idempotency: the script wraps each migration in a `_schema_version` check;
-- the migration itself recreates the table, so re-running outside the script
-- (e.g. via `turso db shell`) would error on the second pass. Prefer the
-- script. If you must re-run, drop the row in `_schema_version` first.
--
-- Safety: SQLite has no `ALTER TABLE ... DROP CONSTRAINT`, so we copy rows
-- into a fresh table with the right constraint, drop the original, and
-- rename. We disable FK enforcement during the swap because
-- `voice_profile_identifier_v31_tmp` does not yet hold the rows that other
-- tables (none today, but defensive) might reference. FK is re-enabled at
-- the end. The lookup index is recreated at the end because the rename
-- does not always carry indexes across in libSQL.

PRAGMA foreign_keys = OFF;

CREATE TABLE voice_profile_identifier_v31_tmp (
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

INSERT INTO voice_profile_identifier_v31_tmp
    (id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at, row_version)
SELECT id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at, row_version
FROM voice_profile_identifier;

DROP TABLE voice_profile_identifier;
ALTER TABLE voice_profile_identifier_v31_tmp RENAME TO voice_profile_identifier;

CREATE INDEX IF NOT EXISTS idx_voice_profile_identifier_profile
    ON voice_profile_identifier (voice_profile_id);

PRAGMA foreign_keys = ON;
