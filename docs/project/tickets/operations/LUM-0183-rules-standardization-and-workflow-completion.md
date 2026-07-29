# LUM-0183 — Standardize the rule surface and complete the agentic workflow rollout

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #241
**Landed:**
**Related:** LUM-0181, LUM-0182, `.rules/`, `AGENTIC-WORKFLOW.md`

## Problem

Three loose ends after the LUM-0181/LUM-0182 rules-and-agents work:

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

## Goals

- One compact, always-apply security-and-privacy rule that links the
  existing detail instead of duplicating it, enforced by `pnpm rules:check`.
- Rule files verified against researched best practice: imperative,
  concrete, one concern per file, every "never" paired with the safe
  alternative, no rules duplicating what tooling already enforces.
- Loopdriver fully retired: launchd agent disabled, repo traces updated,
  ignore rules describe current agent tooling only.
- `scripts/agents/new-run.sh` bootstraps a compliant run directory.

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
- `.gitignore` loopdriver cleanup; fixture-registry path correction;
  `com.loopdriver.lumen` launchd agent disabled (machine-local, recorded
  here as evidence).
- `scripts/agents/new-run.sh` + a matching pointer in `AGENTIC-WORKFLOW.md`.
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
6. Guards + board sync + ship on `feat/phase1-app-hardening`.

## Acceptance criteria

- `pnpm rules:check` fails if `.rules/security-and-privacy.mdc` is missing
  or loses its key fragments; passes with it present.
- No live (non-historical) file references `.loopdriver/` as current
  tooling; the launchd agent no longer runs for this repo.
- `scripts/agents/new-run.sh <slug>` creates the §8 layout with a valid
  manifest and checkpoint skeleton.
- Rule-review findings recorded in this ticket with what changed and what
  was deliberately left alone.

## Verification plan

- `pnpm rules:check`, `pnpm tickets:issues`, `pnpm tickets:check`.
- `bash -n scripts/agents/new-run.sh` plus one real invocation into
  `reports/agent-runs/` (gitignored) and inspection of the result.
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
  - `.gemini/settings.json` points Gemini CLI at `AGENTS.md` and the manual
    (both the flat `contextFileName` and nested `context.fileName` spellings
    for version tolerance).
  - `pnpm rules:check` now guards all three new files (15 entrypoints).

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
    cross-reference to the renumbered Definition of Done fixed in
    `AGENTIC-WORKFLOW.md`. Left otherwise unchanged.
  - `git-and-authorship.mdc`, `shipping-and-tests.mdc`,
    `lumen-theming.mdc` — pass the criteria (concrete commands, paired
    alternatives, no tooling duplication); deliberately unchanged.
  - `README.md` — reading order updated for the new security rule and the
    `.agent-mode` switch.
  - Gap closed: `security-and-privacy.mdc` (new, always-apply, compact,
    links detail instead of duplicating it) — secrets, private meeting
    data, dependency vetting, fail-closed auth. Guard-enforced.
  - Not added on purpose: code-style rules (biome/rustfmt/commitlint
    already enforce them — prose copies would be token waste per the
    reviewed guidance).

- **2026-07-30 — Skill selection (PROCESS §4):** carried over from the
  LUM-0182 session: `ecc:agent-harness-construction` (context budgeting and
  recovery contracts shaping the run bootstrap) and `ecc:autonomous-loops`
  (loop/run-state patterns). No new skills add material value for a rules
  review plus two shell scripts; research was delegated to a web-research
  subagent instead.
