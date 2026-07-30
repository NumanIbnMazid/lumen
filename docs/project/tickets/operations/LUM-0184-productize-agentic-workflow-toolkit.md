# LUM-0184 — Productize the agentic workflow as a reusable public toolkit

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #243
**Landed:**
**Related:** LUM-0182, LUM-0183, PR #242, PR #244,
`AGENTIC-WORKFLOW.md`,
[WorkCairn](https://github.com/NumanIbnMazid/workcairn),
[WorkCairn Roadmap](https://github.com/users/NumanIbnMazid/projects/8)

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
  recovery explicit, and success measurable. Independent work products were
  assigned to `standards_research` (primary-source durable execution,
  security, interoperability, installer, and observability research),
  `product_architecture` (package architecture, lifecycle, dashboard, roadmap,
  and naming), and `agentic_harness_review` (author-bias-free adversarial
  review). All three were read-only.
- **2026-07-30 — Prompt refinement:** interpreted “perfect” as no known
  critical/high defect within a documented threat model plus fixture-proven
  lifecycle behavior. Absolute perfection across every provider is not a
  falsifiable claim; unsupported capabilities must degrade explicitly rather
  than be hidden.
- **2026-07-30 — Product identity:** selected **WorkCairn**, “Durable trails
  for autonomous software work,” with the maxim “Leave proof, not promises.”
  A cairn is a durable waypoint left for the next traveler, matching the
  workflow's cold-resume philosophy. Exact GitHub repository/account and npm
  name searches returned no collision. This is a knockout screen, not legal
  trademark clearance; formal USPTO/WIPO review remains a commercial-release
  gate.
- **2026-07-30 — Research decisions:** adopt a small local control plane,
  transactional SQLite event state, monotonic revisions, immutable attempts,
  idempotency keys, effect intents plus reconciliation, a transactional
  outbox, version-pinned adapters, and Markdown/JSON projections. Borrow
  durable-execution invariants without adding Temporal or a hosted runtime.
  Authorization remains deterministic and outside prompts. Treat repository
  content, web/issue text, tool results, logs, and agent handoffs as untrusted.
  Initial adapters are bundled and explicit; third-party adapters are
  full-trust code, never auto-discovered.
- **2026-07-30 — Standards boundary:** use `AGENTS.md` as a small discovery
  bridge; keep MCP, A2A, and ACP as optional negotiated adapters rather than
  the internal state model. Use one versioned internal action/observation
  contract. OpenTelemetry export is optional and metadata-only by default
  because current GenAI agent conventions remain in development.
- **2026-07-30 — Independent audit:** the Lumen prototype's same-user,
  same-worktree evidence is not an enforceable trust boundary; ledgers,
  receipts, and owner-approval prose can be forged by a broadly privileged
  child. Other release blockers include copied-run/concurrent-worktree leases,
  orphan recovery after supervisor `SIGKILL`, full launch-gate revalidation,
  atomic checkpoint recovery, provider-owned usage evidence, historical
  completion verification, raw-log privacy, lifecycle transactions, and
  cross-platform/provider live smokes. WorkCairn must keep trusted control
  state and operator capabilities outside the agent-writable workspace,
  require a proven provider sandbox for unattended mode, and label weaker
  modes honestly.
- **2026-07-30 — First Lumen hardening:** changed the watchdog/attempt
  supervisor to deliver prompts through standard input rather than child
  process arguments, with a regression proving zero prompt arguments and
  cleanup of the transient prompt file. The watchdog now launches from the
  canonical repository root and re-runs the complete local/remote launch gate
  before every attempt, including provider-limit resumes; focused regressions
  cover both behaviors.
- **2026-07-30 — Live test started:** created the bounded M2 run
  `20260730-watchdog-resume-smoke` after hardening commit `c8a0e06`. Its
  deterministic fixture is bound to that run and will emit one provider-limit
  failure, require a cold resume prompt over stdin, run `/usr/bin/true`
  through the verification ledger, and create completion evidence against a
  genuine post-start commit.
- **2026-07-30 — Live test observed:** the real watchdog launched exactly two
  attempts. Attempt 1 emitted a provider-limit stderr signature; the watchdog
  classified it and took the zero-duration reset path. Attempt 2 received the
  cold-resume brief over stdin, recorded `/usr/bin/true` at commit `1b2c033`,
  and created completion evidence. A separate cold `validate` accepted the
  result with no attention or status-sync debt; the run consumed two of four
  iterations and $0.
- **2026-07-30 — Historical evidence gap:** the live readback exposed a null
  sync artifact path and confirmed the independent audit's warning that a
  completed run was revalidated against mutable current branch/Project state.
  The sync observation now resolves the canonical ticket path. Historical
  completion validation now checks the frozen completion-time ledger,
  delivery commits, and visibility snapshot without requiring the branch,
  issue, or Project to remain frozen forever; regressions cover both fixes.
- **2026-07-30 — Public foundation shipped:** created the public
  [WorkCairn repository](https://github.com/NumanIbnMazid/workcairn) and
  populated the public
  [WorkCairn Roadmap](https://github.com/users/NumanIbnMazid/projects/8) with
  12 read-back issues plus Priority, Area, Type, Release, and Risk fields.
  The release foundation includes deterministic plan/apply/update/remove and
  crash recovery, a trusted SQLite run ledger outside project paths, strict
  agentic/regular activation boundaries, provider capability declarations,
  separate project policy, installable package artifacts, and a loopback-only
  redacted owner console.
- **2026-07-30 — Live release audit:** clean and existing-project lifecycle,
  idempotence, owner-modification preservation, activation blocking, durable
  verification, real CLI-to-console projection, authenticated browser smoke,
  and packed-consumer tests passed. Hosted Ubuntu, macOS, and Windows
  verification passes with 102 tests. Local dependency audit, Dependabot, and
  CodeQL have zero open findings after fixing Windows command/canonical-path
  assumptions, request-derived asset resolution, and polynomial PEM
  redaction. The independent final audit reports no remaining P0, P1, or P2
  finding.
- **2026-07-30 — Honest boundary:** WorkCairn `0.1` is a release-ready public
  source foundation, not a claim of universal unattended operation. Durable
  quota-window resume, hard token/cost wind-down, proven provider sandboxes,
  process-tree cancellation, owner notifications, Windows lifecycle mutation,
  and signed/TUF-backed releases remain explicit public roadmap items.
- **2026-07-30 — Lumen delivery:** opened stacked draft PR
  [#244](https://github.com/NumanIbnMazid/lumen/pull/244) against
  `feat/phase1-app-hardening`. Lumen keeps its checked-in proving harness until
  a later previewed adoption migration; this ticket stays in progress until
  the Lumen PR is reviewed and merged.

### Primary references

- SQLite, [Atomic Commit In SQLite](https://sqlite.org/atomiccommit.html)
- AWS, [Idempotency in durable
  executions](https://docs.aws.amazon.com/durable-execution/patterns/best-practices/idempotency/)
  and [Transactional outbox
  pattern](https://docs.aws.amazon.com/prescriptive-guidance/latest/cloud-design-patterns/transactional-outbox.html)
- NIST, [Adversarial Machine Learning taxonomy and
  mitigations](https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-2e2025.pdf)
- OWASP, [Prompt Injection
  defenses](https://genai.owasp.org/llmrisk/llm01-prompt-injection/)
- MCP, [Security best
  practices](https://modelcontextprotocol.io/docs/tutorials/security/security_best_practices)
- SLSA, [Artifact verification
  guidance](https://slsa.dev/spec/v1.2/verifying-artifacts)
- OpenTelemetry, [GenAI agent
  spans](https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/gen-ai-agent-spans.md)
- A2A, [Task
  lifecycle](https://a2a-protocol.org/v1.0.0/topics/life-of-a-task/)
