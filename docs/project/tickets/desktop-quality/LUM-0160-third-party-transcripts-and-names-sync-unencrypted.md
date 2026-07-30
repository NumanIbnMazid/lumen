# LUM-0160 — Third-party names and transcript bodies sync without end-to-end sealing

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #201
**Landed:**
**Related:** LUM-0155, LUM-0159, LUM-0150

## Problem

Code-path inspection shows that `transcript_document.content` is gzip-compressed,
not encrypted. `sync/turso.rs` binds that blob to the remote row, while the
push worker automatically enqueues transcript documents. No egress-consent or
end-to-end sealing gate protects the transcript body or speaker names.

This is sufficient to establish the defect; no private database inspection is
required or permitted.

## Goal

The sync service must not be able to read transcript bodies or third-party
names, and erasure must reach every remote copy.

## Implementation decision required

Prefer a versioned sealed envelope whose key is unavailable to the service.
Until cross-device key distribution and erasure are designed, fail closed by
disabling transcript-body push while retaining safe metadata sync. The UI must
state the actual behavior.

## Acceptance criteria

- [x] The active push path cannot bind an unsealed transcript body. Legacy
      body sync is disabled and queued rows are locally suppressed/ACKed.
- [ ] Pull is forward-compatible and cannot overwrite local plaintext with an
      unreadable or redacted sentinel.
- [ ] Remote erasure deletes or cryptographically destroys the body.
- [ ] Consent and Settings copy describe what leaves the device.
- [ ] Tests show the old unsealed bind fails and the protected path passes.

## Verification

Use a synthetic transcript containing obvious canary names and phrases, an
isolated local libSQL target, and a test-only key. Inspect only the test target:
the remote value must not contain gzip magic or recoverable canary text without
the client key. Never inspect a personal Turso tenant or application database.

## Update — 2026-07-30 containment

- `TRANSCRIPT_BODY_SYNC_ENABLED` is pinned to `false` by a compile-time
  assertion.
- Push classifies `transcript_document` rows as `suppressed_sensitive`, drops
  the in-flight queue entries locally, and logs only the count. This prevents
  body egress without wedging unrelated sync work.
- Pull returns before fetching remote transcript bodies.
- The legacy implementation remains behind the disabled flag solely for a
  future versioned migration; it is not acceptance evidence.

This ticket remains In Progress. Required remaining work is a versioned sealed
envelope, cross-device key distribution/recovery, migration and conflict rules,
remote erasure or cryptographic destruction, honest Settings copy, and
end-to-end canary verification against an isolated test libSQL target.
