# LUM-0163 — Local acoustic contexts can duplicate and overlap

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #204
**Landed:**
**Related:** LUM-0161, LUM-0103, LUM-0146

## Problem

The live path can schedule cadence-based acoustic contexts and additional
provider-final contexts for the same interval. The implementation comments
describe exclusive, non-overlapping ownership, so the extra work and overlap
can invalidate speaker-scoring assumptions and make async completion order
affect attribution.

## User impact

Duplicate embeddings consume CPU and battery, increase latency, and can make
speaker labels unstable or dependent on timing rather than evidence.

## Goals

- Define one intentional context scheduling model.
- Eliminate accidental duplicate work.
- Make overlapping-context resolution deterministic when overlap is required.
- Unblock production-faithful evaluation for LUM-0161.

## Non-goals

- Removing context overlap that is proven beneficial.
- Changing speaker thresholds before the scheduling confound is measured.
- Using private audio to determine intent.

## Implementation plan

1. Trace cadence and provider-final scheduling from capture through embedding
   completion.
2. Add interval-level instrumentation with no audio or transcript content.
3. Measure context count, duplicated duration, overlap depth, CPU time, queue
   depth, and assignment changes on public fixtures.
4. Choose a documented source-of-truth policy: cadence only, deduplicated union,
   or explicitly weighted overlap.
5. Make tie-breaking independent of async completion order.
6. Update comments and tests to match the chosen contract.

## Acceptance criteria

- [ ] Context scheduling contract is explicit and tested.
- [ ] Exact or near-exact duplicate intervals are coalesced.
- [ ] Completion order cannot change the terminal assignment.
- [ ] CPU, latency, DER, and unknown-duration before/after are recorded.
- [ ] LUM-0161 is re-scored on the resulting production-faithful timeline.
- [ ] Native all-vendor replay and long-session stability pass.

## Verification

- interval scheduler unit tests
- authoritative AMI replay with instrumentation
- deterministic reordered-completion tests
- long-session CPU/memory/queue soak
- `bash scripts/speaker-harness.sh`
- `pnpm privacy:check`

## Rollout and risks

Deduplication can remove useful late context if interval equivalence is too
broad. Start with exact duplicates, publish attribution deltas, and retain an
easy rollback behind an internal configuration switch.

## Notes

- **2026-07-30:** private-audio measurements were removed. The ticket remains a
  prerequisite for trustworthy short-row attribution evaluation.
