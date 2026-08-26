# LUM-0173 — Recap evidence contract overstates verbatim guarantees

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #230
**Landed:**
**Related:** LUM-0167, LUM-0171, LUM-0172

## Problem

The recap schema can describe evidence strings as verbatim quotes even though
the validation path does not compare them with transcript text. Models may
paraphrase, normalize punctuation, or elide text, so the stronger contract is
not mechanically true.

## User impact

Users may treat an evidence excerpt as an exact quotation when it is only
supporting context.

## Goals

- Use accurate copy for supporting excerpts.
- Define a normalization/elision convention if verbatim quoting is required.
- Link every excerpt to the source transcript span.
- Reject fabricated or non-entailing evidence.

## Non-goals

- Rejecting safe punctuation/casing normalization without a product reason.
- Using an LLM judge as the sole verbatim check.
- Persisting private transcripts as fixtures.

## Implementation plan

1. Rename the current contract and UI to `supporting excerpt`.
2. Preserve source start/end anchors and open the exact transcript range.
3. Build public/synthetic exact, normalized, elided, paraphrased, and fabricated
   cases.
4. If a future template requires verbatim text, validate against a documented
   deterministic normalization.
5. Apply the rule to all recap templates and exports.

## Acceptance criteria

- [ ] Current UI and schema no longer claim unverified verbatim quotation.
- [ ] Every evidence item has a valid source range and entailing content.
- [ ] Fabricated evidence fails or is removed with an honest notice.
- [ ] Exact-quote templates pass deterministic normalization tests.
- [ ] Evidence click-through and exported wording match the contract.
- [ ] All recap models/templates pass the public/synthetic suite.

## Verification

- AMI/QMSum-derived evidence fixtures
- deterministic normalization/elision matrix
- fabricated/paraphrase adversarial cases
- native click-through and export test
- `pnpm privacy:check`

## Rollout and risks

Changing copy can affect persisted schema consumers. Version the response field
or retain a compatible alias while correcting user-visible guarantees.

## Notes

- **2026-07-30:** private-corpus statistics were removed. The durable contract
  is supporting evidence unless exactness is mechanically enforced.
