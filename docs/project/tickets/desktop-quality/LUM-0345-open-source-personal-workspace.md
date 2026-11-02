# LUM-0345: User-owned providers and personal storage for open-source Lumen

**Status:** In Progress
**Issue:** #560
**Created:** 2026-11-02
**Updated:** 2026-11-02
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature

## Problem and goal

Prepare Lumen for professional open-source use. A new user should understand how to run it, provide credentials for supported vendors, use officially supported local assistant integrations, and keep recordings and derived data in storage they control.

## Scope

Audit the repository, licensing and contributor experience, onboarding, provider configuration and credential handling, managed-service dependencies, local persistence, and backup/sync. Research current vendor API and subscription integration boundaries. Implement a coherent local-use path, provider settings, and optional personal-storage backup with explicit restore and speaker-data boundaries. Update setup, architecture, privacy and operator documentation and tests.

Out of scope: changing repository visibility before publication review; rewriting published history; reading or migrating private application data; entering credentials; relying on undocumented subscription tokens; claiming backup is simultaneous database sync; paid production experiments.

## Implementation plan

1. Record a cited whole-project audit and architecture decisions.
2. Implement local-use and provider configuration through desktop settings, Rust IPC and existing adapters.
3. Integrate only supported assistant CLI mechanisms with bounded, explicit data access.
4. Implement optional personal backup using versioned manifests and safe export/restore semantics; keep SQLite authoritative locally and voice data opt-in.
5. Revise onboarding/settings and contributor documentation to match verified behavior.
6. Run focused and repository gates, independent correctness/security review, and light/dark browser QA. Track release-only blockers honestly.

Exact module ownership and dependent work units will be recorded after the architecture audit.

## Acceptance and verification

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
