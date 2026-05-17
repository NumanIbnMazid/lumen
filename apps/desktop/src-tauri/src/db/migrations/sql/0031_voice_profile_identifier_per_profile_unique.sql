-- Local SQLite migration v30 → v31 (see `docs/guides/04-DATABASE_MIGRATIONS.md`).
-- Applied once per database via `PRAGMA user_version`; must be idempotent-friendly.
--
-- Replaces the global `UNIQUE(vendor, identifier)` constraint on
-- `voice_profile_identifier` with `UNIQUE(voice_profile_id, vendor, identifier)`.
--
-- Why: Speechmatics enrollment is meant to be per-user — User A naming a voice
-- "Alice" should not prevent User B from naming the same physical voice "Bob"
-- on the same shared device, and on cross-device sync both users' enrollments
-- should coexist independently. Under the old global constraint
-- `INSERT OR IGNORE` silently no-oped whenever a Speechmatics identifier was
-- already linked to *any* profile, so User B's enrollment never landed and
-- their voice never got auto-recognized on subsequent sessions.
--
-- SQLite has no `ALTER TABLE ... DROP CONSTRAINT`, so we recreate the table:
-- create a new tmp table with the right shape, copy rows, swap names.
-- Indexes survive the rename, but recreate the lookup index defensively in
-- case a previous heal dropped it.

CREATE TABLE voice_profile_identifier_v31_tmp (
    id               TEXT PRIMARY KEY,
    voice_profile_id TEXT NOT NULL REFERENCES voice_profile(id),
    vendor           TEXT NOT NULL,
    identifier       TEXT NOT NULL,
    created_at       INTEGER NOT NULL,
    user_id          TEXT,
    updated_at       INTEGER,
    deleted_at       INTEGER,
    UNIQUE(voice_profile_id, vendor, identifier)
);

INSERT INTO voice_profile_identifier_v31_tmp
    (id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at)
SELECT id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at
FROM voice_profile_identifier;

DROP TABLE voice_profile_identifier;
ALTER TABLE voice_profile_identifier_v31_tmp RENAME TO voice_profile_identifier;

CREATE INDEX IF NOT EXISTS idx_voice_profile_identifier_profile
    ON voice_profile_identifier(voice_profile_id);
