# Brief 0021 — Export: Transcript & Summary Formats

**Status:** In implementation  
**Date:** 2026-05-23  
**Author:** Numan Ibn Mazid

---

## Goal

Let users export the raw transcript and the AI-generated summary from a completed (or in-progress) session in common file formats, saving the file to a location of their choice via the native OS file picker.

---

## Scope

**In:**
- Transcript export: plain text (`.txt`), SubRip subtitles (`.srt`), Markdown (`.md`), JSON (`.json`)
- Summary export: plain text (`.txt`), Markdown (`.md`)
- Native OS "Save As" dialog (Tauri `save` dialog)
- Export log persisted to the existing `export_log` table
- Export menu accessible from the `SessionDetail` header (toolbar button)
- Works for both ended and live sessions (live sessions export whatever has been captured so far)

**Out:**
- PDF export (no pure-Rust PDF renderer without adding a heavy dependency; punted to Future work)
- DOCX / PPTX / EPUB (same reason)
- Batch export of multiple sessions at once
- Export via cloud / email

---

## Architecture decisions

### 1. All formatting happens in Rust

Transcript and summary text live in SQLite; the formatter reads from DB and writes a file.
This keeps the architecture consistent — no business logic in React. React calls `invoke('export_transcript', {...})` and Rust does the rest.

### 2. Tauri `dialog::save` for the file path

```rust
let path = app.dialog().file()
    .add_filter("Text", &["txt"])
    .set_file_name(&suggested_name)
    .blocking_save_file();
```

This is synchronous in the Tauri blocking context (IPC runs on a thread pool), so the UX
is: user clicks Export → OS file picker opens → they pick location → file written → success toast.

### 3. SRT format spec

SRT (SubRip) is a de-facto standard subtitle format:
```
1
00:00:01,200 --> 00:00:04,800
Speaker A: Hello, welcome to the meeting.

2
00:00:05,100 --> 00:00:09,300
Speaker B: Thanks for joining.
```
Timestamps come from `transcript_segment.start_ms / end_ms`.

### 4. JSON transcript format

Raw structured data for programmatic use:
```json
{
  "meeting_id": "...",
  "title": "...",
  "exported_at": "2026-05-23T10:00:00Z",
  "segments": [
    {"speaker": "Speaker A", "start_ms": 1200, "end_ms": 4800, "text": "Hello..."}
  ]
}
```

### 5. Export log

The existing `export_log` table stores every export:
```sql
-- already in schema:
-- format CHECK (format IN ('pdf','docx','pptx','md','txt','srt'))
-- Adding 'json' to the CHECK constraint in the SCHEMA (compatible change)
```

---

## Risks / open questions

- `export_log.format` CHECK constraint currently doesn't include `'json'`. We widen it in the SCHEMA.
- Live session export: segments may be actively inserting. We read a snapshot at export time; this is intentional.
- Empty transcript: we still write a valid (empty) file with a header comment.

---

## Task list

- [x] Rust: `ipc/export.rs` with `export_transcript` and `export_summary`
- [x] Rust: DB read helpers for transcript segments + summary markdown
- [x] Register IPC commands in `main.rs`
- [x] React: `ExportMenu.tsx` dropdown component
- [x] Wire `ExportMenu` into `SessionDetail` header toolbar
- [x] Update `PROGRESS.md`

---

## Future work

- PDF export via headless Chromium / system print API
- DOCX export
- Batch export via Sessions list
- Export with custom filename templates (`{title}-{date}.srt`)
