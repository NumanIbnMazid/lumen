# Lumen Automation Guide

> **Now running on [agentic-dev-kit](https://github.com/numanibnmazid/agentic-dev-kit)
> (2026-07-06).** Lumen's automation is the devkit plugin — there is no longer a
> vendored `scripts/ai-loop/` (removed). Run the loop via `/devkit:loop`,
> `/devkit:dashboard` (visual control panel for all config), `/devkit:doctor`,
> `/devkit:configure`, `ai-loop --dry-run`, or the `pnpm loop*`
> scripts (which call the installed runner through `scripts/devkit.mjs`). Config
> lives in `devkit.config.json` — edit it in the dashboard or by hand — mapped to preserve Lumen's exact behavior
> (LUM- tickets, tracks, Ready/In-Progress queue, risk gating, 1.5M cap, Project
> "Lumen Redesign"). The kit adds a decision engine, Reflexion retries,
> learning→skillify, and a cross-platform scheduler (macOS/Linux/Windows).
> Prereq: run the kit installer once per machine (see the repo README).
> The model below — tickets, tracks, risk gating, notifications — is unchanged.

How the Lumen AI Loop works and how to run it. The automation blends three tools:

- **gstack** — the plan→ship engineering workflow (skills like `/office-hours`, `/plan-eng-review`, `/ship`).
- **AI Loop** — the devkit runner: a dependency-free runner that picks a ticket, runs an executor on it, verifies, checkpoints, and notifies. This is what "the agent works on its own" means. Invoked via `/devkit:loop` or `pnpm loop*` → `scripts/devkit.mjs` → the installed kit runner.
- **OpenClaw** — the notifier (WhatsApp) and an optional side executor.

**Core principle:** the repo is the memory, conversation history is a cache. Every loop turn leaves enough state on disk (`docs/project/tickets/`, `docs/project/redesign/agent-handoff.md`, `docs/project/redesign/loop-runs/`) for the next agent — or the next model/provider — to resume without reading chat history.

---

## 0. Schedulers — the two automation models (and how to stop each)

There are **two** ways the loop advances. They differ in cost and in what they can do, so pick
deliberately:

| | **A. In-session heartbeat** | **B. devkit background scheduler** |
|---|---|---|
| Mechanism | Claude session cron (`CronCreate`, ~25 min) that re-prompts THIS open chat | `com.devkit.loop.<slug>-<pathhash>` LaunchAgent (macOS) / systemd timer (Linux) / Task Scheduler (Windows) |
| Executor | **You (the open session)** — no extra process | headless **`claude -p …`** (or `openclaw`/`codex` per `loop.executor`) |
| Cost | No extra API billing beyond the session you're already in | **Bills API credits per executed turn** |
| Can do red (product/UI) work? | Yes — supervised, since you drive it | **No** — green-only by design (never `--allow-red-unattended`) |
| Survives closing the chat? | No (dies with the session) | Yes (runs on your machine unattended) |

**Which to use for Lumen right now:** the redesign board is almost entirely **red** (ui / vendor /
sync / migration / theme). The devkit scheduler is green-only, so on this board it would **gate on
every fire and do no work** (near-zero cost, but no progress). The heartbeat (A) is what actually
advances the redesign, because an interactive session can do supervised red work. Use B once there
are green/machine-verifiable tickets, or if you explicitly opt into `claude -p` credit spend.

### Stop A (in-session heartbeat)
Ask Claude to cancel it (it calls `CronDelete` on the job id, e.g. `451d68d7`), or just close/end
the session — it dies with the session and never persists across restarts.

### Stop B (devkit background scheduler)
```bash
launchctl list | grep com.devkit.loop            # macOS: is it loaded?
```
Stop + remove it the devkit way (managed via `/devkit:configure`, checked via `/devkit:doctor`):
```bash
# macOS / Linux / Windows — cross-platform uninstall through the installed kit runner:
"$(dirname "$(command -v claude)")/../plugins/.../runner/scheduler/install.sh" uninstall
#   easier: run  /devkit:configure  and turn the scheduler off, or /devkit:doctor to locate it.
```
(The runner lives inside the devkit plugin cache; `/devkit:configure`/`/devkit:doctor` resolve the
exact path so you never hardcode the hashed plugin dir.)

**Neither scheduler force-quits an in-progress turn** — a running turn finishes its verify/commit
cleanly; it just won't be re-triggered once stopped.

---

## 1. Quick start

```bash
# Plan a turn without doing anything (safe, default):
pnpm loop                       # picks the top actionable ticket, shows the decision
pnpm loop:next                  # same, as JSON

# See a notification preview (nothing sent):
ai-loop --notify-test

# Run one real turn (see "Going live" for prerequisites):
ai-loop --live

# Keep working: drain the green queue turn-after-turn until a gate/blocker/budget stop:
pnpm loop:run -- --live                    # up to 10 turns (default)
pnpm loop:run -- --live --max-turns 25     # more turns
```

`pnpm loop` is **dry-run by default**: it never spawns an agent, never sends a notification, never touches git. It only selects a ticket, classifies it, and writes a checkpoint.

---

## 2. Autonomy modes

Autonomy is a runtime setting — change it any time, no code change. Default is `full`.

| Mode | Green tickets (docs, fixtures, tests, board) | Red / unknown tickets (UI, schema, billing, security, payments) |
|------|----------------------------------------------|-----------------------------------------------------------------|
| **`full`** (default) | run unattended | run unattended **only with `--allow-red-unattended`**; otherwise notify + gate |
| **`hybrid`** | run unattended | prepare + notify you for approval, then skip |
| **`human`** | prepare + notify for approval | prepare + notify for approval |

Set the mode by flag or env (flag wins):

```bash
ai-loop --live --mode hybrid
DEVKIT_LOOP_MODE=human ai-loop --live
```

`full` grinds the entire *green* backlog with no human input. Unattended edits to *red* tickets need one explicit opt-in:

```bash
ai-loop --live --allow-red-unattended   # or DEVKIT_LOOP_ALLOW_RED=true
```

**Recommended first run:** `--mode hybrid` for a few cycles (watch it prove itself on green work, keep a human gate on red), then switch to `full`.

---

## 3. Risk classification (green vs red)

Each ticket is classified from its **title + track** (never its file path). Fail-closed: anything not affirmatively green is treated as **red**.

- **Green** (low blast radius): titles about docs, fixtures, harness, board, automation, research, synthesis, metrics, runbook.
- **Red** (high blast radius): titles about UI/UX, schema, migration, billing, payment, auth, security, vendor, sync, onboarding, entitlement — plus anything unmatched, and anything touching the loop itself (the devkit runner).

Check how a ticket classifies:

```bash
ai-loop --dry-run --ticket LUM-0044 --json | grep risk
```

---

## 4. What a live turn actually does

```
resolve mode + executor + allow-red
  → pick ticket → classify risk → decideTurn (execute | gate | none)
  → if gate:   notify you for approval, do NOT edit, move on
  → if execute:
       preflight: needs an email fallback OR --allow-notify-spof, AND a clean worktree
       daily token budget check (stop if over cap)
       run the executor (Claude by default), non-interactive, timeout-bounded
       classify result: credit/rate/auth limit → NOTIFY you, stop (never a silent sleep)
       guards on the diff: scope (declared globs) + secret scan + ticket ## Verification commands
       all pass → commit "WIP: LUM-####" (staged files only, never git add -A)
                → move ticket to In Review (NEVER Done) → notify you with a diff summary
       any guard fails → nothing committed → notify you
```

Nothing irreversible happens without a guard passing. The loop never auto-merges and never marks a ticket `Done` — that stays your call.

---

## 5. The executor (who writes the code)

Default is **Claude** (`claude -p`, headless/non-interactive). Fugu-via-OpenClaw and Codex are side fallbacks.

```bash
ai-loop --live --executor claude     # default
ai-loop --live --executor openclaw   # Fugu via OpenClaw
ai-loop --live --executor codex
# or: DEVKIT_LOOP_EXECUTOR=claude
```

Note: Codex also appears in gstack `/plan-eng-review` as an optional independent "outside voice" reviewer — that is unrelated to the executor. Turn it off with `gstack-config set codex_reviews disabled`.

### Automatic skill + model selection
Each turn the loop **decides which gstack skill to run** and **which model to use**, so it
works independently without you picking:

- **Skill** (`lib/skill-router.mjs`): bug → `/investigate`; a red feature with no design doc
  → `/spec`; ticket In Review → `/review`; otherwise implement directly.
- **Model** (`lib/model-router.mjs`), cheapest-that-fits for token efficiency:
  `haiku` (trivial edits) · `sonnet` (standard green work) · `opus` (complex/red code,
  investigation, review) · `fable` (hardest reasoning: architecture, planning, P0 features).
  When the **daily token budget** drops below 15%, it steps down one tier to keep working
  cheaply. Override per run with `--model <tier|id>` or `DEVKIT_LOOP_MODEL`.

The chosen skill + model are printed each turn and recorded in the run log.

---

## 6. Notifications

The loop alerts you by **severity**, so routine chatter goes to one channel and anything
needing you goes to both:

| Severity | Channels | When |
|----------|----------|------|
| **common** | WhatsApp only | routine FYI: turn complete, budget stop |
| **urgent** | WhatsApp **+** email | needs your review/action: approval gate, credit/auth blocker, guard rejection, commit failure, a starved red ticket |

Two channels: WhatsApp is primary; email is the independent fallback (and the second
belt-and-suspenders channel for urgent alerts).

### Email (independent channel, required for live)
`DEVKIT_NOTIFY_EMAIL_CMD` points to `~/.agentic-dev-kit/plugins/devkit/runner/notify-email.sh`, which (1) always appends every alert to `docs/project/redesign/loop-runs/notifications.log` (gitignored, a guaranteed record) and (2) sends a **real email via Gmail SMTP** using `msmtp`.

```bash
export DEVKIT_NOTIFY_EMAIL_CMD="~/.agentic-dev-kit/plugins/devkit/runner/notify-email.sh"
```

**Why msmtp + Gmail:** completely free (uses your own Gmail, no third-party service, no domain), reliable delivery, and the secret never touches disk — it lives in the macOS Keychain.

**One-time setup (2 steps, ~3 minutes):**

1. Create a Gmail **App Password** at <https://myaccount.google.com/apppasswords> (requires 2-Step Verification on). Copy the 16-character password.
2. Store it in the Keychain (replace `xxxx...`):

   ```bash
   security add-generic-password -s lumen-msmtp-gmail -a numanibnmazid@gmail.com -w 'xxxxxxxxxxxxxxxx'
   ```

That's it — `msmtp` (config at `~/.msmtprc`) reads the password from the Keychain on demand. Test it:

```bash
echo "test body" | ~/.agentic-dev-kit/plugins/devkit/runner/notify-email.sh numanibnmazid@gmail.com "[Lumen AI Loop] test"
# check your inbox; msmtp errors (if any) land in loop-runs/msmtp-errors.log
```

If msmtp isn't set up or a send fails, the loop still records every alert in `notifications.log` — a send failure never breaks the loop. To switch providers (Resend/Postmark), change only the send block in `notify-email.sh`. Optional: `DEVKIT_NOTIFY_EMAIL_TO` overrides the recipient.

### WhatsApp (via OpenClaw)
WhatsApp routes through your OpenClaw gateway. **It must be linked first** (one-time):

```bash
openclaw channels login --channel whatsapp     # scan the QR with your phone
openclaw channels status                       # should show whatsapp: linked
```

Until linked, WhatsApp sends fail with `No active WhatsApp Web listener` — which is exactly why the email fallback is required before going live (finding A2: the loop must be able to reach you even if the OpenClaw gateway is down).

Preview what a notification looks like without sending:

```bash
ai-loop --notify-test
```

---

## 7. Going live (checklist)

1. **Email fallback set:** `export DEVKIT_NOTIFY_EMAIL_CMD="~/.agentic-dev-kit/plugins/devkit/runner/notify-email.sh"` (or pass `--allow-notify-spof` to consciously skip — not recommended).
2. **Clean worktree:** commit or stash first. The loop refuses to run dirty so it never commits your uncommitted edits.
3. **Pick a target:** default picks the top actionable ticket; add `--ticket LUM-####` to target one.
4. Run: `ai-loop --live` (add `--mode hybrid` for your first cycles).

---

## 7b. Continuous unattended operation (scheduler)

So work continues **without any editor or app open**, a macOS LaunchAgent runs the loop on
a schedule:

```bash
~/.agentic-dev-kit/plugins/devkit/runner/scheduler/install.sh            # install + load (runs every 30 min)
~/.agentic-dev-kit/plugins/devkit/runner/scheduler/install.sh uninstall  # stop + remove
```

After a kit update that changes the scheduler itself, keep an installed one current
with `/devkit:sync` (it reconciles automatically) or
`~/.agentic-dev-kit/plugins/devkit/runner/scheduler/install.sh --project "$PWD" reconcile`
— it removes the old job and reinstalls to the current spec, so nothing double-fires.
(The *behavior* the scheduler runs already updates on the next fire via the shared clone.)

It runs `loop-continuous.mjs --live` and is **green-only by design** (no
`--allow-red-unattended`): it autonomously completes verifiable green tickets and only
**gates** red product tickets for a human — with gate-notification dedup, so you get "approval
needed for LUM-####" **once per ticket per 12h**, never every interval. The clean-worktree
preflight means it never conflicts with your active local edits (it no-ops on a dirty tree).
Logs: `docs/project/redesign/loop-runs/launchd.{out,err}.log`.

Red product work (UI, vendor, billing) is deliberately NOT run unattended: those tickets are
complex and lack machine-checkable verification, so a human (or an interactive Claude session)
drives them while the board + notifications track progress.

**Running Lumen's loop alongside other devkit projects on the same machine is safe.** Each
project has its own scheduler (label `com.devkit.loop.<slug>-<pathhash>`, so no collision with
another repo — even a same-named one or a worktree), its own `.devkit/` state, and its own daily
budget. The shared kit clone is refreshed under a mutex, so concurrent schedulers never race git.
One caveat: the 1.5M daily cap is **per project**, so N projects can use up to N× that against the
same API account — see the
[Multiple Projects guide](https://github.com/numanibnmazid/agentic-dev-kit/blob/main/docs/guides/multiple-projects.md).

## 7c. In-session continuation (heartbeat cron — fixes the "loop looks stopped" gap)

When an interactive Claude session drives the red/product work, single-shot wakeups
(ScheduleWakeup) are fragile: each turn must re-schedule the next, and a user message can
supersede a pending wakeup — the chain dies silently and the loop "stops". Fix (2026-07-05):
the session also registers a **recurring cron heartbeat** (`CronCreate`, every 25 min) carrying
the queue-driven continuation prompt. Properties:

- **No re-schedule dependency** — fires on schedule even if a turn forgot to re-arm.
- **Idempotent** — the prompt starts with a skip guard (last commit <10 min old → skip), so an
  overlapping ScheduleWakeup tick doesn't double-work.
- **Self-renewing** — the prompt instructs re-creating the heartbeat before its 7-day expiry.
- **Session-scoped** — it dies with the Claude session; the LaunchAgent (7b) remains the
  cross-session fallback (green-only, credit-gated by design).
- **Decision protocol** — the prompt embeds "decide via gstack review skills, never pause for
  scope/design; interrupt the owner only for cost/credit/billing/account-critical blockers"
  (see `docs/project/redesign/agent-handoff.md` → "Autonomous decision protocol").

## 8. Token & credit limits

- **Daily token budget** (persistent, crash-safe): the loop tallies estimated tokens per UTC day in `docs/project/redesign/loop-runs/loop-state.json` and stops when it hits the cap (default 1.5M; set `DEVKIT_LOOP_DAILY_CAP`). Retries are deduped so they don't double-count. Resets at UTC midnight.
- **Per-run context budget:** `--token-limit` (default 200000) bounds the context bundle.
- **Provider credit / rate limits:** the loop detects them from executor output and **notifies you first** (it never silently sleeps). If a reset time is clearly parseable it can schedule a retry; otherwise it stops with the exact resume command.

---

## 9. Resuming after an interruption

Because the repo is the memory, any agent (or you) can resume:

```bash
git status --short --branch
# read, in order:
#   docs/project/redesign/agent-handoff.md      (latest state + next action)
#   docs/project/status-board.md                (ticket board)
#   the active LUM-#### ticket                   (its own checkpoint log)
#   docs/project/redesign/loop-runs/             (run log + checkpoints, gitignored)
```

Every turn appends a JSONL record to `loop-runs/runs.jsonl` and a checkpoint markdown, and updates the ticket + handoff.

---

## 10. gstack workflow (plan → ship)

The loop implements tickets; gstack shapes and reviews them. Typical flow:

| Step | Command |
|------|---------|
| Shape a new idea | `/office-hours` |
| Turn intent into a ticket | `/spec` |
| Lock architecture + tests | `/plan-eng-review` |
| Full review gauntlet | `/autoplan` |
| Debug a failure | `/investigate` |
| QA a web flow | `/qa` |
| Pre-landing code review | `/review` |
| Open a PR | `/ship` |
| Save / restore context | `/context-save` · `/context-restore` |

On Claude these are unprefixed (`/office-hours`); on Codex/Fugu they are `gstack-`-prefixed (`/gstack-office-hours`).

Rule: product-UI tickets (`LUM-0034/0037/0038`) must pass a real `/autoplan` gate before the loop implements them.

---

## 10b. GitHub Project board

All repo-local tickets are mirrored to **GitHub Project #2 "Lumen Redesign"**
(<https://github.com/users/NumanIbnMazid/projects/2>). Repo tickets stay canonical; the
board is the mirror. Configured fields (single-select):

| Field | Options |
|-------|---------|
| **Lumen Status** | Todo · Ready · In Progress · Blocked · In Review · Done · Deferred |
| **Type** | Bug · Feature · Chore · Docs · Test · Research |
| **Priority** | P0 · P1 · P2 · P3 |
| **Track** | cloud-platform · desktop-quality · dashboard-landing · operations |
| **Ticket ID** | text (LUM-####) |

Keep the board in sync (idempotent — run any time a ticket's status/type changes; the loop
also moves tickets to In Review on a completed turn):

```bash
pnpm loop:github-sync:live      # push status + type + priority + track for every ticket
pnpm loop:github-sync           # dry-run preview
```

Ticket **Type** is inferred from the title (`ticketType` in `lib/skill-router.mjs`); to set
it explicitly, add a `**Type:** Bug` line to the ticket file. PR-driven column moves use
`pnpm loop:github-pr-status:live` (see `docs/project/redesign/project-board-automation.md`).

**Recommended views** (GitHub's API can't create views — add these in the UI once, each is a
few clicks via **+ New view**):

1. **Board — Status** (Board layout, group by *Lumen Status*): the main kanban — Todo → Ready
   → In Progress → Blocked → In Review → Done.
2. **Active** (Table, filter `lumen-status:"In Progress","In Review"`): what's in flight now.
3. **By Track** (Board, group by *Track*): work per surface (cloud / desktop / dashboard / ops).
4. **By Type** (Board, group by *Type*): Bugs vs Features vs Docs vs Test vs Research.
5. **Priority queue** (Table, sort by *Priority* asc, filter `-lumen-status:Done,Deferred`):
   what to pick up next, P0 first.

"Merged" is not a separate status — the loop marks a finished ticket **In Review** (never Done;
a human merges), and merged PRs show under the built-in *Linked pull requests* field. If you
want a distinct **Merged** column, add it to the *Lumen Status* field in the UI (Settings →
Lumen Status → + add option) and the sync will use it.

---

## 11. Command reference

**Skills (in a Claude session):** `/devkit:loop` (run a turn) · `/devkit:dashboard`
(visual control panel — view/edit loop, models, risk, notifications, scheduler,
skills, tickets, updates with live effect) · `/devkit:doctor` (health) ·
`/devkit:configure` (guided setup wizard) · `/devkit:sync` (pull kit updates).

```
ai-loop [flags]

  --dry-run                 plan only, no side effects (default)
  --live                    real execution (needs the going-live checklist)
  --ticket LUM-####         target a specific ticket
  --mode full|hybrid|human  autonomy level (default full; env DEVKIT_LOOP_MODE)
  --executor claude|openclaw|codex   who writes the code (default claude; env DEVKIT_LOOP_EXECUTOR)
  --model haiku|sonnet|opus|fable    force a model (default: auto by task + budget; env DEVKIT_LOOP_MODEL)
  --allow-red-unattended    let `full` run red/unknown tickets unattended (env DEVKIT_LOOP_ALLOW_RED)
  --allow-notify-spof       skip the email-fallback requirement (not recommended)
  --token-limit N           per-run context token bound (default 200000)
  --json                    machine-readable output
  --notify-test             preview a notification without sending

pnpm scripts:
  pnpm loop                 = run.mjs --dry-run
  pnpm loop:next            = run.mjs --dry-run --json
  ai-loop --notify-test     = ai-loop --notify-test
  pnpm loop:test            = run the ai-loop unit tests
  pnpm loop:github-sync[:live]        mirror tickets to GitHub Issues/Projects
  pnpm loop:github-pr-status[:live]   move project columns on PR status

Environment:
  DEVKIT_LOOP_MODE, DEVKIT_LOOP_EXECUTOR, DEVKIT_LOOP_MODEL, DEVKIT_LOOP_ALLOW_RED,
  DEVKIT_LOOP_DAILY_CAP, DEVKIT_NOTIFY_EMAIL_CMD, DEVKIT_NOTIFY_EMAIL_TO
```

---

## 12. Safety guarantees (true in every mode, including `full`)

- Fail-closed classification (unknown → red).
- The loop never edits its own code (the devkit runner) unattended.
- Refuses to start on a dirty worktree.
- Runs each ticket's `## Verification` commands; a failure blocks the commit.
- Diff-scope guard (declared globs) + secret scan before any commit or notification.
- Stages only changed in-scope files (never `git add -A`); commits `WIP:`, never auto-merges.
- Moves tickets to `In Review`, never `Done`.
- Notifies you first on credit/rate/auth limits — never a silent sleep.

---

## 13. Troubleshooting

| Symptom | Cause / fix |
|---------|-------------|
| `LIVE preflight failed: notify SPOF (A2)` | Set `DEVKIT_NOTIFY_EMAIL_CMD`, or pass `--allow-notify-spof`. |
| `LIVE preflight failed: worktree is dirty` | Commit or stash your changes first. |
| WhatsApp not received | Not linked. Run `openclaw channels login --channel whatsapp`. |
| Email not received | `notify-email.sh` logs locally by default; wire a real provider in its send line. |
| Every ticket gates in `full` | They're classified red (product work). Use `--allow-red-unattended`, or run them yourself. |
| `Daily token budget reached` | Cap hit for the UTC day; raise `DEVKIT_LOOP_DAILY_CAP` or wait for reset. |
| Loop picks nothing | No `Ready`/`In Progress` ticket on the board. |

---

_Owner: `numanibnmazid@gmail.com` · Loop ticket: `LUM-0040` · Full model in `docs/project/redesign/ai-loop-engineering.md`._
