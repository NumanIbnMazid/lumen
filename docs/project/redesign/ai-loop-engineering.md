# AI Loop Engineering for Lumen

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

## First implementation slice

Build a local-only runner prototype that:

- reads `docs/project/status-board.md`;
- selects one `Ready` or `In Progress` ticket;
- prints the context bundle it would feed an agent;
- supports `--dry-run` only;
- does not execute agents or send notifications yet.
