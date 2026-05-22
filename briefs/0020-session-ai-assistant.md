# Brief 0020 — Session AI Assistant

**Status:** In implementation  
**Date:** 2026-05-23  
**Author:** Numan Ibn Mazid

---

## Goal

Add an in-app AI chat assistant scoped exclusively to the active meeting session. Users can ask questions ("What did I miss?", "Draft a follow-up email") and get answers grounded in the meeting transcript — during a live session or after it ends. Random off-topic queries are gracefully redirected.

---

## Scope

**In:**
- Sliding panel UI inside `SessionDetail` (live and ended sessions)
- System prompt anchors every answer to the current session's transcript
- Quick-question chips (4 pre-built prompts)
- Session mode badge: "Live" or "Ended"
- Caveat banner: assistant only has context from this single session
- Off-topic deflection message in-band (AI + prompt-level enforcement)
- New settings section for AI Assistant (model, Google API key)
- Chat history persisted in local SQLite `session_chat_message` table
- Google Gemini API via their OpenAI-compatible endpoint
- Default model: `gemini-2.5-flash-lite`

**Out:**
- Cross-session chat / knowledge base
- Cloud sync of chat messages (local-only for v1)
- Streaming token-by-token rendering (non-streaming first pass)
- Summarization model changes (that system stays as-is)
- Voice input into chat

---

## Architecture decisions

### 1. Chat API: Google Gemini via OpenAI-compatible endpoint

The existing summarization pipeline calls AssemblyAI's LLM Gateway (OpenAI-compatible).
Chat uses the same HTTP pattern but hits Google's Generative AI endpoint:

```
POST https://generativelanguage.googleapis.com/v1beta/openai/chat/completions
Authorization: Bearer <google_api_key>
Content-Type: application/json

{
  "model": "gemini-2.5-flash-lite",
  "messages": [...],
  "max_tokens": 1024
}
```

Key rule from architecture invariant §3: API calls stay in Rust, never from React directly.

### 2. DB storage

Chat messages are persisted in `session_chat_message` (local SQLite only — NOT synced
to Turso). This is intentional: chat is ephemeral working memory; cloud sync has its
own complexity budget.

Schema addition to `SCHEMA` in `db/mod.rs`:
```sql
CREATE TABLE IF NOT EXISTS session_chat_message (
    id          TEXT PRIMARY KEY,
    meeting_id  TEXT NOT NULL,
    role        TEXT NOT NULL CHECK(role IN ('user','assistant')),
    content     TEXT NOT NULL,
    model       TEXT,
    created_at  INTEGER NOT NULL  -- Unix ms
);
CREATE INDEX IF NOT EXISTS idx_chat_meeting
    ON session_chat_message(meeting_id, created_at);
```

No `user_id` / `row_version` / `deleted_at` — not a sync entity.

### 3. Non-blocking IPC + Tauri event

`send_chat_message` returns immediately (like `generate_summary`); the Rust worker
thread calls Gemini, then emits `chat-response` with `{meetingId, messageId, content, error}`.
The React hook listens for this event and updates local state + DB.

### 4. Transcript context

The worker reads all `transcript_segment` rows for the meeting from the DB (same path
as `generate_summary`). For live sessions this is a snapshot at call time. Transcript
text is formatted as `[MM:SS] Speaker: text` lines and injected into the system prompt.

### 5. UI: sliding side panel

A `SessionAssistant` panel slides in from the right over the session detail content
(not a full-screen modal). It is toggled via a button in the SessionDetail header.
The panel is not closeable mid-flight (while Gemini is responding).

---

## Settings additions

New fields in the Rust `Settings` struct and TS `Settings` interface:

| Field | Type | Default |
|---|---|---|
| `chatModel` | `string` | `"gemini-2.5-flash-lite"` |
| `googleApiKey` | `string \| null` | `null` |

New "AI Assistant" section in Settings → Recap tab (logically groups AI output options).

---

## Risks / open questions

- Google API key is stored plaintext in config.json like `assemblyAiApiKey`. This matches the existing pattern (keys are not in the OS keychain for the current implementation either). Acceptable for now.
- Transcript context window: Gemini Flash Lite supports 1M tokens so length is not a concern.
- If transcript is empty (live session just started), the assistant says so and asks the user to wait for more content.
- Off-topic: system prompt instructs the model to redirect. Belt-and-suspenders: we add a short preamble to the user turn reminding the model of the constraint.

---

## Task list

- [x] DB schema: `session_chat_message` table + index in SCHEMA
- [x] DB methods: `insert_chat_message`, `list_chat_messages_for_meeting`, `delete_chat_messages_for_meeting`
- [x] Settings Rust struct + TS interface: `chatModel`, `googleApiKey`
- [x] Settings UI: AI Assistant section in Settings → Recap tab
- [x] Rust: `session_chat_ai.rs` — Gemini call, system prompt, transcript formatting
- [x] Rust: `ipc/session_chat.rs` — `list_chat_messages`, `send_chat_message`
- [x] Register IPC commands in `main.rs`
- [x] React: `useSessionChat.ts` hook
- [x] React: `SessionAssistant.tsx` panel
- [x] Wire panel into `SessionDetail` header + layout
- [x] Update `PROGRESS.md` and `docs/04-DATABASE.md`

---

## Future work

- Streaming token rendering (SSE from Gemini)
- Cloud sync of chat history
- More AI providers (Anthropic, OpenAI) for chat backend
- AI-suggested follow-up questions after each answer
- "Copy answer" button on each message
