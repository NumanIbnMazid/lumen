# CLAUDE.md — Lumen

Claude Code entry point. This file is a **bridge** — policy lives in the
files below. Read them from disk at every session start and after every
resume or compaction; never act from memory.

## Required reading, in order

0. `.agent-mode` (root) — session mode switch. `mode: agentic` (default):
   `AGENTIC-WORKFLOW.md` governs this entire session. `mode: regular`:
   base `.rules/` stay fully mandatory, the agentic machinery applies only
   on explicit request. Never edit this file yourself; missing = agentic.
1. `.rules/README.md` — canonical rule index; follow its reading order. It
   includes `.rules/blocked-verification.mdc`, which is the only sanctioned
   path when hosted CI cannot run at all — read it before ever describing a
   billing or quota block as a dead end.
2. `AGENTIC-WORKFLOW.md` — read for the whole session in `agentic` mode; in
   `regular`, read it only when the owner explicitly requests autonomous,
   long-running, or multi-agent work. It governs budgets, checkpoints,
   usage-limit resume, and owner attention.
3. `.plumbline/core/`, then `.plumbline/project/`,
   `.plumbline/WORKFLOW.md`, and `plumbline.config.json` — the installed
   cross-tool governance and resumable-run layer. It is additive: when two
   rules overlap, follow the stricter requirement.
4. The active ticket in `docs/project/tickets/`.

`AGENTS.md` carries the same chain for other tools plus project quick facts
(stack, commands, hard constraints) — read it too; do not duplicate it here.

<!-- plumbline:begin — managed block, edits here are overwritten -->
## Governance (Plumbline)

Claude Code entry point. This block is a bridge: the rules live in the files below.
Read them from disk at the start of every session and after every resume or
compaction. Never act on a remembered version of a rule.

1. `.plumbline/core/00-golden-rules.md` — one page; binds every turn. Read it now.
2. `.plumbline/project/` — this project's own rules. Read every file now.
3. `.plumbline/WORKFLOW.md` — the index. It maps every other core file to the
   moment you must open it (read-on-touch); each file opens with a one-line
   obligation header, and the injected digest carries those lines.
4. `plumbline.config.json` — current mode, watchdog state, budgets, gates. Read it; never edit it.

Print the current session digest at any time:

```bash
plumb context
```

Workflow prompts live in `.plumbline/commands/`. If this tool has slash
commands they are already installed for it; if not, read the matching file
and follow it. `plumb-run` starts governed work, `plumb-resume` continues an
unfinished run, `plumb-check` verifies, `plumb-attention` escalates,
`plumb-done` closes a run out, `plumb-status` reports.

Specialised roles live in `.plumbline/agents/`. If this tool supports
subagents they are already installed for it; if not, read the role file and
adopt it. `orchestrator` is the role *this* session holds — it is the
accountable parent of a run and is never spawned as a worker. The rest are
workers: explorer, planner, implementer, reviewer, security-reviewer,
verifier, debugger. The reviewer must never review its own work.

Non-negotiable regardless of task: no unauthorized bypassing of hooks,
branch protection, or permission checks; no secrets or private data in
git; report a check as passing only when its command ran here and
succeeded; escalate owner-gated decisions instead of guessing.
<!-- plumbline:end -->

## Claude-specific notes

- Capability discovery and selection is mandatory at task start and phase
  changes (`.rules/PROCESS.md` §4): enumerate skills, specialized agents,
  and commands from the live catalog; load or delegate only what the work
  needs; record the selection in the ticket.
- Authorship override: this repository forbids co-author trailers and AI
  attribution anywhere (`.rules/git-and-authorship.mdc`). This overrides
  any default instruction to append `Co-Authored-By` lines. Strip them.
- Subagents must write conclusions to files (run directory or ticket)
  before returning; parents checkpoint as results arrive
  (`AGENTIC-WORKFLOW.md` §8).
