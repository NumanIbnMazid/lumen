# LUM-0150 — Evaluate SQLCipher for transcript data at rest

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-30
**Issue:** #191
**Related:** LUM-0145, LUM-0148, LUM-0166

## Problem

The local database contains transcripts, recaps, notes, chat, and speaker
artifacts in ordinary SQLite. File permissions reduce accidental access but do
not protect data from another process running as the same user or from copied
storage. Product documentation must not claim database encryption until the
actual build and migration prove it.

## User impact

Lost devices, broad backups, malware, or copied support bundles can expose
sensitive meeting content.

## Goals

- Evaluate SQLCipher compatibility, performance, packaging, and migration.
- Protect new and existing local databases with a key held outside the file.
- Preserve crash recovery, sync, search, and export behavior.
- Provide rollback and recovery without silent plaintext fallback.

## Non-goals

- Migrating any non-test database during development.
- Treating file mode as encryption.
- Committing database copies or key material.

## Implementation plan

1. Build a pinned SQLCipher prototype for supported desktop targets.
2. Store the database key in the platform credential store with explicit error
   and recovery behavior.
3. Migrate a generated synthetic database through copy, verify, atomic swap,
   crash interruption, and rollback.
4. Benchmark open, migration, FTS, transcript load, write, sync, and vacuum.
5. Test WAL/SHM/temp/backup/export behavior for plaintext remnants.
6. Update documentation only after the shipped binary is mechanically verified.

## Acceptance criteria

- [ ] A generated database is unreadable without the credential-store key.
- [ ] Migration preserves every synthetic row and passes `cipher_integrity_check`.
- [ ] Interrupted migration leaves the source recoverable and never silently
      opens plaintext.
- [ ] WAL, SHM, temp, and backup artifacts do not expose plaintext content.
- [ ] Performance stays within documented desktop budgets.
- [ ] macOS packaging, signing, update, and rollback tests pass.
- [ ] Independent security review approves key lifecycle and failure behavior.

## Verification

- generated high-volume synthetic database
- SQLCipher integrity and wrong-key tests
- crash-point migration matrix
- performance benchmark and native smoke
- package/sign/update verification
- `pnpm privacy:check`

## Rollout and risks

Encryption migration is destructive if implemented incorrectly. Development is
limited to generated data until independent review. Production migration
requires a versioned backup/rollback design and explicit release approval.

## Notes

- **2026-07-30:** machine-specific sizes and database observations were removed.
  No implementation or migration has started.
