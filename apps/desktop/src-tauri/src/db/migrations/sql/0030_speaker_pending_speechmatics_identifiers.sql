-- Local SQLite migration v29 → v30 (see `docs/guides/04-DATABASE_MIGRATIONS.md`).
-- Applied once per database via `PRAGMA user_version`; must be idempotent-friendly.
--
-- Adds `speaker.pending_speechmatics_identifiers` — a JSON array of opaque speaker_identifiers
-- emitted by Speechmatics' `SpeakersResult` for that diarized speaker. Previously this payload
-- was discarded on arrival when the speaker was still anonymous (no `name`, no `voice_profile_id`),
-- which meant naming "Speaker 1" → "Alice" *after* the session finished produced a voice_profile
-- with no Speechmatics enrollment — and therefore no auto-recognition of Alice in any future
-- session. Stashing the identifiers here lets `assign_speaker_name` retroactively wire them
-- into `voice_profile_identifier` (which is what `StartRecognition`'s `speakers` enrollment
-- array reads from on subsequent sessions).
--
-- Column is local-only. `voice_profile_identifier` is the table that pushes to the cloud
-- voice library; `speaker` rows do not push (they live inside the compressed
-- `transcript_document.content` blob). Cross-device propagation rides through the
-- transcript_document JSON's new `pending_speechmatics_identifiers` field.
ALTER TABLE speaker
    ADD COLUMN pending_speechmatics_identifiers TEXT NOT NULL DEFAULT '[]';
