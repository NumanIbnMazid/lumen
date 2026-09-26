# LUM-0118 — Speaker attribution terminal convergence

**Status:** In Review
**Landed:** commit 447b13c72bdbad6a9ecaabdd777fc990733acade
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-22
**Updated:** 2026-09-26
**Issue:** #163
**Related:** LUM-0091, LUM-0103, LUM-0089, LUM-0146

## Problem

Live speaker assignments may be provisional, but they must converge to a stable,
internally consistent saved transcript after provider finalization and local
speaker processing finish. Persistence must not discard a valid live
assignment, and late updates must not resurrect stale labels.

## User impact

A transcript that changes identities after stop, reload, or synchronization is
not trustworthy and makes corrections and generated meeting intelligence
unreliable.

## Goals

- Define a single terminal convergence contract.
- Preserve valid speaker assignments through persistence and reload.
- Apply late evidence deterministically without identity regression.
- Verify the contract across all implemented live vendors.

## Non-goals

- Claiming every short utterance can be identified.
- Treating a provisional cluster as a learned person.
- Using private recording state as a repository fixture.

## Implementation plan

1. Specify legal state transitions for unknown, provisional, named, manual, and
   learned identities.
2. Assert monotonic precedence for manual and learned corrections.
3. Reconcile provider finalization, local embeddings, materialized transcript
   documents, and SQLite rows through one canonical assignment path.
4. Add stop/reload/reopen/sync replays with delayed and duplicated final events.
5. Score the terminal state against authoritative AMI truth and synthetic
   correction scenarios.

## Acceptance criteria

- [x] Legal speaker-state transitions are represented in regression tests.
- [x] Manual and learned identities cannot be automatically demoted.
- [x] Persistence preserves an assignment independently of the visible-speaker
      rail budget.
- [ ] Terminal assignments are byte-stable after two reload cycles.
- [ ] Delayed, duplicate, and out-of-order events are idempotent.
- [ ] Soniox, Speechmatics, and ElevenLabs pass native replay.
- [ ] Independent review confirms the terminal contract and fixture provenance.

## Verification

- speaker-state unit tests
- materialized-document and reload integration tests
- authoritative AMI terminal DER comparison
- native all-vendor stop/reload replay
- `bash scripts/speaker-harness.sh`
- `pnpm privacy:check`

## Rollout and risks

Terminal reconciliation touches data that drives summaries and Assistant
answers. Any migration or repair must be idempotent, avoid guessing identity,
and retain an audit-safe distinction between unknown and named speech.

## Notes

- **2026-07-30:** private-derived fixture references were removed. In Review
  means the implementation is awaiting clean-history independent review and
  final all-vendor evidence; it does not claim merge readiness.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.

## Board sync — 2026-09-26

In Review: Asks that live assignments converge to one stable saved answer — LUM-0286's landed "saved = live" idempotent replay directly implements this
