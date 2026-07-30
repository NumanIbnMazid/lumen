# LUM-0143 — Assistant false abstention and verifier effectiveness

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-30
**Issue:** #184
**Related:** LUM-0115, LUM-0126, LUM-0130, LUM-0137, LUM-0141, LUM-0156

## Problem

The Assistant can reject a supported answer after generation or accept a claim
whose citation is nearby but does not entail it. Evaluation must distinguish
retrieval failure, model failure, verifier rejection, missing response, false
abstention, unsupported answer, and source-grounded but corpus-incorrect
answers.

Private chat history and meeting prompts are not valid committed evaluation
data. They were removed under LUM-0186.

## User impact

False refusals make the Assistant feel broken; unsupported confident answers
damage trust. Both failures are especially costly for decisions, action items,
dates, numbers, and named entities.

## Goals

- Measure supported-answer recall and unsupported-answer precision separately.
- Make verifier decisions explainable and reproducible.
- Keep citations tied to transcript spans that entail the claim.
- Compare every configured model/vendor on the same labelled cases.

## Non-goals

- Maximizing answer rate by weakening grounding.
- Treating citation proximity as entailment.
- Evaluating on private conversations.

## Implementation plan

1. Maintain a versioned public/synthetic labelled case schema with answerability,
   accepted answers, evidence ranges, claim types, and required abstention.
2. Run retrieval, generation, evidence repair, and verification as separately
   scored stages.
3. Add adversarial alternatives, negation, changed decisions, ambiguous names,
   multilingual questions, prompt injection, and insufficient-evidence cases.
4. Record first-attempt and retry-aware outcomes without hiding failures.
5. Expose a user-safe refusal reason and useful next action.
6. Add provider/model cost, latency, truncation, and finish-reason reporting.
7. In `apps/desktop/src-tauri/src/session_chat_ai.rs`, stop treating a provider
   abstention as verified evidence. When timestamped transcript evidence exists,
   audit the first `Not found in this meeting.` response once before accepting
   it. Share the same outcome contract across managed and BYO-key paths.
8. In `apps/desktop/src-tauri/src/ipc/session_chat.rs`, keep unverified negative
   answers and their paired questions out of later provider history so one false
   abstention cannot anchor the next answer.

## Acceptance criteria

- [ ] Supported-answer recall is at least 90% on the acceptance corpus.
- [ ] Unsupported confident-answer rate is zero on critical decision/action
      cases and below the documented bound overall.
- [ ] Every factual sentence has an entailing evidence span or the answer
      explicitly abstains.
- [ ] False abstention, retrieval miss, verifier rejection, and model error are
      separately reported.
- [ ] Evidence click-through opens the supporting transcript range.
- [ ] Every configured Assistant vendor/model is tested with the same cases.
- [ ] No private prompt, transcript, identity, or session identifier is stored.

## Verification

- AMI and QMSum-derived labelled questions
- deterministic synthetic adversarial suite
- provider/model matrix with repeated trials
- native evidence click-through and retry UX
- Assistant unit/integration tests
- `pnpm privacy:check`

## Rollout and risks

Verifier tightening may increase abstention. Report both axes and block shipment
when a gain on one hides an unacceptable regression on the other. Provider
responses and evaluation artifacts must be scrubbed before publication.

## Notes

- **2026-07-30:** historical private cases and their derived metrics were
  removed. The ticket remains In Progress pending a public-fixture model matrix.
- **2026-07-30:** a live, isolated managed replay with the committed public
  LibriSpeech excerpt reproduced two false abstentions. The timestamped capture
  directly contained both answers, and a controlled call at the same managed
  boundary answered correctly when the prompt was simplified. The deterministic
  product defect is that `assistant_reply_has_any_evidence` accepts the model's
  first absence claim as evidence, skips repair, canonicalizes the reply, and
  persists it into later history.
- **2026-07-30:** selected the `ai-regression-testing` skill to keep the managed
  and BYO-key paths under the same deterministic fake-provider contracts. An
  independent core-quality reviewer traced retrieval, proxy normalization,
  verifier behavior, persistence, and UI classification; it confirmed this is
  an abstention-verification gap rather than missing transcript retrieval.
- **2026-07-30:** the first live fix iteration recovered both supported answers,
  but its absent-topic control exposed history contamination: the audit repeated
  a previous cited answer for an unrelated question. The audit now excludes all
  prior chat turns and sees only the system transcript, current question, first
  abstention, and audit instruction. The same isolated managed replay then
  returned a cited answer for the supported location question and preserved
  `Not found in this meeting.` for the absent budget question.
- **2026-07-30:** independent quality review rejected citation syntax as a
  sufficient recovery gate: a timestamped water answer could still be presented
  for a budget question. The audit path now fails closed unless every retained
  claim connects the current question and answer to the exact transcript lines
  covered by its citations. A supported under-bridge location paraphrase remains
  accepted, while the water-for-budget completion becomes
  `verification_failed`.
- **2026-07-30:** selected `ai-regression-testing` again at the review boundary
  because managed and BYO-key are separate provider adapters. Their production
  wrappers now use one canonical request builder, and deterministic
  adapter-boundary fake providers assert the exact two-call sequence, history
  isolation, supported recovery, honest absence, audit transport failure, and
  the water-for-budget mismatch for both routes. Focused Assistant/history tests
  pass 42/42; Rust format, Clippy with warnings denied, and `git diff --check`
  pass. Full gates and fresh independent verdicts remain required before
  publication.
- **2026-07-30:** a second quality review rejected topical overlap as
  entailment: a positive approval claim could share words with a citation that
  explicitly said the budget was not approved. The recovery-only gate now
  preserves polarity and requires every material claim/value token, including
  numbers, to appear in the exact cited span. Both adapters inject and reject
  contradicted approval, wrong amount, wrong date, and wrong name completions,
  while preserving a cited negative answer. Focused tests remain 42/42 and
  format/Clippy/diff checks pass; independent re-review and full gates remain
  pending.
- **2026-07-30:** a third quality review found that value presence alone did not
  bind roles: a line where one person asked another about approval contained all
  words needed for the false claim that the asker approved it. The recovery
  path now fails closed when the exact cited unit contains multiple candidate
  entities/values, multiple role nouns, or question/proposal/alternative
  markers. Both adapters inject the exact role-inversion and competing-launch-
  day cases. `cargo test --bin lumen session_chat` passes 42/42: 41 focused
  Assistant/history/native-route cases plus one Turso session-chat schema test
  matched by the command's name filter. Full verification and independent
  re-review remain pending.
- **2026-07-30:** a fourth quality review found a single-name predicate
  substitution: “Mina reviewed the approved budget” still contained the term
  set for the false claim “Mina approved the budget.” Recovered factual claims
  must now be ordered, contiguous, extractive material from their exact cited
  lines. Only the already bounded location and “what was X like” descriptor
  checks can use their conservative semantic rules; polarity, value, and
  ambiguity checks still apply. The exact reviewed-versus-approved case is
  injected through both adapters. Focused cargo 42/42 and format/Clippy/diff
  checks pass; final independent review and a stable-tree full gate remain
  pending.
- **2026-07-30:** a fifth quality review found the bounded location/descriptor
  rules still bypassed extraction for the whole claim. Ordered extractive
  binding is now mandatory for every recovered factual unit; location logic can
  establish question relevance only after that gate passes. The audit prompt
  asks for source-order extractive wording, and both adapters reject the exact
  location-form and descriptor-form predicate substitutions. Focused cargo
  42/42 and format/Clippy/diff checks pass; final review and stable-tree full
  verification remain pending.
- **2026-07-30:** a sixth quality review found that the topic-search stop list
  erased material chronology and modality, making “before” indistinguishable
  from “after” and “could” from “would.” Extractive binding now uses a separate,
  narrow normalization that removes only articles and transcript speaker
  scaffolding; temporal, modal, conditional, conjunction, pronoun, and polarity
  terms remain material. Both adapters reject inverted before/after and
  could/would claims and preserve exact truthful controls. Focused cargo 42/42
  and format/Clippy/diff checks pass; final review and stable-tree full
  verification remain pending.
- **2026-07-30:** a seventh quality review found that apostrophe tokenization
  erased negative contractions, so cited “can’t launch” evidence could validate
  “can launch.” Material normalization now canonicalizes ASCII and curly
  apostrophes and expands English negative contractions to an explicit `not`
  token before polarity and extractive checks. The recovery-only gate also
  fails closed when cited evidence makes a claim conditional or merely
  possible, preventing “if/possibly Mina approved” from becoming “Mina
  approved.” Both managed and BYO-key adapters inject the exact ASCII/curly
  negation, conditional, and possibility counterexamples and preserve truthful
  contracted-negative controls. Focused cargo 42/42 and format/Clippy/diff
  checks pass; independent review and stable-tree full verification remain
  pending.
- **2026-07-30:** an eighth quality review found that arbitrary token-window
  matching could still discard assertion scope: “Once the budget is approved”
  could become “the budget is approved,” and an interrogative transcript line
  could become a fact. Recovered non-spatial claims must now reproduce a
  complete cited clause; question-mark evidence fails closed. The bounded
  location path may still extract a spatial phrase after all scope, polarity,
  value, and relevance checks. Both adapters reject the exact `Once` and
  interrogative cases while preserving complete direct, conditional,
  possibility, and location controls.
- **2026-07-30:** fresh privacy review found that arbitrary first-call provider
  error bodies could reach IPC logs and the renderer even though second-pass
  failures were already content-free. Managed and BYO-key first completions,
  including decision questions, now map failures to one stable service error
  before IPC. Both ordinary adapter wrappers inject a sensitive fake first-call
  body and assert that it is neither returned nor retried. Focused cargo 42/42
  and format/Clippy/diff checks pass; fresh reviews and the unchanged-tree full
  gate remain pending.
- **2026-07-30:** a ninth quality review found that the bounded spatial
  extraction path could drop governing uncertainty: “might be under a bridge”
  could become the fact “under a bridge.” The exact cited clause now fails
  closed when a modal, conditional, temporal, reporting, or uncertainty marker
  is absent from the recovered wording. Both adapters reject `might`, `could`,
  and `when`/`will` location promotions while preserving the complete “might be
  under” wording and the assertive “stood under” spatial extraction. Focused
  cargo 42/42 and format/Clippy/diff checks pass; exact-tree reviews and full
  verification remain pending.
- **2026-07-30:** a tenth quality review showed that expanding a denylist still
  allowed “probably/presumably under a bridge” to become the fact “under a
  bridge.” Partial spatial recovery now uses a structural allowlist instead:
  omitted prefix material must be a small assertive subject/location predicate
  such as “he stood” or “the scene takes place,” and an omitted suffix must
  begin a spatial continuation such as “beside shallow water.” Both adapters
  reject `can`, `probably`, and `presumably` promotions, preserve complete
  uncertain wording, and retain the observed assertive `stood under` recovery.
  Focused cargo 42/42 and format/Clippy/diff checks pass; exact-tree reviews and
  the stable full gate remain pending.
- **2026-07-30:** independent quality, privacy/security, and process reviewers
  pass the exact structural-spatial and provider-error working tree. Quality
  directly probed governing prefixes, spatial suffixes, punctuation,
  reporting/quoted scope, multiple clauses, polarity, and generic-location
  normalization. Privacy traced every managed/BYO-key ordinary and decision
  error route through IPC and persistence. Process confirmed the three-file
  ticket-first diff and In Progress tracker truth. The stable full repository
  gate, immutable commit checks, and publication evidence remain pending.
- **2026-07-30:** the frozen successor passes the full repository gate: 30/30
  agent/Plumbline contract tests, Biome over 708 files, 14/14 typecheck tasks,
  1,782 Vitest tests with one intentional skip, and 965/965 executed Rust tests
  with nine intentional skips. Repository privacy and all 20 scanner
  regressions, ticket/issue and status guards, all 25 rule entrypoints, and
  `git diff --check` pass afterward. LUM-0143 remains In Progress because the
  public acceptance corpus thresholds, evidence click-through, and full
  configured vendor/model matrix are still open; immutable commit checks and
  publication evidence remain pending.
