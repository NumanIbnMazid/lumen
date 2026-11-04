# LUM-0357: Send reviewed meeting actions to Towline without duplicates

**Issue:** #582
**Status:** In Progress
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Depends on:** LUM-0349 / #566 / PR #580

## Problem
Meeting action items currently need manual copying into the task app. Add an explicit reviewed transfer from Lumen to Towline on existing infrastructure, with reliable retry, a source link and observed task status. Only selected action text and reviewed optional fields leave Lumen; never upload a full transcript automatically.

## Scope

### In scope
Use the existing verified native credential boundary from the dependency change. Add a protected-only Towline connection, durable local transfer outbox, origin/account binding, bounded authenticated HTTPS calls without redirects, and receipt/status presentation. Add selected-action review controls to SessionRecapTab and connection controls to Automations. Wire strict navigation-only Lumen source links through the official Tauri deep-link support after dependency/capability review. Coordinate the paired Towline authenticated atomic task-receipt endpoint, named scoped-token UI and dedicated source action under Towline issue239.

Implementation modules: desktop Rust towline transport/outbox and IPC; additive database registration; React TowlineActionTransfer/SessionRecapTab/Automations; Tauri deep-link configuration and validated session routing; native operator runbook. Keep credential prerequisite files owned by PR580 and preserve other active Lumen work.

### Out of scope
automatic recap content changes, inferred assignment/dates, bulk transcript transfer, OAuth, shared-project automation, semantic deduplication of reworded actions, paid services or public/store release.

## Acceptance criteria
Selected synthetic action creates exactly one task even after ambiguous network success, restart, concurrent send or explicit retry. Same transfer key with changed payload conflicts rather than overwriting. Tokens stay in the native credential store; unavailable storage or revoked credentials cannot report Connected. Endpoint/account changes cannot send pending work to another destination. Source action opens the exact synthetic meeting in warm/cold app startup. Explicit refresh reports Open, Completed, Missing or Unavailable with checked time. Keyboard and both light/dark themes work. Another open Towline device receives the created task.

## Verification
Meaningful synthetic RED/GREEN at transport, storage, identity and UI boundaries; focused Rust/TypeScript tests; relevant canonical verification, ticket guards, dependency review and independent security/correctness review. Native testing uses disposable data and credential namespaces only. Name untested OS lanes. Existing hardware only; no new recurring service or AI calls. Actual owner credential entry remains an explicit user setup action. No integration success is claimed before implementation.


## Work record
2026-11-04: Owner authorized research and implementation in both apps with unattended technical decisions. Selected deep-research for source/official-document comparison and separate implementation/review/verification. Existing credential work was discovered in its active worktree/PR and will be reused, not duplicated. Ordinary safe implementation choices are delegated; paid/external destructive decisions remain outside this scope.

## Implementation paths
- `apps/desktop/src-tauri/src/towline.rs`, `db/towline.rs`, `ipc/towline.rs`: protected connection, durable transfer outbox and transport. Additive wiring in db/mod.rs, ipc/mod.rs, main.rs.
- `apps/desktop/src/components/TowlineActionTransfer.tsx`, SessionRecapTab and Automations: reviewed selection, connection and observed status.
- Native deep-link plugin/configuration and strict source navigation; `docs/guides/11-LIVE-DESKTOP-TESTING.md` for the operator flow.

## Run and working assumptions
The feature branch began on reviewed credential prerequisite commit9f52630b. PR #580 is now merged as df370ab6f16332f9bb9594b2472906436b254e4e; the parent verified hosted checks green and will preserve this tested branch and apply only the feature commit onto a fresh branch from current main before integration. Unchanged exact action text within the same meeting reuses a durable transfer identity; reworded actions require a new review. Version one sends to personal Inbox. Native credential support is macOS/Windows; Linux connection remains unavailable until a protected backend exists. Existing implementation/review agents are reused with disjoint ownership. Desktop app runtime cannot attach the repository CLI watchdog to its current session; checkpointed autonomous work continues, but automatic restart is not claimed.

2026-11-04 dependency decision: use official Tauri deep-link2.4.10 and single-instance2.3.7 plus JS deep-link2.4.7, all MIT OR Apache-2.0 from tauri-apps/plugins-workspace. Their manifests support the existing Tauri2.11/Rust1.89 boundary; newer latest releases would raise it. Only the main window can read the navigation event. No runtime dynamic protocol registration, transcript/content URLs, new server, or paid service. Sources: https://v2.tauri.app/plugin/deep-linking/ and published crates.io manifests.

## Verification checkpoint — 2026-11-04

Implementation and independent source reviews are complete on the feature branch; status remains In Progress because this is not integrated or installed-release acceptance. Full `pnpm verify` completed successfully at2026-11-03T20:26:52Z in this worktree: TypeScript3303 passed/84 skipped, Rust2527 passed/79 skipped, plus typecheck, formatting, Clippy, manifest and harness checks. Evidence: `reports/agent-runs/20261104-towline-integration/verification/check-0002.log` and `verification.jsonl`. Earlier failed attempts remain recorded.

Focused connector16/16, UI/host42/42 and navigation23/23 passed after meaningful regression failures. Independent review caught and verified fixes for permanent-delete outbox cleanup and reviewed/saved destination binding under the native owner lock. Browser design QA passed11 synthetic flow checks in daybreak/midnight, including narrow layout. A disposable macOS production credential-adapter probe proved verified write, exact fresh-process read and verified deletion without touching owner entries. These are distinct lanes, not a claim of an installed end-to-end transfer.

The source navigation's actual installed cold/warm protocol launch, installed app credential identity, Windows runtime, and actual Lumen native HTTPS-to-Towline UI flow remain unverified. Linux protected connector storage is unsupported. Paired Towline API and two-receiver synthetic checks are recorded in its own readiness run; hosted DO/PostgreSQL/platform delivery is not inferred from local fixtures.

User setup and account boundaries: [Towline integration guide](../../../guides/towline-integration.md). Connections/receipts do not automatically migrate from signed-out Lumen to a cloud account. Finish pending guest transfers and disconnect before first sign-in; disconnect or revoke the Towline token before cloud-account deletion. Permanent meeting deletion removes local transfer payloads, not remote tasks. No implicit credential adoption or ownership relaxation was added.

Final evidence and remaining acceptance: `reports/agent-runs/20261104-towline-integration/final-verification-summary.md`. Parent retains integration, private PR, Project readback and platform-release ownership. No commit/merge or installed delivery is claimed by this documentation checkpoint.

Prerequisite update: PR #580 merged as df370ab6f16332f9bb9594b2472906436b254e4e. The successful verification above predates the planned fresh-branch integration onto main5144b63e; rerun canonical verification after that integration before claiming integration readiness.

Documentation guards passed in this worktree: `pnpm tickets:issues` (352 tickets), `pnpm tickets:check` (no new unbacked status claims;38 known violations remain baselined), and `pnpm rules:check` (25 entrypoints). No heavy gate was rerun during this documentation-only pass.

2026-11-04 tracking correction: this unmerged feature originally used LUM-0356. Concurrent main work already assigned that number to the separate operations ticket #583. This feature now uses the next unused ID LUM-0357 while preserving issue #582 and its preparation evidence. The merged operations record is unchanged.

## Owner review / decision
The owner directly answered “Approve cleanup and resume” to the combined fresh six-hour verification and generated-cache cleanup question on2026-11-05 (client date; receipt2026-11-04T18:14:37Z). Only the identified generated incremental compiler cache was authorized; source, recordings, app data, other caches and owner processes remain excluded. The expired sealed run remains unchanged.

Fresh supervised continuation: `reports/agent-runs/20261105-towline-0357-resume`, with an immutable six-hour ceiling and direct approval receipt. Before cleanup, every path ancestor and descendant was checked for symlinks, compiler/test process names were absent, and the whole shared target had no open handles. Removed only `target/debug/incremental`:3937 generated regular files,14.996GiB allocated at removal (the earlier estimate was about13GB). Other runs' stray targets were preserved. No CACHEDIR.TAG was fabricated and no blanket Cargo cleanup ran.

Canonical `pnpm verify` on the integrated base5144b63e passed in this continuation at2026-11-04T18:31:22.795Z (started18:27:59.252Z):3332 TypeScript tests passed/84 skipped,2573 Rust tests passed/79 skipped; harness30/30 and personal-launch4/4, Biome, version checks, typecheck, Rust format and Clippy also passed. Official evidence: `reports/agent-runs/20261105-towline-0357-resume/verification/check-0001.log` and its ledger. No product file changed during verification. Post-gate disk measurement31.188GiB remains under40GiB; exit3 reports only2 untouched foreign worktree targets, no unmeasured locations. Historical preparation-tree verification and installed/native/platform limits above still apply. At verification time, product changes were staged on the delivery branch, uncommitted and unmerged. No PR, signing, publication or owner-app action is authorized by this cleanup approval.

Latest-main boundary: read-only comparison found remote main3611823f is2 backup-delivery commits beyond verified base5144b63e. Three additive documentation/IPC overlaps need preservation on integration; no reset/rebase has run. Verification above does not cover that later base. Parent must integrate and verify the resulting tree before treating it as latest-main delivery.
