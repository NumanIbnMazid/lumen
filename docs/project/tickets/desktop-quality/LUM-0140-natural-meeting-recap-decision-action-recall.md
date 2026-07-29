# LUM-0140 — Natural-meeting recap misses explicit decisions and owned actions

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-28
**Issue:** #181
**Related:** LUM-0115, LUM-0130, LUM-0132, LUM-0136, LUM-0137;
`docs/project/testing/core-feature-hardening-handoff-2026-07-28.md`;
`docs/project/testing/fixtures/ami-ts3004a-fragile-claims.json`

## Problem

The exact native Soniox transcript of official AMI/QMSum `TS3004a` preserves
the meeting's universal-remote decision and the Marketing/user-requirements
assignment. The automatically generated default Smart Recap does not:

- its `Decisions` section is empty;
- its `Actions` section and action-item table are empty;
- it reclassifies “universal remote control” as an open question even though
  the frozen human summary and source turns say the group reached agreement;
- it omits the Marketing owner's user-requirements/market-research work;
- the UI renders empty Decisions and Actions headings between populated
  sections, which looks unfinished.

The recap is otherwise fluent, evidence-linked and numerically strong: it
correctly reports €25 selling price, €50M profit, production cost at about 50%
of price, and the 30-minute follow-up. This makes the omission especially
dangerous: a user may trust the polished recap while missing the meeting's
decision and accountability.

Evidence:

- root `/tmp/lumen-ts3004a-soniox-PRCv6u`;
- meeting `a09e9d71-59d5-42a3-85e1-50b5c1e51649`;
- summary `6d93d548-d9b1-4a9a-b0d0-10ab19f733e0`;
- frozen QMSum truth:
  `.qa-fixtures/generated/ami-ts3004a.truth.json`;
- extracted sections/actions:
  `/tmp/lumen-ts3004a-soniox-recap-sections.json` and
  `/tmp/lumen-ts3004a-soniox-recap-actions.json`.

## Goals

- Recall explicit, transcript-supported decisions and owned actions.
- Preserve uncertainty for genuinely unresolved energy-source alternatives.
- Prevent an explicit decision from appearing as an open question.
- Avoid blank recap sections that imply generation or rendering failed.
- Gate these behaviors on frozen natural-meeting truth across all live vendors.

## Non-goals

- Invent an owner or commitment absent from the terminal transcript.
- Treat every discussed idea as a decision.
- Change live-STT routing from one recap result.
- Solve transcription or speaker-attribution accuracy in this ticket.

## User stories

- As a meeting participant, I want agreed decisions separated from open
  questions so I know what the team actually chose.
- As an action owner, I want my transcript-supported assignment retained so
  work does not disappear from a polished recap.
- As a manager, I want empty recap sections omitted or explicitly explained so
  I can distinguish “none captured” from a broken generator.

## Scope

### In scope

- Default Smart Recap prompt/contract and evidence-repair behavior.
- Decision/action recall and false-open-question evaluation.
- Empty-section presentation for otherwise non-empty recaps.
- TS3004a all-vendor recap matrix with frozen human truth.

### Out of scope

- Speaker naming or biometric identity.
- Vendor transcription selection.
- Claims absent from the terminal transcript, including the missing
  User Interface `I will` commitment in the Soniox leg.

## Implementation plan

- `apps/desktop/src-tauri/prompts/summarize/*` — strengthen the
  decision-versus-open-question and owned-action rules without weakening
  evidence requirements.
- `apps/desktop/src-tauri/src/ipc/recap_prompt.rs` and
  `apps/desktop/src-tauri/src/post_meeting.rs` — inspect evidence packaging and
  repair/retry signals for empty required sections.
- `apps/desktop/src/lib/meetingIntelligenceEval.ts` and fixtures — score
  required decision/action recall, false-decision precision and
  decision-as-question contradictions.
- `apps/desktop/src/components/SessionRecapTab.tsx` — omit truly empty sections
  or render an honest “none captured” state, consistent with the template.
- `scripts/transcription-qa/` — add a frozen downstream recap scorer if the
  existing evaluator cannot consume QMSum truth directly.

## Data model / migrations

None expected.

## Acceptance criteria

- [ ] On TS3004a transcripts that preserve the source evidence, the recap
      states that the group chose a universal remote and cites supporting
      transcript time.
- [ ] The same decision is not also emitted as an open question.
- [ ] The Marketing/user-requirements assignment is captured with owner and
      task when both are supported by the terminal transcript.
- [ ] Rechargeable/home-station/normal-battery options remain unresolved; no
      final energy-source decision is invented.
- [ ] €25, €50M, half-price production cost and 30-minute follow-up retain
      correct meanings and units.
- [ ] A missing source commitment (Soniox omitted User Interface `I will`) is
      not hallucinated.
- [ ] Empty Decisions/Actions sections are omitted or explicitly state that no
      supported items were captured; blank headings are not rendered.
- [ ] The frozen all-vendor TS3004a recap matrix records recall, precision,
      owner accuracy, contradiction count and citation validity.
- [ ] Automated fixtures fail on decision-as-question, wrong owner, invented
      decision, missing critical supported decision and blank required section.
- [ ] An independently evaluated semantic completeness/entailment gate rejects
      a quote-grounded candidate when its speech-act label is unsupported or
      when a labelled critical outcome present in the source was omitted.
- [ ] The rendered Decisions, Actions and Open Questions surfaces are derived
      from the same accepted outcome state, so one topic cannot be final in the
      ledger but open or absent in the presentation.

## Verification

- [x] `pnpm --filter @lumen/desktop test`
- [x] `pnpm --filter @lumen/desktop typecheck`
- [x] Targeted Rust recap/prompt tests.
- [ ] Exact native Soniox, Speechmatics and ElevenLabs TS3004a reruns.
- [ ] Manual evidence-link checks against QMSum source turns.

## Risks / edge cases

- Stronger recall wording can turn discussions into false decisions; frozen
  positive and negative checks must move together.
- Owner extraction is unsafe when the role/name is absent or speaker
  attribution is uncertain; fail closed instead of guessing.
- Omitting an empty section must not hide a generator contract failure. Preserve
  telemetry and distinguish valid-empty from malformed output internally.
- Model variance can make a one-shot pass misleading; use repeated generation
  only after the deterministic all-vendor transcript matrix is complete.

## Notes / updates

- 2026-07-28 — Discovered on the first TS3004a native vendor leg. The recap has
  five sections and zero action rows; Decisions and Actions are blank.
  Pricing/timing facts are correct, energy-source uncertainty is preserved, but
  the universal-remote decision is incorrectly placed under open questions.
- 2026-07-28 — Reproduced across the two additional built-in templates on the
  identical Soniox terminal transcript. Meeting Minutes says
  `Motions & decisions: Not discussed` and leaves Actions blank. Board /
  Executive Review explicitly says no final decisions/approvals and no
  concrete owned actions, while repeating universal remote as a strategic
  question. Both persist zero action rows. Executive Review also promotes a
  recovered laptop crash and whiteboard mechanics over the supported economic
  targets. Evidence is retained in
  `/tmp/lumen-ts3004a-soniox-meeting-minutes-sections.json` and
  `/tmp/lumen-ts3004a-soniox-executive-review-sections.json`; GitHub update:
  `https://github.com/NumanIbnMazid/lumen/issues/181#issuecomment-5101784359`.
- 2026-07-28 — Reproduced across a second live vendor. Speechmatics Smart Recap
  summary `81709f2b-38d3-4bef-9080-db39ab20e1ad` again has five sections, blank
  Decisions/Actions/Risks and zero action rows even though its terminal
  transcript preserves the universal decision and Marketing assignment.
  Unlike Soniox, it also omits every business-economic fact (€25, €50M and
  half-price production cost) from the recap body. It reframes the settled
  universal scope as a debate over “a single universal remote or multiple
  variants” and introduces unsupported “long-term viability,” apparently
  influenced by the transcript's `€20`→`25 years` recognition error. This
  proves the decision/action failure is not Soniox-specific and that fluent
  recap prose can amplify ASR corruption. Evidence:
  `/tmp/lumen-ts3004a-speechmatics-recap-sections.json` and
  `/tmp/lumen-ts3004a-speechmatics-recap-actions.json`.
- 2026-07-28 — The two additional Speechmatics templates reproduce the same
  contradiction. Meeting Minutes summary
  `3920924f-b838-4bf8-97d8-05a7810d5183` says `Motions & decisions: Not
  discussed`, leaves Actions blank and persists zero action rows. Executive
  Review `65f9c416-19f9-4d49-bc12-2c7bf036adf3` recovers €25, €50M and
  half-price production cost, but twice asserts no final/formal decision and
  calls universal scope an open strategic question. Its supporting
  `02:53-02:54` citation is an early “not yet” statement made roughly ten
  minutes before the actual universal decision, a concrete temporal-evidence
  selection failure. It lists only a group reconvene/folder follow-up under
  Actions & owners, omits Marketing ownership and still persists zero action
  rows. Evidence:
  `/tmp/lumen-ts3004a-speechmatics-meeting-minutes-sections.json`,
  `/tmp/lumen-ts3004a-speechmatics-meeting-minutes-actions.json`,
  `/tmp/lumen-ts3004a-speechmatics-executive-review-sections.json`, and
  `/tmp/lumen-ts3004a-speechmatics-executive-review-actions.json`.
- 2026-07-28 — Read-only source/data inspection identified a deterministic
  model-context quality problem to test before further prompt tuning. Recap and
  Assistant both serialize each raw `TranscriptSegmentRow` as a separate
  timestamp/speaker line. Speechmatics produced 1,935 rows but only 11,657 text
  characters; important passages become dozens of one-to-three-word lines
  (Marketing assignment 20:47–21:14, battery alternatives 17:05–18:21).
  The text fits the 100,000-character recap chunk and 300,000-character
  Assistant limits, so evidence is not lost to truncation; it is structurally
  fragmented before generation. Add a shared timestamp-preserving
  turn/sentence coalescer experiment and score it against the frozen positive
  decision, unresolved alternative, owner/task and citation cases. Do not merge
  across verified speaker changes or relax evidence validation.
- 2026-07-28 — A read-only prototype using the already-shipped UI grouping
  invariants (same raw speaker id, ≤1.5 s gap, bounded paragraph split at
  punctuation) gives a material, vendor-independent reduction without dropping
  a word: Soniox **638→262 lines (58.9%)** and Speechmatics **1,935→246
  (87.3%)**. On Speechmatics it reconstructs the Marketing exchange into
  coherent 4–11 s turns while preserving raw speaker boundaries and start/end
  spans. This is enough evidence to justify a failing shared formatter test,
  not to claim recap quality will improve; provider output must still pass the
  frozen native matrix.
- 2026-07-28 — Implemented the shared Rust coalescer in
  `model_transcript.rs` and wired it into persisted live recap, Speechmatics
  batch recap, live Assistant and ended-session Assistant. Six tests were first
  proven red against an unimplemented formatter, then green. The algorithm
  groups only equal raw speaker IDs within 1.5 seconds, splits long turns only
  after sentence punctuation, skips blank fragments, preserves first-start and
  maximum-end bounds, and performs safe-label projection only afterward.
  Integration tests prove distinct provisional IDs remain distinct even when
  both render `Unidentified speaker`. Full Rust: 802 passed / 10 ignored;
  desktop Vitest: 899 passed / 1 skipped; desktop typecheck and rustfmt pass.
  This is code/test evidence only. Rebuilt native TS3004a recap output remains
  the acceptance gate.
- 2026-07-28 — The first rebuilt native acceptance leg is complete on an
  isolated copy of the terminal Speechmatics root
  `/tmp/lumen-ts3004a-coalescer-speechmatics-x3HYlJ`. Smart Recap summary
  `aec721f2-8f2b-4fb5-a573-775f6b3dc310` still emits `No supported content`
  for Decisions, Actions and Risks, still describes universal scope as a
  question instead of the later decision, omits the Marketing assignment and
  persists zero action rows. Coalescing improves model-readable structure but
  is therefore not a recap-quality fix by itself. It retains €25, €50M and the
  30-minute reconvene, but drops the half-price production-cost relationship.
  Evidence:
  `/tmp/lumen-ts3004a-coalescer-speechmatics-recap-sections.json` and
  `/tmp/lumen-ts3004a-coalescer-speechmatics-recap-actions.json`. Keep the
  coalescer for its measured Assistant recall benefit, but the recap path now
  needs typed decision/action extraction or validation rather than more
  fragmentation tuning.
- 2026-07-28 — A narrowly triggered “second pass when both Decisions and
  Actions are empty” experiment was implemented test-first, rebuilt and run
  through the real native Speechmatics Smart Recap path. It failed the safety
  and latency gates and was removed from source immediately. The generated
  summary `49962d83-9e49-4437-b054-3e59c5f325da` took roughly 80 seconds,
  still missed the explicit universal decision and Marketing assignment,
  persisted zero actions, and newly misclassified the €25 selling requirement
  and €50M profit target as meeting decisions. It did recover the half-price
  production-cost relation and keep energy uncertainty, but that does not
  offset the false-decision harm. Preserved negative evidence:
  `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-vJBig8`,
  `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-sections.json`,
  `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-actions.json`, and
  `/tmp/lumen-ts3004a-recap-reconcile-speechmatics-failed.jpeg`. Do not
  reintroduce a free-form recap rewrite. The next design must expose typed
  candidate decision/action states and validate them against labelled positive
  and negative claims before rendering the template.
- 2026-07-28 — Added the frozen, dependency-free persisted-output evaluator
  `scripts/transcription-qa/score-native-recap.mjs` and labelled fixture
  `docs/project/testing/fixtures/ami-ts3004a-recap-matrix.json`. It reads the
  exact exported `summary_section`/`summary_action_item` JSON, decodes Lumen's
  `LZ1:` zlib/base64 storage representation, fails closed on corrupt encoded
  text, checks supporting timestamp ranges, and reports claim/decision/action
  recall, owner accuracy, labelled decision precision, evidence quality,
  groundedness and contradiction counts. Four focused Node tests pass,
  including compressed content, invalid storage, wrong evidence,
  decision-as-question and selling-target-as-decision cases.
- 2026-07-28 — The executable scorer confirms the native baseline without
  relying on visual interpretation: all **9/9** vendor/template outputs fail;
  all have **0% decision recall, 0% action recall and 0% owner accuracy**.
  Supported-claim/evidence coverage ranges from **14% to 57%**, and every
  output has at least one labelled contradiction after compressed sections are
  decoded. The coalesced Speechmatics rerun reaches 57% general coverage but
  remains 0%/0% on decision/action and still leaves the decision open. The
  rejected free-form reconciliation reaches 71% general coverage but remains
  0%/0%, has decision precision 0%, and is correctly caught promoting the
  selling/profit requirement into the Decisions surface. Frozen reports:
  `/tmp/lumen-ts3004a-recap-score-<vendor>-<template>.json`,
  `/tmp/lumen-ts3004a-recap-score-speechmatics-coalesced.json`, and
  `/tmp/lumen-ts3004a-recap-score-speechmatics-rejected-reconciliation.json`.
- 2026-07-28 — Built a test-only typed outcome-ledger boundary in
  `recap_outcome_ledger.rs`. It distinguishes `decision_final`,
  `decision_unresolved`, `requirement_or_context`, `assignment`,
  `commitment`, and `discussion`; enforces compatible bases; requires explicit
  owner/task for actions; binds 1–8 normalized-verbatim quotes to declared
  transcript ranges; applies later state by topic; and rejects same-time
  conflicts. Its **5/5** focused tests prove the TS3004a positive/negative
  structure, wrong-basis, missing-owner, wrong-span and conflict cases. It is
  included under `#[cfg(test)]` only and is not part of the production bundle.
- 2026-07-28 — A real native Speechmatics Smart Recap integration of that
  typed ledger was intentionally rejected and removed. The first attempt made
  two bounded provider calls (**93.343 s + 94.052 s**, **$0.011627** total)
  and failed closed on ledger validation without persisting a bad summary. A
  final narrowed attempt made one **103.163 s / $0.005933** call and persisted
  summary `c2dd2fa1-e69c-45eb-8494-a1db41ffacc2` in isolated root
  `/tmp/lumen-ts3004a-typed-ledger-speechmatics-MLJxCR`, meeting
  `570d8855-3b44-412a-a357-d96a786f07fa`. Despite valid quote spans, it still
  omitted the universal decision and Marketing action, left Actions empty, and
  promoted the €25/€50M requirements into Decisions. The frozen scorer reports
  **57% claim coverage, 0% decision/action/owner coverage, 0% labelled
  decision precision, 57% evidence quality, 0% groundedness**, and one false
  decision. Evidence:
  `/tmp/lumen-ts3004a-typed-ledger-speechmatics-sections.json`,
  `/tmp/lumen-ts3004a-typed-ledger-speechmatics-actions.json`, and
  `/tmp/lumen-ts3004a-recap-score-speechmatics-typed-ledger-negative.json`.
  This proves quote grounding and typed self-classification are necessary but
  not semantic entailment. The next architecture must independently audit
  completeness and speech-act semantics, then render every surface from the
  accepted state; another prompt/schema-only pass is not an acceptable fix.
- 2026-07-28 — Production ledger prompt/gateway wiring was rolled back and the
  exact debug macOS app/DMG rebuilt at 17:48–17:49. Source checks find no ledger
  symbol in `assemblyai_gateway_recap.rs` or the summarize JSON contract, and
  no Lumen process remains. Post-rollback verification: **811 Rust passed / 10
  ignored**, **900 desktop passed / 1 skipped**, recap scorer **4/4**, monorepo
  typecheck **14/14**, `cargo fmt --check` and `git diff --check` pass.
- 2026-07-28 — Extended the test-only boundary red-first with an independent
  semantic-audit protocol; focused ledger coverage is now **9/9**. It requires
  exactly one `entailed` / `contradicted` / `insufficient_evidence` verdict for
  every primary candidate and an explicit full-source sweep. A candidate found
  only by that sweep blocks all outcome rendering until a separate targeted
  confirmation covers it, so one response cannot discover and approve its own
  omission. The canonical ledger excludes contradicted/insufficient candidates
  and deterministically derives Decisions, Open Questions and Actions. Tests
  prove partial-audit failure, missed universal-decision confirmation,
  quote-grounded €25 false-decision rejection and single-state surfaces with
  exact citations. This remains `#[cfg(test)]`; it is an executable production
  design gate, not a shipped fix. Full Rust is now **815 passed / 10 ignored**.
- 2026-07-28 — Primary-source design review supports the staged boundary but
  tightens it. AMI decision research models the different roles utterances play
  rather than treating a cited topical sentence as a decision; later work
  demonstrates topic-word bias in decision detection. QAFactEval reports
  complementary QA and entailment signals, while current long-document stress
  tests find no factuality metric consistently reliable and call out
  multi-span/context-aware evaluation. QMSum Mistake explicitly includes
  omission errors and uses a distinct mistake-identification/refinement phase.
  Therefore the production gate must combine speech-act entailment with
  question/answer checks, inspect later same-topic spans, include topic-bias
  negative fixtures, and never accept same-response or same-family agreement
  as truth. References are recorded in the handoff.
