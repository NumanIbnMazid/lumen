# LUM-0054 — Persist per-meeting transcription + detected language

**Status:** In Review  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-06  
**Updated:** 2026-08-19
**Issue:** #94
**Landed:** commits 41b65f1, 98bf28c, 789b8ff, 4001a17 (merged to `main`)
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
- [x] A meeting recorded with a manual language shows that language on detail regardless of the
      current setting. _(Code complete: declared written at record-start from settings; chip reads the
      persisted value, not the live setting. Live-QA confirmation pending.)_
- [x] An `auto` meeting shows "Auto · <detected>" once detection resolved. _(Code complete: detected
      written post-meeting from Speechmatics metadata; chip renders "Auto · <detected>". Live-QA pending.)_
- [x] Rust + desktop typecheck/tests green.

## Notes / updates
- 2026-07-06 — Created from LUM-0034 phase D scope discovery (meeting record lacks a language field).
- 2026-07-06 — Slice 1 landed (9ac2c99): `declared_language` + `detected_language` columns on the
  `meeting` table (fresh SCHEMA + idempotent ALTER migration), mirrored in the Turso bootstrap
  schema; `set_meeting_languages` / `meeting_languages` DB accessors + round-trip unit test.
- 2026-07-06 — Slice 2(c) landed (98bf28c): both fields on `MeetingRow` (optional camelCase) threaded
  through all 4 query sites (list/search/get/list_trashed); read-model test extended.
- 2026-07-06 — Slice 2(a/b) landed (41b65f1): `declared_language` written at record-start from
  `settings.transcription_language`; `detected_language` written post-meeting from the Speechmatics
  language-identification metadata (preserving declared). The full storage→read-model→write path is
  live; recorded meetings now carry real language data.
- 2026-07-06 — Slice 3 landed (789b8ff): `LanguageChip` placed in the SessionDetail meta row
  (`declaredLanguage`/`detectedLanguage` added to the `SessionRow` TS type). Renders manual language,
  "Auto · <detected>", or nothing for legacy meetings. Chip is token-themed → theme parity is
  automatic. Desktop typecheck + LanguageChip tests green. → **In Review**: all acceptance criteria
  met in code; the only remaining step is a live-QA pass (record a manual + an auto meeting, confirm
  the chip) — that needs real audio (owner-gated per LUM-0032).
- 2026-07-06 — Optional follow-up landed (4001a17): Meetings Library language filter (client-side,
  no new query) + `LanguageChip` on each session card. Filter/derivation extracted to a pure
  `sessionLanguageFilter` lib with 7 unit tests. Feature scope now fully built; still In Review
  pending the same live-QA pass.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
