# Brief 0015 — Cloud sync rewrite: document-per-meeting model

> **Status:** Plan
> **Owner:** Numan Ibn Mazid
> **Supersedes (partially):** brief 0014 §B–D for `transcript_segment`, `speaker`,
> `speaker_embedding`, `summary*`, `private_note`. Brief 0014 §A (Supabase auth) and §E
> (audio-stays-local) remain in force.
> **Tracks:** DB / SYNC / DESKTOP

---

## 1. Background

Brief 0014 (cloud sync v1) syncs the desktop library to Turso by mirroring the local
SQLite schema row-for-row. That choice was clean for the first iteration — every local
table has a one-to-one cloud counterpart, every write goes through `sync_state`, the same
upsert path is used for local and remote — but it does not scale to the data shape that
Speechmatics, Voxtral, and Whisper actually produce.

Concrete numbers from a real install:

| Per 1-hour meeting | Current cost |
|---|---|
| `transcript_segment` row inserts | ~720 (one per ~5 s, plus speaker turn boundary segments) |
| `sync_state` enqueues during recording | ~720 (one per segment) + ~720 parent-meeting touches |
| `sync_state` enqueues after batch enhance | ~720 (batch deletes live, inserts new IDs) |
| Net libsql round-trips per meeting | ~720 INSERT-OR-REPLACE statements |
| Net cloud rows per meeting | ~720 |

For a user with 1,000 meetings (a year of moderate use), the cloud has roughly **720,000
rows** in `transcript_segment` alone — most under 200 bytes — and the local queue has
seen ~1.4 million enqueue / claim / push operations to put them there. Every per-row
push is one HTTPS request to Turso. The 0014 worker spent most of its wall-clock time on
the HTTPS round-trip, not on the actual data transfer.

In addition, the live → batch transcription pipeline produces orphan queue entries
(brief 0014 D fix #f), the queue churn contends with the live-recording SQLite mutex
(brief 0011), and the per-row model makes whole-transcript conflict resolution
across devices fragile (brief 0014 D.3 is per-field, but transcripts rarely diverge by
single segments — they diverge by entire batch reruns).

The industry pattern for ASR transcripts is **document-per-meeting**: the transcript is
one logical artifact, persisted and synced as one JSON document, materialised into a
relational view locally for FTS / UI / speaker assignment. This brief describes the
rewrite to that model.

---

## 2. Goals

1. **Cloud sync drops to 1 row per meeting** for transcript + speaker + speaker
   embedding data. Same for summaries (1 row per meeting). Net round-trips per
   recording drop from ~720 to ~3 (meeting, recording, transcript document, summary
   document, private notes — and only when each changes).
2. **Live transcription is in-memory only.** Recording writes never touch `sync_state`
   for transcript rows. No queue churn during capture. No orphan class.
3. **Batch-enhanced transcript is the canonical persisted form.** If batch is skipped
   or fails, the in-memory live buffer is flushed once to a document at meeting
   finalize.
4. **Cross-device conflict resolution is whole-document LWW by version.** Simpler than
   the per-field rules in brief 0014 §D.3, and matches the semantics users actually
   expect ("the latest enhance wins").
5. **Local FTS, speaker assignment, timestamp navigation, and the editor UX stay
   pixel-for-pixel the same.** All changes are below the IPC layer.
6. **Migration is non-destructive.** Existing installs upgrade in place; no data loss;
   the new build can read libraries written by the old build until the cutover
   migration completes.
7. **The `sync_state` event-driven worker from the previous redesign stays.** This
   brief reduces *what* is enqueued, not how the queue is drained.

---

## 3. Non-goals

- Changing how audio is stored (still encrypted WAV on disk, never uploaded — brief
  0014 §E).
- Changing voice-library tables (`voice_profile`, `voice_embedding`,
  `voice_profile_identifier`). They are cross-meeting, low-volume, and the per-row
  model fits them.
- Switching DB engines, adding Postgres, dropping libSQL.
- Operational-transform / CRDT merges. We use whole-document LWW with a numeric
  `version` and explicit conflict diagnostics.
- Streaming partial document updates ("section 3 changed"). Documents are written
  atomically in full.
- A new Tauri IPC surface for the React app. The existing
  `get_transcript_segments`, `get_transcript_segments_since`, `get_summary`,
  `get_speakers`, etc. continue to work — they read from the materialised view.

---

## 4. Architecture overview

### 4.1 Three storage layers per meeting

```
 ┌─────────────────────────────────────────────────────────────────┐
 │ Live capture (in-memory)                                        │
 │   crate::transcription::live_buffer::LiveTranscriptBuffer       │
 │   - Ring buffer of LiveSegment {start_ms, end_ms, text,         │
 │     language, confidence, speaker_label}.                       │
 │   - Owned by the recording handle for the active meeting.       │
 │   - Emits `transcript-segment` Tauri events as today.           │
 │   - Discarded on app exit OR on successful finalize.            │
 └────────────────────┬────────────────────────────────────────────┘
                      │ on recording stop OR on app start with                       │   active in-memory buffer (crash recovery)
                      ▼
 ┌─────────────────────────────────────────────────────────────────┐
 │ Persisted document (local SQLite + cloud Turso)                 │
 │   transcript_document(meeting_id PK, content BLOB, …)           │
 │     - One row per meeting.                                      │
 │     - `content` is gzip-compressed JSON.                        │
 │     - Synced to Turso 1:1.                                      │
 │   summary_document(meeting_id PK, content BLOB, …)              │
 │     - One row per meeting (created when first summary runs).    │
 │   private_notes_document(meeting_id PK, content BLOB, …)        │
 │     - One row per meeting (created on first note).              │
 └────────────────────┬────────────────────────────────────────────┘
                      │ on document write / pull
                      ▼
 ┌─────────────────────────────────────────────────────────────────┐
 │ Local materialised view (SQLite, derived, not synced)           │
 │   transcript_segment (existing table, kept for FTS / IPC)       │
 │   speaker, speaker_embedding (existing tables)                  │
 │   summary, summary_section, summary_action_item,                │
 │     summary_timestamp (existing tables)                         │
 │   private_note (existing table)                                 │
 │   meeting_search (FTS5, existing)                               │
 │ All five tables are rebuilt from documents on every document    │
 │ write. They are NEVER enqueued in sync_state.                   │
 └─────────────────────────────────────────────────────────────────┘
```

The user-visible UI does not change. The Rust IPC handlers continue to read from
`transcript_segment`, `speaker`, `summary*`, `private_note`, and `meeting_search` —
exactly as they do today. Only the persistence and sync paths change.

### 4.2 Lifecycle of a single meeting

1. **Start recording.** `meeting` and `recording` rows are inserted as today
   (small, per-row, still synced individually — they're a handful of bytes and
   don't churn).
2. **During recording.** Live ASR words go to
   `LiveTranscriptBuffer`. The UI receives them via Tauri events. Nothing hits
   `transcript_segment` and nothing enqueues to `sync_state`. SQLite writes are
   limited to the recording duration heartbeat (already 1 row per meeting).
3. **Stop recording.** The recording finalize thread:
   1. Encrypts the WAV (unchanged, brief 0002).
   2. Calls `finish_recording` + `finish_meeting` (small, per-row, synced).
   3. **Flushes the live buffer to `transcript_document`** as a "live-only"
      document. The local materialised view (`transcript_segment` + `speaker` +
      `speaker_embedding`) is rebuilt from this document. `sync_state` gets ONE
      row for the new `transcript_document`. The live buffer is then dropped.
4. **Post-meeting pipeline** (`run_meeting_followup`). If a batch ASR provider
   is configured and the user hasn't disabled enhance:
   1. Decrypt WAV, run Speechmatics batch (brief 0008 + 0010).
   2. **Overwrite `transcript_document`** with the batch result. Same primary
      key (`meeting_id`), incremented `version`, new `content`. The
      materialised view is rebuilt from the new document. `sync_state` for this
      meeting's document goes from `clean` back to `pending_push`.
   3. Run summary template → write `summary_document` (one row).
5. **User edits** (rename speaker, edit recap section, add note). Each edit:
   1. Mutates the corresponding **document** in memory.
   2. Writes the new document atomically (`UPDATE transcript_document SET
      content = ?, version = version + 1, updated_at = ? WHERE meeting_id = ?`).
   3. Rebuilds the affected slice of the materialised view (e.g. just the
      `speaker` row, just the `transcript_segment` rows whose speaker changed).
   4. Enqueues one `sync_state` row for the document.
6. **Cloud pull.** A pulled document is applied locally by overwriting the
   local row (if the remote `version` is higher) and rebuilding the
   materialised view for that meeting.

### 4.3 Conflict resolution

The cloud document has a monotonic `version` integer (starts at 1, increments on
every successful push). When pushing, the worker passes the local `version + 1`
in an `INSERT OR REPLACE` with a `WHERE` guard:

```sql
UPDATE transcript_document
   SET content = ?, version = ?, updated_at = ?
 WHERE meeting_id = ? AND version < ?;
```

If `UPDATE` affects 0 rows the remote has a newer document. Local pulls it,
re-runs the user's edit on top (if the edit was a structural patch we can
replay — see §6.3), or surfaces a conflict for editor-driven changes. For ASR
overwrites (batch enhance) the user's intent is "use the new batch result",
which is exactly LWW by version — no special handling needed.

This replaces brief 0014 §D.3's per-field rules. The
`summary_section.manually_edited_at` "earliest non-null wins" semantics are
preserved *inside the JSON document* (the field is part of the section object;
when merging two documents we pick the smaller non-null value field-by-field).
The conflict resolver lives in one place, `crate::sync::conflict.rs`, and is
fully unit-testable on synthetic JSON.

---

## 5. Schema (full detail)

### 5.1 New local SQLite tables (migration v21)

```sql
-- Compressed JSON document holding the full transcript for one meeting.
-- One row per meeting. Created when the recording finalize flushes the live
-- buffer, replaced when batch enhance completes, mutated on every user edit.
CREATE TABLE transcript_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id) ON DELETE CASCADE,
    -- Always populated. gzip-compressed serde_json::to_vec() of TranscriptJson
    -- (see §5.4). Empty document for meetings with no transcript yet is
    -- represented by `{ "segments": [], "speakers": [], "version": 1 }` (then
    -- gzipped).
    content       BLOB NOT NULL,
    -- Uncompressed byte length of the JSON. Cached so the UI can show file
    -- size without decompressing.
    content_size  INTEGER NOT NULL,
    -- Number of segment objects in the document. Cached for paging /
    -- progress indicators.
    segment_count INTEGER NOT NULL,
    -- Schema version of the document body (separate from row_version).
    -- Bumped only when the JSON shape changes. Starts at 1.
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    -- Monotonic version for LWW conflict resolution (see §4.3).
    row_version   INTEGER NOT NULL DEFAULT 1,
    -- Cloud sync identity columns (mirror brief 0014 §B).
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    -- Audit columns.
    created_at    INTEGER NOT NULL
);

CREATE INDEX idx_transcript_document_user_updated
    ON transcript_document(user_id, updated_at);

-- Compressed JSON document holding the full summary tree for one meeting.
-- Replaces summary / summary_section / summary_action_item / summary_timestamp
-- from the cloud-sync perspective. The four tables remain locally as a
-- materialised view (see §5.3).
CREATE TABLE summary_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id) ON DELETE CASCADE,
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    -- Number of sections in the document (cached).
    section_count INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);

CREATE INDEX idx_summary_document_user_updated
    ON summary_document(user_id, updated_at);

-- Compressed JSON document holding all margin notes for one meeting.
CREATE TABLE private_notes_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id) ON DELETE CASCADE,
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    note_count    INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);

CREATE INDEX idx_private_notes_document_user_updated
    ON private_notes_document(user_id, updated_at);
```

### 5.2 Existing local tables — role changes

These tables **remain in place** (the IPC layer continues to read them) but are
reclassified as a **local-only materialised view** rebuilt from the documents:

| Table | New role |
|---|---|
| `transcript_segment` | Derived from `transcript_document.content.segments[]`. Rebuilt on every document write. **Not synced.** `sync_state` rows for this table become forbidden after v22. |
| `speaker` | Derived from `transcript_document.content.speakers[]`. Same as above. |
| `speaker_embedding` | Derived from `transcript_document.content.speakers[].embedding` (base64-encoded BLOB inside the JSON). Same as above. |
| `summary` | Derived from `summary_document.content`. Same as above. |
| `summary_section` | Derived from `summary_document.content.sections[]`. Same. |
| `summary_action_item` | Derived from `summary_document.content.action_items[]`. Same. |
| `summary_timestamp` | Derived from `summary_document.content.timestamps[]`. Same. |
| `private_note` | Derived from `private_notes_document.content.notes[]`. Same. |
| `meeting_search` (FTS5) | Rebuilt from the materialised view, same as today. |

The materialised view is rebuilt inside a single transaction whenever the
corresponding document is written or pulled (see §6.4). The rebuild is keyed by
`meeting_id` so it does not touch other meetings.

`sync_enqueue_row_push_conn` keeps its existing signature, but the
`SyncPushTable` enum loses entries for the materialised tables and gains
`TranscriptDocument`, `SummaryDocument`, `PrivateNotesDocument`. Any attempt to
enqueue a materialised-view table is rejected at compile time once the enum
variants are removed.

### 5.3 Existing local tables — kept as-is

These remain row-per-entity, synced individually. They are small and rarely
churn:

| Table | Why it stays per-row |
|---|---|
| `meeting` | One row per meeting; the document parent. Small (≤ 300 B). |
| `recording` | One row per meeting; small; `encrypted_path` is device-local but the row's metadata is per-row. |
| `voice_profile` | Cross-meeting library; ~tens per user. |
| `voice_embedding` | Cross-meeting; ~tens. BLOB but bounded. |
| `voice_profile_identifier` | Cross-meeting; ~tens. |
| `device` | Cross-device; one row per install. |

### 5.4 Document JSON shape

`TranscriptDocument` (uncompressed JSON, before gzip):

```jsonc
{
  "schema": 1,
  "speakers": [
    {
      "id": "spk-uuid",                  // stable, used by segments[].speaker_id
      "label": "S1",                     // ASR-emitted label (stable per meeting)
      "name": "Numan",                   // user-edited display name (nullable)
      "voice_profile_id": "vp-uuid",     // link to voice_profile, nullable
      "match_source": "manual",          // 'manual' | 'auto' | 'unknown'
      "created_at": 1714665600000,
      "updated_at": 1714665600000,
      "embedding_b64": null              // base64 of the 192-float f32 embedding, nullable
    }
  ],
  "segments": [
    {
      "id": "seg-uuid",                  // stable; preserved across edits
      "start_ms": 0,
      "end_ms": 4500,
      "text": "Welcome everyone…",
      "language": "en",                  // nullable
      "confidence": 0.94,                // nullable
      "speaker_id": "spk-uuid",          // nullable
      "speaker_update_reason": "live"    // nullable
    }
  ],
  "metadata": {
    "source": "speechmatics_batch",      // or "live_only" if batch never ran
    "asr_duration_ms": 3540000,
    "language": "en"
  }
}
```

`SummaryDocument`:

```jsonc
{
  "schema": 1,
  "summary": {
    "id": "sum-uuid",
    "title": "Q3 planning sync",
    "template": "meeting",
    "output_language": "en",
    "detail_level": "standard",
    "provider": "openai",
    "fallback_notice": null,
    "created_at": 1714665600000,
    "updated_at": 1714665600000
  },
  "sections": [
    {
      "id": "sec-uuid",
      "position": 0,
      "title": "Decisions",
      "content": "We agreed to ship by EOQ.",
      "speakers_json": "[\"spk-1\"]",    // JSON-string keeping the existing column shape
      "anchor_time_s": 12.5,
      "transcript_context": "…",
      "end_time_s": 45.0,
      "original_content": "…",
      "manually_edited_at": 1714670000000
    }
  ],
  "action_items": [
    { "id": "ai-uuid", "position": 0, "text": "Send brief to design" }
  ],
  "timestamps": [
    { "id": "ts-uuid", "label": "Decision: ship date", "time_s": 12.5 }
  ]
}
```

`PrivateNotesDocument`:

```jsonc
{
  "schema": 1,
  "notes": [
    {
      "id": "note-uuid",
      "timestamp_ms": 12500,
      "transcript_segment_id": "seg-uuid",  // nullable
      "text": "Confirm budget with Priya",
      "created_at": 1714665600000,
      "updated_at": 1714665600000
    }
  ]
}
```

**Storage format:** `serde_json::to_vec` → `flate2::write::GzEncoder` (level 6).
A 1-hour Speechmatics batch transcript JSON of ~150 KB compresses to ~30 KB
gzipped; a 1-hour live-only transcript of ~120 KB compresses to ~25 KB. The
`content_size` column stores the **uncompressed** length so UI / diagnostics
can show "transcript size" without decompressing.

### 5.5 Cloud (Turso) schema

The Turso baseline becomes:

```sql
-- Unchanged from brief 0014 §C:
--   meeting, recording, voice_profile, voice_embedding,
--   voice_profile_identifier, device

-- New: one row per meeting for each document kind.
CREATE TABLE transcript_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id),
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    segment_count INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);
CREATE INDEX idx_transcript_document_user_updated
    ON transcript_document(user_id, updated_at);

CREATE TABLE summary_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id),
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    section_count INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);
CREATE INDEX idx_summary_document_user_updated
    ON summary_document(user_id, updated_at);

CREATE TABLE private_notes_document (
    meeting_id    TEXT PRIMARY KEY REFERENCES meeting(id),
    content       BLOB NOT NULL,
    content_size  INTEGER NOT NULL,
    note_count    INTEGER NOT NULL,
    doc_schema    INTEGER NOT NULL DEFAULT 1,
    row_version   INTEGER NOT NULL DEFAULT 1,
    user_id       TEXT,
    updated_at    INTEGER NOT NULL,
    deleted_at    INTEGER,
    created_at    INTEGER NOT NULL
);
CREATE INDEX idx_private_notes_document_user_updated
    ON private_notes_document(user_id, updated_at);
```

**Dropped Turso tables** after the migration finishes (see Phase 5):
`transcript_segment`, `speaker`, `speaker_embedding`, `summary`,
`summary_section`, `summary_action_item`, `summary_timestamp`, `private_note`.

These DROPs are deferred — the cutover keeps the old tables for one release
cycle in case rollback is needed. They are emptied first (DELETE FROM …) then
dropped in the post-cutover release.

### 5.6 Index strategy

Local:

```sql
-- transcript_document: covered by PRIMARY KEY (meeting_id) for joins; user_updated
-- index supports pull cursors.

-- For UI lookups against the materialised view we keep the existing indexes from
-- brief 0014 (idx_ts_meeting_start, idx_ts_meeting_created, etc.).
```

Cloud:

```sql
-- Document tables only need (user_id, updated_at) for cursor pulls and the
-- PRIMARY KEY for upserts. No per-segment indexes — the segments live inside
-- the document, not in their own table.
```

---

## 6. Code organisation

```
apps/desktop/src-tauri/src/
  db/
    mod.rs                            (existing, smaller after refactor)
    transcript_document.rs            (NEW: read/write/parse document)
    summary_document.rs               (NEW)
    private_notes_document.rs         (NEW)
    materialised_view.rs              (NEW: rebuild relational rows from doc)
    document_codec.rs                 (NEW: gzip + JSON helpers, schema versioning)
  sync/
    mod.rs                            (existing — push table enum updated)
    push_tick.rs                      (existing — already event-driven)
    pull_tick.rs                      (existing — adds document handlers)
    notifier.rs                       (existing)
    conflict.rs                       (NEW: per-document LWW resolver)
    document_payload.rs               (NEW: shared push/pull row structs)
  transcription/
    live_buffer.rs                    (NEW: in-memory ring buffer for live ASR)
    speechmatics.rs                   (UPDATED: writes to live_buffer)
    whisper.rs                        (UPDATED: writes to live_buffer)
    voxtral.rs                        (UPDATED: writes to live_buffer)
  ipc/
    pipeline.rs                       (UPDATED: reads from materialised view)
    transcription.rs                  (UPDATED: get_transcript_segments now hits view)
    recording.rs                      (UPDATED: stop flushes live_buffer → document)
  post_meeting.rs                     (UPDATED: writes transcript_document instead of segments)
  batch_transcript_persist.rs         (UPDATED or DELETED: behaviour moves into transcript_document.rs)
```

### 6.1 New module: `db::transcript_document`

```rust
pub struct TranscriptJson { … }                  // serde-derived shape from §5.4
pub fn read(meeting_id: &str) -> Result<Option<TranscriptJson>, DbError>;
pub fn write(meeting_id: &str, doc: &TranscriptJson) -> Result<(), DbError>;
pub fn write_from_live_buffer(
    meeting_id: &str,
    buffer: &LiveTranscriptBuffer,
) -> Result<(), DbError>;
pub fn rebuild_materialised_view(meeting_id: &str) -> Result<(), DbError>;
pub fn document_exists(meeting_id: &str) -> Result<bool, DbError>;
```

`write` performs (in one transaction):
1. `INSERT OR REPLACE INTO transcript_document` with the gzipped bytes,
   `content_size`, `segment_count`, bumped `row_version`, `updated_at = now()`.
2. Calls `rebuild_materialised_view(meeting_id)` which:
   - `DELETE FROM transcript_segment WHERE meeting_id = ?;`
   - `DELETE FROM speaker_embedding WHERE speaker_id IN (SELECT id FROM speaker WHERE meeting_id = ?);`
   - `DELETE FROM speaker WHERE meeting_id = ?;`
   - Inserts rows from the new document.
   - Calls `refresh_meeting_search_row(meeting_id)`.
3. Calls `sync_enqueue_row_push_conn(SyncPushTable::TranscriptDocument, meeting_id)`.

Reads (`read`) decompress + `serde_json::from_slice`. The result is cached
per-meeting in an LRU keyed by `(meeting_id, row_version)` so repeated UI
fetches don't re-decompress.

### 6.2 Live transcript buffer

```rust
// crate::transcription::live_buffer
pub struct LiveSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: Option<String>,
    pub confidence: Option<f64>,
    pub speaker_label: Option<String>,
}
pub struct LiveTranscriptBuffer {
    segments: Mutex<Vec<LiveSegment>>,
    speakers: Mutex<HashMap<String, LiveSpeaker>>,  // keyed by label
    meeting_id: String,
}
impl LiveTranscriptBuffer {
    pub fn push_segment(&self, seg: LiveSegment);
    pub fn snapshot(&self) -> (Vec<LiveSegment>, Vec<LiveSpeaker>);
    pub fn into_document(self) -> TranscriptJson;
}
```

Owned by `RecordingHandle` for the lifetime of one recording. On `stop_recording`
the buffer is converted to a `TranscriptJson` and written via
`transcript_document::write_from_live_buffer`. The buffer is dropped after a
successful write.

Tauri events keep firing exactly as today (`transcript-segment` with the same
payload). The buffer is the source of truth during recording; if the React UI
asks for `get_transcript_segments` *while recording is active*, a new IPC path
reads from the buffer (not from SQLite) so the live view is consistent.

### 6.3 Edit replay on conflict

Three classes of edit on `transcript_document`:

| Edit | Replayable? |
|---|---|
| Assign speaker to segment range | Yes (replay sets `segments[i].speaker_id`) |
| Rename speaker | Yes (replay sets `speakers[i].name`) |
| Merge / unlink speaker ↔ voice_profile | Yes (replay updates `voice_profile_id`) |
| Batch enhance (overwrite all segments) | No — LWW wins by definition |

On conflict (push refused because remote `version` is newer):
1. Pull the remote document. Replace local `transcript_document.content`.
2. Re-apply the user's outstanding edit (we keep a small replay log of recent
   user-driven mutations, keyed by `meeting_id`, in
   `transcript_document_pending_edits` — see §5.7 below).
3. Push the new document with the just-incremented `version`.

For batch enhance the replay log is empty (batch is server-of-record), so the
pull simply wins.

#### 5.7 Replay log table (added in migration v22)

```sql
CREATE TABLE transcript_document_pending_edits (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    meeting_id TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,            -- 'assign_speaker' | 'rename_speaker' | …
    payload    BLOB NOT NULL,            -- gzipped JSON; opaque to SQL
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_tdpe_meeting ON transcript_document_pending_edits(meeting_id, id);
```

Each user-edit IPC adds a row here in the same transaction as the document
write. On successful push the rows are deleted. On conflict-then-pull they are
replayed in `id` order.

### 6.4 Push / pull flow (extending brief 0014's event-driven worker)

**Push** (per-document):

```
worker tick → claim sync_state batch → for each transcript_document row:
  read content + row_version from local
  remote.execute("INSERT OR REPLACE INTO transcript_document
                  (meeting_id, content, content_size, segment_count,
                   doc_schema, row_version, user_id, updated_at,
                   deleted_at, created_at)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                  WHERE NOT EXISTS (SELECT 1 FROM transcript_document
                                    WHERE meeting_id = ?1 AND row_version >= ?6)")
  if rows_affected == 0:
    fetch remote document → apply locally → replay pending edits → enqueue again
  else:
    mark sync_state clean
```

**Pull** (per-document, parent-first):

```
for each table in [meeting, recording, voice_profile, voice_embedding,
                   voice_profile_identifier, device,
                   transcript_document, summary_document,
                   private_notes_document]:
  fetch rows where user_id = ? AND updated_at > cursor.pulled_through
  for each row:
    if it's a document: write_local_document() which calls
      materialised_view::rebuild(meeting_id)
    else: existing upsert path
  advance cursor
```

The pull path becomes shorter (no more 14 per-table pulls — just 3 documents
plus the small unchanged tables).

---

## 7. Phased rollout

The migration is split into five phases. Each phase is a separate PR / release
slice so we can ship, observe, and roll back independently. Phases 1–3 are
prep; the cutover is phase 4. Phase 5 is cleanup.

### Phase 1 — Live-buffer + recording path (small, safe)

**Scope:** Stop persisting live ASR segments. No schema change. No cloud impact yet.

1. Add `transcription::live_buffer::LiveTranscriptBuffer`.
2. Update `transcription/speechmatics.rs`, `transcription/whisper.rs`, and
   `transcription/voxtral.rs` to push to the buffer instead of calling
   `insert_transcript_segment_streaming`.
3. Update `ipc/recording.rs::stop_recording`'s finalize thread to flush the
   buffer into the existing `transcript_segment` table (one bulk transaction,
   one `sync_state` enqueue per segment as today). This is a temporary bridge.
4. Update `ipc/transcription.rs::get_transcript_segments` to read from the
   buffer while recording is active, and from `transcript_segment` afterwards.
5. Update `ipc/transcription.rs::get_transcript_segments_since` similarly.

**Result:** Live recording no longer churns `sync_state`. Behaviour after stop
is identical to today.

**Migration:** None.

**Rollback:** Revert PR; no data shape changed.

**Tests:**
- Existing transcript-segment IPC tests pass unchanged.
- New: `live_buffer pushes appear via Tauri events but not in sync_state`.
- New: `get_transcript_segments returns buffer contents during recording`.
- Manual: start a 10-minute recording, watch Settings → Cloud sync. `pending`
  count should not change during capture.

### Phase 2 — `transcript_document` plumbing (no behaviour change yet)

**Scope:** Add the document table and codec. Write the document from the
existing `transcript_segment` rows on finalize, but **keep** writing the
per-row entries too. Cloud still receives the old per-row rows.

1. Migration v21: create `transcript_document` table (§5.1).
2. New module `db::transcript_document` (read / write / rebuild_view).
3. New module `db::document_codec` (gzip + serde + schema versioning).
4. `ipc/recording.rs::stop_recording` and `post_meeting.rs::run_post_meeting`
   both call `transcript_document::write` *in addition to* their existing
   per-row inserts. The materialised-view rebuild is a no-op when the
   per-row rows are identical to what `rebuild_materialised_view` would
   produce (assert in debug builds; log a diff line if mismatched).
5. The materialised-view rebuild is **dry-run** (computes what would change
   but does not delete/insert) under a feature flag. Default off.

**Result:** Every new meeting now has a `transcript_document` row. Old
meetings get one on next read (lazy backfill, see §8). Cloud sync still uses
per-row.

**Migration:** v21 (table create). Idempotent. No data loss possible because
we're adding, not removing.

**Rollback:** Disable the new code path with a build-time feature flag
(`cargo build --no-default-features` style). The `transcript_document` table
sits unused.

**Tests:**
- `transcript_document::read after write returns the same json`.
- `document_codec round-trip (json → gzip → json) preserves equality`.
- `rebuild_materialised_view produces rows identical to live-path inserts` (a
  parameterised test that records both paths and diffs them).

### Phase 3 — Materialised-view rebuild (still no cloud change)

**Scope:** Make `transcript_document::write` the **sole** writer to
`transcript_segment` / `speaker` / `speaker_embedding`. The live finalize and
batch enhance paths write the document; the materialised view is rebuilt by
the document module.

1. Update `post_meeting.rs` and `batch_transcript_persist.rs` to call
   `transcript_document::write` only. Delete the direct
   `insert_transcript_segment(_streaming)?` calls.
2. Update `ipc/recording.rs::stop_recording` finalize thread similarly.
3. Mark `insert_transcript_segment_streaming` / `insert_speaker_streaming` as
   `pub(crate)` and only call from `db::materialised_view`.
4. `materialised_view::rebuild_for_meeting(meeting_id)` is the only path that
   writes to `transcript_segment` / `speaker` / `speaker_embedding`. It does
   so inside a transaction and calls `sync_purge_meeting_scope` first to drop
   any per-row `sync_state` entries the old code created.
5. New invariant (debug-asserted): after `rebuild_for_meeting`, no row in
   `sync_state` has `table_name IN ('transcript_segment', 'speaker',
   'speaker_embedding')` for that `meeting_id`.

**Result:** All transcript writes go through documents locally. Per-row
`sync_state` entries for transcript / speaker / speaker_embedding stop being
created. Cloud sync still has the old per-row rows; they will be replaced in
phase 4.

**Migration:** None (schema change was in phase 2).

**Rollback:** Revert the PR. The `transcript_document` rows are still being
written (carried over from phase 2), so re-running phase 3 later is safe.

**Tests:**
- `phase3: editing a speaker name enqueues only TranscriptDocument, never speaker`.
- `phase3: batch enhance enqueues only TranscriptDocument`.
- `phase3: get_transcript_segments returns the same rows post-rebuild`.
- Manual: 10-minute meeting + manual batch enhance + rename a speaker. Verify
  Settings → Cloud sync shows 1 outstanding change (the document), not 720.

### Phase 4 — Cutover: switch cloud sync to documents

**Scope:** Cloud now syncs `transcript_document`, not `transcript_segment`.
This is the user-visible win.

1. Apply the new Turso schema (`docs/sql/turso-baseline-schema.sql` updated
   with the three new tables). For existing Turso DBs operators run the
   migration script `docs/sql/turso-migration-0015.sql`:
   ```sql
   CREATE TABLE transcript_document (…);          -- as §5.5
   CREATE TABLE summary_document (…);
   CREATE TABLE private_notes_document (…);
   CREATE INDEX …
   -- (leave existing per-row tables in place for now)
   ```
2. Rust: extend `sync::SyncPushTable` with `TranscriptDocument`,
   `SummaryDocument`, `PrivateNotesDocument`. Update
   `SYNC_STATE_CLAIM_ORDER_BY` to include them in dependency order (parent
   meeting → recording → document).
3. Rust: implement `turso::upsert_transcript_document_remote`,
   `turso::upsert_summary_document_remote`,
   `turso::upsert_private_notes_document_remote`. They use the conditional
   `INSERT OR REPLACE … WHERE NOT EXISTS (… row_version >= ?)` pattern from
   §6.4.
4. Rust: implement `pull_tick::pull_transcript_documents`,
   `pull_tick::pull_summary_documents`,
   `pull_tick::pull_private_notes_documents`. Each pulled document is applied
   via `transcript_document::apply_pulled` which writes the row + rebuilds
   the local materialised view.
5. Rust: **stop enqueueing** `transcript_segment`, `speaker`,
   `speaker_embedding`, `summary`, `summary_section`, `summary_action_item`,
   `summary_timestamp`, `private_note` for cloud push. Remove their variants
   from `SyncPushTable`.
6. Migration v22 on the local DB: one-shot
   `DELETE FROM sync_state WHERE table_name IN ('transcript_segment',
   'speaker', 'speaker_embedding', 'summary', 'summary_section',
   'summary_action_item', 'summary_timestamp', 'private_note');`
7. Migration v22 also: backfill `summary_document` and
   `private_notes_document` for all meetings that have summary rows / notes
   but no document yet (one-shot SELECT-and-INSERT inside the migration).
   Existing `transcript_document` rows from phase 2 are already there for new
   meetings; meetings created **before** phase 2 are backfilled here too.

**Result:** Cloud sync ships ONE document per meeting. Pending queue per
meeting drops from ~720 to 1.

**Migration:** v22 on local. Cloud DB migration script run by operators.

**Cloud rollback:** The old per-row tables (`transcript_segment`, etc.) still
exist on Turso, they're just no longer being pushed to or pulled from. A
desktop build from before phase 4 will still see and sync them; a build from
phase 4+ will not. This means you can downgrade a desktop install without
losing data — at the cost of any document-only edits made after upgrade.

**Tests:**
- `phase4: pushing a transcript_document succeeds and remote row_version increments`.
- `phase4: concurrent edit on device A and B converges to higher row_version (LWW)`.
- `phase4: conflict-then-replay applies pending edits in id order`.
- `phase4: pulling a transcript_document rebuilds segment view exactly`.
- Manual end-to-end: install on Mac A, record + edit speaker, install on Mac B,
  pull, verify the speaker name appears on B.

### Phase 5 — Cleanup (one release later)

**Scope:** Drop the old per-row Turso tables.

1. After at least one release where no desktop client still writes the old
   tables (telemetry / operator confirmation).
2. Run `docs/sql/turso-cleanup-0015.sql`:
   ```sql
   DROP INDEX IF EXISTS idx_ts_meeting_start;
   DROP INDEX IF EXISTS idx_ts_meeting_created;
   DROP INDEX IF EXISTS idx_ts_meeting_speaker_updated;
   DROP INDEX IF EXISTS idx_ts_speaker;
   DROP INDEX IF EXISTS idx_speaker_meeting;
   DROP INDEX IF EXISTS idx_summary_meeting_created;
   DROP INDEX IF EXISTS idx_summary_section_summary;
   DROP INDEX IF EXISTS idx_summary_action_item_summary;
   DROP INDEX IF EXISTS idx_summary_timestamp_summary;
   DROP INDEX IF EXISTS idx_private_note_segment;
   DROP INDEX IF EXISTS idx_private_note_meeting;
   DROP TABLE IF EXISTS private_note;
   DROP TABLE IF EXISTS summary_timestamp;
   DROP TABLE IF EXISTS summary_action_item;
   DROP TABLE IF EXISTS summary_section;
   DROP TABLE IF EXISTS summary;
   DROP TABLE IF EXISTS speaker_embedding;
   DROP TABLE IF EXISTS transcript_segment;
   DROP TABLE IF EXISTS speaker;
   ```
3. Update `docs/sql/turso-baseline-schema.sql` to reflect the final state (no
   per-row transcript / summary / note tables).
4. Local SQLite keeps these tables forever — they are still the materialised
   view that the IPC layer reads.

**Result:** Turso has only meeting / recording / voice-library / device /
three document tables. Cloud row count for a 1,000-meeting user drops from
~720,000 to ~5,000.

**Migration:** Cloud DROPs are destructive but only against tables that the
new client no longer reads or writes.

**Rollback:** Restore from Turso snapshot if needed. Once Phase 5 is shipped,
downgrading the desktop build below phase 4 is no longer supported.

---

## 8. Migration mechanics on existing libraries

Lazy backfill (per meeting, on first read after upgrade):

```rust
fn ensure_transcript_document_for_meeting(meeting_id: &str) -> Result<(), DbError> {
    if transcript_document::document_exists(meeting_id)? {
        return Ok(());
    }
    let segments = legacy::read_transcript_segments(meeting_id)?;
    let speakers = legacy::read_speakers(meeting_id)?;
    let embeddings = legacy::read_speaker_embeddings(meeting_id)?;
    if segments.is_empty() && speakers.is_empty() {
        return Ok(());                       // nothing to capture; skip
    }
    let doc = TranscriptJson::from_legacy(segments, speakers, embeddings);
    transcript_document::write(meeting_id, &doc)?;   // enqueues for push
    Ok(())
}
```

Triggered from:
- `ipc::pipeline::get_summary` — after fetching summary, ensure transcript
  document exists for the meeting being viewed.
- `ipc::transcription::get_transcript_segments` — same.
- `sync::pull_tick` — for every meeting pulled.
- Plus a bounded background sweep on app start: pick up to 50 meetings
  without a transcript document, ensure them, repeat every 5 s until done.

Same pattern for `summary_document` and `private_notes_document`.

After backfill, a one-shot `M22_CLEANUP` migration deletes the now-redundant
per-row `sync_state` rows:

```sql
DELETE FROM sync_state
 WHERE table_name IN ('transcript_segment','speaker','speaker_embedding',
                      'summary','summary_section','summary_action_item',
                      'summary_timestamp','private_note');
```

This is safe because Phase 3 has already ensured no new per-row entries are
written. Any stragglers (e.g. installs that upgraded from very old versions)
are dropped here.

---

## 9. UX implications

### 9.1 The "Cloud sync" panel

The Settings → Cloud sync panel (rewritten in the previous redesign) needs
one small copy update: "Last sync" reflects the document push, not per-row.
The technical-details disclosure starts showing **document** counts:

| Old | New |
|---|---|
| Outstanding changes (queue rows) | Outstanding documents to upload |
| Queue total | Total documents tracked |

This is honest about what's actually moving across the wire and gives the
user a sense of "1 meeting = ~1 push" instead of "1 meeting = hundreds of
pushes".

### 9.2 First-pull experience

When a user signs into a fresh install, the worker pulls **one document per
meeting**. A 1,000-meeting library transfers as 1,000 rows × ~30 KB =
~30 MB. The same library under brief 0014 would have transferred ~720,000
rows totalling ~150 MB. Sign-in to library-visible time drops from several
minutes to a few seconds, plus the per-meeting materialised-view rebuild
(parallelisable but serial today).

### 9.3 Recording UI

Live transcript view continues to scroll segment-by-segment as Speechmatics /
whisper produce them. The implementation reads from `LiveTranscriptBuffer`
instead of polling the DB, so the live view becomes **faster** (no SQLite
mutex contention with the audio thread).

---

## 10. Risks and tradeoffs

| Risk | Mitigation |
|---|---|
| Crash during recording loses live transcript (no DB persistence). | The encrypted WAV is on disk; on next launch the user re-runs batch enhance and gets a transcript. The brief 0014 §E "audio_on_other_device" UX already exists for the "audio lost" edge. Crash mid-recording was already a degraded state before this change. |
| Whole-document conflict resolution is coarser than per-field. | The replay log (§6.3 / §5.7) preserves user edits across pulls. The two genuinely per-field rules from brief 0014 §D.3 (`summary_section.manually_edited_at`, `transcript_segment.speaker_id.match_source`) become document-internal merges in `sync::conflict.rs`, fully unit-tested. |
| Document writes are not partial — editing one segment rewrites the whole document. | A 30 KB write is microseconds locally and one ~10 KB push to Turso (gzip + libsql framing). Net less work than today's per-row scatter writes. |
| Materialised view rebuild on every pull is O(N) per meeting. | Rebuild is per-meeting and runs only when a document is pulled or written. For a 1-hour meeting with 720 segments this is a single transaction, ~20 ms on the test laptop. |
| Backfill produces a spike of pushes when an upgraded install first runs. | The bounded background sweep (50 meetings per cycle) caps the push rate. The user sees "Syncing N documents…" instead of a frozen UI. |
| Operator runbook gets longer (Turso migration script). | One script per phase, idempotent, in `docs/sql/`. Documented in `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`. |
| The replay log can grow if pushes keep failing. | Cap at 100 entries per meeting; older entries dropped with a warning. In practice pushes only fail transiently. |

---

## 11. Testing plan

Each phase ships with:

**Unit tests** (Rust, in-module):
- `document_codec`: round-trip JSON / gzip / size accounting.
- `transcript_document`: write + read + materialised-view rebuild equality.
- `summary_document`: same.
- `private_notes_document`: same.
- `sync::conflict`: 12 LWW scenarios incl. mixed-edit replay.
- `live_buffer`: snapshot consistency under concurrent push + read.

**Integration tests** (Rust, against an in-memory SQLite + in-process libsql
mock):
- End-to-end: record live → flush document → batch enhance overwrites
  document → cloud pull simulates remote update → conflict + replay.
- Migration v21 / v22 from a fixture database captured from a brief-0014
  install. Verify all transcripts survive.
- Phase 4 push: claim batch → push document → assert one row in remote per
  meeting.

**Frontend tests** (Vitest):
- `useTranscript` hook returns same shape after rewrite (the materialised
  view is unchanged in shape).
- Settings → Cloud sync technical-details copy updates.

**Manual end-to-end** before each phase ships:
- Mac primary + Mac secondary install.
- Record 10-minute meeting on primary.
- Sign in on secondary, observe pull.
- Edit speaker on secondary while primary is offline.
- Re-batch on primary.
- Both should converge to the higher `row_version`.

---

## 12. Operator / docs changes

- New section in `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`:
  "Migrating an existing Turso DB to the document model" (Phase 4 script).
- Add `docs/sql/turso-migration-0015.sql` and
  `docs/sql/turso-cleanup-0015.sql`.
- Update `docs/sql/turso-baseline-schema.sql` after Phase 4 ships.
- Add `briefs/0015-cloud-sync-document-model.md` (this file).
- Annotate `briefs/0014-cloud-sync-and-profiles.md` with a "Superseded for
  transcript / summary / notes by brief 0015" note at the top of §B and §D.

---

## 13. Order of execution / acceptance gates

1. **PR 1 (Phase 1):** live buffer + recording finalize. Acceptance: 10-min
   recording shows zero `sync_state` enqueues for `transcript_segment` during
   capture. Existing IPC tests pass. ~2 days.
2. **PR 2 (Phase 2):** transcript_document table + codec + dual-write.
   Acceptance: every new meeting has a `transcript_document` row matching its
   `transcript_segment` rows byte-for-byte after rebuild. ~2 days.
3. **PR 3 (Phase 3):** materialised view is sole writer to per-row tables.
   Acceptance: editing a speaker enqueues exactly one document, not 720+
   per-row rows. ~2 days.
4. **PR 4 (Phase 4):** cloud cutover. New Turso tables, new push/pull,
   removed per-row push paths. Acceptance: cross-device sync round-trip in
   < 5 s for a fresh meeting. Cloud row count per meeting = 1 transcript + 1
   summary + 1 notes (if present). ~3 days.
5. **PR 5 (Phase 5):** drop dead Turso tables. Acceptance: clean Turso baseline
   schema applies to a fresh DB and matches a migrated DB. ~0.5 days.

Total: ~10 working days end-to-end. Each PR is independently shippable; the
desktop build remains usable between phases (no half-finished UX).
