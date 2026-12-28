# LUM-0351: Recording stays usable and app errors explain the failed action

**Status:** Done
**Issue:** #570
**Landed:** 41206968d4afb29996e0573830a48ebb578a0ca2 (PR #571)
**Created:** 2026-11-03
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug

## Problem
A personal recording attempt displayed only UNEXPECTED. Local diagnostics show capture started while optional live captions lacked a transcription key. The shared error dialog drops the original cause and command context; its copied reference is not written to the log, making diagnosis difficult. The owner also requests clear app-wide error reporting.

## Scope

### In scope
Fix the observed recording/caption setup behavior, make provider setup guidance accurate, and improve shared error presentation across desktop actions. Include action context, actionable known failure categories, bounded privacy-safe diagnostic details and a reference shared by the visible report and local log. Audit common direct, caught and unhandled failure paths and preserve useful recovery actions.

### Out of scope
No private-library mutation or reproduction using private recordings, credential entry, paid provider calls, subscription/auth bypass, publication, dependency or database replacement. Do not stop or reload the owner's running app during implementation. No claim that every unforeseen exception can have a specific recovery remedy.

## Acceptance criteria
- Recording without a transcription key continues as recording-only with clear caption setup guidance and no fatal recording error.
- Known provider, permission, device, file, database, network and quota failures describe what failed and what the user can do.
- Unexpected errors retain safe action/diagnostic information rather than only a generic sentence; report and log share one reference.
- No secrets, private meeting content or account identifiers leak into copyable reports, logs or fixtures.
- Shared dialogs are accessible in light/dark themes, and affected command and recording regressions have focused tests.

## Implementation plan
1. Isolate the observed startup and caption paths in ipc/transcription.rs and useRecording.ts; add regression tests before changing their behavior.
2. Improve lib/userFacingError.ts, globalErrorHandlers.ts, invokeWithFeedback.ts and their consumers/tests as one shared error system. Bound unknown-object traversal and diagnostic output; never include IPC argument values.
3. Audit remaining surfaced failures and error boundaries, integrate safe command context, and update the desktop testing runbook.
4. Independently review correctness/security, run focused tests, full verification and synthetic browser QA, then integrate through green-CI PRs.

## Verification
PR #571 merged after all 13 hosted checks passed. Full local pnpm verify passed: 3,253 TypeScript tests passed (84 skipped), 2,490 Rust tests passed (79 skipped), plus lint, typecheck, formatting, Clippy and version checks. tickets:issues, tickets:check, rules:check and privacy:check passed. Independent correctness and security reviews accepted the changes. Synthetic browser QA covered recording-only startup, shared errors in light/dark themes, keyboard focus, clipboard failure, small-window scrolling and library recovery. Native interactive recording and paid vendor calls were not performed. The updated personal desktop bundle was built, locally signed, verified and opened with owner approval; process identity and binary hash confirmed the fixed build, with Start recording available and no startup error dialog.

## Rollout and assumptions
The user explicitly requested the repair and app-wide clarity. Existing recording and managed authentication remain intact. Ordinary recording without captions is a supported workflow. A code fix is not proof that the already-running development process has loaded it; installation/restart must be verified separately without interrupting the owner.

## Refined brief
GOAL: Recording-only use works and failures identify the failed action, likely cause and safe next step.
CONTEXT: Personal React/Tauri app; optional transcription starts after native capture; shared classifier currently discards unknown causes and creates uncorrelated report IDs.
SCOPE: Recording/caption contract and shared desktop error presentation, with key consumers audited.
ACCEPTANCE: Criteria above; preserve privacy and real recording state on partial failure.
VERIFICATION: Focused failing-before/passing-after tests, independent review, full canonical gates and synthetic browser checks.
BUDGET: M1 supervised repair, four-hour ceiling, at most twenty units; cost unmeasured when no meter is available.
ASSUMPTIONS: Use a separate checkout to keep the owner's active app stable. The prior completed unattended run stays stopped.

## Work record
2026-11-03: Selected repository debugger procedure for cause isolation, scoped implementation delegation for the shared error layer, and independent correctness/security review. Existing run-state commands provide canonical evidence. Browser/computer-use skills will be read before any UI action. The plumb-check skill is not invoked because its trigger is an explicit migrated-command request. Read-only diagnostic filtering retained only the relevant failure mechanism; no private data is copied into this ticket.

2026-11-03 delivery: Missing transcription credentials now produce a nonfatal, provider-specific captions notice. Failed recording recovery retains usable Stop controls. Shared reports contain safe action context and a stable reference; audited consumers retain retry and partial-success behavior. The initial isolated dependency setup and one stale unsafe-copy test expectation were corrected before the full suite passed. The owner-approved app restart loaded the packaged build; no test recording was made in the normal library. Existing credential-storage and real-account follow-ups remain tracked separately.
