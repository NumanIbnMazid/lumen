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
