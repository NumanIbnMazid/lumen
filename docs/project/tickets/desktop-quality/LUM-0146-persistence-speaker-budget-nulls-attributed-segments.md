# LUM-0146 — Persistence speaker budget must not null attributed segments

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-09-26
**Issue:** #187
**Landed:** commit f3b87cb97a745a0df689e57d524a1bac17c854b3 (the row-anchored saved pass that covers this ticket's criteria; the earlier feature-branch commit cited here never reached this repository)
**Related:** LUM-0103, LUM-0118, LUM-0124, LUM-0134, LUM-0154, LUM-0161

## Problem

The visible-speaker rail is a presentation budget, not a data-retention policy.
Persistence must not replace an otherwise valid `speaker_id` merely because the
cluster is not currently displayed in the rail.

## User impact

Dropping an assignment at save time makes the post-meeting transcript less
correct than the live transcript and prevents later correction or convergence.

## Goals

- Preserve every valid live `speaker_id` through document materialization.
- Keep the visible rail bounded independently.
- Protect named/manual/learned identities from demotion.
- Verify saved, reloaded, and synchronized representations agree.

## Non-goals

- Promoting provisional clusters to people.
- Repairing historical rows by guessing a lost identity.
- Increasing the visible rail without UI evidence.

## Implementation plan

1. Keep canonical speaker assignment in the transcript document regardless of
   rail visibility.
2. Apply presentation filtering only when projecting the visible speaker list.
3. Assert equality between document and materialized SQLite assignments.
4. Add high-cluster-count synthetic cases, reloads, and correction flows.
5. Measure unknown-line and line-splitting effects on public labelled fixtures.

## Acceptance criteria

- [x] A valid assignment outside the rail budget persists unchanged.
- [x] Named, manual, and learned identities are never nulled by the rail budget.
- [x] The visible speaker count remains bounded.
- [x] Document and SQLite materialization use the same assignment.
- [ ] Native stop/reload replay passes for every live vendor.
- [ ] Public-fixture before/after speaker accuracy and visible-unknown metrics
      are recorded.
- [ ] The clean final commit is reviewed and merged.

## Verification

- Rust persistence and materialized-view tests
- synthetic over-budget speaker regression
- authoritative AMI accuracy comparison
- all-vendor native stop/reload replay
- `bash scripts/speaker-harness.sh`
- `pnpm privacy:check`

## Rollout and risks

Preserving more provisional identifiers can split visible transcript groups
without improving names. The UI impact must be measured, and historical data
must not be rewritten when the lost identity cannot be proven.

## Notes

- **2026-07-30:** implementation commit `6b9a67a` exists only in the
  unmerged feature stack. The ticket stays In Progress until it is reconstructed
  on clean history and passes final verification.

## Board sync — 2026-09-26

In Review: The ticket's own cited commit (6b9a67a) does not exist in this repository at all — unverifiable as written — but the landed row-attribution/row_replay work (protects manual and named ownership through persistence) covers the same acceptance criteria directly
