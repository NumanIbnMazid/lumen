# LUM-0169 — Custom-template section headings render with the internal hint appended

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #210
**Landed:**
**Related:** `docs/project/handoffs/session7/W20-summary-real-meetings.md`, LUM-0083, LUM-0167

## Problem

A user-defined custom recap template stores a short section `title` and a separate `details`
hint. `build_instructions_from_custom_template` emits each section into the prompt as
`format!("{}. {title} — {details}", n)` (`ipc/recap_summary.rs:216`). Because a custom
template supplies **no** byte-exact TEMPLATE SECTION CONTRACT — `builtin_template_section_contract`
returns `None` for any `custom:` id (`recap_summary.rs:110-112`) — the model treats that whole
concatenated string as the section title and returns it verbatim.

`run_recap_and_persist` stores `out.sections[].title` unchanged, so this is what the user sees
as their heading:

> `Integration approach agreed — How the bulk and status APIs will be integrated, and what pattern was chosen.`
> `Budget approved and dollar amounts — Every budget figure approved in this meeting, with the exact amount and the person who approved it.`

The user typed "Integration approach agreed" as the title; the rest was a private authoring
hint. Reproduced on **9/9 sections across 3 generations** against real meeting `0e2e0bee`.

The custom-template feature shipped in `28e5da4` and had never been exercised end to end.

## Goals

- A custom section heading is exactly the `title` the user typed.

## Non-goals

- Adding a full section contract for custom templates (LUM-0167 covers the evidence-guard gap).

## Scope

### In scope

- Separate the title from the hint in the prompt so the model cannot merge them.
- Reconcile returned section titles against the user's stored titles before persisting.

### Out of scope

- Custom-template UI changes.

## Implementation plan

- `apps/desktop/src-tauri/src/ipc/recap_summary.rs:206-220` — emit the title as a quoted,
  byte-exact string on its own and the hint on a separate labelled line, mirroring
  `format_manifest_contract`'s shape.
- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — map returned sections back onto
  the user's stored titles for `custom:` templates.

## Data model / migrations

None.

## Acceptance criteria

- [ ] For a custom template, every persisted `summary_section.title` equals the user's stored
      section title byte-for-byte.
- [ ] Section order still follows the group ordering `build_instructions_from_custom_template` defines.

## Verification

- [ ] `cargo test -p lumen --bins` (bare).
- [ ] Replay via `post_meeting.rs :: w20_real_meeting_recap` with `W20_TEMPLATE=custom:<id>`
      and `W20_CUSTOM=<template json>`.

## Risks / edge cases

- Two custom sections with the same title — reconcile by index, not by title alone.
- Recap output language ≠ English: the model may translate the heading, so reconciliation must
  be positional.

## Notes / updates

- 2026-07-29 — Found while measuring the custom path against a real meeting. Same run produced
  the reassuring result that the model **honestly left all three unsupported sections empty
  (9/9)** even when the hints actively invited invention, so this is a rendering defect, not a
  grounding one. `summary_section.content` is `LZ1:`-compressed — decode with
  `scripts/transcription-qa/score-native-recap.mjs` before inspecting it.
