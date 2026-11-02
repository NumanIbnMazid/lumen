# LUM-0345: User-owned providers and personal storage for open-source Lumen

**Status:** In Progress
**Issue:** #560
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

Keep existing AGPL-3.0-only licensing. Preserve existing user data and managed-account security. User authorized product/implementation decisions on 2026-11-02. Research may narrow unsupported integration claims; implementation scope remains reviewable on a feature branch.

## Work record

2026-11-02: Selected deep-research for vendor/storage evidence, official OpenAI documentation for supported subscription/CLI behavior, exploration for architecture, and independent reviewer/security-reviewer for integration. M1 supervised run, maximum three concurrent workers, session-judgment budget within repository ceilings, checkpoint after each unit. Run: `.plumbline/runs/20261102-open-source-personal-workspace/`.

## Verification

Focused synthetic tests cover unsupported database preservation, provider protocol/CLI boundaries, portable backup corruption and restore, setup and UI errors. Run the full `pnpm verify`, personal launcher tests, docs build, ticket/rules/privacy checks, and browser design QA in daybreak and midnight. Real credentials, vendor billing, native capture, real storage upload and installer signing require separate release validation.

## Implementation progress

2026-11-03: Integrated personal build/startup isolation, recording-only onboarding, native OpenAI/Anthropic/AssemblyAI and consented Claude Code, deliberate assistant-handoff JSON export, versioned personal folder backup and transactional independent-copy restore. Local SQLite remains authoritative; reusable voice profiles, credentials and device keys never enter portable bundles. Unsupported populated schemas fail without deleting the database. Settings now groups AI & summaries and Storage & backup, with unavailable managed controls hidden.

Independent reviews caught and corrected handoff export logging, inherited managed configuration, replay isolation, backup retry/identity/reliability preservation, provider error propagation and managed-provider selection. Production JavaScript dependency advisories reduced from 25 to zero with independent review and compatibility tests. Browser design QA passed 17 checks in daybreak/midnight. Native dependency audit identified existing advisories; remediation and final full integration gates are in progress. No publication or real account/native verification is claimed.
