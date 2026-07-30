# LUM-0159 — Transcript documents must not carry biometric templates

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #200
**Related:** LUM-0145, LUM-0149, LUM-0150, LUM-0155, LUM-0160, decision 0002

## Problem

`transcript_document.content` can include pending vendor speaker identifiers.
The document is synchronized as product data, so embedding biometric or
voice-derived identifiers in it bypasses the dedicated consent, encryption,
retention, and erasure controls for voice matching.

## User impact

A user may withdraw voice-matching consent while an older transcript snapshot
still retains and re-synchronizes the identifier. That breaks user expectation
and erasure guarantees.

## Goals

- Remove voice-derived identifiers from transcript sync payloads.
- Keep local speaker processing functional without cloud leakage.
- Scrub legacy local documents and propagate a safe replacement.
- Prevent erased identifiers from being resurrected.

## Non-goals

- Solving transcript-text encryption and third-party lawful basis (LUM-0160).
- Uploading raw acoustic embeddings.
- Treating gzip as encryption.

## Implementation plan

1. Strip the identifier field at the canonical serialization boundary.
2. Preserve never-synced local state outside the synchronized document.
3. On database open, detect legacy payloads, remove only prohibited fields,
   advance row version, and enqueue the sanitized replacement.
4. Ensure empty and erased states cannot be confused during rebuild.
5. Test create, update, rebuild, sync, pull, erase, and re-open paths with
   synthetic data.

## Acceptance criteria

- [ ] New synchronized transcript documents contain no acoustic embedding,
      vendor speaker identifier, or equivalent biometric template.
- [ ] Legacy documents are scrubbed idempotently without restoring erased data.
- [ ] The sanitized replacement reaches the remote sync plane.
- [ ] Local speaker correction and terminal convergence still work.
- [ ] Privacy copy describes the remaining transcript/name sync accurately.
- [ ] Independent security review confirms every serialization and rebuild path.

## Verification

- serialization and migration unit tests
- synthetic isolated sync integration test
- payload schema inspection before and after scrub
- withdrawal/reopen/resync regression
- full Rust test suite
- `pnpm privacy:check`

## Rollout and risks

Migration must never read or publish content into logs. A naive write-back can
resurrect an erased identifier; tests must distinguish never-present, present,
and explicitly erased states.

## Notes

- **2026-07-30:** private database counts and runtime receipts were removed.
  The P0 remains open until clean-history review and isolated remote verification.
