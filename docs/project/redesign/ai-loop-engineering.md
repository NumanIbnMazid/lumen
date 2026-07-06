# AI Loop Engineering for Lumen

> **Historical design doc.** The loop it describes now runs as the
> [agentic-dev-kit](https://github.com/numanibnmazid/agentic-dev-kit) plugin —
> the vendored `scripts/ai-loop/` was removed (2026-07-06). Kept as design
> rationale; for how to run the loop today see `AUTOMATION.md` and
> `devkit.config.json`. Module/path references below point at the original
> vendored layout, now superseded by the kit runner.

**Status:** Draft operating model  
**Created:** 2026-07-05  
**Related ticket:** `LUM-0040`

## Goal

Create a reliable loop where AI agents can continue planning, implementing, verifying, documenting, and shipping Lumen work with minimal human interruption, even when:

- the user switches AI models/providers;
- a session hits token limits;
- a model/provider hits credit or rate limits;
- an agent needs external credentials or human approval.

## Principle

The repo is the memory. Conversation history is a cache.

Every loop must leave enough state on disk for the next agent to resume without reading prior chat.

## Loop lifecycle

```text
Select ticket
  ↓
Read process + handoff + ticket
  ↓
Plan smallest useful slice
  ↓
Implement / research / review
  ↓
Verify
  ↓
Update ticket + board + handoff
  ↓
Commit / PR when ready
  ↓
Notify only if blocked
  ↓
Schedule next loop
```

## State files

- `AGENTS.md` — repo-wide rules.
- `docs/project/status-board.md` — current board.
- `docs/project/redesign/agent-handoff.md` — active redesign handoff.
- `docs/project/tickets/**/LUM-####-*.md` — ticket truth.
- Future: `docs/project/redesign/loop-runs/` — append-only run records if the runner becomes automated.

## Runner design

A future loop runner should have these modules:

| Module | Responsibility |
|---|---|
| Ticket selector | Pick highest-priority ready ticket or continue active ticket. |
| Context loader | Read required docs and summarize into a bounded prompt. |
| Agent executor | Run Codex/Fugu, Claude, Cursor, or OpenClaw-compatible agent command. |
| Budget sentinel | Detect token/credit/rate-limit errors and write a blocker record. |
| Verifier | Run ticket-specific commands and capture output. |
| State writer | Update ticket, board, handoff, and run log. |
| Notifier | Send email/WhatsApp only for real blockers. |
| Scheduler | Retry after reset window or next configured interval. |

## Credit/rate-limit handling

The runner cannot bypass AI provider limits. It should:

1. Detect known limit strings or non-zero exit codes.
2. Save exact command, model, provider, timestamp, and partial output.
3. If reset time is available from the provider/CLI, schedule retry after reset plus safety buffer.
4. If reset time is not available, notify the owner and stop the loop cleanly.
5. Never spin aggressively and burn local CPU/API calls.

## Notification implementation

Email first:

- Provider options: Cloudflare Email Service, Resend, Postmark, or SMTP.
- Required env: `LUMEN_NOTIFY_EMAIL_TO`, provider API key, verified sender.
- Subject: `[Lumen AI Loop][LUM-####][branch] Blocker summary`.

WhatsApp second:

- Provider options: Twilio WhatsApp or Meta WhatsApp Cloud API.
- Required setup: approved sender/business number and credentials.
- Required env: `LUMEN_NOTIFY_WHATSAPP_TO`, provider token, sender id.

Never store the user's phone/email provider credentials in git.

## OpenClaw integration plan

OpenClaw is installed but not configured. Treat it as an optional executor behind the same loop contract.

Configuration work should be a separate implementation slice:

1. Locate installed OpenClaw config and CLI.
2. Configure a repo-scoped workspace pointing at this branch.
3. Give it the same read-first docs list.
4. Restrict it to one ticket per loop.
5. Make it write status to the same ticket/handoff files.
6. Add a dry-run mode before enabling unattended execution.

## Safety rails

- No destructive git commands without explicit human approval.
- No force-kill of unknown processes.
- No secrets in repo files.
- No automatic paid service configuration unless credentials are already available in the environment and the task ticket explicitly permits it.
- No auto-PR merge; use review/ship workflow.
- If an agent is unsure whether a command will stop its own runtime, it must warn the user instead of running it.

## First implementation slice — DONE (2026-07-05)

Implemented in `scripts/ai-loop/` (dependency-free Node, runnable by any agent):

- `lib/board.mjs` — parses tickets + status board; deterministic `selectNextTicket`.
- `lib/budget.mjs` — token estimate, checkpoint threshold, and blocker
  classification (`ok` / `wait` / `notify`) with reset-hint parsing.
- `lib/context.mjs` — bounded context bundle, checkpoint writer, JSONL run log.
- `lib/notify.mjs` — standard subject/body; WhatsApp via OpenClaw; email via a
  user-provided command. Dry-run by default.
- `run.mjs` — CLI. Default `--dry-run`. `--live` is gated (no unattended spawn).
- Tests: `lib/board.test.mjs`, `lib/budget.test.mjs` (run with `pnpm loop:test`).

Commands: `pnpm loop`, `pnpm loop:next`, `pnpm loop:notify-test`, `pnpm loop:test`.

## Local environment findings (2026-07-05)

- `openclaw` is installed (`/opt/homebrew/bin/openclaw`, v2026.6.11), gateway
  running on `ws://127.0.0.1:18789`, WhatsApp channel enabled and allow-listed to
  `8801685238317`, Anthropic (`claude-opus-4-7`) configured. So WhatsApp
  notifications can work through the user's own OpenClaw without new credentials.
- OpenClaw's `coding-agent` skill is currently **disabled**, and the default
  agent workspace is global (`~/.openclaw/workspace`), not this repo. Repo-scoped
  execution therefore needs a deliberate setup step (see
  `docs/project/redesign/openclaw-setup.md`), which is why live execution stays
  gated for now.
- `gh` CLI is installed but its token is **invalid** (`gh auth status` fails).
  GitHub Issues/Projects automation is blocked until the owner re-authenticates
  (`gh auth login`). Repo-local tickets remain the canonical board meanwhile.

## Enabling live execution (human-gated checklist)

Do NOT enable unattended agent runs until all of these are true:

1. An executor is chosen and callable non-interactively (e.g. `codex exec`,
   `claude -p`, `cursor`, or `openclaw agent`), verified on a throwaway prompt.
2. The target ticket is explicitly marked safe for unattended edits by the owner.
3. A notification channel is verified live (`pnpm loop:notify-test` then one real
   send) so blockers reach the owner.
4. A wall-clock and per-run token cap are set so a runaway loop stops itself.
5. Git safety: work stays on the redesign branch; no auto-merge; commits go
   through the existing lefthook (biome + typecheck + commitlint) gate.

When enabling, extend `run.mjs` `--live` to: build the bundle → spawn the chosen
executor with the bundle on stdin → capture output → `classifyResult` → on `ok`
run the ticket's verification → update ticket/board/handoff → commit → on `wait`
sleep until reset+buffer → on `notify` call `notifyOwner` and stop.
