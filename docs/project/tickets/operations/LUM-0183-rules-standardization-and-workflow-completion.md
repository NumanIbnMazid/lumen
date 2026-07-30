# LUM-0183 — Standardize the rule surface and complete the agentic workflow rollout

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #241
**Landed:**
**Related:** LUM-0181, LUM-0182, PR #242, `.rules/`, `AGENTIC-WORKFLOW.md`,
Plumbline

## Problem

The LUM-0181/LUM-0182 rules-and-agents work left several rollout gaps:

1. `.rules/` has no dedicated security-and-privacy rule. Secret handling,
   private-meeting-data scrubbing, and dependency caution exist but are
   scattered across three files, so an agent touching only one of them can
   miss the others. Researched best practice (2026) converges on
   security/secrets as a standing rule category of its own.
2. The retired loopdriver automation left live traces: a launchd agent
   recreated `.loopdriver/` in the repo every 30 minutes, `.gitignore` still
   documents loopdriver as current tooling, and the fixture registry points
   at a deleted `.loopdriver/fixtures/` cache.
3. The agentic workflow (LUM-0182) defines the run-directory contract but
   ships no bootstrap, so every run hand-writes `manifest.json` and
   `checkpoint.md` — the most error-prone step of an unattended start.
4. The first executable audit of the new bootstrap/watchdog found that a
   quoted goal produces invalid JSON, an empty run can be reported as
   complete, old output can be mistaken for a new usage-limit failure, and
   parallel watchdogs can launch against the same run. Those failures make
   unattended recovery unsafe even though the manual describes the right
   behavior.
5. Default-on wording drifted after prompt refinement moved into `.rules/`:
   regular mode simultaneously says base rules remain mandatory and that
   formal prompt refinement is opt-in. Gemini also carries an obsolete
   settings key, and Claude's relative hook path can fail below the repo root.

## Goals

- One compact, always-apply security-and-privacy rule that links the
  existing detail instead of duplicating it, enforced by `pnpm rules:check`.
- Rule files verified against researched best practice: imperative,
  concrete, one concern per file, every "never" paired with the safe
  alternative, no rules duplicating what tooling already enforces.
- Loopdriver fully retired: launchd agent disabled and no active runtime
  dependency. Keep only a clearly labelled `.gitignore` privacy backstop so
  an obsolete local job cannot expose recreated private fixture state.
- A typed run-state contract safely bootstraps, validates, budgets, completes,
  and escalates an unattended run.
- The watchdog refuses incomplete/duplicate runs, evaluates only the current
  attempt, enforces durable completion evidence, and stops safely at ceilings.
- Default-on and regular-mode behavior is unambiguous and mechanically tested
  in the Claude and Gemini entrypoints.

## Non-goals

- Rewriting `.rules/PROCESS.md` semantics or the LUM-0181 rule content.
- Restoring or replacing loopdriver; `AGENTIC-WORKFLOW.md` +
  `scripts/agents/` are the successors.
- Touching the other machines' launchd agents for unrelated projects.

## User stories

- As the owner, any agent that opens this repo sees one short security rule
  and cannot claim it lived in a file it did not read.
- As the owner, I start an unattended run with one command and get a
  checkpoint/manifest layout that matches the manual exactly.

## Scope

### In scope

- `.rules/security-and-privacy.mdc` (new) + `scripts/check-repository-rules.mjs`
  guard entry + `.rules/README.md` and `.cursor/rules/repository-rules.mdc`
  reading-order updates.
- Review pass over the five existing rule files against researched criteria.
- `.gitignore` retired-state privacy backstop; fixture-registry path correction;
  `com.loopdriver.lumen` launchd agent disabled (machine-local, recorded
  here as evidence).
- `scripts/agents/new-run.sh` + a matching pointer in `AGENTIC-WORKFLOW.md`.
- `scripts/agents/run-state.mjs` + tests for safe JSON creation, contract
  validation, budget wind-down, durable completion, and watchdog failure
  handling.
- Claude/Gemini session hooks and concise cross-tool governance injection.
- Reconciliation of default-on/regular-mode wording across `.agent-mode`,
  entrypoints, rules, and the manual.
- Owner-requested (2026-07-30, in session): make the agentic workflow the
  default for every session with an owner-only escape hatch — root
  `.agent-mode` file (`mode: agentic` default / `mode: regular`), wired into
  every entrypoint and enforced by `pnpm rules:check`. Agents may read but
  never edit the switch.

### Out of scope

- Historical documents that cite `.loopdriver/` paths as evidence of past
  runs (allowed to keep old paths per `.rules/README.md`).

## Implementation plan

1. Research rule-file best practice (done in-session: Cursor .mdc guidance,
   AGENTS.md 2026 guides, rules anti-pattern studies).
2. Add the security rule, wire it into the guard and the two reading-order
   surfaces.
3. Review the five existing rule files; record findings and any edits here.
4. Retire loopdriver traces (ignore rules, fixture registry, launchd).
5. Add `scripts/agents/new-run.sh`; reference it from the manual §8.
6. Add a typed run-state helper and make the bootstrap/watchdog delegate
   validation, budgets, completion, and owner escalation to it.
7. Add executable harness tests and strengthen `pnpm rules:check` so invalid
   modes, obsolete settings, broken JSON, or non-executable scripts fail.
8. Reconcile the default-on wording and hook configuration against current
   Claude Code and Gemini CLI primary documentation.
9. Guards + board sync + ship on `feat/phase1-app-hardening`.

## Acceptance criteria

- `pnpm rules:check` fails if `.rules/security-and-privacy.mdc` is missing
  or loses its key fragments; passes with it present.
- No live (non-historical) file uses `.loopdriver/` as current tooling or a
  runtime input; the launchd agent no longer runs for this repo. `.gitignore`
  retains only an explicit retired-state privacy backstop.
- `scripts/agents/new-run.sh <slug> <ticket> <goal...>` atomically creates the
  §8 layout with a valid, escaped manifest, initial prompt, and checkpoint.
- The watchdog rejects a missing/invalid contract, unsafe/default permission
  assumptions (including unrestricted Codex flags and shell/env wrappers),
  stale visibility records, and duplicate supervisors; it classifies provider
  limits only from the current attempt's stderr and terminates the complete
  owned process group at a timeout or interrupt.
- A run completes only after exact/unique checkpoint parsing, concrete
  Done refs that resolve against git/GitHub and are descended from the
  manifest's captured start commit on its source branch, with those immutable
  anchors checked against a read-only receipt outside the mutable run
  directory; every exact verification command declared in the manifest with a
  current repository fingerprint; and live
  ticket/status-board/issue/active-or-archived-Project agreement. At the 80%
  wind-down threshold the watchdog launches no new attempt; at a hard ceiling
  it stops and records owner attention plus machine-readable status-sync debt.
- Claude and Gemini inject the short governance digest on session start and
  resume using project-root-safe hook paths; Gemini uses only current
  `context.fileName` configuration.
- Regular mode disables autonomous-run machinery only. The always-apply prompt
  refinement rule remains mandatory in both modes.
- Rule-review findings recorded in this ticket with what changed and what
  was deliberately left alone.

## Verification plan

- `pnpm rules:check`, `pnpm tickets:issues`, `pnpm tickets:check`.
- `pnpm agents:check`.
- `bash -n scripts/agents/new-run.sh scripts/agents/resume-watchdog.sh
  scripts/agents/session-context.sh`; Node syntax checks for both typed helpers.
- One real quoted-goal invocation into an isolated temporary runs root,
  followed by `node scripts/agents/run-state.mjs validate <run-dir>`.
- `launchctl list | grep loopdriver` shows no `com.loopdriver.lumen`.

## Rollout / migration notes

- The launchd plist was disabled by rename
  (`~/Library/LaunchAgents/com.loopdriver.lumen.plist.disabled`), not
  deleted — reversible if the owner ever wants it back. Sibling loopdriver
  agents for other projects were left untouched.

## Notes

- **2026-07-30 — Default-on enforcement made mechanical (owner asked
  whether the manual is actually read by default):** audit found the
  entrypoints were auto-loaded by Claude Code, Cursor, and Codex/Kimi, but
  the manual body was one pointer hop away — compliance, not mechanism —
  and Gemini CLI read nothing at all (no `.gemini/settings.json`, no
  `GEMINI.md`). Closed both gaps:
  - `scripts/agents/session-context.sh` emits a short governance digest
    (mode, watchdog, the non-negotiables, the reading chain) that reads
    `.agent-mode` live and degrades to `agentic` when the file is missing.
    Both mode branches and the fallback were tested against an isolated
    copy.
  - `.claude/settings.json` runs it as a `SessionStart` hook, so it fires
    on startup, resume, and after compaction — the exact moments rules get
    forgotten. Unverified until the next fresh session starts; the script
    itself runs clean from the repo root today.
  - `.gemini/settings.json` initially pointed Gemini CLI at both `AGENTS.md`
    and the full manual using flat and nested key variants. The executable
    audit corrected this: current Gemini uses only `context.fileName`, loads
    the compact `AGENTS.md`, and injects the digest through its structured
    `SessionStart` hook. This removes an obsolete setting and avoids paying
    for the 498-line manual on every prompt.
  - `pnpm rules:check` guards the rule, hook, run-contract, privacy-backstop,
    and process-supervisor surfaces.

- **2026-07-30 — Owner review round 2 (in session):**
  - Prompt refinement moved from `AGENTIC-WORKFLOW.md` §4 into
    `.rules/prompt-refinement.mdc` (always-apply, guard-enforced); the
    manual keeps a summary pointer so section numbering stays stable.
  - `PROCESS.md` §4 rewritten from "skill discovery" to **capability
    discovery**: one selection discipline across skills, specialized
    agents, and commands/workflows, with guidance on which kind fits which
    situation. Guard fragment updated to match.
  - Watchdog governance made explicit: `.agent-mode` gains `watchdog: on`
    (default) / `off`; `on` makes launching an unattended run outside
    `resume-watchdog.sh` a process violation; `new-run.sh` reads the switch
    and prints the required launch command. Owner-only toggle.
  - Owner's organization idea adopted as `AGENTIC-WORKFLOW.md` §6.4
    "Organizational delegation model": owner=CEO, orchestrator=engineering
    lead owning the task from the root, staffed specialist roles mapped to
    real work products; bounded by artifact-only communication, evidence
    over debate, depth ≤ 2, and no department without a deliverable —
    simulated meetings/role theater explicitly rejected (aligned with the
    ruflo audit findings from LUM-0182 research).

- **2026-07-30 — Rule-review findings (researched criteria: imperative and
  concrete, one concern per file, every "never" paired with a safe
  alternative, nothing that tooling already enforces, no stale
  references):**
  - `PROCESS.md` — sound; the owner's removal of the audits-and-plans
    section also removed the last stale `docs/audits/plans/` path. One live
    cross-reference to the renumbered Definition of Done was fixed in
    `AGENTIC-WORKFLOW.md`, and a narrow external-watchdog recovery exception
    now records sync debt instead of falsely claiming atomic Project updates
    after a child process dies.
  - `shipping-and-tests.mdc` and `lumen-theming.mdc` pass the criteria
    (concrete commands, paired alternatives, no tooling duplication).
    `git-and-authorship.mdc` had one unsafe sentence saying billing/usage/CI
    limits could be manually bypassed; corrected so limits remain blockers and
    manual review never substitutes for required green CI.
  - `README.md` — reading order updated for the new security rule and the
    `.agent-mode` switch.
  - Gap closed: `security-and-privacy.mdc` (new, always-apply, compact,
    links detail instead of duplicating it) — secrets, private meeting
    data, dependency vetting, fail-closed auth. Guard-enforced.
  - Not added on purpose: code-style rules (biome/rustfmt/commitlint
    already enforce them — prose copies would be token waste per the
    reviewed guidance).

- **2026-07-30 — Prior capability selection (PROCESS §4):** the LUM-0182
  session used `ecc:agent-harness-construction` (context budgeting and
  recovery contracts) and `ecc:autonomous-loops` (loop/run-state patterns),
  plus a separate web-research context.
- **2026-07-30 — Executable architecture audit and current capability
  selection:** selected `agent-architecture-audit` to trace claims through
  instruction, tool-execution, recovery, and persistence layers, then
  `agent-harness-construction` for typed observations and explicit recovery
  contracts. Reproduced two release-blocking failures before editing:
  `new-run.sh` wrote invalid `manifest.json` for `Review "quoted" behavior`,
  and `AGENT_CMD=true resume-watchdog.sh <empty-dir>` exited 0 while claiming
  the run was complete. Primary-source review also found Gemini's current key
  is `context.fileName`, Gemini supports `SessionStart` context injection, and
  Claude recommends project-root-qualified hook commands.

- **2026-07-30 — Runtime gaps closed:**
  - `run-state.mjs` owns schema validation, live ticket/issue identity,
    exact checkpoint parsing, atomic initialization, budget and executable
    declared verification ledgers, repository fingerprints, active+archived
    Project GraphQL read-back, status-board and rendered-issue comparison,
    scrubbed opt-in issue notification, explicit status-sync debt, and atomic
    completion evidence. Goal text is JSON-escaped.
  - `new-run.sh` now requires a synchronized ticket and goal, creates no
    partial directory on invalid input, and supports an isolated runs root for
    tests.
  - `resume-watchdog.sh` rejects incomplete/parked runs, short-circuits
    already completed runs before lock or launch, requires an explicit command
    and scoped permission-policy description, locks one supervisor per run
    through an atomic owner file, isolates stdout/stderr, classifies
    provider limits only from stderr, rechecks mode and budget before/during
    reset waits, and accepts success only with validated `completion.json`.
  - `run-attempt.mjs` launches every attempt as a separate process group;
    timeout, watchdog interrupt, and direct-child exit terminate descendant
    workers too.
  - Terminal M2 attention uses fixed scrubbed public text, writes
    `status-sync-pending.json`, and attempts an explicit issue notification.
    It does not claim ticket/Project synchronization after the child dies;
    recovery must first synchronize/read back Blocked state with
    `reconcile-attention`, keep the question open for the owner, then
    synchronize an explicit `In Progress`/`Deferred` decision before
    `resolve-attention`.
  - The broader retirement check found two missed live loopdriver
    dependencies: the speaker harness copied an unverified third-party
    conversation fixture from it and the active LUM-0119 text described that
    fixture as an input. Both were removed; the replacement speaker gate uses
    an owner-hosted, exact-SHA AMI corpus archive with authoritative annotations.
    `.gitignore` deliberately retains a retired-state privacy backstop only;
    the speaker harness and all three DER benchmark scripts now download
    public evaluation audio to the XDG cache, not private `~/.lumen/`
    application data.

- **2026-07-30 — Independent adversarial review and remediation:** a separate
  reviewer traced the executable design after the first green run and found
  gaps that prose/unit happy paths had missed: lock-initialization races,
  completed-run relaunch, descendant leaks, an implicit `claude -p` policy,
  stale wall budgets, self-attested verification, stdout false positives,
  unsynchronized terminal attention, and missing PR-CI coverage. All
  executable findings were fixed. A final adversarial pass then found two
  remaining bypasses: Codex unrestricted flags/shell-wrapped commands and
  delivery refs that existed but were unrelated to the run. A first provenance
  fix remained self-attestable because an agent could rewrite `startedHead`;
  the final fix adds a read-only receipt in Git common metadata that seals the
  initial manifest hash outside the run directory. The watchdog rejects
  `danger-full-access`, shell interpreters, and `env` wrappers; commit/branch/PR
  evidence must be new, descended from the sealed start head, and bound to the
  sealed `sourceBranch`. The harness now creates an isolated temporary Git
  repository and real post-initialization commits, so its success cases no
  longer mutate their own trust anchors. These contracts are pinned by 25
  focused tests. The harness runs in the PR `repository-rules` job and at the
  start of `scripts/verify.sh`.

- **2026-07-30 — Verification:** `pnpm agents:check` (25/25),
  `pnpm rules:check` (23 guarded surfaces), `pnpm tickets:issues`,
  `pnpm tickets:check`, Bash syntax, ShellCheck, session-hook JSON validation,
  ticket renderer/checker tests, and `git diff --check` pass. The full
  `pnpm verify` also passed the agent harness, Biome (two warnings in the
  untouched `RecapTemplatePicker.tsx`), version-manifest sync, all 14 workspace
  typechecks, the TypeScript unit suite, and Rust formatting. It stopped at
  `cargo clippy -- -D warnings` on 150 existing warnings/errors in untouched
  product Rust (including MSRV and legacy lint debt), so Rust tests after that
  stage did not run. This process change neither bypasses nor claims that
  branch-wide gate is green.

- **2026-07-30 — Owner-only switch boundary:** the executable `mode:` and
  `watchdog:` values in `.agent-mode` were not changed. Its old explanatory
  phrase "PRP formality" conflicts with prompt refinement now being an
  always-apply base rule, but repository policy forbids agents from editing
  this owner-controlled file, including comments. The canonical README,
  manual, bridges, and injected digest now consistently say prompt refinement
  remains mandatory in regular mode. The owner may update that comment to
  remove the last textual ambiguity; runtime behavior is not blocked.

- **2026-07-30 — Draft handoff:** implementation commit `ac38a70` was pushed
  to `feat/phase1-app-hardening` and draft PR #242 was opened against `main`.
  GitHub Actions did not execute repository code: all jobs ended with zero
  steps and the check annotation says recent account payments failed or the
  spending limit must be increased in **Settings → Billing & plans**. Keep the
  PR draft and this ticket `In Progress` until that owner-controlled billing
  blocker, the branch-wide Clippy debt above, and the owner-only `.agent-mode`
  comment decision are resolved.

- **2026-07-30 — Plumbline integration reconciled:** the owner-installed
  Plumbline 0.1.0 managed core, project rules, commands, Cursor bridge, and
  configuration are now tracked on the clean canonical branch. Existing
  `.rules/` and `AGENTIC-WORKFLOW.md` remain mandatory; the AGENTS/Claude
  bridges declare Plumbline additive and resolve overlap by the stricter rule.
  The Claude session hook uses portable `plumb context` instead of an
  owner-machine executable path. `.plumbline/runs/` is ignored because run
  journals are local runtime state and can contain machine paths; scrubbed
  conclusions remain in tickets and the tracked handoff. The owner-controlled
  configuration still declares no Plumbline gates, so repository gates remain
  authoritative and no Plumbline-gate pass is claimed.
