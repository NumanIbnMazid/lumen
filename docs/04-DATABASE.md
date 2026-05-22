# 04 — Database Design

> Local-first SQLite, encrypted with SQLCipher, with FTS5 for text search and `sqlite-vec` for vector search. Schema is portable to PostgreSQL for the optional cloud sync backend.

---

## 1. Choice of database

**SQLite (with SQLCipher + FTS5 + sqlite-vec)** — single file, zero-admin, fast, encrypted at rest, runs on every desktop OS. PostgreSQL is overkill for a local app and hostile to bundling.

**Phase 2 (see `docs/phase2/11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`):** Postgres is the **primary store** for synced entities; local SQLite remains as **cache + sync outbox**. **Media files stay on device**; paths and checksums replicate. Earlier “v2 optional sync” wording assumed secondary mirror — that is **inverted** for platform builds: cloud is authoritative, local follows.

### Why these extensions

- **SQLCipher** — transparent AES-256 encryption at the page level. Master key from OS keychain.
- **FTS5** — built-in full-text search; needed for "find that meeting where we discussed X".
- **sqlite-vec** — modern vector extension, pure C, < 2 MB. For voice-print matching and semantic search.

---

## 2. Entity-Relationship Diagram

```mermaid
erDiagram
    USER ||--o{ MEETING : owns
    USER ||--o{ VOICE_PROFILE : has
    USER ||--o{ TEMPLATE : creates
    USER ||--|| SETTINGS : configures
    USER ||--o{ AI_PROVIDER_CONFIG : configures
    USER ||--o{ TAG : creates

    MEETING ||--|| RECORDING : has
    MEETING ||--o{ TRANSCRIPT_SEGMENT : contains
    MEETING ||--|| SUMMARY : has
    MEETING ||--o{ MEETING_SPEAKER : has
    MEETING ||--o{ HIGHLIGHT : contains
    MEETING ||--o{ NOTE : contains
    MEETING ||--o{ MEETING_TAG : has
    MEETING }o--|| TEMPLATE : uses

    MEETING_SPEAKER }o--o| VOICE_PROFILE : maps_to
    TRANSCRIPT_SEGMENT }o--|| MEETING_SPEAKER : spoken_by

    SUMMARY ||--o{ SUMMARY_SECTION : has
    SUMMARY_SECTION ||--o{ SUMMARY_TIMESTAMP : anchors

    VOICE_PROFILE ||--o{ VOICE_EMBEDDING : has
    MEETING_TAG }o--|| TAG : references

    EXPORT_LOG }o--|| MEETING : derives_from
    SESSION_CHAT_MESSAGE }o--|| MEETING : scoped_to

    USER {
        TEXT id PK
        TEXT email
        TEXT display_name
        TEXT avatar_path
        TEXT auth_provider "local|google|apple|microsoft"
        TEXT license_tier "free|pro|team"
        DATETIME created_at
        DATETIME updated_at
    }

    SETTINGS {
        TEXT user_id PK FK
        TEXT theme "light|dark|system|custom"
        TEXT accent_color
        TEXT ui_language
        TEXT default_template_id FK
        BOOLEAN auto_summarize
        BOOLEAN capture_video_default
        TEXT recording_format "wav|flac"
        INTEGER audio_sample_rate
        TEXT data_dir_path
        BOOLEAN telemetry_enabled
        DATETIME updated_at
    }

    AI_PROVIDER_CONFIG {
        TEXT id PK
        TEXT user_id FK
        TEXT capability "transcription|diarization|summarization|embedding"
        TEXT provider_id "whisper-local|deepgram|anthropic|..."
        TEXT model_name
        TEXT api_key_keychain_ref
        TEXT base_url
        TEXT extra_config_json
        BOOLEAN is_active
        DATETIME created_at
        DATETIME updated_at
    }

    MEETING {
        TEXT id PK
        TEXT user_id FK
        TEXT title
        TEXT description
        DATETIME started_at
        DATETIME ended_at
        INTEGER duration_seconds
        TEXT primary_language "en|bn|..."
        TEXT detected_languages_json
        TEXT template_id FK
        TEXT status "recording|processing|complete|failed"
        TEXT failure_reason
        DATETIME created_at
        DATETIME updated_at
    }

    RECORDING {
        TEXT meeting_id PK FK
        TEXT audio_path
        TEXT video_path
        INTEGER audio_size_bytes
        INTEGER video_size_bytes
        INTEGER sample_rate
        INTEGER channels
        TEXT codec
        TEXT encryption_iv
        TEXT checksum_sha256
    }

    TRANSCRIPT_SEGMENT {
        TEXT id PK
        TEXT meeting_id FK
        TEXT meeting_speaker_id FK
        INTEGER start_ms
        INTEGER end_ms
        TEXT text
        REAL confidence
        TEXT language
        TEXT words_json
        BOOLEAN is_user_edited
        DATETIME created_at
    }

    MEETING_SPEAKER {
        TEXT id PK
        TEXT meeting_id FK
        TEXT voice_profile_id FK
        TEXT label "Speaker_1 or named"
        REAL identification_confidence
        INTEGER total_speaking_ms
        DATETIME created_at
    }

    VOICE_PROFILE {
        TEXT id PK
        TEXT user_id FK
        TEXT name
        TEXT email
        TEXT notes
        INTEGER sample_count
        DATETIME first_seen_at
        DATETIME last_seen_at
        DATETIME created_at
        DATETIME updated_at
    }

    VOICE_EMBEDDING {
        TEXT id PK
        TEXT voice_profile_id FK
        BLOB embedding "256-dim float32"
        TEXT source_meeting_id FK
        DATETIME created_at
    }

    SUMMARY {
        TEXT id PK
        TEXT meeting_id FK
        TEXT template_id FK
        TEXT model_provider
        TEXT model_name
        TEXT raw_markdown
        TEXT structured_json
        INTEGER token_count
        REAL generation_seconds
        DATETIME generated_at
    }

    SUMMARY_SECTION {
        TEXT id PK
        TEXT summary_id FK
        TEXT section_type "topic|decision|action|question|note"
        TEXT title
        TEXT body
        INTEGER ordering
    }

    SUMMARY_TIMESTAMP {
        TEXT id PK
        TEXT summary_section_id FK
        INTEGER position_ms
        TEXT segment_id FK
    }

    TEMPLATE {
        TEXT id PK
        TEXT user_id FK
        TEXT name
        TEXT description
        TEXT system_prompt
        TEXT structure_json
        BOOLEAN is_built_in
        BOOLEAN is_default
        DATETIME created_at
        DATETIME updated_at
    }

    HIGHLIGHT {
        TEXT id PK
        TEXT meeting_id FK
        INTEGER start_ms
        INTEGER end_ms
        TEXT color
        TEXT note
        DATETIME created_at
    }

    NOTE {
        TEXT id PK
        TEXT meeting_id FK
        INTEGER position_ms
        TEXT body_markdown
        DATETIME created_at
        DATETIME updated_at
    }

    TAG {
        TEXT id PK
        TEXT user_id FK
        TEXT name
        TEXT color
    }

    MEETING_TAG {
        TEXT meeting_id FK
        TEXT tag_id FK
    }

    EXPORT_LOG {
        TEXT id PK
        TEXT meeting_id FK
        TEXT kind "transcript|summary"
        TEXT format "txt|srt|md|json"
        TEXT output_path
        INTEGER created_at
    }

    SESSION_CHAT_MESSAGE {
        TEXT id PK
        TEXT meeting_id FK
        TEXT role "user|assistant"
        TEXT content
        TEXT model
        INTEGER created_at
    }
```

---

## 3. Schema by domain (DDL)

The **executable** baseline for a new database is the `SCHEMA` constant in [`apps/desktop/src-tauri/src/db/mod.rs`](../apps/desktop/src-tauri/src/db/mod.rs); upgrades apply the `MIGRATIONS` slice (from v24 onward, individual steps may live under `apps/desktop/src-tauri/src/db/migrations/sql/`). Triggers, FTS5 virtual tables, and vector tables follow the same source. The SQL below is a domain-oriented reference; if it drifts from `SCHEMA`, trust the Rust source.

```sql
-- ============================================================
-- Users & settings
-- ============================================================
CREATE TABLE user (
  id              TEXT PRIMARY KEY,           -- UUIDv7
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
  provider_id              TEXT NOT NULL,        -- e.g. 'anthropic', 'whisper-local'
  model_name               TEXT,
  api_key_keychain_ref     TEXT,                 -- opaque ref; never the key itself
  base_url                 TEXT,
  extra_config_json        TEXT,                 -- provider-specific knobs
  is_active                INTEGER NOT NULL DEFAULT 0,
  created_at               TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at               TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (user_id, capability, provider_id)
);
CREATE INDEX idx_ai_active ON ai_provider_config(user_id, capability, is_active);

-- ============================================================
-- Meetings
-- ============================================================
CREATE TABLE meeting (
  id                    TEXT PRIMARY KEY,
  user_id               TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
  title                 TEXT,
  description           TEXT,
  started_at            TEXT NOT NULL,
  ended_at              TEXT,
  duration_seconds      INTEGER,
  primary_language      TEXT,
  detected_languages_json TEXT,
  template_id           TEXT REFERENCES template(id),
  status                TEXT NOT NULL DEFAULT 'recording'
                              CHECK (status IN ('recording','processing','complete','failed')),
  failure_reason        TEXT,
  created_at            TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at            TEXT NOT NULL DEFAULT (datetime('now'))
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

-- ============================================================
-- Transcripts
-- ============================================================
CREATE TABLE meeting_speaker (
  id                          TEXT PRIMARY KEY,
  meeting_id                  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  voice_profile_id            TEXT REFERENCES voice_profile(id),
  label                       TEXT NOT NULL,            -- 'Speaker_1' or named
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
  words_json          TEXT,    -- per-word offsets+confidence
  is_user_edited      INTEGER NOT NULL DEFAULT 0,
  created_at          TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_segment_meeting_time ON transcript_segment(meeting_id, start_ms);

-- Full-text search on transcripts
CREATE VIRTUAL TABLE transcript_fts USING fts5(
  text,
  meeting_id UNINDEXED,
  segment_id UNINDEXED,
  speaker_label UNINDEXED,
  content=''
);

-- Trigger: keep FTS in sync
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

-- ============================================================
-- Summaries
-- ============================================================
CREATE TABLE template (
  id              TEXT PRIMARY KEY,
  user_id         TEXT REFERENCES user(id) ON DELETE CASCADE,  -- null = built-in
  name            TEXT NOT NULL,
  description     TEXT,
  system_prompt   TEXT NOT NULL,
  structure_json  TEXT NOT NULL,    -- declares sections and types
  is_built_in     INTEGER NOT NULL DEFAULT 0,
  is_default      INTEGER NOT NULL DEFAULT 0,
  created_at      TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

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

-- FTS on summary_section.body for cross-meeting searching
CREATE VIRTUAL TABLE summary_fts USING fts5(
  body,
  meeting_id UNINDEXED,
  section_id UNINDEXED
);

-- ============================================================
-- Voice profiles & embeddings
-- ============================================================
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

-- Vector search via sqlite-vec virtual table
CREATE VIRTUAL TABLE voice_vec USING vec0(
  embedding float[256]
);

-- A row in voice_vec.rowid corresponds to voice_embedding(rowid)
-- (kept consistent via app-level inserts; simpler than triggers across vtab)

-- Same idea for semantic summary search:
CREATE VIRTUAL TABLE summary_vec USING vec0(
  embedding float[384]   -- bge-small-en
);

-- ============================================================
-- Annotations
-- ============================================================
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

-- ============================================================
-- Audit / exports
-- ============================================================
CREATE TABLE export_log (
  id          TEXT PRIMARY KEY,
  meeting_id  TEXT NOT NULL,
  kind        TEXT NOT NULL CHECK (kind IN ('transcript','summary')),
  format      TEXT NOT NULL CHECK (format IN ('txt','srt','md','json')),
  output_path TEXT NOT NULL,
  created_at  INTEGER NOT NULL
);
CREATE INDEX idx_export_log_meeting ON export_log(meeting_id, created_at DESC);

-- ============================================================
-- AI session chat (local-only, not synced to cloud)
-- ============================================================
CREATE TABLE session_chat_message (
  id          TEXT PRIMARY KEY,
  meeting_id  TEXT NOT NULL,
  role        TEXT NOT NULL CHECK (role IN ('user','assistant')),
  content     TEXT NOT NULL,
  model       TEXT,           -- model slug used for the assistant turn, null for user rows
  created_at  INTEGER NOT NULL
);
CREATE INDEX idx_chat_meeting ON session_chat_message(meeting_id, created_at);

-- Schema version table (single row)
CREATE TABLE schema_version (
  version       INTEGER PRIMARY KEY,
  applied_at    TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT INTO schema_version (version) VALUES (1);
```

---

## 4. Built-in templates seed

```sql
INSERT INTO template (id, user_id, name, description, system_prompt, structure_json, is_built_in, is_default) VALUES
('tpl_general', NULL, 'General Meeting',
 'Balanced summary with topics, decisions, and action items.',
 'You are summarizing a meeting transcript. Produce: ...',
 '{"sections":["overview","topics","decisions","actions","questions"]}', 1, 1),

('tpl_oneonone', NULL, '1:1 Meeting',
 'Manager + report cadence summary.',
 'Summarize this 1:1 conversation between a manager and a report ...',
 '{"sections":["discussion","blockers","feedback","followups"]}', 1, 0),

('tpl_standup', NULL, 'Standup',
 'Per-person yesterday/today/blockers.',
 'You are summarizing a daily standup ...',
 '{"sections":["per_person"]}', 1, 0),

('tpl_sales', NULL, 'Sales Call',
 'Customer discovery + commitments.',
 'Summarize this sales call ...',
 '{"sections":["customer_pain","objections","commitments","next_steps"]}', 1, 0),

('tpl_interview', NULL, 'Interview',
 'Candidate evaluation summary.',
 'Summarize this candidate interview ...',
 '{"sections":["background","strengths","concerns","verdict"]}', 1, 0);
```

---

## 5. Migration strategy

Migrations are **forward-only** (no `down` scripts). The desktop app runs them at startup against the local SQLCipher database using SQLite `PRAGMA user_version` as the version counter—each step runs once. **Never edit a migration that has shipped**; add a new step so existing installs are not asked to re-apply changed DDL.

Full policy (additive-first and expand–contract patterns, Turso pairing, testing, and review checklist): **[`docs/guides/04-DATABASE_MIGRATIONS.md`](./guides/04-DATABASE_MIGRATIONS.md)**.

- **Local orchestrator:** `apps/desktop/src-tauri/src/db/mod.rs` (`SCHEMA`, `MIGRATIONS`, and idempotent `ensure_*` heals for edge cases).
- **Turso:** `docs/sql/turso-baseline-schema.sql` for empty databases plus numbered `docs/sql/turso-migration-*.sql` for remote schema changes (see the guide for flush vs incremental apply).

For sync to Postgres in a future phase, schema would be translated via a small mapper (TEXT→TEXT, INTEGER→INTEGER, datetime strings preserved, BLOBs base64'd or kept binary).

---

## 6. Indexing strategy

| Index | Purpose |
|---|---|
| `idx_meeting_user_started` | "Show my meetings" sorted by date — the home view |
| `idx_meeting_status` | Resume any "processing" meeting after crash |
| `idx_segment_meeting_time` | Render transcript in order during playback |
| `idx_speaker_meeting` | Speaker stats for insights panel |
| `idx_summary_meeting` | Show latest summary per meeting |
| `idx_voice_user_name` | Fast lookup when user types a name |
| FTS5 tables | Search |
| sqlite-vec tables | Voice + semantic similarity |

We deliberately avoid premature indexing. Add new indexes only when EXPLAIN QUERY PLAN shows a scan on a hot path.

---

## 7. Storage of large blobs

**Audio and video are NOT stored in SQLite.** They're files on disk under `<data_dir>/recordings/<meeting_id>/`, encrypted with AES-GCM. SQLite holds only the path + metadata. This avoids:

- 2GB SQLite blob limits
- Backup churn
- Page-level fragmentation

The encryption key for files is the same master key as SQLCipher (derived once from the keychain).

---

## 8. Backup & data portability

- **Export:** "Export all data" → produces a single encrypted `.lumen-archive` (zstd-compressed tarball of SQLite + recordings + manifest.json with schema_version).
- **Import:** Restores into a fresh DB; checks schema_version compatibility.
- **Cloud sync (v2):** Per-row sync via Supabase Realtime; large blobs sync separately to S3-compatible storage with resumable uploads.
- A "data dir" setting lets the user point the whole thing at iCloud Drive / Dropbox / OneDrive if they want crude sync without the cloud backend.
