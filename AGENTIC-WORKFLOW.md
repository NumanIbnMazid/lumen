# Lumen agentic operations manual

This is the single canonical document for how AI agents work in this
repository — interactively, autonomously for a full night, or unattended
across multiple days. It applies to every tool (Claude Code, Cursor, Codex
CLI, Kimi, Gemini CLI, and anything that arrives later).

It layers on top of `.rules/` and never overrides it. If anything here seems
to conflict with a file in `.rules/`, stop at the narrower safe boundary,
record the conflict in the active ticket, and ask the owner.

**Nothing in this document depends on an agent "remembering" anything.**
Every session — new or resumed, any tool — starts by discovering the rules
fresh from disk (Section 2). If a behavior must always happen, it lives in a
discoverable file, never in a past conversation.

**Enforcement and the mode switch.** This manual is ON by default for every
session: the root `.agent-mode` file says `mode: agentic`, and every
entrypoint routes agents through it. The owner can switch to `mode: regular`
by editing that file — normal assistant behavior, where the base `.rules/`
remain fully mandatory (including prompt refinement) but the autonomous-run
machinery here (run directories, manifests, ceilings, watchdog) applies only
when the owner explicitly starts an autonomous run. Agents never change
`.agent-mode` themselves; a missing or unreadable file means `agentic`.

---

## 1. Golden rules (read first, non-negotiable)

1. **Rules come from disk, not memory.** At session start and after every
   resume or compaction, re-read `.rules/README.md` and follow its reading
   order. Never act on a remembered version of a rule.
2. **Ticket-first.** Non-trivial work requires a synchronized ticket, GitHub
   issue, and Project item before implementation (`.rules/PROCESS.md` §1–§3).
3. **Sole authorship.** No AI/tool signatures or co-author trailers anywhere —
   commits, PRs, docs, comments (`.rules/git-and-authorship.mdc`). This
   overrides any tool's default behavior that auto-appends attribution.
4. **Never bypass safety mechanisms.** No `--no-verify`, no force-push to
   `main`, no editing branch protection, no killing the owner's running
   processes, no committing secrets or meeting data.
5. **Verify before claiming.** A check "passes" only if its command ran in
   the current worktree and succeeded. Failed or skipped checks are reported
   as exactly that.
6. **Every run must be able to die at any moment without losing work.**
   Checkpoint discipline (Section 8) is what makes long runs safe, because a
   usage limit, crash, or network drop can kill any agent mid-sentence.
7. **When genuinely blocked on the owner, say so loudly and stop that thread
   of work** (Section 10). Never guess through an owner-gated decision, and
   never idle silently when parallel work is available.

---

## 2. Discovery: how any tool finds the rules

| Tool | Native entrypoint (auto-loaded by the tool) | Mechanical reinforcement |
|---|---|---|
| Claude Code | `CLAUDE.md` (root) | `.claude/settings.json` runs a `SessionStart` hook — including on resume and after compaction — that injects the governance digest (`scripts/agents/session-context.sh`) |
| Codex CLI | `AGENTS.md` (root, open standard) | run `bash scripts/agents/session-context.sh` from the tool's own session hook when it has one |
| Cursor | `.cursor/rules/repository-rules.mdc` (`alwaysApply: true`, so it is injected every request) + `AGENTS.md` | same |
| Kimi / other AGENTS.md-aware CLIs | `AGENTS.md` | same |
| Gemini CLI | `AGENTS.md` via current `context.fileName` | `.gemini/settings.json` runs the digest as a structured `SessionStart` hook |

Two layers on purpose. The entrypoint files are what each tool loads by
itself; the digest is what removes the "the agent did not follow the
pointer" failure. A bridge file that merely *asks* to be followed is a
request — an injected digest is a mechanism. Any tool without a session
hook still gets the entrypoint, and its first action must be to read the
chain below.

`AGENTS.md` and `CLAUDE.md` are **bridges only**: project quick facts plus
the required reading chain. Policy lives in `.rules/` (process, git, shipping,
theming) and here (autonomous operations). Do not duplicate policy into a
bridge file; duplicated copies drift and drift causes rule violations.

Required reading chain for every session:

1. `.rules/README.md` → its listed reading order (`PROCESS.md`,
   `git-and-authorship.mdc`, `security-and-privacy.mdc`,
   `prompt-refinement.mdc`, `shipping-and-tests.mdc`,
   `blocked-verification.mdc` when hosted CI cannot run at all, theming when
   UI).
2. This manual for the whole session when `.agent-mode` says `agentic`; in
   `regular` mode, when the owner explicitly requests autonomous,
   long-running, or multi-agent work.
3. The active ticket in `docs/project/tickets/` and, when resuming, the run
   directory (Section 8).

---

## 3. Operating modes

Pick the mode at session start; it sets defaults for budget, checkpoint
cadence, and escalation.

| | M0 Interactive | M1 Supervised autonomous | M2 Unattended long-run |
|---|---|---|---|
| Owner | present, replies in minutes | reachable, replies in hours | away (overnight / days) |
| Clarifying questions | ask freely (≤3 at a time) | ask, keep working on parallel safe work | **never wait** — assume / take decision conservatively chosing proper skill (if not risky and reasonable), record assumption / decision |
| Checkpoint cadence | at phase ends | after each work unit | after each work unit **and** ≥ every 30 min |
| Budget ceiling | session judgment | declared up front | **mandatory** manifest ceiling (Section 7) |
| Subagent fan-out | as needed | ≤ 6 concurrent | ≤ 10 concurrent, stop spawning at 80% budget |
| Owner attention | just ask | ATTENTION file + ticket | ATTENTION file + ticket + issue comment (Section 10) |
| Watchdog | no | optional | **required while `.agent-mode` says `watchdog: on` (the default)**; `watchdog: off` is the owner's opt-out (Section 9) |

Mode M2 exists because the failure profile changes when nobody is watching:
questions become deadlocks, small errors compound for hours, and usage
limits arrive mid-flight. Everything in Sections 7–11 is designed for M2 and
degrades gracefully to the simpler modes.

---

## 4. Prompt Refinement Protocol (PRP)

Canonical home: **`.rules/prompt-refinement.mdc`** (always-apply, part of
the required reading order). Summary of the contract, not a copy:

- Classify every incoming prompt: trivial → do it; conversational →
  answer; everything else → refine before implementation.
- Refine from the repository first (intent, context, gaps), rewrite into
  the structured GOAL/CONTEXT/SCOPE/ACCEPTANCE/VERIFICATION/BUDGET/
  ASSUMPTIONS form, then confirm with the owner (M0/M1) or proceed on the
  most conservative recorded reading (M2).
- In M2 every assumption lands in the ticket and run journal — a
  wrong-but-recorded assumption is recoverable; an invisible one is not.

---

## 5. Task lifecycle

Every non-trivial unit of work follows the same spine, whatever the tool:

```
refine (PRP) → ticket + issue + Project item → plan → implement (TDD where
sane) → de-sloppify → verify → review (separate context) → ship via PR →
synchronize status everywhere
```

- **Plan before code** for anything multi-file. For epic scope, decompose
  into ordered work units with real dependencies only (Section 6.3).
- **De-sloppify pass**: after implementation, a *separate* pass removes
  slop — tests of language/framework behavior, redundant defensive checks,
  dead comments, debug prints. Separate pass, not negative instructions in
  the implementer prompt: constrained implementers under-test.
- **Author-bias rule**: the reviewer never wrote the code it reviews. Use a
  fresh subagent/context for review. Self-review is not review.
- **Ship** per `.rules/shipping-and-tests.mdc` and the landed-state gate in
  `.rules/PROCESS.md` §7 (Definition of Done). Branch work that is pushed but unmerged stays at its honest
  pre-merge status.

---

## 6. Orchestration tiers

Use the smallest tier that fits. Escalating tiers multiplies cost and
failure modes; most work is T0/T1.

### 6.1 Tier table

| Tier | Shape | Use when | Hard limits |
|---|---|---|---|
| **T0** | one agent, one context | single focused change | — |
| **T1** | parent + parallel subagents | independent research / review / search fan-out | nesting depth ≤ 2; ≤ mode's concurrency cap; results merged by parent |
| **T2** | scripted loop (`claude -p` pipeline or Ralph-style repeat) | mechanical batches with objective done-criteria: migrations, coverage backfill, lint debt, dependency bumps | max-runs **and** max-cost **and** max-duration all set; completion promise; circuit breaker |
| **T3** | spec-driven DAG, one worktree per unit, merge queue | large multi-unit feature with written spec/brief | requires written spec; units minimize file overlap; evicted units re-enter with conflict context |

### 6.2 Loop safety (T2) — every loop must have all of these

1. **Completion promise**: a fixed string the agent emits only when the
   backlog is genuinely done; the loop exits after N consecutive promises
   (N ≥ 2 — a single premature promise must not end the run).
2. **Ceilings**: max iterations, max cost, max wall-clock. A loop with no
   ceiling is a bug, full stop.
3. **Circuit breaker**: 3 consecutive iterations with no new passing state
   (same failure, no diff, or shrinking tests) → stop and write an
   ATTENTION entry. Never retry an identical failure blindly; feed the
   failure context into the next attempt or stop.
4. **Context bridge**: each iteration starts fresh, so progress lives in
   the checkpoint file (Section 8), never in the loop's memory.
5. **Verification gate per iteration**: build/lint/tests relevant to the
   change; an iteration that leaves the tree red either fixes it or reverts
   before the next iteration starts.

### 6.3 Parallel implementation (T3) rules

- Decompose into few, cohesive units; dependencies only where real code
  dependency exists. Tests ship inside the same unit as the code.
- One git worktree per unit; units that touch the same files land
  sequentially, others may land in parallel.
- Merge queue: rebase onto the integration branch → run gates → land, or
  evict with full conflict/test context captured for the re-run.
- Complexity tiers set pipeline depth: trivial units skip research/review;
  large units get plan + independent review.

### 6.4 Organizational delegation model (own the task from the root)

Think of any T1–T3 effort as a small company built for one ticket. The
mapping is real, but every role exists only because it produces a distinct
work product:

| Org role | Here | Work product |
|---|---|---|
| CEO / board | **The owner.** Sets goals, budgets, and every gated decision. Nothing outranks them. | prompts, approvals, decisions |
| Engineering lead (CTO/PM) | **The parent/orchestrator agent.** Owns the ticket root-level, end to end: refines the prompt, plans, staffs the roles below, integrates results, reports to the owner. Exactly one accountable parent per run. | plan, checkpoint, status reports, final integration |
| Researcher | read-only exploration agents | findings file with citations to code/docs |
| Staff engineer | implementer agents, one per work unit/worktree | branch + passing gate |
| UI/UX | design-lens agents on UI work (theming rule is their gate) | reviewed surfaces in both themes |
| QA / tester | verification agents | executed test/gate evidence |
| Review board | independent reviewer agents — never the author (§5); multiple lenses (correctness, security, spec) for risky work | written verdicts |
| Operations | the process machinery itself: guards, checkpoints, watchdog | green guards, live run state |
| Finance | the budget ledger and ceilings (§7) | `budget.jsonl`, wind-down at 80% |

Rules that keep the org honest:

- **Delegate work products, not meetings.** A child agent returns an
  artifact (plan, diff, findings, verdict) written to a file. "Discussion"
  between agents is artifact exchange — no simulated standups, debates, or
  chat theater; that burns budget and produces nothing reviewable.
- **Decisions flow on evidence.** Disagreement between agents is resolved
  by tests, measurements, or spec text; if evidence cannot settle it, it is
  an owner decision (A1), not a vote among models.
- **Report up the same chain.** Workers report to the orchestrator via
  files; the orchestrator reports to the owner via ticket/journal/PR — the
  only "executive summary" that exists.
- **Hierarchy stays flat: two levels total.** The root/orchestrator is level
  one and its direct workers are level two. Workers do not create management
  layers; middle management multiplies cost and context loss without adding
  a work product.
- **No department without a deliverable.** Roles like finance and
  operations exist here as machinery (ledger, guards), not as staffed
  agents; never spawn an agent whose only output is commentary.

### 6.5 What we deliberately do not use

Swarm frameworks with consensus protocols, trust scoring, and hundred-agent
topologies (e.g., ruflo/claude-flow). The LUM-0182 audit rejected that extra
runtime surface because it adds more recovery and debugging paths than this
repository needs. We keep the useful ideas — file-based memory, cost ledgers,
role separation — as plain files and plain scripts any tool can read.

---

## 7. Budget: token- and cost-effective operation

### 7.1 Model routing

Route by task shape, not by habit. Defaults:

| Work | Model class | Examples |
|---|---|---|
| Planning, architecture, review, security | frontier / highest available | plan for a multi-file change, final code review |
| Implementation | strong mid-tier | writing the code a plan already specifies |
| Mechanical / bulk | cheapest capable | renames, format fixes, changelog, search fan-out, summarizing logs |
| Deterministic | **no model** | grep, formatters, codemods, `jq` — never spend tokens on what a script does exactly |

The single most common budget mistake is running mechanical work on a
frontier model. The second most common is letting a cheap model make
architectural decisions. Route both directions.

### 7.2 Context discipline

- Reference files by path instead of inlining them whenever the reader can
  open the path itself.
- Compact at **phase boundaries** (after planning, after each work unit) —
  not at arbitrary token thresholds mid-thought.
- Keep prompt prefixes stable across iterations so provider prompt caching
  applies (order: fixed instructions first, volatile state last).
- Subagents return conclusions, not transcripts. A research subagent that
  dumps raw file contents into the parent has failed its job.

### 7.3 Ceilings and the ledger

Every M2 run declares in its manifest (Section 8): max cost and/or token
count, max wall-clock, and max iterations. The run appends one JSON line per
completed unit/iteration to `budget.jsonl`:

```json
{"timestamp":"<ISO-8601>","unit":"<id>","model":"<model>","approxTokens":0,"costUsd":0}
```

`scripts/agents/run-state.mjs budget <run-dir>` validates and totals that
ledger. The watchdog calls it before every launch or relaunch, enforces the
wall-clock ceiling against its own active child, and refuses a new attempt at
the 80% threshold. Local usage meters (e.g., `npx ccusage`, provider
statusbars) help populate the ledger.

The cross-tool ledger is operational evidence, not a billing-system hard cap:
an agent reports its own approximate usage, and providers expose different
meters. When a provider offers a real spend cap, configure it too. Never claim
the manifest alone can prevent provider-side overage.

At **80% of any ceiling**: stop spawning new subagents, stop starting new
units, finish or checkpoint in-flight work, write a wind-down entry to the
journal. Hitting 100% must be a non-event because 80% already made the run
safe to kill (Section 9).

### 7.4 Disk

Disk is a budget like tokens, and the owner's disk is not yours to fill.
One run made a build folder for each review, lab and undo check: 24 of them,
about 530 GB, until the owner had to free the disk by hand and the cleanup
took the run's working record with it (LUM-0339).

- **A written cap.** What agent work keeps outside git stays under 40 GB in
  total, unless the owner names another figure. Counted: the build root
  (`~/.cache/lumen-agent-build`), the public audio cache (`~/.cache/lumen`),
  what the local CI gate leaves in the temporary folder, a build folder
  inside any worktree, and the session's scratch folder (the folder
  a tool gives the session for temporary files). Another figure is passed
  as `--cap-gb <n>` or set in `LUMEN_AGENT_DISK_CAP_GB`, and written in the
  run's journal with the owner's words.
- **One build folder per kind, and no others.** Under the build root:
  `target` for tests, lint, the local CI gate and the speaker harness, and
  `target-opt` for an optimized bench binary. Reviews, labs and undo checks
  reuse them one after another. Give every cargo command one of the two,
  and `pnpm ci:parity` the first:
  `CARGO_TARGET_DIR="$HOME/.cache/lumen-agent-build/target"`. Without it
  cargo builds inside the checkout, and the gate builds from nothing in its
  temporary worktree every time. A script that sets its own build folder
  inside the checkout builds there whatever you pass; move the result out
  and delete the folder when it is done. The build root may also hold `bin`
  (copied binaries), `runs` (data of driven runs) and `logs`.
- **Measure before and after every heavy step** (a build, a bench queue, a
  driven run through the app) with
  `pnpm agents:disk --prune --also <scratch folder>`, and write the total
  into the journal. A rebuild of the app leaves about 450 MB of replaced
  object files behind each time; `--prune` keeps the two newest sets of
  each build and deletes the older ones, incremental folders not written
  for a day, builds nothing has written for a week, and what a finished
  gate run left in the temporary folder. It follows no symbolic link, and
  `--dry-run` lists what it would delete. Never prune while a build runs in
  the same folder: a build's new object files start out as old files under
  new names, and deleting those breaks its link step. The tool leaves a
  build folder written in the last two minutes alone and says so, which
  narrows that risk and does not remove it. So the run straight after a
  build measures and does not prune that folder; the run before the next
  heavy step does. When pruning is not enough, delete `target` or
  `target-opt` whole: a full rebuild takes minutes.
- **Read the exit status.** 0: inside the budget. 2: over the cap, so stop
  and free space. 1: something could not be deleted; the report names it.
  3: a stray, which the tool never deletes, or a part it could not
  measure. A stray is a folder in the build root that is not one of the
  five above, a build folder inside a worktree, a worktree of the local CI
  gate left behind, or a watched place that is a symbolic link. If the
  stray is yours, move what you need out of it and remove it. If it is
  not, tell the owner and carry on. Not measured means a folder the tool
  may not read, or the worktrees when git cannot list them: the total is
  then too low. 64 is a wrong argument or setting, 70 a fault in the tool
  itself. In the main checkout one folder is not looked at, its own
  build folder `apps/desktop/src-tauri/target`, where the repository's
  cargo setting puts the owner's build; any other build folder there is a
  stray like any other.
- **Delete run data once it is read.** A driven run's data folder, its app
  build and any copied test binary go as soon as the small results (lines,
  captures, clocks) are copied into the run directory.
- **Remove a worktree when its pull request merges.**
- Over the cap, or a build tool failing for lack of space: stop heavy work
  and free what is yours (prune, then the build folders, then run data you
  have already read). If that is not enough, raise an A2. Never delete what
  you did not create.

---

## 8. Run state and checkpointing

### 8.1 Layout

Each autonomous run (M1 optional, M2 mandatory) owns one directory —
bootstrap it with `scripts/agents/new-run.sh <slug> <ticket> <goal...>` rather
than hand-writing the layout:

```
reports/agent-runs/<YYYYMMDD-slug>/
  manifest.json    # goal/ticket/start head/branch, ceilings, routing, required checks
  initial-prompt.md # durable first prompt, generated from the ticket + goal
  checkpoint.md    # THE resume file — always current (see 8.2)
  journal.md       # append-only narrative: decisions, assumptions, wind-downs
  budget.jsonl     # one line per unit/iteration (Section 7.3)
  verification.jsonl # checks executed by run-state.mjs verify
  verification/    # stdout/stderr logs for those checks
  ATTENTION.md     # owner-attention queue (Section 10); absent = nothing pending
  status-sync-pending.json # terminal attention not yet reconciled to ticket/Project
  completion.json  # durable success evidence; absent until Section 8.4 passes
  attempts/        # watchdog stdout/stderr, isolated per attempt
```

The bootstrap also writes a read-only receipt under the repository's Git
common metadata (`lumen-agent-run-receipts/<run-id>.json`). It seals the
initial manifest hash, start commit, and source branch outside the mutable run
directory. Every validation checks that receipt, so rewriting `startedHead` or
another manifest field cannot turn old work into post-run delivery evidence.

Plain files, deliberately: any tool — or the owner with a text editor — can
read and resume a run started by any other tool. Run directories are
evidence and scratch state; durable outcomes still live where PROCESS.md
puts them (tickets, status board, issues, commits). Do not commit run
directories that contain private meeting data; scrub per PROCESS §2.

### 8.2 checkpoint.md format

```
## Goal            <one line + ticket id>
## Done            <finished units, each with commit/branch/worktree ref>
## In flight       <unit → exact state: branch, failing test, next command>
## Not started     <ordered backlog>
## Assumptions     <decisions made without the owner>
## Resume here     <the exact next action, written for a stranger>
```

Update it after every completed unit, before any risky operation, and at
least every 30 minutes in M2. The test of a good checkpoint: **a brand-new
session with zero conversation history can continue the run from this file
alone.** Write it for that stranger.

### 8.3 Work-unit durability rules

- Each unit's changes live on its own branch/worktree and are committed
  (locally at minimum) the moment the unit's gate passes — never held only
  in an agent's context or unstaged tree across unit boundaries.
- Subagents write conclusions to files in the run directory before
  returning, so a parent's death does not orphan their findings.

### 8.4 Completion is a durable state, not an exit code

Exit code 0 means the wrapped CLI stopped; it does not prove the ticket is
done. Before a successful exit, the orchestrator:

1. empties `In flight` and `Not started` in `checkpoint.md`;
2. records concrete commit, branch, or PR evidence under `Done`;
3. resolves `ATTENTION.md` and any `status-sync-pending.json`;
4. synchronizes the local ticket, status-board section, rendered remote issue
   body/state, and both fields on the active-or-archived Project item;
5. runs every exact command array declared in
   `manifest.requiredVerification` through the non-shell verification ledger;
6. records the owner-facing outcome with
   `node scripts/agents/run-state.mjs complete <run-dir> --summary "..."`.

The verification helper executes the argument array directly (never through
a shell), captures stdout/stderr, and fingerprints the repository state. The
completion command first verifies the external sealed receipt, then resolves
each Done commit/branch/PR against git or GitHub and binds it to the captured
starting commit and source branch. It rejects manifest tampering, pre-run or
unrelated artifacts, malformed/duplicate checkpoint headings,
undeclared/missing/stale verification, unsynchronized visibility records,
pending attention, and exhausted ceilings before atomically creating
`completion.json`. The watchdog requires the same visibility sync before every
incomplete launch and recomputes all live proofs before accepting an existing
marker; JSON shape alone is never completion. A clean exit without it becomes
A1 owner attention.

---

## 9. Usage-limit exhaustion and auto-resume

The defining M2 scenario: the plan window or usage limit runs out at 3 a.m.
with, say, ten subagents in flight.

### 9.1 What actually happens at hard cut

Every in-flight agent context is lost, mid-thought. Nothing in-context
survives. The only things that survive are files and commits. That is why
Sections 7–8 exist: at 80% budget the run already stopped spawning and
checkpointed, so a hard cut at 100% loses at most one unit's uncommitted
progress — and `checkpoint.md` says exactly which unit that was.

Rules that make the hard cut boring:

1. Subagent work products hit disk before the subagent returns (8.3).
2. The parent updates `checkpoint.md` as results arrive, not at the end.
3. No unit is "half-landed": a unit's branch either passes its gate and is
   committed, or the checkpoint marks it in-flight with its exact state.
4. Wind-down at 80% is mandatory, so 100% should never surprise the run.

### 9.2 Detection and resume

Usage exhaustion shows up as the CLI refusing with a limit message that
names a reset time (e.g., "limit reached · resets 3pm"). Auto-resume is a
**watchdog process outside the agent** — the agent cannot reschedule itself
once it can no longer run.

**Who controls the watchdog:** the `watchdog:` line in root `.agent-mode`.
`on` (the default) means launching an unattended run *without* the watchdog
is a process violation — whoever starts an M2 run starts it through
`scripts/agents/resume-watchdog.sh` (`new-run.sh` prints the exact
command). `off` is the owner's explicit opt-out: runs still checkpoint, but
a usage cut waits for a human restart. Agents read the switch, never flip
it.

`scripts/agents/resume-watchdog.sh` implements the standard pattern:

1. Validate the run contract and atomically acquire a per-run owner lock, so
   two watchdogs cannot supervise the same work and there is no unpublished
   owner window.
2. Check the ledger/ceilings, require an explicit CLI command and
   owner-approved scoped permission-policy description, then launch the CLI
   in its own supervised process group. The prompt is sent over standard
   input, not exposed in the child process argument list.
3. On exit, scan only that attempt's stderr for a provider limit message;
   model prose on stdout never triggers a retry.
4. Sleep until reset + safety margin (default 5 min); jitter a few minutes
   to avoid the on-the-hour stampede. Re-read `.agent-mode` and the remaining
   wall budget during the wait. Re-run the complete contract, ownership,
   attention, ticket, issue, status-board, and Project launch gate immediately
   before every attempt.
5. Relaunch headless with the resume prompt: *"Resume run
   `reports/agent-runs/<id>`: read `checkpoint.md`, verify repo state
   matches it (`git status`, branches), then continue from 'Resume here'."*
6. Accept success only with valid `completion.json`. A plain exit 0, a
   ceiling, `MAX_RESTARTS` exhaustion, or repeated non-limit failure writes
   attention plus explicit status-reconciliation debt. Timeout and interrupt
   terminate the entire owned process group, not just its direct child.

There is deliberately no default agent command or implicit permission mode.
Describe the reviewed, least-privilege policy and pass a CLI as an argument
array, without shell templates:

```bash
AGENT_PERMISSION_POLICY="Codex workspace-write sandbox; network/auth unchanged" \
  scripts/agents/resume-watchdog.sh reports/agent-runs/<id> -- codex exec
```

Known permission-bypass flags/modes are rejected, including Claude
`bypassPermissions` and Codex `danger-full-access`. Shell interpreters and
`env` wrappers (including `bash -lc` and `env bash -c`) are rejected: pass the
agent executable and arguments directly. The watchdog does not grant or
broaden CLI permissions; configure the named tool's scoped unattended policy
before launch.

The resume prompt never assumes the previous context. It re-reads rules
(Section 2), the ticket, and the checkpoint — the same cold-start path a
different tool would take. **Verify before trusting**: if `git status`
disagrees with `checkpoint.md`, reconcile (or escalate) before continuing;
never bulldoze a tree that someone (possibly the owner) touched overnight.

### 9.3 Prevention beats recovery

- Check the usage window *before* starting an M2 run; starting a six-hour
  run twenty minutes before a reset boundary is self-sabotage.
- Prefer more, smaller units over few giant ones — smaller blast radius per
  cut.
- Schedule the heaviest fan-out early in the usage window.

---

## 10. Owner-attention protocol

Autonomous work regularly hits decisions only the owner may make
(owner-gated choices per PROCESS §5, destructive operations, spend beyond
ceiling, credential/auth expiry, scope changes). The protocol:

### 10.1 Severity levels

| Level | Meaning | Run behavior |
|---|---|---|
| **A0 — FYI** | useful context, no action needed | journal entry only; keep working |
| **A1 — Decision needed** | a unit is blocked on an owner choice | park that unit; continue all independent work; write ATTENTION entry |
| **A2 — Hard stop** | continuing anything would be unsafe (destructive op, secret exposure, rule conflict, auth for everything expired) | checkpoint, stop the run, write ATTENTION entry |

### 10.2 Where attention requests go

An agent-originated A1/A2 writes, in the same work boundary:

1. `ATTENTION.md` in the run directory — the machine-checkable queue;
2. the ticket — status `Blocked` when the ticket cannot proceed, with the
   blocker named per PROCESS §3;
3. a GitHub issue comment when the owner needs the context away from the
   repo (M2 default for A2, judgment for A1).

Terminal watchdog A1/A2 entries are the recovery exception: after a child
dies, the supervisor must not edit the working-tree ticket or status board.
It atomically writes `status-sync-pending.json` with the requested `Blocked`
state and attempts a deliberately scrubbed issue comment from the issue
identity captured in `manifest.json`. It never claims ticket/Project
synchronization at that point. The next agent or owner must:

1. update the canonical ticket, status board, issue body, and both Project
   status fields to `Blocked`;
2. read the Project item back;
3. run
   `node scripts/agents/run-state.mjs reconcile-attention <run-dir>`.
   This records that visibility debt is paid but deliberately keeps
   `ATTENTION.md` and the launch gate open;
4. obtain the owner's actual decision;
5. synchronize every record to `In Progress` when resume is approved, or
   `Deferred` when it is not; then run
   `node scripts/agents/run-state.mjs resolve-attention <run-dir>
   --owner-approved yes --decision "<recorded decision>"`.

Both commands verify the status-board section, rendered issue body/state, and
active-or-archived Project item. Resolution archives the attention files only
after an explicit decision and non-Blocked synchronized status. The watchdog
also requires `In Progress`, so `Blocked` or `Deferred` work cannot relaunch.
If GitHub auth or the network is unavailable, the local entries remain
authoritative and the notification failure is written to `watchdog.log`; it
never erases the blocker.

### 10.3 Attention entry format (PROCESS §5 applies)

```
## [A1] <one-line decision, stated as a question>   <timestamp>
WHY IT MATTERS: <user/product impact in plain language>
RECOMMENDATION: <the option the agent would pick, and why>
ALTERNATIVES: <meaningful options with tradeoffs — not a menu dump>
NEEDED FROM YOU: <the exact answer or action that unblocks>
PARKED: <what is waiting on this>  CONTINUING: <what is not>
```

Never fabricate progress on a parked unit, and never let one A1 silently
stall the whole run when independent units remain.

---

## 11. Failure playbook

| Scenario | Detection | Action |
|---|---|---|
| Usage limit mid-run | CLI limit message | Section 9: checkpoint already current; watchdog waits for reset and resumes |
| Agent/process crash | watchdog sees non-limit exit | one relaunch with resume prompt; second crash → A2 |
| Clean exit without completion evidence | exit 0, no valid `completion.json` | A1; inspect checkpoint, then complete or resume honestly |
| Duplicate watchdog | per-run lock already held | refuse the second supervisor; never launch another agent |
| Repo state ≠ checkpoint on resume | `git status`/branch check | reconcile if provably an agent's own leftovers; anything possibly the owner's → A1, never reset |
| CI red on PR, jobs actually ran | `gh pr checks` plus real step logs | fetch failing logs, fix in a focused pass; ≥3 failed fix attempts → A1 with log excerpt |
| CI cannot run at all (billing, quota, provider outage) | jobs fail in seconds with **zero steps**; check-run annotation names the account/limit, not a test | infrastructure block, not a code failure and never a shortcut. Follow `.rules/blocked-verification.mdc`: restore the provider, else the same workflows on free infrastructure, else its owner-authorized recorded local verification — whose step 3 is executed by `pnpm ci:parity --commit <sha>`. An agent never decides such a merge alone → A1 |
| Flaky test | pass/fail alternation on identical tree | quarantine per repo convention, file follow-up ticket; never delete the test to go green |
| Merge conflict storm (T3) | repeated evictions | land sequentially by overlap; restructure units; persistent → A1 |
| Context overflow / degraded reasoning | compaction thrash, incoherent plans | checkpoint, end session, fresh session resumes from files |
| Rule conflict | two rules disagree | stop at narrower boundary, record in ticket (per `.rules/README.md`), A1 |
| Secret/private data about to be committed | pre-commit scan, §2 scrub list | abort the commit path, remove from tree/history before anything else, A2 if exposure is possible |
| Destructive op seems needed | any delete/reset/migration of non-scratch state | never in M2 without explicit prior authorization in the ticket; otherwise A1/A2 |
| External auth expired (gh, MCP, vendor keys) | 401s | park dependent units, continue local-only work, A1 with the exact re-auth command |
| Runaway loop | circuit breaker (6.2) | stop, capture the repeating failure, A1 |
| Disk/toolchain breakage | build tools failing repo-wide | attempt one clean re-setup (documented commands only); still broken → A2 |

---

## 12. Multi-tool parity

Any tool may start, and any tool may resume, any run — because state is
plain files (Section 8) and rules are discovered from disk (Section 2).
Per-tool duties:

- **Claude Code** — reads `CLAUDE.md`. Honors capability discovery (skills,
  specialized agents, commands) per PROCESS
  §4. Must strip its default co-author/attribution trailers (Golden rule 3).
- **Cursor** — reads `.cursor/rules/` + `AGENTS.md`. Subagent definitions
  under `.cursor/agents/` must not embed policy; they link here. Do not
  assume Cursor subagents inherit rules files — restate the reading chain in
  each agent definition's prompt.
- **Codex CLI / Kimi / others** — read `AGENTS.md`. Same reading chain, same
  run-state conventions.
- **Gemini CLI** — `.gemini/settings.json` loads `AGENTS.md` using current
  `context.fileName` and injects the structured governance digest through
  `SessionStart`; do not create a divergent `GEMINI.md`.

When a tool lacks a feature (subagents, hooks), it degrades to a lower
orchestration tier — never to skipping gates. A tool that cannot run the
verification commands reports that fact; it does not claim green.

---

## 13. Sources and adopted/rejected patterns (appendix)

Research base (reviewed 2026-07-30): [Cursor subagents](https://cursor.com/docs/subagents);
[Claude Code hooks](https://code.claude.com/docs/en/hooks);
[Gemini CLI hooks](https://geminicli.com/docs/hooks/reference/) and
[context files](https://geminicli.com/docs/cli/gemini-md/);
[ruvnet/ruflo](https://github.com/ruvnet/ruflo);
[awesome-claude-code](https://github.com/hesreallyhim/awesome-claude-code);
and the [AGENTS.md open standard](https://agents.md/) stewarded by the Linux
Foundation's Agentic AI Foundation. LUM-0182 also reviewed Ralph-loop,
usage-meter, auto-resume, model-routing, and caching patterns.

Adopted: AGENTS.md as the cross-tool bridge; markdown agent definitions
with capped nesting; checkpoint-by-file; SHARED_TASK_NOTES-style resume
files; completion promises with consecutive-signal thresholds; circuit
breakers; separate de-sloppify and review passes; JSONL cost ledger; model
routing; phase-boundary compaction; external watchdog for limit resume.

Rejected: swarm/consensus frameworks (audited as mostly non-functional);
opaque binary state stores (single-tool lock-in); unbounded loops; negative
instructions in implementer prompts; trusting vendor benchmark claims
without independent verification.
