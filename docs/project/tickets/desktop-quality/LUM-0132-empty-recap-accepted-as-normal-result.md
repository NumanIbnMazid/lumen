# LUM-0132 — A recap with no supported content is shown as a normal result

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #173
**Related:** LUM-0115, LUM-0125, LUM-0129, LUM-0130,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

During the LUM-0130 native acceptance matrix, a clean 158-word transcript
(WER 0.0316, complete lexical evidence, three durable speakers) produced a recap
in which **every** section body was empty. The result was treated as success:
the `summary` row stored a title, every `summary_section` row stored empty
content, an OS notification said "Your AI recap is ready", and the Recap tab
rendered five bare headings — `At a glance`, `Commitments`, `Decisions`,
`Risks & open questions`, `Discussion` — with nothing under them, no error, no
explanation, and no retry prompt.

Evidence: meeting `<isolated-run-id>`, summary
`<isolated-run-id>`, recap model `gpt-5-nano` via
`assemblyai_llm_gateway`, isolated root `/tmp/lumen-v3-elevenlabs-vlu9n0`.

Root cause is a validator gap, not a transport or parse bug.
`validate_builtin_recap_output` enforces section count, exact titles, a per
section word **maximum**, citation validity for **non-empty** sections, and
action/timestamp anchor sanity. Nothing requires the response as a whole to
carry any content, and the evidence rule is explicitly skipped when a section is
empty. For the default `smart_recap` template every section is
`empty_behavior: "empty-string"`, so an all-empty response is fully conforming
and the existing one-shot repair never fires. Custom templates get no structural
validation at all, because the contract lookup returns `None` for `custom:` ids.

Two distinct user harms follow. A recap that could have been generated silently
is not, with no retry offered. And a recap that is *legitimately* empty — the
safe outcome LUM-0129 relies on for contentless audio — is indistinguishable
from a broken one.

## Goals

- Never present an all-empty recap as an ordinary successful result.
- Give the model one bounded chance to populate a recap when the transcript
  clearly had substance.
- Preserve LUM-0129's safe-abstention outcome: for genuinely contentless or
  unusable audio an empty recap must remain reachable — but explained.

## Non-goals

- Weakening any existing citation, identity-certainty, or template rule.
- Forcing content into sections the transcript cannot support.
- Introducing a user-facing accuracy score or a calibrated reliability band
  (LUM-0130 owns that).

## User stories

- As a user whose meeting transcribed correctly, I want a populated recap, or a
  clear failure I can retry — not five empty headings.
- As a user who recorded near-silence, I want the recap to tell me it had
  nothing to work from, so I do not think the feature is broken.

## Scope

### In scope

- An aggregate "no supported content" validation rule applied at the single
  validation entry point, so builtin **and** custom templates are covered.
- A new bounded validation class and a repair instruction for it.
- A substance condition so the rule cannot fire on genuinely contentless audio.
- An explicit, accessible UI state when a persisted recap has no supported
  content, replacing bare headings.

### Out of scope

- Replacing the string-matching validation classifier with a typed enum
  (tracked in LUM-0115 risks).
- Backfilling recaps already persisted with empty bodies.
- Multi-attempt retry policy beyond the existing single bounded repair.

## Implementation plan

- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — add
  `recap_has_supported_content`; call it from
  `parse_recap_json_response_with_contract_and_identity` so it also covers
  `custom:` templates; add `RecapValidationClass::NoSupportedContent` plus its
  repair instruction; thread a small transcript-substance signal from
  `summarize_transcript_via_assembly_gateway`.
- `apps/desktop/src/components/SessionRecapTab.tsx` — render an explicit
  "nothing could be summarized" state with a regenerate affordance when the
  persisted recap has no section content, no actions, and no timestamps.

## Data model / migrations

None.

## Acceptance criteria

- [x] A response whose sections, actions, and timestamps are all empty is
      rejected when the transcript was substantive, and gets exactly one
      bounded repair attempt.
- [x] The same response is still **accepted** when the transcript was not
      substantive, preserving LUM-0129's safe-abstention outcome.
- [x] The rule applies to custom templates, which previously bypassed all
      structural validation.
- [x] The new validation class carries no transcript or model text.
- [x] Existing citation, identity-certainty, word-maximum, and template-shape
      rules are unchanged and still pass.
- [x] A persisted recap with no supported content renders an explicit
      explanation and a regenerate control instead of bare headings.

## Verification

- [x] Focused Rust recap-validation suite passes 16/16, including a
      low-substance case that still permits an empty recap.
- [x] `SessionRecapTab` interaction tests cover the empty-content state: 5/5.
- [x] Full desktop Rust 793 passed / 10 ignored / zero failed; full JS/TS 1,522
      passed / one expected skip.

## Risks / edge cases

- **Direct conflict with LUM-0129.** An unconditional "empty ⇒ invalid" rule
  would loop on contentless audio and push the model toward fabrication. The
  substance condition is mandatory, and the regression suite must include a
  low-substance case that still permits empty.
- The substance threshold is a new knob. Keep it deliberately conservative and
  log the class so real repair rates are observable before it is tightened.
- Every newly invalid recap costs a second gateway call. Expect a measurable
  repair-rate increase on `gpt-5-nano`.
- Custom templates gain their first structural rejection path; users with very
  loose personal templates may see failures on thin meetings.
- Recaps already persisted empty are untouched by this change.

## Notes / updates

- 2026-07-26 — Reproduced during the LUM-0130 native acceptance matrix. Session
  1 saw the same shape once and recorded it only as generation variance in
  LUM-0115; it is now reproduced against a clean, fully populated transcript
  and is treated as a defect.
- 2026-07-26 — Correction to the first report: the recap schema has no
  `bullets` column. The `[]` observed on `summary_section` is `speakers_json`;
  the empty body is `content`, mirrored into `original_content`.
- 2026-07-26 — Implemented. `RecapIdentityContext` became `RecapSourceContext`
  and now also carries the transcript word count, so the single validation entry
  point `parse_recap_json_response_with_contract_and_source` can ask whether the
  source was substantive. `recap_has_supported_content` requires at least one
  non-blank section body, action item, or key-timestamp label. The rule runs
  before the builtin-contract branch, which is what extends it to `custom:`
  templates for the first time. `RecapValidationClass::NoSupportedContent`
  reuses the existing single bounded repair, and its instruction tells the model
  to populate what the transcript supports while still leaving genuinely
  unsupported sections empty and never inventing content.
- 2026-07-26 — The substance floor is `MIN_SUBSTANTIVE_RECAP_SOURCE_WORDS = 120`
  whitespace-separated words. It is deliberately conservative and explicitly not
  calibrated: it sits well above the registered adverse fixtures (about 49 words,
  where LUM-0129 requires empty to stay legal) and below the clean three-reader
  fixture (158 words) that exposed the defect. It must be revisited with
  labelled data across models rather than tuned to one model's behaviour.
- 2026-07-26 — The UI half no longer renders bare headings. When a persisted
  recap has no section content, no action items, and no key timestamps, the tab
  shows a themed live-region notice — "No recap content was produced for this
  recording. Your transcript and audio are unchanged — generate a new version to
  try again." — beside the existing Generate new version control.
- 2026-07-26 — Post-fix native ElevenLabs replay (meeting
  `<isolated-run-id>`) produced a populated, grounded recap on
  the first attempt: `At a glance` 429 characters with in-range citations and
  `Discussion` 222 characters, while `Decisions`, `Actions`, and
  `Risks & open questions` stayed correctly empty for a source with none. This
  confirms partial emptiness remains legal and the new rule does not false-fire;
  it does not by itself exercise the rejection path, which the unit tests own.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
