# Summarization phase — plan

## Existing docs & code

- **briefs/0004-summary-speakers.md** — original Phase 3: pyannote diarization (HF token), Claude/Ollama summarize, FTS + DB tables (`summary`, `summary_section`, `summary_timestamp`).
- **`POST /summarize`** (sidecar): templates `meeting`, `interview`, `lecture`, `standup`, `brainstorm`, `1on1`; providers `claude`, `ollama`.
- **`RecapTab`** was a stub; **`generate_summary` / `run_diarization`** existed as IPC but were **not** chained after **`stop_recording`**.
- **`hf_token`** is still passed to **`POST /diarize`** (pyannote). It is **not** used for LLM summaries. Keeping the field; settings copy clarifies **diarization only**.

## Phase 1 (this implementation)

### Product

1. **LLM providers**: Claude (Anthropic), **OpenAI (ChatGPT)**, **Google Gemini**, Ollama (local), **Deepgram** (optional: `summarize=v2` on prerecorded session audio — English-only; uses the same Deepgram API key as streaming transcription when configured).
2. **Settings**: API keys per provider, **summary language** (name + locale for prompt), **detail level** (concise | standard | detailed), **summary template id** (built-ins + presets below), optional **extra instructions** (free text appended to prompt).
3. **After meeting ends**: `run_meeting_followup(meeting_id, encrypted_path)` — optional HF diarization, then summarize (speaker labels richer when diarization ran).
4. **Events**: `post-processing-started`, `summarization-started`, existing `diarization-complete`, `summary-complete`; `summary-error` payload with message for UI.
5. **Summary UI** (session Summary tab): shimmer/phase text while generating; show title, sections, action items, key timestamps with **jump to transcript** (`/sessions/:id/echo?t=<ms>`); **Transcription timeline** — topic titles with **recording spans** (e.g. `Topic: 2:30 – 4:15`); title click scrolls the recap heading, timestamps open Echo (`docs/features/summary-topic-transcription-timeline.md`); **speaker chips** per section (from structured JSON); **transcript_evidence** in a modal via “context” icon; **copy** full summary; **language flags** dropdown for *next* regeneration (stored in settings); **inline markdown** edit per section (debounced save to DB).
6. **Built-in templates** (aligned with common meeting-note tools: agenda, decisions, actions, risks): `meeting`, `interview`, `lecture`, `standup`, `brainstorm`, `1on1`, `client`, `product`, `sales`, `engineering`, `weekly_sync`.

### Data model

- Migration **v6 → v7**: `summary_section` adds `speakers_json`, `anchor_time_s`, `transcript_context` (evidence text from model); expose `id` to the client for updates.
- Migration **v12 → v13**: `summary_section.end_time_s` stores the LLM topic **end** (seconds) when valid; **`anchor_time_s`** remains topic start / jump cue.
- LLM returns extended JSON (backward compatible): sections may include `speakers`, `start_time_s`, `end_time_s`, `transcript_evidence`; parser fills defaults when missing.

### Phase 2 (later)

- **Visual template builder**: user-defined templates as JSON/files (`sections[]` with title + prompt), meeting context blocks, versioning.
- **Re-generate summary** button with live template/language swap.
- **FTS**: index summary text incremental updates after edits.

## Research notes (compact)

- Typical meeting-notes apps (**Otter**, **Grain**, **Fathom**) structure output as: **Executive summary**, **Topics / Discussed**, **Decisions**, **Action items**, **Next steps**, **Owners** — our built-ins encode similar angles in prompt instructions per template id.
- **Detail level**: concise (~bullets), standard (balanced prose), detailed (more quotes and rationale) — enforced in system prompt wording.
