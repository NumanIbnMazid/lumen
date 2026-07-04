# Lumen AI Loop runner

A dependency-free, resumable automation loop for the Lumen redesign. It exists so
any AI agent/model/provider can continue the work using the repo as memory, and
so token/credit limits pause work safely instead of losing state.

Ticket: `LUM-0040`. Design: `docs/project/redesign/ai-loop-engineering.md`.

## Commands

```bash
pnpm loop              # dry-run: pick next ticket, build context, checkpoint
pnpm loop:next         # dry-run JSON (machine readable)
pnpm loop:notify-test  # preview the owner notification (no send)
pnpm loop:test         # unit tests for selection/budget/blocker logic
pnpm loop:github-sync # dry-run GitHub Issues + Project mirror
pnpm loop:github-pr-status # dry-run linked PR ticket status update
```

Direct usage:

```bash
node scripts/ai-loop/run.mjs --dry-run              # default, safe
node scripts/ai-loop/run.mjs --ticket LUM-0043      # target a specific ticket
node scripts/ai-loop/run.mjs --dry-run --json       # JSON output
node scripts/ai-loop/github-sync.mjs --live             # manually mirror tickets to GitHub
node scripts/ai-loop/github-pr-status.mjs --live --status in-review --text "Refs LUM-0044"
```

## What it does (dry-run)

1. **Selects** the next actionable ticket from `docs/project/status-board.md` +
   ticket files. Deterministic order: `In Progress` before `Ready`, then P0→P3,
   then ticket id. Different agents converge on the same next unit of work.
2. **Builds a bounded context bundle** (read-first docs + the full ticket) and
   **estimates tokens** so a loop won't blow the model context.
3. **Writes a checkpoint** to `docs/project/redesign/loop-runs/` and appends a
   JSONL run record. These are gitignored (state, not source).

## Safety model

- Default is `--dry-run`. It never executes an agent, never sends a message, and
  never mutates git.
- `--live` is intentionally gated: it prepares context + checkpoint but refuses
  to spawn an unattended agent until a human enables it per the enablement steps
  in the AI Loop Engineering doc.
- No secrets are read from or written to the repo. Notification credentials come
  from the environment or the user's own OpenClaw config only.
- The runner never force-kills processes and never auto-merges PRs.

## Budget + blocker handling

`lib/budget.mjs` classifies an agent run into:

- `ok` — continue,
- `wait` — rate/credit limit *with* a known reset, or transient network error →
  schedule a retry after reset + safety buffer,
- `notify` — credit exhaustion with no reset, auth/credential failure, or an
  unknown non-zero exit → alert the owner and stop cleanly.

It also parses reset hints (`retry-after`, ISO timestamps, `resets in 2h`).

## Notifications

`lib/notify.mjs` builds a standard subject/body and can deliver via:

- **WhatsApp** through the user's already-configured OpenClaw gateway
  (`openclaw message send --channel whatsapp`).
- **Email** via a user-provided command in `LUMEN_NOTIFY_EMAIL_CMD` (e.g. a
  himalaya/msmtp wrapper). No SDK, no embedded credentials.

Both are dry-run unless `live` is set and the channel is configured.

## Enabling live agent execution (future, human-gated)

See `docs/project/redesign/ai-loop-engineering.md` → "Enabling live execution".
Do not enable unattended execution without: a chosen executor CLI, a per-ticket
allow decision, and a verified notification channel.


## GitHub board manual fallback

GitHub Issues + Projects v2 is a mirror of repo-local tickets. If Actions, usage
quota, or token scopes block hosted automation, keep working locally and run the
manual scripts instead:

```bash
pnpm loop:github-sync:live
pnpm loop:github-pr-status:live -- --status in-review --text "Refs LUM-####"
```

The optional workflow `.github/workflows/project-automation.yml` requires a repo
secret named `LUMEN_PROJECT_TOKEN` with `repo` + `project` scope. Without that
secret, it exits with a notice and does not block PR checks.
