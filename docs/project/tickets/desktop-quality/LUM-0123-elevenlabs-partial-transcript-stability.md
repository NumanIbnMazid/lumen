# LUM-0123 — ElevenLabs partial-transcript stability

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #164
**Related:** LUM-0088; `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

On an exact 7.08-second Bengali FLEURS control, ElevenLabs ultimately returned
the correct sentence apart from one orthographic variant, but its live partials
temporarily invented a time, a user-facing question, a meeting, and multiple
postponement claims. These hypotheses remained visible for seconds before the
stop-time final replaced them. A correct final transcript does not undo a live
user acting on false captions, especially in legal, clinical, interview, or
executive settings.

The desktop currently forwards every non-empty ElevenLabs
`partial_transcript` directly to the WebView. The provisional text styling is
useful, but styling alone does not bound semantic volatility.

## Goals

- Expose only the stable prefix of consecutive ElevenLabs hypotheses.
- Preserve honest live progress without presenting a vendor's newly invented
  divergent tail as if Lumen had already heard it.
- Measure partial volatility independently from final WER/CER.

## Non-goals

- Content-specific censorship, fact checking, or Bengali-only heuristics.
- Changing Speechmatics or Soniox partial handling without evidence.
- Claiming that a two-observation prefix makes provisional text factual.

## User stories

- As a live-caption user, I want unstable guesses to remain withheld so that I
  do not act on text the speaker never said.
- As a multilingual user, I want the safeguard to preserve Unicode text rather
  than depend on English ASCII tokenization.

## Scope

### In scope

- A small stateful ElevenLabs partial stabilizer that compares consecutive
  hypotheses and emits only a boundary-safe common prefix.
- Reset on a committed transcript, connection end, and reconnect.
- Adapter unit tests covering hallucinated replacement tails, prefix growth,
  repeated values, Unicode, and reset.
- A labelled live rerun that records the raw vendor instability and the
  product-facing stabilized sequence.

### Out of scope

- Semantic classifiers or another model call in the realtime path.
- Hiding committed finals.
- Generalizing the policy to other vendors before their own partial-revision
  distributions are measured.

## Implementation plan

- `apps/desktop/src-tauri/src/transcription/elevenlabs.rs` — add a
  connection-local partial stabilizer and route emitted partials through it.
- `apps/api/scripts/live-stt-probe.mjs` — retain raw events and derive
  comparable partial-revision/stability metrics without changing vendor input.
- `docs/project/testing/labelled-audio-fixture-registry.md` — register the exact
  FLEURS Bengali fixture and result boundary.

## Data model / migrations

None.

## Acceptance criteria

- [x] A first, uncorroborated ElevenLabs hypothesis is not emitted by itself.
- [x] Two consecutive hypotheses emit only their common prefix through the
      last safe word boundary; the divergent tail remains withheld.
- [x] Stable prefix growth emits useful Unicode live text; if the vendor later
      rewrites an already-emitted prefix, Lumen retracts it instead of leaving
      stale provisional text visible.
- [x] A final/commit resets the stabilizer for the next utterance.
- [x] Raw probe evidence still records the complete vendor partial stream and
      comparable Unicode character-retraction metrics.
- [x] Focused Rust tests and the relevant full gates pass.

## Verification

- [x] `cargo test transcription::elevenlabs --manifest-path apps/desktop/src-tauri/Cargo.toml`
- [x] `pnpm test`
- [x] Credentialed Bengali FLEURS replay across the ElevenLabs direct probe and
      native desktop product path.

## Risks / edge cases

- The guard intentionally adds one-hypothesis latency. That tradeoff must be
  compared with the current multi-second false-tail exposure.
- Languages without whitespace word boundaries may require a grapheme-aware
  policy; until proven, a withheld partial is safer than a fabricated caption,
  while committed text remains available.
- The longest-common-prefix rule is structural, not semantic truth. UI styling
  must continue to mark the result as provisional.

## Notes / updates

- 2026-07-26 — Ticket opened from a source-backed FLEURS `bn_in` finding.
  ElevenLabs final WER/CER was 0.067/0.015, but five interim hypotheses added
  unsupported content before converging. Final-only quality would have hidden
  the live trust defect.
- 2026-07-26 — Added a connection-local consecutive-hypothesis stable-prefix
  guard with Unicode, deduplication, correction/retraction, and commit-reset
  tests. The probe now measures non-monotonic partial transitions using
  normalized Unicode character prefixes and resets the window on every final:
  Speechmatics 0, Soniox 0, ElevenLabs 5 with a maximum 32-character
  retraction on the registered Bengali control.
- 2026-07-26 — Native desktop acceptance passed in a fresh isolated data root
  with Bengali selected, system-audio capture disabled, and the exact
  registered PCM replayed through the file-as-mic path. The live Captions UI
  showed a legitimate stable prefix at 00:06 and then the complete sentence;
  none of the raw direct-probe inventions (noon time, question, meeting, or
  postponement claims) reached the product UI. Two sessions persisted exactly
  one Bengali segment each (`759–6739 ms`) with the same final orthographic
  variant. Session IDs:
  `<isolated-run-id>` and
  `<isolated-run-id>`.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
