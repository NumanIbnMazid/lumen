# LUM-0111 — Parallel auth-test isolation

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Owner:** Codex
**Created:** 2026-07-17
**Updated:** 2026-07-17
**Issue:** #223
**Related:** LUM-0103, LUM-0110

## Problem

Desktop unit tests share a process-global Supabase session. Parallel tests that
seed or clear that session can overwrite one another, producing a false failure
in user-scoped meeting visibility and making the quality gate unreliable.

## Goals

- Make tests that mutate the global auth session mutually exclusive.
- Preserve production authentication concurrency and behavior.

## Scope

### In scope

- A test-only auth-session guard and adoption at each current mutating test.
- A parallel full-suite regression run.

### Out of scope

- Changing production session storage or account-scoping behavior.

## Implementation plan

- `apps/desktop/src-tauri/src/sync/supabase_auth.rs` — expose the test-only
  process-wide guard alongside test session helpers.
- `apps/desktop/src-tauri/src/{db,sync}` — hold the guard for the complete
  arrange/assert/reset sequence in each global-session test.

## Data model / migrations

None.

## Acceptance criteria

- [x] A parallel full desktop test suite passes without the observed account-visibility race.
- [x] Production code paths are unchanged outside `cfg(test)`.

## Verification

- [x] `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml` — 601 passed, 9 ignored.

## Risks / edge cases

- A newly added global-session test must acquire the guard; keeping it next to
  the test helpers makes this contract discoverable.

## Notes / updates

- 2026-07-17 — Opened after a full parallel verification run exposed the race:
  the isolated account-visibility test passes, so the product query is not the
  failing behavior.
- 2026-07-17 — Completed: every current test that seeds or clears the shared
  auth session now holds the test-only guard for its complete arrange/assert
  sequence. A parallel full suite passed (601/601 active tests); no production
  code is compiled for this change.
