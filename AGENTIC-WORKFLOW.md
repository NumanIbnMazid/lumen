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
remain fully mandatory but the machinery here (formal prompt refinement, run
directories, manifests and ceilings) applies only when the owner explicitly
starts an autonomous run. Agents never change `.agent-mode` themselves; a
missing or unreadable file means `agentic`.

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

| Tool | Native entrypoint | What it must reach |
|---|---|---|
| Claude Code | `CLAUDE.md` (root) | `.rules/` reading order + this manual |
| Codex CLI | `AGENTS.md` (root, open standard) | same |
| Cursor | `.cursor/rules/repository-rules.mdc` (also reads `AGENTS.md`) | same |
| Kimi / other AGENTS.md-aware CLIs | `AGENTS.md` | same |
| Gemini CLI | `AGENTS.md` via `.gemini/settings.json`, else `GEMINI.md` | same |

`AGENTS.md` and `CLAUDE.md` are **bridges only**: project quick facts plus
the required reading chain. Policy lives in `.rules/` (process, git, shipping,
theming) and here (autonomous operations). Do not duplicate policy into a
bridge file; duplicated copies drift and drift causes rule violations.

Required reading chain for every session:

1. `.rules/README.md` → its listed reading order (`PROCESS.md`,
   `git-and-authorship.mdc`, `security-and-privacy.mdc`,
   `shipping-and-tests.mdc`, theming when UI).
2. This manual, when the session is autonomous, long-running, multi-agent,
   or the prompt is underspecified.
3. The active ticket in `docs/project/tickets/` and, when resuming, the run
   directory (Section 8).

---

## 3. Operating modes

Pick the mode at session start; it sets defaults for budget, checkpoint
cadence, and escalation.

| | M0 Interactive | M1 Supervised autonomous | M2 Unattended long-run |
|---|---|---|---|
| Owner | present, replies in minutes | reachable, replies in hours | away (overnight / days) |
| Clarifying questions | ask freely (≤3 at a time) | ask, keep working on parallel safe work | **never wait** — assume conservatively, record assumption |
| Checkpoint cadence | at phase ends | after each work unit | after each work unit **and** ≥ every 30 min |
| Budget ceiling | session judgment | declared up front | **mandatory** manifest ceiling (Section 7) |
| Subagent fan-out | as needed | ≤ 6 concurrent | ≤ 10 concurrent, stop spawning at 80% budget |
| Owner attention | just ask | ATTENTION file + ticket | ATTENTION file + ticket + issue comment (Section 10) |
| Watchdog | no | optional | **required** (Section 9) |

Mode M2 exists because the failure profile changes when nobody is watching:
questions become deadlocks, small errors compound for hours, and usage
limits arrive mid-flight. Everything in Sections 7–11 is designed for M2 and
degrades gracefully to the simpler modes.

---

## 4. Prompt Refinement Protocol (PRP)

The owner may hand any tool a one-line, novice, or ambiguous prompt. **Never
feed a raw underspecified prompt into expensive work.** Refine first — the
refinement costs a few hundred tokens and routinely saves six figures of
tokens in misdirected implementation.

### 4.1 Classify

- **Trivial** (single file, obvious intent, reversible): just do it.
- **Conversational** (question, thinking out loud): answer; do not build.
- **Everything else**: run the pipeline below before implementation.

### 4.2 Refinement pipeline

1. **Detect intent** — feature / bug fix / refactor / research / testing /
   review / docs / infra / design.
2. **Detect context from the repo, not the owner** — tech stack, existing
   patterns, related tickets, prior briefs in `briefs/`. Only ask the owner
   what the repository genuinely cannot answer.
3. **Find the gaps** — scope boundaries, acceptance criteria, verification
   method, security/privacy impact, performance constraints.
4. **Rewrite the prompt** into the structured form below.
5. **Confirm or proceed:**
   - M0/M1: show the rewritten prompt; one confirmation, then execute.
   - M2: choose the most conservative reading, write the rewritten prompt
     and every assumption into the ticket and run journal, then execute.
     A wrong-but-recorded assumption is recoverable; an invisible one is not.

### 4.3 Structured prompt form

```
GOAL: <one sentence, user-visible outcome>
CONTEXT: <repo facts: stack, files, patterns, related tickets/briefs>
SCOPE: <what will change; explicit out-of-scope list>
ACCEPTANCE: <observable criteria; how "done" is measured>
VERIFICATION: <exact commands / manual checks that must pass>
BUDGET: <mode, model routing, token/cost ceiling, time ceiling>
ASSUMPTIONS: <anything decided without the owner, flagged for review>
```

### 4.4 Worked example

Owner prompt: *"make the transcript export better"*

Refined (M2, recorded in ticket): GOAL: exported transcripts open cleanly in
Word and preserve speaker labels. CONTEXT: export code in
`apps/desktop/src/lib/export/`, formats in brief 0021. SCOPE: DOCX + SRT
label fidelity; out of scope: new formats, styling redesign. ACCEPTANCE:
existing export tests pass plus new fixture with 3 speakers round-trips.
VERIFICATION: `pnpm test -- export`. BUDGET: M2 defaults. ASSUMPTIONS:
"better" = correctness, not aesthetics — flagged for owner review.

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

### 6.4 What we deliberately do not use

Swarm frameworks with consensus protocols, trust scoring, and hundred-agent
topologies (e.g., ruflo/claude-flow). An independent audit found most of
that tool surface non-functional, and the debugging surface it adds is
exactly what an unattended run cannot afford. We keep the useful ideas —
file-based memory, cost ledgers, role separation — as plain files and plain
scripts any tool can read.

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

Every M2 run declares in its manifest (Section 8): max cost (or token
count), max wall-clock, max iterations. The run appends one JSON line per
completed unit/iteration to `budget.jsonl` (timestamp, unit, model,
approximate tokens/cost). Local usage meters (e.g., `npx ccusage`, usage
statusbars) are read-only helpers for humans and watchdogs; the ledger is
what the run itself maintains.

At **80% of any ceiling**: stop spawning new subagents, stop starting new
units, finish or checkpoint in-flight work, write a wind-down entry to the
journal. Hitting 100% must be a non-event because 80% already made the run
safe to kill (Section 9).

---

## 8. Run state and checkpointing

### 8.1 Layout

Each autonomous run (M1 optional, M2 mandatory) owns one directory —
bootstrap it with `scripts/agents/new-run.sh <slug> [ticket] [goal]` rather
than hand-writing the layout:

```
reports/agent-runs/<YYYYMMDD-slug>/
  manifest.json    # mode, goal, ticket id, ceilings, model routing, started
  checkpoint.md    # THE resume file — always current (see 8.2)
  journal.md       # append-only narrative: decisions, assumptions, wind-downs
  budget.jsonl     # one line per unit/iteration (Section 7.3)
  ATTENTION.md     # owner-attention queue (Section 10); absent = nothing pending
```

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

`scripts/agents/resume-watchdog.sh` implements the standard pattern:

1. Launch or wrap the run; capture output to the run directory.
2. On exit, scan the tail for a limit message; parse the reset time.
3. Sleep until reset + safety margin (default 5 min); jitter a few minutes
   to avoid the on-the-hour stampede.
4. Relaunch headless with the resume prompt: *"Resume run
   `reports/agent-runs/<id>`: read `checkpoint.md`, verify repo state
   matches it (`git status`, branches), then continue from 'Resume here'."*
5. Give up after `MAX_RESTARTS` (default 5) or on any non-limit failure,
   and leave an ATTENTION entry either way.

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

An A1/A2 writes, in the same work boundary:

1. `ATTENTION.md` in the run directory — the machine-checkable queue;
2. the ticket — status `Blocked` when the ticket cannot proceed, with the
   blocker named per PROCESS §3;
3. a GitHub issue comment when the owner needs the context away from the
   repo (M2 default for A2, judgment for A1).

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
| Repo state ≠ checkpoint on resume | `git status`/branch check | reconcile if provably an agent's own leftovers; anything possibly the owner's → A1, never reset |
| CI red on PR | `gh pr checks` | fetch failing logs, fix in a focused pass; ≥3 failed fix attempts → A1 with log excerpt |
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

- **Claude Code** — reads `CLAUDE.md`. Honors skill discovery per PROCESS
  §4. Must strip its default co-author/attribution trailers (Golden rule 3).
- **Cursor** — reads `.cursor/rules/` + `AGENTS.md`. Subagent definitions
  under `.cursor/agents/` must not embed policy; they link here. Do not
  assume Cursor subagents inherit rules files — restate the reading chain in
  each agent definition's prompt.
- **Codex CLI / Kimi / others** — read `AGENTS.md`. Same reading chain, same
  run-state conventions.
- **Gemini CLI** — point `.gemini/settings.json` at `AGENTS.md`; do not
  create a divergent `GEMINI.md`.

When a tool lacks a feature (subagents, hooks), it degrades to a lower
orchestration tier — never to skipping gates. A tool that cannot run the
verification commands reports that fact; it does not claim green.

---

## 13. Sources and adopted/rejected patterns (appendix)

Research base (2026-07): Cursor subagents documentation; ruvnet/ruflo
(formerly claude-flow) plus its independent audit; hesreallyhim/
awesome-claude-code catalog; the AGENTS.md open standard (agents.md, Linux
Foundation / Agentic AI Foundation); Ralph-loop autonomous patterns and
Anthropic's Ralph Wiggum plugin; usage tooling (ccusage, usage statusbars);
auto-resume community tooling; model-routing/caching cost playbooks.

Adopted: AGENTS.md as the cross-tool bridge; markdown agent definitions
with capped nesting; checkpoint-by-file; SHARED_TASK_NOTES-style resume
files; completion promises with consecutive-signal thresholds; circuit
breakers; separate de-sloppify and review passes; JSONL cost ledger; model
routing; phase-boundary compaction; external watchdog for limit resume.

Rejected: swarm/consensus frameworks (audited as mostly non-functional);
opaque binary state stores (single-tool lock-in); unbounded loops; negative
instructions in implementer prompts; trusting vendor benchmark claims
without independent verification.
