# LUM-0162 — Rust tests must fail closed without an isolated data root

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #203
**Landed:**
**Related:** LUM-0148, LUM-0179

## Problem

Some Rust paths resolve the default application data directory when the replay
environment is incomplete. A bare or partially configured test must never touch
non-test databases, recordings, temp files, logs, or credentials.

## User impact

Automated verification could mutate, decrypt, sync, or delete data unrelated to
the test.

## Goals

- Give every test process a unique isolated root.
- Fail before data initialization when isolation is missing or partial.
- Avoid process-global path mutation that races parallel tests.
- Prove default paths remain untouched using synthetic sentinels.

## Non-goals

- Inspecting a default database to confirm it is unchanged.
- Killing or reconfiguring another process.
- Reusing interactive development configuration.

## Implementation plan

1. Inject runtime paths into database, recording, temp, log, cache, and sync
   constructors.
2. Under `cfg(test)`, create a per-process/per-test temporary root or require an
   explicit one.
3. Panic before initialization on incomplete replay/test configuration.
4. Remove helpers that call the platform home directory during tests.
5. Add parallel isolation and sentinel tests for every storage class.

## Acceptance criteria

- [ ] Bare `cargo test` cannot resolve the default application data root.
- [ ] Missing one required isolation value fails before opening any resource.
- [ ] Parallel tests use distinct roots and cannot delete each other's files.
- [ ] Database, audio, temp, logs, models, cache, and credentials are covered.
- [ ] No test relies on reading or hashing non-test data.
- [ ] Full Rust suite passes repeatedly in parallel.

## Verification

- runtime path unit matrix
- parallel isolated storage tests
- synthetic sentinel/default-path denial test
- repeated full Rust suite
- `pnpm privacy:check`

## Rollout and risks

Environment-only controls are easy to misconfigure. Constructor-level path
injection and fail-closed assertions are the durable boundary.

## Notes

- **2026-07-30:** private path and file observations were removed. The fix in
  the feature stack requires clean-history verification.
