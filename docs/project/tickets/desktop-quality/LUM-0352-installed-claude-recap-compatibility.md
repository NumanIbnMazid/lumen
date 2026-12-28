# LUM-0352: Installed Claude can generate recaps when documented options are hidden from help

**Status:** Done
**Landed:** 0b0070f5c9924d8f694c19c260ef8a04dbcf6e88 (PR #574)
**Issue:** #573
**Created:** 2026-11-03
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug

## Problem
Recap generation through installed Claude is rejected before any request is sent. The installed official CLI supports the documented turn limit but omits it from help; Lumen incorrectly treats that omission as missing privacy controls.

## Scope
### In scope
Correct capability detection, retain every privacy control and the runtime turn limit, and cover authentic CLI help behavior with regression tests. Verify selected model/effort contract and document compatibility without claiming account access.
### Out of scope
No private recap retries or meeting fixtures, credential access, paid inference, vendor policy bypass, unrelated error-system redesign or automatic restart during a recording.

## Acceptance criteria
- Supported installed Claude passes preflight even when help omits the documented turn-limit option.
- Missing required privacy controls still fail before meeting text is sent.
- Every inference invocation retains the one-turn limit, disabled tools, isolated workspace and bounded cancellable transport.
- Tests reproduce the original failure using observed help structure and verify the full process boundary with synthetic input.
- The repair is independently reviewed, merged after green CI and made available to the app.

## Implementation plan
1. Reproduce assistant_cli.rs capability rejection with installed non-inference help and inspect recap routing.
2. Add realistic visible-option fixture and failing regression; separate help visibility from supported runtime options without changing privacy behavior.
3. Verify selected model/effort against official docs; update compatibility guidance and independently review the focused change.
4. Run focused and full verification, synchronize issue/Project status, merge through PRs and deliver the update safely.

## Verification
The authentic installed-help regression failed before the repair and all nine focused Rust adapter tests pass after it. Full pnpm verify passed, including formatting, Clippy, typecheck and TypeScript/native suites. Independent correctness and security reviews approved the change. Ticket, rules and privacy guards passed. The full suite passed 3,253 TypeScript tests and 2,492 Rust tests, with 84 TypeScript and 79 native tests skipped under existing conditions. Product PR #574 merged after all 13 hosted checks passed. Tests use synthetic CLI executables and no live inference. Installed --help/--version are diagnostics only; authentication, account access and an actual generated recap remain untested.

## Refined brief
GOAL: The installed Claude recap option accepts a compatible CLI without weakening privacy.
CONTEXT: Claude Code preflight requires visible help tokens; max-turns is documented but hidden in the installed version.
SCOPE: Native adapter, regression fixture and compatibility docs; no private-data or paid-provider tests.
ACCEPTANCE: Above criteria, including fail-closed privacy controls and runtime turn cap.
VERIFICATION: Focused reproduction, independent contract/security review and canonical gates.
BUDGET: M1 supervised, four hours, twenty units; cost unmeasured without telemetry.
ASSUMPTIONS: Existing authorization to fix and merge applies; app restart only at an authorized safe boundary. Completed prior runs and heartbeat stay stopped.

## Work record
2026-11-03: Selected repository debugger procedure, independent provider-contract research/review and canonical run-state commands. No additional skill needed for this focused native adapter repair. Isolated worktree preserves the running app. Official CLI and model references confirm the hidden option and supported model/effort contract; authentication and account access remain untested.

2026-11-03: The production change removes only the hidden turn-limit option from help visibility requirements. Every invocation still includes the limit and all privacy flags. A separate cleanup removed help fixtures derived from the required-flags list; observed option signatures now test compatibility. Quickstart documents installed Claude setup. Selected Opus 5.5/high is supported by the documented CLI contract; no user setting was changed.

2026-11-03: Delivered the reviewed repair to main through PR #574. The personal app bundle built and its local ad-hoc signature verified; installed binary matches the prepared artifact. At the authorized restart boundary the running development process held no writable media files or child processes. Updating the clean original checkout allowed its existing launcher to rebuild and relaunch; source, new binary timestamp and running executable inode were verified. No private recap was submitted. Selected computer-use skill for runtime observation; unbundled development app was not exposed to native UI inventory, so no native UI acceptance claim is made.
