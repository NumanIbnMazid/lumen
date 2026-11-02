# LUM-0345: User-owned providers and personal storage for open-source Lumen

**Status:** Done
**Issue:** #560
**Landed:** f329ba88f6bb19244b57f7c8f974aa062772b6fd
**Created:** 2026-11-02
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature

## Problem

Prepare Lumen for professional open-source use. A new user should understand how to run it, provide credentials for supported vendors, use officially supported local assistant integrations, and keep recordings and derived data in storage they control.

## Scope

### In scope

Audit the repository, licensing and contributor experience, onboarding, provider configuration and credential handling, managed-service dependencies, local persistence, and backup/sync. Research current vendor API and subscription integration boundaries. Implement a coherent local-use path, provider settings, and optional personal-storage backup with explicit restore and speaker-data boundaries. Update setup, architecture, privacy and operator documentation and tests.

### Out of scope

Changing repository visibility before publication review; rewriting published history; reading or migrating private application data; entering credentials; relying on undocumented subscription tokens; claiming backup is simultaneous database sync; paid production experiments.

## Implementation plan

1. Record a cited whole-project audit and architecture decisions.
2. Implement local-use and provider configuration through desktop settings, Rust IPC and existing adapters.
3. Integrate only supported assistant CLI mechanisms with bounded, explicit data access.
4. Implement optional personal backup using versioned manifests and safe export/restore semantics; keep SQLite authoritative locally and voice data opt-in.
5. Revise onboarding/settings and contributor documentation to match verified behavior.
6. Run focused and repository gates, independent correctness/security review, and light/dark browser QA. Track release-only blockers honestly.

Implementation units own database startup, personal AI transport/CLI, portable backup/import, and personal setup/distribution. Settings and IPC registration integrate sequentially. Evidence: [brief](../../../../briefs/0027-open-source-personal-workspace.md) and [research](../../../../reports/Lumen%20open%20source%20readiness.md).

## Acceptance criteria

- A documented setup needs no maintainer credentials for personal use.
- Supported providers expose truthful capabilities and credential requirements.
- Subscription support follows vendor documentation and distinguishes desktop apps, CLI login and billable APIs.
- Backup has an understandable folder structure, retry/failure status, credential exclusions and recovery guidance.
- Database and speaker identity portability are explicitly defined without unsafe live SQLite file sync.
- Relevant tests, pnpm verify, pnpm tickets:issues, pnpm tickets:check and pnpm rules:check pass; unexecuted native/account checks remain explicit.

## Rollout and decisions

Keep existing AGPL-3.0-only licensing. Preserve existing user data and managed-account security. User authorized product/implementation decisions on 2026-11-02. Research may narrow unsupported integration claims; implementation landed through reviewed PR #561.

## Work record

2026-11-02: Selected deep-research for vendor/storage evidence, official OpenAI documentation for supported subscription/CLI behavior, exploration for architecture, and independent reviewer/security-reviewer for integration. M1 supervised run, maximum three concurrent workers, session-judgment budget within repository ceilings, checkpoint after each unit. Run: `.plumbline/runs/20261102-open-source-personal-workspace/`.

## Verification

Focused synthetic tests cover unsupported database preservation, provider protocol/CLI boundaries, portable backup corruption and restore, setup and UI errors. Run the full `pnpm verify`, personal launcher tests, docs build, ticket/rules/privacy checks, and browser design QA in daybreak and midnight. Real credentials, vendor billing, native capture, real storage upload and installer signing require separate release validation.

## Implementation progress

2026-11-03: Integrated personal build/startup isolation, recording-only onboarding, native OpenAI/Anthropic/AssemblyAI and consented Claude Code, deliberate assistant-handoff JSON export, versioned personal folder backup and transactional independent-copy restore. Local SQLite remains authoritative; reusable voice profiles, credentials and device keys never enter portable bundles. Unsupported populated schemas fail without deleting the database. Settings now groups AI & summaries and Storage & backup, with unavailable managed controls hidden.

Independent reviews caught and corrected handoff export logging, inherited managed configuration, replay isolation, backup retry/identity/reliability preservation, provider error propagation and managed-provider selection. Production JavaScript dependency advisories reduced from 25 to zero with independent review and compatibility tests. Browser design QA passed 17 checks in daybreak/midnight. Native compatible updates reduce 26 vulnerability instances to 8 retained upstream libsql findings, with ten maintenance warnings and one Linux glib unsoundness warning. No advisories were suppressed. Rust minimum is now 1.89. Full native tests and strict Clippy passed in the reviewed dependency unit and in the final integrated `pnpm verify`. All hosted checks passed on the final implementation head, including native tests and the speaker regression harness. No publication or real account/native verification is claimed.


## Delivery and follow-ups

Implementation merged through [PR #561](https://github.com/NumanIbnMazid/lumen/pull/561) as commit `f329ba88f6bb19244b57f7c8f974aa062772b6fd`. All required hosted checks were green before the squash merge; PR Checks run 41508865246 and speaker harness run 41508865319 provide the final CI evidence. The full integrated feature/JavaScript gate passed 3,153 TypeScript and 2,479 native tests, with 84/79 configured skips. The native dependency unit also passed 2,479 tests, with 79 skips and one passing test with a background-thread cleanup warning; no baseline cause is asserted. Browser QA passed 17 checks plus two final screenshot checks. Current production JavaScript audit reports zero advisories. The new-commit secret scan passed; the historical scan's 36 findings were individually triaged as synthetic/noncredential material.

- [LUM-0346 / #562](../cloud-platform/LUM-0346-resolve-legacy-native-transport-advisories.md) tracks residual native dependencies and framework warnings.
- [LUM-0347 / #563](../operations/LUM-0347-verify-open-source-publication-and-installers.md) tracks hosting privacy, security reporting, exact redistribution notices and signed/native/account release evidence. Repository visibility is unchanged.

The optional local Plumbline executable also reports installation/version drift (missing managed core/05-writing-for-people.md and installation-ownership warnings). Repository rules:check passes; no governance file or owner installation was rewritten to conceal that diagnostic. Its prescribed repair is a separately reviewed `plumb upgrade`/`plumb init`, preserving project rules.


Final integrated verification on 2026-11-03: `pnpm verify` passed with 3,153 TypeScript tests and 2,479 native tests; 84/79 skipped, with no leaky-test warning in the integrated run. Personal launcher/Vite tests passed 4/4; docs build and process/privacy guards passed. Production JavaScript audit reports zero; integrated native audit returns exit 1 with the eight explicitly retained vulnerabilities, ten maintenance warnings and one glib unsoundness warning. The native audit is not green. No yanked packages were reported in the completed registry check.
