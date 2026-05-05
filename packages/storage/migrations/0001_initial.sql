-- =============================================================
-- Migration 0001 — initial schema
-- Source of truth: docs/04-DATABASE.md
-- DO NOT EDIT. Write a new migration file for any schema change.
-- =============================================================

-- Users & settings
CREATE TABLE user (
  id              TEXT PRIMARY KEY,
  email           TEXT,
  display_name    TEXT,
  avatar_path     TEXT,
  auth_provider   TEXT NOT NULL DEFAULT 'local'
                       CHECK (auth_provider IN ('local','google','apple','microsoft')),
  license_tier    TEXT NOT NULL DEFAULT 'free'
                       CHECK (license_tier IN ('free','pro','team')),
  created_at      TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE settings (
  user_id                 TEXT PRIMARY KEY REFERENCES user(id) ON DELETE CASCADE,
  theme                   TEXT NOT NULL DEFAULT 'system',
  accent_color            TEXT NOT NULL DEFAULT '#0EA5E9',
  ui_language             TEXT NOT NULL DEFAULT 'en',
  default_template_id     TEXT REFERENCES template(id),
  auto_summarize          INTEGER NOT NULL DEFAULT 1,
  capture_video_default   INTEGER NOT NULL DEFAULT 0,
  recording_format        TEXT NOT NULL DEFAULT 'wav',
  audio_sample_rate       INTEGER NOT NULL DEFAULT 16000,
  data_dir_path           TEXT NOT NULL,
  telemetry_enabled       INTEGER NOT NULL DEFAULT 0,
  updated_at              TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE ai_provider_config (
  id                       TEXT PRIMARY KEY,
  user_id                  TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  capability               TEXT NOT NULL
                                CHECK (capability IN ('transcription','diarization','summarization','embedding')),
  provider_id              TEXT NOT NULL,
  model_name               TEXT,
  api_key_keychain_ref     TEXT,
  base_url                 TEXT,
  extra_config_json        TEXT,
  is_active                INTEGER NOT NULL DEFAULT 0,
  created_at               TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at               TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (user_id, capability, provider_id)
);
CREATE INDEX idx_ai_active ON ai_provider_config(user_id, capability, is_active);

-- Meetings
CREATE TABLE template (
  id              TEXT PRIMARY KEY,
  user_id         TEXT REFERENCES user(id) ON DELETE CASCADE,
  name            TEXT NOT NULL,
  description     TEXT,
  system_prompt   TEXT NOT NULL,
  structure_json  TEXT NOT NULL,
  is_built_in     INTEGER NOT NULL DEFAULT 0,
  is_default      INTEGER NOT NULL DEFAULT 0,
  created_at      TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE meeting (
  id                      TEXT PRIMARY KEY,
  user_id                 TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  title                   TEXT,
  description             TEXT,
  started_at              TEXT NOT NULL,
  ended_at                TEXT,
  duration_seconds        INTEGER,
  primary_language        TEXT,
  detected_languages_json TEXT,
  template_id             TEXT REFERENCES template(id),
  status                  TEXT NOT NULL DEFAULT 'recording'
                               CHECK (status IN ('recording','processing','complete','failed')),
  failure_reason          TEXT,
  created_at              TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at              TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_meeting_user_started ON meeting(user_id, started_at DESC);
CREATE INDEX idx_meeting_status ON meeting(status);

CREATE TABLE recording (
  meeting_id        TEXT PRIMARY KEY REFERENCES meeting(id) ON DELETE CASCADE,
  audio_path        TEXT NOT NULL,
  video_path        TEXT,
  audio_size_bytes  INTEGER,
  video_size_bytes  INTEGER,
  sample_rate       INTEGER NOT NULL,
  channels          INTEGER NOT NULL,
  codec             TEXT,
  encryption_iv     TEXT NOT NULL,
  checksum_sha256   TEXT
);

-- Transcripts
CREATE TABLE meeting_speaker (
  id                          TEXT PRIMARY KEY,
  meeting_id                  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  voice_profile_id            TEXT REFERENCES voice_profile(id),
  label                       TEXT NOT NULL,
  identification_confidence   REAL,
  total_speaking_ms           INTEGER NOT NULL DEFAULT 0,
  created_at                  TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_speaker_meeting ON meeting_speaker(meeting_id);

CREATE TABLE transcript_segment (
  id                  TEXT PRIMARY KEY,
  meeting_id          TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  meeting_speaker_id  TEXT REFERENCES meeting_speaker(id),
  start_ms            INTEGER NOT NULL,
  end_ms              INTEGER NOT NULL,
  text                TEXT NOT NULL,
  confidence          REAL,
  language            TEXT,
  words_json          TEXT,
  is_user_edited      INTEGER NOT NULL DEFAULT 0,
  created_at          TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_segment_meeting_time ON transcript_segment(meeting_id, start_ms);

CREATE VIRTUAL TABLE transcript_fts USING fts5(
  text,
  meeting_id UNINDEXED,
  segment_id UNINDEXED,
  speaker_label UNINDEXED,
  content=''
);

CREATE TRIGGER transcript_fts_ai AFTER INSERT ON transcript_segment BEGIN
  INSERT INTO transcript_fts(rowid, text, meeting_id, segment_id, speaker_label)
  VALUES (new.rowid, new.text, new.meeting_id, new.id,
          (SELECT label FROM meeting_speaker WHERE id = new.meeting_speaker_id));
END;
CREATE TRIGGER transcript_fts_au AFTER UPDATE ON transcript_segment BEGIN
  UPDATE transcript_fts SET text = new.text WHERE rowid = new.rowid;
END;
CREATE TRIGGER transcript_fts_ad AFTER DELETE ON transcript_segment BEGIN
  DELETE FROM transcript_fts WHERE rowid = old.rowid;
END;

-- Summaries
CREATE TABLE summary (
  id                 TEXT PRIMARY KEY,
  meeting_id         TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  template_id        TEXT REFERENCES template(id),
  model_provider     TEXT NOT NULL,
  model_name         TEXT NOT NULL,
  raw_markdown       TEXT NOT NULL,
  structured_json    TEXT NOT NULL,
  token_count        INTEGER,
  generation_seconds REAL,
  generated_at       TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_summary_meeting ON summary(meeting_id, generated_at DESC);

CREATE TABLE summary_section (
  id            TEXT PRIMARY KEY,
  summary_id    TEXT NOT NULL REFERENCES summary(id) ON DELETE CASCADE,
  section_type  TEXT NOT NULL CHECK (section_type IN
                       ('topic','decision','action','question','note','custom')),
  title         TEXT,
  body          TEXT NOT NULL,
  ordering      INTEGER NOT NULL
);

CREATE TABLE summary_timestamp (
  id                  TEXT PRIMARY KEY,
  summary_section_id  TEXT NOT NULL REFERENCES summary_section(id) ON DELETE CASCADE,
  position_ms         INTEGER NOT NULL,
  segment_id          TEXT REFERENCES transcript_segment(id)
);

CREATE VIRTUAL TABLE summary_fts USING fts5(
  body,
  meeting_id UNINDEXED,
  section_id UNINDEXED
);

-- Voice profiles & embeddings
CREATE TABLE voice_profile (
  id              TEXT PRIMARY KEY,
  user_id         TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  name            TEXT NOT NULL,
  email           TEXT,
  notes           TEXT,
  sample_count    INTEGER NOT NULL DEFAULT 0,
  first_seen_at   TEXT,
  last_seen_at    TEXT,
  created_at      TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX idx_voice_user_name ON voice_profile(user_id, name);

CREATE TABLE voice_embedding (
  id                TEXT PRIMARY KEY,
  voice_profile_id  TEXT NOT NULL REFERENCES voice_profile(id) ON DELETE CASCADE,
  source_meeting_id TEXT REFERENCES meeting(id) ON DELETE SET NULL,
  created_at        TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE VIRTUAL TABLE voice_vec USING vec0(
  embedding float[256]
);

CREATE VIRTUAL TABLE summary_vec USING vec0(
  embedding float[384]
);

-- Annotations
CREATE TABLE highlight (
  id          TEXT PRIMARY KEY,
  meeting_id  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  start_ms    INTEGER NOT NULL,
  end_ms      INTEGER NOT NULL,
  color       TEXT NOT NULL DEFAULT '#FBBF24',
  note        TEXT,
  created_at  TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE note (
  id              TEXT PRIMARY KEY,
  meeting_id      TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  position_ms     INTEGER NOT NULL,
  body_markdown   TEXT NOT NULL,
  created_at      TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE tag (
  id        TEXT PRIMARY KEY,
  user_id   TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  color     TEXT,
  UNIQUE (user_id, name)
);

CREATE TABLE meeting_tag (
  meeting_id  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  tag_id      TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  PRIMARY KEY (meeting_id, tag_id)
);

-- Exports
CREATE TABLE export_log (
  id           TEXT PRIMARY KEY,
  meeting_id   TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  format       TEXT NOT NULL CHECK (format IN ('pdf','docx','pptx','md','txt','srt')),
  template_id  TEXT REFERENCES template(id),
  output_path  TEXT NOT NULL,
  created_at   TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Schema version (single row; app refuses to start if version > known)
CREATE TABLE schema_version (
  version     INTEGER PRIMARY KEY,
  applied_at  TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT INTO schema_version (version) VALUES (1);

-- Built-in templates seed
INSERT INTO template (id, user_id, name, description, system_prompt, structure_json, is_built_in, is_default) VALUES
  ('tpl_general', NULL, 'General Meeting',
   'Balanced summary with topics, decisions, and action items.',
   'You are summarizing a meeting transcript. Extract: overview, key topics, decisions made, action items with owners, and open questions.',
   '{"sections":["overview","topics","decisions","actions","questions"]}', 1, 1),
  ('tpl_oneonone', NULL, '1:1 Meeting',
   'Manager and report cadence summary.',
   'Summarize this 1:1 conversation. Extract: discussion items, blockers, feedback and growth notes, and follow-ups with owners.',
   '{"sections":["discussion","blockers","feedback","followups"]}', 1, 0),
  ('tpl_standup', NULL, 'Standup',
   'Per-person yesterday/today/blockers.',
   'Summarize this daily standup. For each person extract: what they completed, what they are working on next, and any blockers.',
   '{"sections":["per_person"]}', 1, 0),
  ('tpl_sales', NULL, 'Sales Call',
   'Customer discovery and commitments.',
   'Summarize this sales call. Extract: customer pain points, objections raised, commitments made by either party, and agreed next steps.',
   '{"sections":["customer_pain","objections","commitments","next_steps"]}', 1, 0),
  ('tpl_interview', NULL, 'Interview',
   'Candidate evaluation summary.',
   'Summarize this candidate interview. Extract: candidate background, key answers, notable strengths, concerns, and a verdict.',
   '{"sections":["background","strengths","concerns","verdict"]}', 1, 0);
