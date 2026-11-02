# LUM-0348: Personal AI model choice and simple setup

**Status:** Done
**Issue:** #565
**Landed:** 31598d11482305b5cb638e3c62bcd232e3f06b9f
**Created:** 2026-11-03
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature

## Problem
Personal users need direct AI chat with clear connections, available model choices and supported reasoning controls. Startup, optional service roles and documentation should be understandable without maintainer knowledge.

## Scope

### In scope
Research current official API and installed-assistant integrations, implement supported account/model/effort selection and direct chat improvements, simplify personal startup with explicit optional service entrypoints, add in-app help and contributor documentation, audit and verify the changed user journeys.

### Out of scope

Unsupported subscription token extraction, fake model access, private library testing, repository publication and automatic paid experiments are out of scope.

## Acceptance criteria
- Connection/model/effort controls reflect actual provider capabilities and fail clearly for unavailable models.
- Users can chat in Lumen through supported BYOK or officially supported installed-assistant connections.
- Personal startup has a clear standard command and actionable prerequisite diagnostics; optional dashboard/API roles are explained.
- In-app guidance covers setup, credentials, model choice, billing and local/backup data boundaries.
- Focused tests, full verification, independent review and light/dark browser QA pass; native isolated testing is attempted when feasible and its limits reported.

## Verification
Product verification at commit 5e305f57 passed all five exact canonical gates: `pnpm verify`, `pnpm tickets:issues`, `pnpm tickets:check`, `pnpm rules:check`, and `pnpm privacy:check`. Full verification passed 3,184 TypeScript tests (84 skipped) and 2,488 Rust tests (79 skipped), including lint, typecheck, strict Clippy and the unchanged watchdog harness. [All hosted checks](https://github.com/NumanIbnMazid/lumen/actions/runs/41536679452) passed before [PR #568](https://github.com/NumanIbnMazid/lumen/pull/568) was squash-merged.

Independent native correctness/security, startup/help, settings persistence, chat layout and recording-assistant reviews accepted the final changes. [Synthetic browser QA evidence](../../testing/evidence/lum-0348/README.md) covers Daybreak and Midnight, keyboard/focus, narrow layout, Help links, saved choices, replies and cancellation. Native IPC, private-library isolation, real accounts and paid provider inference were not tested. No personal content or credentials appear in evidence.

## Work record
2026-11-03: Owner explicitly requested unattended work and delegated routine product decisions, implementation and testing. Deep research, official OpenAI documentation, independent review and isolated desktop testing selected. Maximum four-hour supervised execution window, thirty work units, default USD25 recorded-cost ceiling; actual cost may be unmeasured. Publication remains a separate reviewed action.

## Implementation plan

1. Audit native text_provider.rs and assistant_cli.rs, Settings/provider controls, session and cross-meeting chat, and source startup scripts. Research official model/effort and subscription boundaries and comparable open-source apps.
2. Implement capability-aware native provider connections and model discovery/selection with validated effort options; preserve existing managed routing and sanitize errors.
3. Integrate direct chat model controls and in-app setup/help; preserve light/dark themes and saved settings.
4. Simplify package.json startup commands and add actionable prerequisite/service guidance in README and apps/website-docs.
5. Run focused contract tests, independent review, synthetic browser/native QA and full gates; ship through green CI PRs.

## Rollout and assumptions

User delegated product decisions and routine implementation/testing while unavailable. Do not expose invented models or reuse private login tokens. Official account/CLI mechanisms only. Existing user libraries and owner processes are preserved. Native test libraries are disposable and synthetic. Paid real-provider calls, credential entry and publication remain outside this run. Research is in research_notes/Lumen model choice and usability/.

## Refined execution brief

GOAL: Personal users can start Lumen easily, connect supported AI, choose a real model and supported effort, and chat with explicit control over meeting context.
CONTEXT: React/Tauri desktop; native text_provider.rs and assistant_cli.rs; existing personal launcher, Settings tabs, meeting assistant and local backup.
SCOPE: Personal startup aliases and read-only doctor; bundled Help; capability-aware provider/model/effort settings and direct chat; tests and current user/runbook documentation. Excludes publication, real inference, credentials, private libraries, database replacement and managed auth changes.
ACCEPTANCE: Standard startup launches only the personal desktop; doctor reports actionable prerequisites without mutations; offline Help links to real settings; chat exposes connection/model/effort and explicit context, with cancellation and errors; unsupported model controls are never invented; existing settings and grounded chat remain compatible.
VERIFICATION: Focused Node/Vitest/native contract checks, desktop typecheck, synthetic browser QA in daybreak and a dark theme; every manifest gate through run-state verify (pnpm verify, tickets:issues, tickets:check, rules:check, privacy:check). Native launch only after reviewed isolation is feasible.
BUDGET: M2; existing four-hour, thirty-unit, USD25 recorded-cost ceilings; cost unmeasured where unavailable; wind down at 80%. No additional workers. Parent provides independent review/integration.
ASSUMPTIONS: Default personal startup is authorized; optional services remain explicit. Unknown model IDs may use a clearly labelled manual fallback with conservative effort support. Installed-assistant use requires official evidence and isolated no-tool execution. Browser QA is sufficient to continue if native isolation cannot be established, with that limitation reported.

2026-11-03 capability selection: writing-for-humans for product copy and handoffs; run-state verification ledger for gates; existing parent/researcher artifacts for independent research/review. Runtime catalog reviewed; no workers spawned under the execution assignment. OpenAI documentation skill will apply when implementing OpenAI integration; repository plumb-check skill will apply at verification.

2026-11-03 Unit 1: Personal start/dev aliases, explicit optional services, read-only prerequisite doctor and offline Help guide implemented. Doctor tests (3), launcher tests (4), Help link test (1), desktop typecheck and ticket/rules/privacy guards pass. Native launch and browser visual QA remain pending. Parent owns independent review and native isolation.

2026-11-03 Units 2/3: Added dated model/effort suggestions, authenticated catalog refresh, manual IDs, bounded official API requests and explicit Claude Code choices. Added ephemeral general chat with no implicit library context and explicit finished-recording selection. Independent review fixes preserve old GPT-5 low-effort requests, stop post-cancellation audit/repair calls, allow recording-list retry and sanitize personal errors. Focused UI13 and native migration/cancellation regressions pass. Broader product gates passed before review fixes and are being repeated. Full verify is blocked in the executor by sandbox-denied process inspection in the unchanged watchdog ownership test; parent must execute the unchanged canonical gate. Parent browser QA is available; native live testing remains deferred because whole-process isolated storage is not established. No real credentials or inference used.

2026-11-03 Browser QA follow-up: corrected Settings tab URL synchronization and moved pending autosaves into the shared provider so immediate navigation preserves choices. Writes are serialized, revision retries retain unrelated external changes, and failed drafts remain in memory with a safe retry banner. Focused page/provider tests cover the reported Help route sequence, immediate Max-to-chat navigation, concurrent edits and persistence failure. Minor effort provenance and personal/managed preview parity fixed. An unchanged Pulse follow assertion failed once in parent full verification; twenty isolated runs did not reproduce it. Its test now awaits mutation delivery instead of a timer, preserving every assertion; full TypeScript rerun passed before later Settings fixes. Fresh preview HTTP readback now matches disk. Final re-review, fresh visual QA and canonical full verification remain pending.

2026-11-03 Integration boundary: all independent native, startup/help, settings persistence, compact chat and test-synchronization reviews approve. Fresh synthetic browser QA passed in Daybreak and Midnight, including immediate model/effort navigation, Help links, visible replies, keyboard, disabled/loading and Stop recovery states. Narrow960px and reduced-motion/transparency/high-contrast emulation checked; native/account access remains untested. Full TypeScript gate passed3182 tests with84 skipped. Final canonical full verification and green-CI PR integration remain. Follow-ups LUM-0349/#566 (durable credentials) and LUM-0350/#567 (official ChatGPT plan OAuth) are synchronized Todo; neither is claimed delivered by this ticket.


## Delivery

2026-11-03: Merged in PR #568 after every hosted check passed. Direct personal chat, explicit recording context, supported API and Claude Code model/effort choices, simpler personal startup and bundled Help are delivered. The final browser follow-up removed duplicate AI controls in the recording Assistant. Settings changes survive immediate navigation and preserve later user intent during queued saves.

The final pass used the existing independent reviewers and canonical run-state verification/completion commands; no additional implementation workers were started. Product code is frozen. This ticket's completed scope does not claim a ready-to-publish distribution or universal subscription access.

Remaining work is tracked separately: durable credential backends in LUM-0349/#566; official app-owned ChatGPT plan connection in LUM-0350/#567; native dependency advisories in LUM-0346/#562; publication, installers and real-account recovery in LUM-0347/#563. Native interactive QA remains unavailable until whole-process storage isolation is reviewed. API Max is not Codex Ultra, and listed models do not establish account entitlement. Folder backup does not establish remote Drive upload or multi-device database/speaker synchronization.
