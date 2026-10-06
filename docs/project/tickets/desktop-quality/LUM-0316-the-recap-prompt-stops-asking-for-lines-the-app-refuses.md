# LUM-0316 — The recap prompt stops asking for lines the app refuses

**Status:** In Progress
**Issue:** #489
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0298, LUM-0172, LUM-0173

## Problem

The shared recap instructions (`apps/desktop/src-tauri/prompts/summarize/json_contract.md`) tell the
model to omit the citation on a high-level summary line, a header gloss or a meta observation ("A
bullet without a citation is correct and expected"), and allow an action item implied across the
meeting to go uncited. The built-in recap templates ask for evidence on every factual claim
(`apps/desktop/src-tauri/src/ipc/recap_summary.rs`), and the desktop's validator
(`apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs`) refuses every uncited section point and
every uncited action item.

So the model is asked for lines the app then refuses. Measured for LUM-0298: about 13% of first
answers (4 of 30) are refused for missing citations and cost one extra repair call (about 20 s at
`low` effort). Since PR #488 a recap is kept when only a framing sentence was uncited, but one with
a whole uncited section is still lost if the repair fails too.

**User impact:** slower recaps, and occasionally a recap that fails after the meeting ("Recap
remained invalid after one bounded repair attempt"), the owner's main recap complaint.

## Goals

The model is told the same rule the app checks, so first answers stop being refused for missing
citations, without the recap inventing or losing facts.

## Scope

### In scope

- Align the shared instructions with the built-in templates' evidence rule: every section point and
  every action item ends with its own citation, and there are no uncited summary or meta lines.
- Measure before and after on real gateway recaps before anything ships.

### Out of scope

- Changing the validator or the repair.
- Custom templates (they have no section contract and are not checked this way).
- Recap quality beyond these refusals (LUM-0140, LUM-0172, LUM-0173).

## Plan

1. Write the aligned instruction in `json_contract.md` (and anything that repeats the old rule),
   keeping the custom-template path's behavior.
2. Measure with the run-local recap probe against the real gateway, on the registered five-voice
   fixture and the public AMI meeting, same requests before and after: first answers refused by the
   desktop's rules, and a quality read (decisions, action items, numbers, key facts) against what
   the sources say.
3. Ship only if refusals drop and quality holds; tests for the prompt text; a native check.

## Acceptance criteria

1. On about 20 real gateway recaps, before and after on the same requests: first answers refused for
   missing citations drop, and recap quality holds (no invented action items, decisions or numbers;
   the key facts kept).
2. No prompt change ships unless 1 holds.
3. Recap prompt tests pass, and the native lane saves a complete recap.

## Verification

The run-local recap probe with the desktop's validator rules; the recap prompt tests
(`cargo test --bin lumen -- recap`); a native check (driven native core lane).

## Notes

2026-10-06 — Opened from LUM-0298's independent review (PR #488), which found the instruction
behind the measured refusals. The owner chose "Measure a prompt fix next": align the instruction
and measure it on about 20 real gateway recaps first (a few cents); no prompt change ships unless
refusals drop and quality holds. Capabilities: writing-for-humans for the instruction text the model
and the reader see; an independent reviewer agent before anything merges; no other skill applies to
a prompt-text change.
