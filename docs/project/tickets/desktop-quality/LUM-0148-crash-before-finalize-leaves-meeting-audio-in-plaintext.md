# LUM-0148 — Crash before finalize can leave plaintext meeting audio

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-30
**Issue:** #189
**Related:** LUM-0144, LUM-0145, LUM-0150, LUM-0162

## Problem

Capture writes temporary plaintext audio before the encrypted recording is
finalized. A crash, panic, or power loss can bypass the normal sealing and
cleanup path. Startup recovery must not expose, copy, or log the audio.

## User impact

Sensitive meeting audio can remain readable on disk after the application
appears to have stopped.

## Goals

- Minimize the plaintext lifetime and permissions.
- Seal recoverable temporary audio on startup.
- Destroy unrecoverable plaintext safely and visibly.
- Keep tests and development processes isolated from default data roots.

## Non-goals

- Reading non-test audio during development.
- Treating file-mode changes as encryption.
- Silently deleting a recoverable user recording.

## Implementation plan

1. Create temporary capture files with restrictive permissions and an
   authenticated metadata sidecar.
2. Prefer streaming encryption or bounded encrypted chunks so a full plaintext
   file is never required.
3. On startup, enumerate only the application-owned temp namespace, validate
   ownership and state, then seal or securely remove.
4. Make recovery idempotent across repeated crashes.
5. Add synthetic crash points before, during, and after seal/rename.
6. Surface recovery outcome without paths or content.

## Acceptance criteria

- [ ] New temp audio is never world/group readable.
- [ ] A crash at every instrumented point leaves either encrypted recoverable
      audio or no plaintext artifact.
- [ ] Startup recovery is idempotent and limited to the isolated namespace.
- [ ] Logs and UI contain no local path or audio content.
- [ ] Native tests use generated audio in a temporary data root.
- [ ] Independent security review confirms key and cleanup behavior.

## Verification

- synthetic audio crash-point matrix
- file-mode and plaintext-signature inspection
- repeated startup recovery test
- native macOS smoke in an isolated root
- full Rust suite
- `pnpm privacy:check`

## Rollout and risks

Secure deletion is storage-dependent; reducing plaintext creation is stronger
than relying on overwrite. Recovery must never traverse broad or user-selected
directories.

## Notes

- **2026-07-30:** private file counts, sizes, and observations were removed.
  The ticket remains P0 until crash-safe encryption is verified.
