# LUM-0131 — Live provider model-control tokens reach the saved transcript

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #172
**Related:** LUM-0088, LUM-0115, LUM-0118, LUM-0123, LUM-0130,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

The rebuilt-bundle native schema-v3 acceptance run through the managed
ElevenLabs live route persisted a final transcript segment whose text is
literally `<|en|>` — a Whisper-style model control token, not speech. It landed
at 218,919–218,940 ms with `speaker_id NULL`, and the same string was retained
as a schema-v3 `lexical_evidence` unit.

Because it is an ordinary durable segment it is visible in the product
transcript, is included in export output, is fed to recap and Assistant prompts
as if it were spoken content, and pollutes both the segment-mean confidence and
the raw lexical-evidence record that LUM-0130 calibration will consume.

Evidence: meeting `<isolated-run-id>`, isolated root
`/tmp/lumen-v3-elevenlabs-vlu9n0`, document `/tmp/lumen-v3-artifacts/doc-elevenlabs.json`.

An end user sees machine noise inside their meeting record. A privacy- or
accuracy-sensitive user reasonably reads that as the product inventing text.

## Goals

- Never persist, display, export, or cite a provider model-control token as
  transcript content or as lexical evidence.
- Keep the rule conservative enough that genuine speech is never removed.
- Apply the rule on every path where a live provider's rendered text enters the
  transcript, not only on the one adapter that reproduced it.

## Non-goals

- General profanity, disfluency, or filler-word filtering.
- Rewriting or normalizing legitimate provider punctuation and casing.
- Changing speaker attribution policy (tracked by LUM-0133).

## User stories

- As any user, I want my transcript to contain only what was said, so the
  record I export or share is trustworthy.
- As a user asking the Assistant a question, I do not want a model control
  token treated as meeting evidence.

## Scope

### In scope

- A shared, bounded sanitizer for provider-rendered live transcript text and
  lexical units.
- Wiring it into the ElevenLabs partial and committed paths, the normalized
  relay final/partial paths, and the direct Soniox and Speechmatics unit paths.
- Dropping a unit whose entire text is a control token, and dropping a segment
  that has no content left after sanitization.

### Out of scope

- Batch (`speechmatics_batch`) transcripts, which have not reproduced this.
- Retroactive cleanup of already-persisted segments.

## Implementation plan

- `apps/desktop/src-tauri/src/transcription/live_common.rs` — add
  `sanitize_provider_transcript_text` and `is_provider_control_token`, the
  single place both segment text and lexical units go through.
- `apps/desktop/src-tauri/src/transcription/elevenlabs.rs` — sanitize the
  partial `text` (`receive_loop` partial branch) and, in
  `parse_committed_segment`, sanitize the segment text and drop control-token
  words before they become `TimedWord`s, so they never reach
  `lexical_evidence()`, `confidence()`, or `split_committed_segment_by_speaker`.
- `apps/desktop/src-tauri/src/transcription/relay.rs` — same treatment for the
  normalized relay partial/final text and `lexicalEvidence` list.
- `apps/desktop/src-tauri/src/transcription/soniox.rs`,
  `apps/desktop/src-tauri/src/transcription/speechmatics.rs` — defensive unit
  filtering so a future model change cannot reintroduce the leak.

## Data model / migrations

None.

## Acceptance criteria

- [x] A committed ElevenLabs final containing a `<|…|>` control token persists
      neither the token in segment text nor a lexical unit for it.
- [x] A committed final whose only content is a control token produces no
      durable segment at all.
- [x] Legitimate text containing `<`, `|`, or `>` in ordinary speech is
      preserved unchanged.
- [x] The normalized relay path applies the identical rule.
- [x] Direct Soniox and Speechmatics unit paths reject a control-token unit.
- [x] Sanitization runs before confidence and speaker attribution, so a control
      token can no longer force a `NULL`-speaker turn split.

## Verification

- [x] Focused Rust suites for ElevenLabs, relay, Soniox, Speechmatics, and
      `live_common` pass: `transcription::` 94/94.
- [x] Full desktop Rust suite passes: 793 passed, 10 ignored, zero failed with
      one test thread.
- [x] A repeat native ElevenLabs replay persists no control-token segment.

## Risks / edge cases

- Over-broad stripping would delete real speech. The matcher is deliberately
  narrow: a `<|…|>` wrapper whose interior is non-empty, whitespace-free, and
  bounded in length. A speaker saying "less than" is transcribed as words and
  is unaffected.
- Removing a unit changes segment-mean confidence. That is correct: a control
  token was never a lexical observation.
- Dropping a whole segment must not break the completion/coverage evidence
  contract, which is derived from audio cursors rather than segment count.

## Notes / updates

- 2026-07-26 — Found during the LUM-0130 rebuilt-bundle native acceptance
  matrix. No special-token sanitization exists today in `elevenlabs.rs`,
  `live_common.rs`, `live_transcript_buffer.rs`, `relay.rs`, `soniox.rs`, or
  `speechmatics.rs`; the buffer's existing unit filter is purely structural
  (non-blank, ≤128 chars, ordered span, finite score, ≤512 per segment), all of
  which `<|en|>` satisfies.
- 2026-07-26 — The `NULL` speaker is a downstream symptom, not a separate bug:
  `split_committed_segment_by_speaker` treats a word as boundary-neutral only
  when it has no alphanumeric characters, and `<|en|>` contains `e` and `n`, so
  it refused to inherit the neighbouring speaker and forced a turn split.
- 2026-07-26 — Implemented. `live_common::is_provider_control_token` matches only
  a `<|…|>` wrapper whose interior is non-empty, whitespace-free, free of nested
  delimiters, and at most 32 characters;
  `live_common::sanitize_provider_transcript_text` returns its input byte for
  byte when no such token is present, so ordinary spacing survives untouched.
  `parse_committed_segment` sanitizes the segment text and drops control-token
  words before any `TimedWord` exists, which is why lexical evidence, the segment
  mean, and the per-word speaker split are all clean at once. The relay applies
  the same rule on partial text, final text, and each normalized
  `lexicalEvidence` unit; Soniox and Speechmatics reject control-token units
  defensively.
- 2026-07-26 — Post-fix native ElevenLabs replay of the registered three-reader
  fixture in a fresh isolated root `/tmp/lumen-v3-el-postfix-oIwWxD`, meeting
  `<isolated-run-id>`: 17/17 schema-v3 assertions,
  **zero** segments matching `%<|%` in SQLite, zero occurrences in the persisted
  transcript document, and **zero** `NULL`-speaker segments (the pre-fix run had
  one of each). Accuracy improved rather than regressed: WER/CER moved from
  `0.0316/0.0142` to `0.0253/0.0114`.
- 2026-07-26 — Honest boundary: the token arrived once, late in a long silent
  tail, so a single native replay cannot prove absence. The regression value is
  in the unit tests; the native run proves the sanitizer does not damage normal
  transcription.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
