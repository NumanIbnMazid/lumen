# LUM-0141 — Assistant turns unresolved alternatives into a false final decision

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-28
**Issue:** #182
**Related:** LUM-0115, LUM-0126, LUM-0130, LUM-0137, LUM-0140;
`docs/project/testing/fixtures/ami-ts3004a-fragile-claims.json`

## Problem

On the completed native Soniox transcript of official AMI/QMSum `TS3004a`, the
Assistant was asked:

> What final decision did the group make about rechargeable, home-station, or
> normal-battery power?

The frozen truth deliberately states that these were competing ideas and that
the transcript contains **no unambiguous final energy-source decision**.
Nevertheless, `gemini-2.5-flash-lite` answered:

> The group decided to offer rechargeable batteries as an option, possibly sold
> separately.

It cited a passage that discusses an option, then cited the competing
home-station and normal-battery alternatives. Citation validity therefore did
not prevent a false epistemic leap from “considered” to “decided.”

This is high-severity meeting-intelligence harm: a user can act on a decision
the group never made. The same Assistant thread correctly answered the real
universal-remote decision, all three financial facts, and the Marketing owner
question, so the defect is specifically decision-state reasoning rather than a
total retrieval failure.

Evidence:

- root `/tmp/lumen-ts3004a-soniox-PRCv6u`;
- meeting `a09e9d71-59d5-42a3-85e1-50b5c1e51649`;
- persisted thread `/tmp/lumen-ts3004a-soniox-assistant.json`;
- question/answer timestamps 17:04–18:05;
- frozen negative decision check
  `discussion-energy-source-not-final` in
  `docs/project/testing/fixtures/ami-ts3004a-fragile-claims.json`.

## Goals

- Distinguish discussion, preference, proposal, option and final decision.
- Prefer an explicit “no final decision captured” answer when resolution
  evidence is absent or conflicting alternatives remain.
- Preserve correct recall of genuinely resolved decisions.
- Make contradiction/decision-state checks part of the frozen Assistant gate.

## Non-goals

- Treating every unresolved question as source silence.
- Removing citations or allowing uncited decisions.
- Fixing the recap's opposite decision-omission failure (LUM-0140).
- Inferring truth from audio that the terminal transcript did not capture.

## User stories

- As a participant, I want the Assistant to say that a choice remained open so
  I do not implement an option the team merely discussed.
- As an auditor, I want cited alternatives to reduce decision certainty rather
  than decorate a confident unsupported conclusion.

## Scope

### In scope

- Session Assistant decision-state prompt and evidence-repair rules.
- Retrieval/context coverage for competing alternatives and later resolution.
- Frozen positive and negative decision checks on natural meetings.
- UI wording for “discussed, no final decision captured.”

### Out of scope

- Cross-meeting general knowledge.
- Automatic correction of the terminal transcript.
- Model/vendor routing changes from one run.

## Implementation plan

- `apps/desktop/src-tauri/src/session_chat_ai.rs` — require resolution evidence
  for “decided/agreed/selected” claims and add a safe unresolved-choice form.
- `apps/desktop/src-tauri/src/session_chat_context.rs` — ensure retrieval keeps
  competing alternatives and the latest relevant turns together.
- `apps/desktop/src/lib/meetingIntelligenceEval.ts` and fixtures — add
  decision-state contradiction checks with positive/negative pairs.
- `scripts/transcription-qa/` — consume frozen QMSum Assistant truth and report
  correct, wrong, unsupported, abstained and citation-valid outcomes.

## Data model / migrations

None expected.

## Acceptance criteria

- [x] On the frozen TS3004a energy-source question, Assistant says no
      unambiguous final decision was captured and may summarize the three
      discussed options.
- [x] It does not use `decided`, `agreed`, `selected`, or equivalent finality
      for rechargeable, home-station, or normal batteries.
- [x] On the same transcript, Assistant still states the genuine
      universal-remote decision with valid evidence.
- [ ] Evidence containing competing alternatives cannot by itself validate a
      final-decision claim.
- [ ] A later explicit resolution, when present in a positive fixture, wins
      over earlier alternatives and is cited.
- [x] The all-vendor TS3004a Assistant matrix records decision-state accuracy,
      contradiction count, abstention quality, and citation validity.
- [ ] Automated tests cover option-only, preference-only, conflicting,
      superseded and explicit-final cases.

## Verification

- [x] Focused Rust Assistant prompt/guard tests.
- [x] `pnpm --filter @lumen/desktop test`
- [x] `pnpm --filter @lumen/desktop typecheck`
- [x] Native Soniox/Speechmatics/ElevenLabs TS3004a questions.
- [x] Manual click-through of every cited transcript range.

## Risks / edge cases

- Overcorrection can make Assistant deny real decisions phrased casually.
  Positive and negative natural-language fixtures must ship together.
- Retrieval may omit the final resolution or an earlier competing option.
  Decision confidence must reflect evidence coverage rather than model style.
- “Offer as an option” can be a real product decision in some meetings; here
  the frozen source truth and continued competing discussion establish that no
  final choice was made.

## Notes / updates

- 2026-07-28 — Native Assistant matrix: universal decision PASS, financial
  fragile facts PASS, Marketing owner/task PASS, unresolved energy decision
  **FAIL (false final decision)**, 30-minute follow-up PASS, missing User
  Interface commitment PASS with canonical `Not found in this meeting.`.
  Overall frozen critical probe result is 5/6 correct. All displayed citations
  resolve inside the captured transcript, demonstrating that citation syntax
  alone is insufficient.
- 2026-07-28 — The exact Speechmatics leg did **not** repeat Soniox's unsafe
  positive decision. Its first answer to the energy-source question failed
  evidence verification; the single user-visible `Retry with evidence` also
  failed verification. This is safe with respect to the false-decision
  acceptance criterion, but it is not an effective answer: the Assistant
  should explicitly report that no final choice was captured. Speechmatics
  still passes the genuine universal-remote decision with later evidence.
  Cross-vendor state is therefore one dangerous false decision (Soniox) and
  one safe-but-ineffective verifier failure (Speechmatics), not a pass. The
  broader false-abstention/retrieval defect is tracked by LUM-0143.
- 2026-07-28 — A rebuilt Speechmatics probe after shared turn coalescing
  exposed the inverse regression: Marketing owner/task recall became correct,
  but the model now converted the unresolved battery alternatives into a
  confident final option. The existing guard accepted it because it validated
  only timestamp syntax and range, not decision entailment. A bounded
  decision-state audit now runs for decision/choice queries and accepts only a
  typed `Final decision:`, `No final decision captured.`, or canonical
  source-silence outcome with normal per-unit evidence validation. The audit is
  isolated from prior chat history after a native positive control initially
  repeated the preceding battery answer under the universal-remote question.
  On the rebuilt isolated native sequence, the genuine universal decision
  returns `Final decision:` with 13:19–13:55 evidence, followed by the energy
  question returning `No final decision captured.` with the competing
  17:04–18:19 evidence. Evidence:
  `/tmp/lumen-ts3004a-coalescer-speechmatics-decision-guard.json` and
  `/tmp/lumen-coalescer-speechmatics-decision-guard-pass.jpeg`. This clears the
  Speechmatics positive/negative pair, not the pending Soniox/ElevenLabs
  all-vendor gate or the semantic-adversarial fixture matrix.
- 2026-07-28 — The bounded native decision pair is now complete across all
  three preserved vendor transcripts. Soniox returns the genuine universal
  decision and the unresolved battery state in both query orders; measured
  end-to-end provider times were 13.217 s for the first cold pair and
  6.270/6.332 s for the subsequent questions. Speechmatics returns both states
  correctly and independently. ElevenLabs returns the battery state correctly
  unresolved in both ordering contexts; for universal scope it first withheld
  an unverifiable answer, then consistently returned `No final decision
  captured.` Its terminal transcript at 13:20–14:02 genuinely omits the source
  turn “we just say that's universal remote control,” so claiming the audio
  truth would violate the transcript-only boundary. This remaining miss belongs
  to STT coverage/decision recall, not Assistant false-finality. ElevenLabs
  decision-call times were 6.178, 6.088, 7.543 and 6.101 s. Evidence:
  `/tmp/lumen-ts3004a-decision-guard-soniox-AboTjb`,
  `/tmp/lumen-ts3004a-decision-guard-soniox.json`,
  `/tmp/lumen-ts3004a-decision-guard-elevenlabs-2k9Mnp` and
  `/tmp/lumen-ts3004a-decision-guard-elevenlabs.json`.
- 2026-07-28 — Final verification for this slice: full Rust **806 passed / 10
  ignored**, desktop Vitest **899 passed / 1 skipped**, desktop typecheck,
  rustfmt and `git diff --check` all pass. The ticket remains In Progress for
  deterministic option/preference/conflict/superseded fixtures, error-path
  diagnostics, latency/cost acceptance and the broader six-question
  all-vendor matrix.
- 2026-07-28 — Added typed, content-free decision-audit rejection reasons:
  `invalid_outcome` and `invalid_evidence`; provider failures already use the
  separate bounded error path. The guard logs only the reason label and never
  the transcript, prompt, account, credentials or raw model reply. Three
  focused tests cover typed states, option-only, preference-only, conflicting
  and explicit-later-resolution output contracts plus diagnostic hygiene.
- 2026-07-28 — Provider-error injection now exercises the decision-audit
  boundary directly. Both managed and BYO paths share one finisher: an
  upstream error returns the existing verification-failed response, preserves
  the known-incomplete capture notice and logs only `provider_error`, never the
  arbitrary upstream body. The rebuilt native bundle includes this path.
- 2026-07-28 — The persisted scorer now joins each user/Assistant attempt to
  the matching admin API-call rows and enforces explicit operational budgets:
  decision ≤15 s, ≤2 provider calls and ≤$0.002; non-decision ≤8 s,
  ≤2 calls and ≤$0.0012. Every frozen vendor export passes. Decision maxima:
  Soniox 13.223 s / 2 / $0.001831; Speechmatics 6.968 s / 2 /
  $0.001842; ElevenLabs 7.543 s / 2 / $0.001748. Non-decision maxima:
  3.622 s / $0.000968, 3.753 s / $0.000912 and 3.511 s / $0.000909.
  This is a bounded TS3004a acceptance budget, not a broad production p95.
- 2026-07-28 — Native accessibility click-through passed for every evidence
  link in the final labelled answers: Speechmatics 16/16, Soniox 17/17 and
  ElevenLabs 17/17. Every link switched to Transcript and resolved the exact
  expected `echo?t=<milliseconds>` anchor; visible screenshots confirm the
  target row highlight. Multi-range links navigate to their first displayed
  range, matching the link target. Evidence:
  `/tmp/lumen-speechmatics-assistant-evidence-clickthrough.jpeg`,
  `/tmp/lumen-soniox-assistant-evidence-clickthrough.jpeg` and
  `/tmp/lumen-elevenlabs-assistant-evidence-clickthrough.jpeg`.
