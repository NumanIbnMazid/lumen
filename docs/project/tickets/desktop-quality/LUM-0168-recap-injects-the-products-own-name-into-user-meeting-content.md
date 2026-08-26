# LUM-0168 — Recap can inject the product name into meeting content

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #209
**Landed:**
**Related:** LUM-0136, LUM-0167, LUM-0140

## Problem

System and prompt vocabulary can leak into generated recap facts. Citation
range checks and a general entailment judge may still accept a sentence whose
proper noun is absent from the transcript.

## User impact

An invented organization or product name can change the meaning of a decision,
misattribute an action, and make exported notes professionally unsafe.

## Goals

- Prevent prompt/system entities from becoming unsupported meeting facts.
- Ground proper nouns and named entities mechanically where possible.
- Preserve correct spelling variants and multilingual entities.
- Apply the same integrity rule to every recap template and model/vendor.

## Non-goals

- Rejecting ordinary product UI labels outside generated content.
- Requiring exact casing when the transcript supports a safe normalization.
- Storing private transcripts as regression inputs.

## Implementation plan

1. Extract named entities from transcript evidence, meeting metadata explicitly
   allowed by the template, and generated claims.
2. Require generated factual entities to map to evidence or a documented
   normalization.
3. Add prompt-vocabulary leakage, homonym, acronym, transliteration, and
   multilingual adversarial cases.
4. Repair or abstain at the claim level rather than accepting the whole section.
5. Run every recap template across the configured model/vendor matrix.

## Acceptance criteria

- [ ] Unsupported system/product names are rejected in every factual section.
- [ ] Supported organizations, people, acronyms, and transliterations remain.
- [ ] Every surviving factual entity links to an entailing transcript span.
- [ ] Claim-level repair does not fabricate replacement entities.
- [ ] At least three public meetings and ten adversarial seeds pass per model.
- [ ] Desktop recap rendering clearly marks omitted/unsupported content.

## Verification

- AMI/QMSum-derived recap cases
- deterministic prompt-vocabulary leakage suite
- multilingual named-entity cases
- recap template and provider/model matrix
- native citation click-through
- `pnpm privacy:check`

## Rollout and risks

Exact string checks over-reject spelling variants, while LLM-only judges can
miss prompt leakage. Combine normalized mechanical grounding with a bounded
semantic verifier and publish both false-positive and false-negative results.

## Notes

- **2026-07-30:** the original private example and its derived statistics were
  removed. Status remains In Progress until public multi-meeting evidence passes.
