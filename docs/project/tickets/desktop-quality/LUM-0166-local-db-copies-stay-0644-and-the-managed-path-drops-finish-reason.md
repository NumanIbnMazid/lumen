# LUM-0166 — Harden local database modes and preserve finish reason

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #207
**Landed:**
**Related:** LUM-0145, LUM-0143, LUM-0090, LUM-0157

## Problem

Database sidecars, backups, and migration copies can retain permissive file
modes even when the primary database is hardened. Separately, the managed chat
response path can drop provider `finish_reason`, preventing the desktop from
distinguishing a complete response from truncation.

## User impact

Local copies can expose meeting data to other accounts on a shared machine, and
the Assistant can present a truncated answer as complete.

## Goals

- Enforce restrictive modes for every local database artifact.
- Apply the policy at creation, copy, migration, backup, and startup repair.
- Carry finish reason from provider through API, Rust client, and UI.
- Treat missing or truncated state honestly.

## Non-goals

- Encrypting the database (LUM-0150).
- Deleting existing data.
- Inferring finish reason from response length.

## Implementation plan

1. Centralize secure database-file creation and post-copy permission repair.
2. Cover main DB, WAL, SHM, backups, legacy migrations, and temporary copies.
3. Add a startup sweep limited to known database artifact names.
4. Version the managed response contract with nullable `finishReason`.
5. Preserve provider value end to end and render truncated/unknown states.
6. Add generated-file and contract tests across all paths.

## Acceptance criteria

- [ ] Every generated database artifact has owner-only permissions on supported
      Unix platforms.
- [ ] Startup repairs known legacy modes without broad directory traversal.
- [ ] Windows behavior is documented and tested through platform ACL helpers.
- [ ] Finish reason reaches desktop unchanged when provided.
- [ ] Missing or length-limited responses are never labelled complete.
- [ ] No local paths or content enter logs/evidence.

## Verification

- generated database artifact permission matrix
- migration/backup/startup repair tests
- API/Rust/desktop finish-reason contract tests
- native Assistant truncation UX
- `pnpm privacy:check`

## Rollout and risks

Mode repair must avoid following symlinks or changing unrelated files. Contract
rollout must remain backward compatible with servers that omit finish reason.

## Notes

- **2026-07-30:** machine-specific file listings and runtime measurements were
  removed. Both workstreams remain unmerged.
