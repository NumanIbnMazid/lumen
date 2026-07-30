# LUM-0179 — Development watchers must not reopen non-test data after agent edits

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #236
**Landed:**
**Related:** LUM-0162, LUM-0148

## Problem

A running Tauri development watcher can rebuild and relaunch when Rust source is
edited. If the relaunched process has no explicit isolated data root, it can
open the default application data directory. Automated development work must
never make a source edit that causes execution against non-test user data.

## User impact

An unintended relaunch can touch recordings, transcripts, sync queues, or
credentials without the user initiating an app action.

## Goals

- Make automation-launched development and test processes fail closed without
  an isolated data root.
- Detect unrelated interactive watchers without killing or reconfiguring them.
- Separate build-only validation from native runtime validation.
- Document a safe live-app workflow for future agents.

## Non-goals

- Signalling, killing, attaching to, or changing an existing user process.
- Reading or hashing a non-test database as a safety check.
- Reusing a normal development profile for automated QA.

## Implementation plan

1. Require an explicit automation/test mode plus isolated data, cache,
   recordings, logs, token, and user identifiers before native launch.
2. Fail closed when any required isolation value is absent.
3. Provide a dedicated launcher that creates a temporary root, validates it,
   records its paths, and refuses ambiguous process ownership.
4. Teach source-edit workflows to use build/test commands that do not attach to
   an existing watcher.
5. Add synthetic sentinel tests proving no default-path access.
6. Document cleanup and recovery without destructive broad-path commands.

## Acceptance criteria

- [ ] Automated native launches cannot resolve a default user data root.
- [ ] Missing or partial isolation exits before database/audio initialization.
- [ ] Build-only Rust validation does not relaunch an unrelated app.
- [ ] The launcher never kills or reconfigures an existing process.
- [ ] Tests prove isolated logs, database, cache, recordings, and credentials.
- [ ] Handoff documentation contains the exact safe startup and navigation flow.

## Verification

- runtime path unit tests with missing-variable permutations
- isolated native smoke with synthetic sentinel files
- watcher coexistence test without process mutation
- desktop build/test commands
- `pnpm privacy:check`

## Rollout and risks

Process detection is inherently racy. The safety boundary must be enforced
inside the launched application before data initialization, not only in a shell
wrapper. Existing processes are observational context only.

## Notes

- **2026-07-30:** private process IDs, paths, and database observations were
  removed. The operating constraint remains: never kill or reconfigure a user
  process.
