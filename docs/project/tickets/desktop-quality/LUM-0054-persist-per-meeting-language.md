# LUM-0054 — Persist per-meeting transcription + detected language

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-06  
**Updated:** 2026-07-06  
**Related:** `LUM-0051` (auto-detect), `LUM-0034` (LanguageChip placement), `LUM-0033` (sync plane)

## Problem

Discovered during LUM-0034 phase D: the desktop `meeting` table (and `SessionRow`) carry **no
language field**, so the `LanguageChip` (built, commit 5a4429b) can't be placed correctly on
session detail, and a language search-filter can't exist. Using the current global
`transcriptionLanguage` setting as a proxy would MISLABEL historical meetings (a meeting recorded
in Bengali would show whatever the setting is now). Correct behavior needs the language the meeting
actually used, plus the auto-detected language when `auto` was selected.

## Goals

- Persist per meeting: `declared_language` (what the user selected — a code or `auto`) and
  `detected_language` (resolved when auto-detection ran; nullable), set at recording start /
  post-meeting from the LUM-0051 batch response.
- Surface both on `SessionRow` so the UI (LanguageChip, filters) reads real data.
- Respect the LUM-0033 one-plane decision: new columns sync via the chosen plane; add to the
  Turso schema + the Postgres path per the migration sequence.

## Scope

### In scope
- `meeting` table: `declared_language TEXT`, `detected_language TEXT` (idempotent DDL + Turso schema).
- Write at recording start (declared, from settings) and post-meeting (detected, from batch resp).
- `SessionRow` fields + the Rust query that populates them; a Rust unit test.
- Then LUM-0034: place `<LanguageChip selected={declared} detected={detected} />` on session detail
  + optionally a language filter in the Meetings Library search.

### Out of scope
- Per-utterance language tagging.

## Acceptance criteria
- [ ] A meeting recorded with a manual language shows that language on detail regardless of the
      current setting.
- [ ] An `auto` meeting shows "Auto · <detected>" once detection resolved.
- [ ] Rust + desktop typecheck/tests green.

## Notes / updates
- 2026-07-06 — Created from LUM-0034 phase D scope discovery (meeting record lacks a language field).
- 2026-07-06 — Slice 1 landed (9ac2c99): `declared_language` + `detected_language` columns on the
  `meeting` table (fresh SCHEMA + idempotent ALTER migration), mirrored in the Turso bootstrap
  schema; `set_meeting_languages` / `meeting_languages` DB accessors + round-trip unit test. Blast
  radius kept minimal — the 4 `MeetingRow` SELECT sites and `SessionRow` are untouched (follow-up
  slice). **Next:** write `declared_language` at recording start (from settings), write
  `detected_language` post-meeting from the LUM-0051 batch response, then surface both on
  `SessionRow` and place the `LanguageChip` on session detail.
