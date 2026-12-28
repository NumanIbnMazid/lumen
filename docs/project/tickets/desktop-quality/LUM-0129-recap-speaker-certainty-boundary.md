# LUM-0129 — Keep internal speaker clusters out of recaps and session titles

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #170
**Related:** LUM-0103, LUM-0115, LUM-0118, LUM-0128,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

A fresh native Speechmatics replay of the registered one-reader severe adverse
fixture persisted one provisional and two durable anonymous acoustic clusters.
The first automatic recap renamed the meeting to `Fragmentary dialogue among
A1, A2, and A3`.

`A1`–`A3` are internal local acoustic cluster labels, not people. The title
leaked implementation detail, asserted a multi-person dialogue that did not
occur, and contradicted the terminal UI projection. LUM-0128 fixed this
certainty boundary for Assistant context, but the post-meeting recap builder
still sends raw database labels to the model.

## Goals

- Never expose raw anonymous/provisional cluster labels to recap generation.
- Preserve confirmed human names and distinguish durable anonymous turns
  without claiming identity.
- Tell the recap model that uncertainty markers cannot prove participant count
  or support a participant-based session title.

## Non-goals

- Merging the two durable acoustic clusters from the severe fixture; that
  precision/recall problem remains under LUM-0103.
- Treating provider labels as cross-session identity.

## User stories

- As a meeting owner, I want generated titles and recaps to use only trustworthy
  identity information, so I do not mistake internal cluster IDs for people.

## Scope

### In scope

- Certainty-aware speaker labels in both live-transcript and batch-transcript
  recap preparation paths.
- Prompt rules forbidding participant-count/title claims based only on
  unidentified markers.
- A deterministic output boundary that rejects both uncertainty markers and
  multi-party title framing when every transcript speaker is unidentified.
- Regression tests for provisional, durable anonymous, manual, and
  voice-library speakers.
- Native re-generation against the exact adverse replay.

### Out of scope

- Acoustic clustering thresholds or automatic merges.
- Assistant context, already covered by LUM-0128.

## Implementation plan

- `apps/desktop/src-tauri/src/post_meeting.rs` — replace raw-label fallback
  with recap-safe, certainty-aware display labels for both database and batch
  transcript paths.
- `apps/desktop/src-tauri/prompts/summarize/json_contract.md` — define
  unidentified markers as uncertainty rather than identity or participant-count
  evidence.
- Add focused Rust regressions around the post-meeting label projection.

## Data model / migrations

None.

## Acceptance criteria

- [x] Provisional labels such as `A1` never enter recap transcript context.
- [x] Durable anonymous speakers use stable human-readable uncertainty labels,
  never raw cluster IDs.
- [x] Confirmed human names remain available.
- [x] Recap/session titles never use internal cluster IDs or infer participant
  count solely from uncertainty markers.
- [x] When every transcript speaker is unidentified, recap/session titles do
  not call the source a dialogue, conversation, or exchange in any recap prose
  language exposed by desktop settings.
- [x] Exact native adverse re-generation no longer produces the leaked title.

## Verification

- [x] Focused post-meeting Rust tests pass.
- [x] Full relevant Rust suite passes.
- [x] Native exact-fixture recap title/content inspection passes.

## Risks / edge cases

- Collapsing every anonymous turn can hide useful turn boundaries. Durable
  anonymous speakers therefore receive numbered uncertainty labels, while
  provisional fragments stay unnumbered.
- The model may still infer a dialogue from turn structure. The prompt must
  explicitly forbid participant-count/title claims from uncertainty labels.
  Output validation must enforce the same boundary because prompt-only
  compliance is not a safety mechanism.

## Notes / updates

- 2026-07-26 — Reproduced in isolated root
  `/tmp/lumen-adverse-native-speechmatics-8j9mxV`, meeting
  `<isolated-run-id>`. SQLite stored `A1` as provisional
  and durable `A2`/`A3`; UI exposed two speakers plus one unknown row. The
  automatic recap contained empty safe sections but its generated
  `session_list_title` leaked all three cluster labels and fabricated a
  multi-person dialogue.
- 2026-07-26 — The first Speechmatics replay after replacing raw labels proved
  prompt-only enforcement insufficient: the model generated `Unidentified
  speaker exchange excerpt`. A hard validator rejected uncertainty markers and
  one bounded repair produced the safe subject title `Fragmentary transcript
  excerpt showing an angry individual attempting to hide their face`, with all
  recap sections and actions empty. Meeting
  `<isolated-run-id>`, isolated root
  `/tmp/lumen-adverse-native-speechmatics-final-lSAIrB`.
- 2026-07-26 — Native ElevenLabs replay then exposed the remaining semantic
  form of the same defect. Although all four stored acoustic labels were
  unidentified (three provisional, one durable) and the terminal UI showed one
  speaker, the first recap titled the source `Bridge scene dialogue with
  Ricky`. The sections/actions were safely empty, but `dialogue` still promoted
  uncertain turn structure into a multi-person claim. Meeting
  `<isolated-run-id>`, isolated root
  `/tmp/lumen-adverse-native-elevenlabs-qnXcts`.
- 2026-07-26 — Added an identity-context output validator and regressions. It
  always rejects uncertainty markers in titles and, when every transcript
  label is unidentified, also rejects the words `dialogue`, `conversation`,
  and `exchange`. Focused recap tests pass 11/11. Regenerating the first
  ElevenLabs transcript produced `Fragmentary meeting transcript`; a completely
  fresh rebuilt ElevenLabs replay then automatically persisted the safe meeting
  title `Bridge reflection scene` and rendered one terminal speaker. Meeting
  `<isolated-run-id>`, isolated root
  `/tmp/lumen-adverse-native-elevenlabs-final-jO05dW`. The recap still repeated
  transcript-level ASR errors with valid citations; that separate
  transcript-reliability boundary is filed as LUM-0130.
- 2026-07-26 — Final regression gate passed: 757 Rust tests passed with 10
  environment/real-audio tests ignored; 1,515 JS/TS tests passed with the one
  expected credentialed provider evaluation skipped; typecheck passed 14/14.
- 2026-07-26 — Final staff review caught an English-only hole in the semantic
  title validator. The deterministic term boundary now covers all 11 recap
  prose languages exposed by desktop settings; regressions include English,
  Spanish, Bengali, Japanese, Arabic, and Russian examples.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
