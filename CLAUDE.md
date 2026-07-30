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
3. The active ticket in `docs/project/tickets/`.

`AGENTS.md` carries the same chain for other tools plus project quick facts
(stack, commands, hard constraints) — read it too; do not duplicate it here.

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
