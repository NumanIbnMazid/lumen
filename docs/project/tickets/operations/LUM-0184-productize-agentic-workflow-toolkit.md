# LUM-0184 — Productize the agentic workflow as a reusable public toolkit

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #243
**Landed:**
**Related:** LUM-0182, LUM-0183, PR #242, `AGENTIC-WORKFLOW.md`

## Problem

Lumen's agentic workflow is now executable and adversarially tested, but the
engine is coupled to Lumen's ticket format, GitHub Project schema, paths,
privacy rules, and tool entrypoints. Copying the files into another project
would also copy assumptions that may be wrong, and there is no supported
install, upgrade, migration, rollback, observability, or compatibility path.

The current harness has strong unit-style process tests but has not yet run a
complete live workflow against disposable new/existing project fixtures using
real CLI lifecycle boundaries. Productizing it before those observations would
preserve hidden integration gaps.

## Goals

- Exercise start, checkpoint, crash, resume, provider-limit, attention,
  verification, completion, update, and uninstall paths against disposable
  repositories; fix every material gap found.
- Extract a project-neutral, evidence-first workflow into a separately
  versioned public repository with a memorable philosophy and name.
- Make installation safe and repeatable for both new and existing projects:
  plan/diff first, no silent overwrites, idempotent re-run, versioned
  migrations, rollback evidence, and a deterministic doctor command.
- Keep core workflow invariants separate from project/domain adapters and make
  repository-specific policy explicitly discoverable and customizable.
- Provide a local owner console when it materially improves configuration,
  live progress, attention, reports, budgets, statistics, documentation, and
  update safety without exposing private run data.
- Publish the repository and populate a public GitHub Project with its roadmap.

## Non-goals

- Building a new model provider, agent runtime, or swarm/consensus framework.
- Replacing native tool entrypoints such as `AGENTS.md`, Claude hooks, Cursor
  rules, or Gemini context; the toolkit composes with them.
- Hosting private run data or requiring a cloud service for core operation.
- Automatically rewriting project policy or resolving semantic conflicts
  without owner review.
- Publishing to a package registry in the first release; the repository must
  be package-ready and installable from a release/archive or source checkout.

## User stories

- As a project owner, I can preview installation, see every file and conflict,
  install the workflow, run a doctor check, and remove it without losing my
  pre-existing instructions.
- As an agent, I can discover immutable core rules and the project's separate
  adapter without receiving duplicated or contradictory context.
- As an owner returning in the morning, I can open one local console and see
  what ran, what changed, what failed, what needs my decision, budget use, and
  whether the installation is current.
- As a maintainer, I can release a new workflow version with a migration,
  compatibility matrix, changelog, and fixture-proven upgrade path.

## Scope

### In scope

- Further Lumen hardening in `scripts/agents/`, `AGENTIC-WORKFLOW.md`, rule
  guards, and harness tests when live validation exposes reusable defects.
- A sibling pnpm/TypeScript repository organized around:
  - `packages/core/` — schemas, state transitions, policy composition,
    provenance, validation, and typed observations;
  - `packages/cli/` — init/plan/apply/doctor/run/resume/update/migrate/remove
    commands;
  - `apps/console/` — local-only owner console, if justified by the audit;
  - `templates/core/` and `templates/adapters/` — invariant workflow files
    versus project/domain customization;
  - `docs/` — philosophy, architecture, quickstart, customization, security,
    operations, compatibility, upgrades, releases, and contribution.
- Clean new-project and existing-project fixtures, including conflicts,
  legacy versions, interrupted writes, dirty worktrees, missing tools,
  sensitive run artifacts, and cross-platform path behavior.
- A public GitHub repository with license, contribution/security policies,
  issue/PR templates, CI, releases/update design, and a populated Project.

### Out of scope

- Editing the owner-controlled Lumen `.agent-mode`.
- Fixing unrelated Lumen product-code Clippy debt or GitHub billing.
- Making the standalone console remotely accessible.

## Implementation plan

1. Baseline the current 12-layer architecture and record live-run observations.
2. Research current primary guidance for durable execution, agent security,
   telemetry, cross-tool instructions, installers/migrations, and local
   dashboards; record adopted and rejected patterns.
3. Close Lumen defects that are prerequisites for extraction and pin each with
   an adversarial regression.
4. Choose the public name after collision/trademark/package checks; define the
   philosophy, boundaries, threat model, schemas, and compatibility policy.
5. Build the core and CLI with preview/apply transactions, ownership metadata,
   three-way update behavior, backups, rollback, and machine-readable output.
6. Build adapters that point at project/domain policy rather than copying it
   into core files.
7. Build the local console only after the state/read-model contract is stable;
   make it read-only by default and gate mutations through narrow CLI actions.
8. Test clean install, existing-project integration, idempotence, upgrade,
   interrupted migration recovery, live run/resume, and uninstall in isolated
   repositories on supported platforms.
9. Add public documentation, CI, release metadata, security policy, license,
   contribution workflow, GitHub issues, and a public Project roadmap.
10. Push the standalone repository, read back visibility and access settings,
    and record the final handoff here without claiming Lumen completion before
    merge.

## Acceptance criteria

- The current Lumen workflow has a recorded live-test matrix and no unresolved
  critical/high finding from an independent architecture review.
- The standalone core has no Lumen-specific names, paths, ticket fields, or
  private-data assumptions; all project-specific behavior is in adapters.
- `plan` shows an exact deterministic change set and `apply` never silently
  overwrites an owner file. Interrupted application is recoverable.
- Reinstall is idempotent. Upgrade/migration detects local customization,
  performs a safe merge or parks an explicit conflict, and supports rollback.
- Removal deletes only toolkit-owned content and preserves owner/domain files.
- State and command results use versioned schemas with structured
  status/summary/next-actions/artifacts observations.
- The console binds locally, exposes no secrets/raw private data by default,
  is accessible and responsive, and cannot mutate state outside narrow,
  auditable actions.
- Fixture tests cover new/existing projects, conflicts, tampering, crash/resume,
  provider-limit classification, attention, stale verification, upgrade, and
  uninstall.
- Documentation covers philosophy, quickstart, architecture, adapters,
  security/threat model, telemetry/privacy, operations, troubleshooting,
  upgrades/migrations, releases, contribution, and support policy.
- The repository is public, has green local verification, contains no
  credentials/private Lumen data/absolute owner paths, and has a populated
  public GitHub Project.

## Verification plan

- Lumen: `pnpm agents:check`, `pnpm rules:check`, `pnpm tickets:issues`,
  `pnpm tickets:check`, relevant shell/Node syntax and ShellCheck.
- Standalone: focused unit tests plus repository-wide lint, typecheck, test,
  build, package, and clean-fixture end-to-end gates defined by its package
  scripts.
- Run installer lifecycle tests in disposable Git repositories: preview,
  apply, repeat apply, customize adapter, upgrade, forced interruption,
  resume/rollback, and remove.
- Exercise one bounded live run through the standalone watchdog with a fixture
  agent command, including crash and resume.
- Run accessibility checks and browser smoke tests if the console is built.
- Inspect the packed/release artifact and a fresh consumer install.
- Read back public repository visibility, default branch, branch protection or
  rulesets where available, issues, and Project contents.

## Rollout / migration notes

- Lumen remains the proving ground until the standalone release is verified.
  Extraction does not immediately replace Lumen's checked-in scripts.
- Adoption back into Lumen will be a later explicit migration with a previewed
  diff and rollback, not an in-place rewrite during productization.
- Initial distribution may use GitHub releases/source installation while the
  package namespace and registry release policy are reviewed.

## Risks / edge cases

- Installer ownership mistakes can overwrite or delete project policy. Use
  explicit ownership metadata, content hashes, transactions, and backups.
- A dashboard can leak prompts, paths, logs, or credentials. Default to
  metadata/redacted views, localhost binding, no analytics, and read-only
  operation.
- Provider CLI flags and outputs drift. Keep provider adapters versioned and
  capability-detected; do not pretend cross-tool parity where a tool cannot
  satisfy a gate.
- GitHub APIs, Project schemas, and Actions availability can fail. Preserve
  local evidence and make remote synchronization an explicit adapter.
- Scope can balloon into an agent platform. The product remains a durable
  workflow/control plane around existing agents, not a model runtime.

## Notes

- **2026-07-30 — Capability selection:** selected
  `agent-architecture-audit` to trace the workflow through instruction,
  execution, transport, persistence, and live recovery layers; selected
  `agent-harness-construction` to keep actions narrow, observations typed,
  recovery explicit, and success measurable. An independent reviewer/research
  context will be used for author-bias-free findings before release.
- **2026-07-30 — Prompt refinement:** interpreted “perfect” as no known
  critical/high defect within a documented threat model plus fixture-proven
  lifecycle behavior. Absolute perfection across every provider is not a
  falsifiable claim; unsupported capabilities must degrade explicitly rather
  than be hidden.
