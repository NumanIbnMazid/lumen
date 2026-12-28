# LUM-0353: Detect missing Claude Code sign-in before summary requests

**Status:** Done
**Issue:** #576
**Created:** 2026-11-04
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0352
**Landed:** f266e18f0dc3d5a8a00b1539e0bbb0a8b5d10b1e (PR #577)

## Problem
Summary generation gets past compatibility checks but fails with a generic sign-in/usage message. The signed-in official CLI loses access to its login when Lumen strips the standard USER environment variable. Controlled auth-status checks reproduce loggedIn false with the old environment and true when only USER is restored. Lumen also needs a specific preflight error when sign-in is genuinely missing.

## Scope
### In scope
Preserve standard OS user identity and check the selected official CLI authentication status before inference, preserve bounded output and cancellation, return a specific safe sign-in error, and document the exact recovery step. Ensure nonzero status can be inspected without leaking account details or confusing errors with successful summaries.
### Out of scope
No credential entry or extraction, private transcript retries, paid inference, policy bypass, provider/model changes, or unrelated platform work.

## Acceptance criteria
- The official CLI can discover its existing sign-in without forwarding credentials or weakening environment isolation.
- A signed-out CLI produces an explicit Claude Code sign-in error before any meeting text is sent for inference.
- A signed-in CLI proceeds through all existing privacy, model and effort checks; malformed or failed status checks fail safely.
- UI errors explain the command to sign in and distinguish Claude Desktop from Claude Code without exposing account details or raw CLI output.
- Synthetic process tests reproduce the current failure and exercise both signed-in and signed-out paths, output bounds and cancellation.
- Independently reviewed repair passes relevant gates and green CI before merge, with a safe app update.
- Live account status is read back only after the user completes sign-in; actual recap success is not inferred from status or synthetic tests.

## Implementation plan
1. Reproduce with official non-inference status and trace adapter errors.
2. Repair assistant_cli.rs status/transport handling and userFacingError.ts mapping with regression tests.
3. Update Personal AI guidance, quickstart and operator documentation where needed.
4. Run focused/full gates, independent correctness/security review, PR integration and safe runtime update.

## Verification
Focused Rust adapter and TypeScript error tests, pnpm verify, tickets:issues, tickets:check, rules:check and privacy:check. Only synthetic CLI fixtures and non-inference official status checks. Account login requires the user.

## Refined brief
GOAL: Identify and resolve the current installed Claude summary blocker without hiding its cause.
CONTEXT: Compatibility repair is merged; controlled non-inference checks isolate removal of USER as the cause of lost CLI sign-in. Empty-input validation accepts production flags.
SCOPE: Authentication preflight, safe actionable diagnostics and setup guidance; no credential automation or paid/private inference.
ACCEPTANCE: The criteria above; live status and real recap outcomes remain distinct.
VERIFICATION: Focused failure-before/success-after tests, independent review, canonical gates and green CI.
BUDGET: M1 supervised, four hours, twenty units, cost unmeasured without telemetry.
ASSUMPTIONS: Existing fix/merge and safe restart authorization persists. Prior completed runs and paused automation remain stopped.

## Work record
2026-11-04: Selected repository debugger procedure and independent provider-contract/security review, with canonical run-state scripts. No additional skill required for native process and safe error mapping. Investigation is in an isolated worktree to preserve the running app. The user received the exact sign-in command; implementation continues independently while awaiting their account step.

2026-11-04: User confirmed CLI sign-in. Further isolation corrected the initial diagnosis: interactive-shell auth works, while the adapter loses it by removing USER. Restoring only USER succeeds; LOGNAME and SHELL do not. Existing provider and ChatGPT connection support is being independently audited following the user request; no unsupported subscription access will be claimed.

2026-11-04 verification: Two focused native regressions failed before the repair; all 12 adapter tests pass afterward. Frontend focused tests passed, including four new safe error cases; an independent reviewer reran 79 error tests successfully. Independent correctness and security review approved. Synthetic browser Settings, Help and error reports were inspected in daybreak and midnight. Full pnpm verify passed with 3,257 TypeScript and 2,495 Rust tests; existing skips remain 84 and 79. An initial full run failed an unchanged 3.6-second watchdog fixture startup race; the isolated test and subsequent full run passed, and the failure is retained in local evidence. No actual recap, paid inference or private-library QA was performed.

2026-11-04 delivery: PR #577 merged after all 13 CI checks passed. Personal app bundle built and code-signature verified; installed executable SHA-256 e4220d74bb47dd86d88278158929a505a8df254cbc7c862b03c8244878b81471. Before the previously authorized update, the running instance had no writable audio/media handles or child work. The main checkout fast-forwarded to the reviewed merge and the development app restarted; the new process executable inode matches its newly built file. Actual private recap success remains pending the user retry and is not claimed. ChatGPT plan work is tracked separately in #566/#567.
