# LUM-0344: Locked transcript backup gives a clear recovery action and lets other changes sync

**Status:** Done
**Issue:** #557
**Landed:** 4a92af27a267c5d332c0463ad219db99868209ac
**Created:** 2026-10-23
**Updated:** 2026-10-23
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0269, LUM-0016

## Problem

When this device cannot access the account transcript encryption key, queued transcript uploads stay pending safely. The general sync UI presents this as ordinary progress with a spinner and does not direct the reader to unlock backup. In a synthetic queue with 50 locked transcripts and a summary, the same 50 rows fill every batch and the summary never uploads.

## Scope

### In scope

Show an actionable locked-backup state in the shared sync presentation, link to the existing Transcript backup section, and exclude blocked transcript uploads from further claims during that tick while leaving them pending. Preserve higher-priority signed-out, offline, paused, and conflict states. Successful recovery must make pending transcripts eligible again. Locked transcripts must also stop suppressing remote pulls once other uploadable work is below the existing backlog threshold. Queue read errors must retain the conservative pull deferral.

### Out of scope

Reading or changing private data, entering a passphrase, changing cryptography/auth/account boundaries, voice model changes, or claiming real account sync completed.

## Implementation plan

- Shared status and navigation: apps/desktop/src/hooks/useSyncStatus.ts, components/CloudSyncActivityIndicator.tsx, components/CloudSyncSettingsPanel.tsx, components/TranscriptBackupSection.tsx, lib/settingsNavigation.ts, pages/Settings.tsx.
- Queue scheduling: apps/desktop/src-tauri/src/sync/push_tick.rs and db/mod.rs, with the narrowest eligible-claim helper needed.
- Regression tests at presentation, interaction/navigation, and synthetic SQLite queue layers.
- Update docs/guides/11-LIVE-DESKTOP-TESTING.md for the recovery link.

## Acceptance criteria

1. Locked pending backup gives an accurate warning and a direct recovery link, with no progress spinner.
2. Other sync states keep their appropriate precedence; arbitrary errors containing locked do not trigger backup recovery.
3. A full locked batch does not starve other eligible changes; locked transcripts remain pending and are never acknowledged or uploaded without their key.
4. Unlocking makes transcripts eligible again and uses the existing owner-operated recovery flow.
5. Focused tests, full gates, independent correctness/security review, and light/dark UI verification pass before integration.

## Verification

Focused vitest status/settings/navigation tests; existing backup interaction tests; Rust queue tests with synthetic rows; pnpm tickets:issues, pnpm tickets:check, pnpm rules:check; pnpm verify and current-head pnpm ci:parity when hosted CI cannot start. Browser design QA in daybreak and a dark theme. Native/account sync is not claimed without owner recovery and live readback.

## Rollout

No schema migration, key change, or queue deletion. Existing locked rows stay pending until recovery.

## Notes

2026-10-23: debugger reproduced misleading progress and batch starvation independently. Capabilities selected: implementer for this bounded repair, fresh reviewer plus security reviewer for encryption/queue safety, browser skill for light/dark visual validation. Parent owns integration.

2026-10-23: Implementation uses the assigned implementer role and focused Vitest,
TypeScript, Biome, and synthetic SQLite test commands; no additional skill or
subagent is needed for this bounded unit. Shared presentation recognizes only
the exact pending backup-lock diagnostic, offers a recovery link, and preserves
other status precedence. Navigation waits for the backup section to mount and
focuses it without invoking recovery. Normal and shutdown push loops skip
transcripts after the first locked batch for that tick; a new tick clears the
exclusion. Cryptography, account checks, and recovery commands are unchanged.

2026-10-23: Red tests reproduced misleading progress, missing backup navigation,
locked-only repeated claims, and starvation with 75 transcripts plus a summary.
After the repair, 38 focused frontend tests, the full desktop suite (2,076
passed, 76 fixture-dependent skips), desktop TypeScript, scoped Biome/rustfmt,
six Rust queue-claim tests, and ticket/rules guards passed. Independent review, light/dark browser QA, full
repository gates, and integration remain with the parent. No native account
recovery or actual cloud upload is claimed.

2026-10-23: Independent correctness review found that the pre-push backlog count
also suppressed remote pulls for every tick with more than 30 locked rows. The
same repair now rechecks uploadable pending/in-flight work after a lock is
observed. Downloads may proceed when only locked transcripts or a small eligible
backlog remain; a large eligible backlog or failed count keeps upload priority.
Synthetic tests cover locked-only downloads, mixed/in-flight backlog, and a
queue read error. All three new regressions failed before the correction and
passed after it; the six queue-claim regressions still pass. Independent
correctness review found no remaining issue. Security review and integration
gates remain parent-owned.

2026-10-23: Independent correctness and security reviews approve the final repair. Browser design QA of the real React frontend passed in daybreak and midnight: the lock warning replaces both progress spinners, header and panel links focus Transcript backup, and the existing empty recovery form remains disabled. Ten ordinary status/theme combinations retained their expected presentation. No native IPC, account recovery, cloud upload, or credential entry was performed. A separate cleanup review found no unnecessary helpers, debug code or unrelated changes.

2026-10-23: Landed in PR #558 as commit 4a92af27. The squash tree matches verified commit d5a535e5. Full pnpm verify and clean-worktree CI parity passed: 3,138 TypeScript tests and 2,429 Rust tests passed, with 84 and 78 skips respectively. Independent correctness/security review and light/dark browser design QA passed. Hosted CI executed zero steps because of billing; LUM-0243 tracks its rerun. The code repair is complete. Actual encrypted transcript uploads still require owner-operated recovery in the app and are not claimed as completed.
