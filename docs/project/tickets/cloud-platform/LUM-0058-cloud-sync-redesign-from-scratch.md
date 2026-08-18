# LUM-0058 — Cloud sync + data platform: redesign from scratch

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Issue:** #98
**Related:** LUM-0033 (cloud-sync data-platform reset — this supersedes/absorbs it), LUM-0057 (E2E voiceprint sync rides this), `sync/turso.rs`, `apps/api`

## Problem

Owner directive (2026-07-08): "the whole syncing and cloud mechanism is not good — redesign from scratch." Today there are two data planes (Turso/libSQL for meeting content, Postgres for billing/usage) with per-table cursor push/pull, upsert-only semantics (no real tombstones — deletes can resurrect), document-level LWW that can clobber concurrent field edits, and a history of OCC/schema-reset churn. Cross-device correctness, deletion (GDPR erasure), and offline→online reconciliation are not solid.

## Goals

- One clear, correct sync architecture with real conflict resolution and tombstone deletes.
- Cross-device correctness for meetings, transcripts, speakers, and (E2E-encrypted) voiceprints.
- Offline-first: local writes never lost; deterministic reconciliation on reconnect.
- GDPR-grade deletion that propagates to every device + crypto-shred for biometric data.

## Non-goals

- Big-bang migration (must be phased, flag-gated, rollback-safe — respect the no-destructive-migration rule).
- Changing the billing/control plane's role.

## Scope (design first, then phased build)

- Decide the go-forward data plane (single vs the current split) — reconcile with LUM-0033's "one cloud data plane" decision; document the boundary.
- Conflict model: move from document-level LWW to field-level or CRDT-style merge where concurrent edits are realistic (speaker renames, notes); keep a `sync_conflict` ledger.
- Tombstones + deletion propagation; crypto-shred hook for LUM-0057 voiceprints.
- Offline outbox with FIFO + poison-row handling (the audit's residual F34/F54).
- Migration sequence: dual-write + read-verify + fallback per table, never big-bang.

## Skills to apply

senior-architect + engineering-advanced-skills:database-schema-designer + migration-architect for the design; ra-qm-skills:gdpr-dsgvo-expert for deletion/erasure; then /plan-eng-review before build.

## Acceptance criteria

- [ ] A written from-scratch sync design doc (planes, conflict model, deletion, migration sequence) passes /plan-eng-review.
- [ ] Two-device correctness + deletion-propagation + offline-reconnect are specified with tests.
- [ ] Migration is phased, flag-gated, rollback-safe.

## Verification

- [ ] Design reviewed; implementation tickets split out (each ≤1–3 days).

## Notes / updates

- 2026-07-08 — Created from owner directive. Design-first; absorbs LUM-0033. Blocks nothing in WS-A (speaker/transcription quality) but is prerequisite for LUM-0057 cross-device voiceprints.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
