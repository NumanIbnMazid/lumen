# OpenClaw setup for the Lumen AI loop

**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `LUM-0040`, `docs/project/redesign/ai-loop-engineering.md`

OpenClaw is the user's orchestrator. This doc records the verified local state and
the exact steps to use it as an optional loop executor and notifier — without
putting any secret in the repo.

## Verified state (2026-07-05)

- Binary: `/opt/homebrew/bin/openclaw` (v2026.6.11).
- Gateway: local, running, `ws://127.0.0.1:18789` (LaunchAgent loaded).
- **Primary model:** `fugu-api-sakana-ai/fugu` (Sakana Fugu custom provider at
  `https://api.sakana.ai/v1`). Also configured: `fugu-ultra-api-sakana-ai/fugu-ultra`.
- Channels: `whatsapp` plugin enabled + DM allow-list includes `8801685238317`, **but
  the WhatsApp Web session is NOT linked** (verified 2026-07-05: a live send returns
  `OutboundDeliveryError: No active WhatsApp Web listener`). Until you run
  `openclaw channels login --channel whatsapp` and link a phone, WhatsApp alerts do NOT
  send. The loop's independent email fallback (`LUMEN_NOTIFY_EMAIL_CMD`, e.g.
  `scripts/ai-loop/notify-email.sh`) is currently the ONLY working notification channel —
  this is exactly why finding A2 requires it before unattended `--live`.
- **`coding-agent` skill:** enabled.
- **ACP backend:** `acpx` enabled; default harness **`openclaw`** (native OpenClaw
  runtime using the configured Fugu model — **not** Cursor/Codex CLI).
- **Repo agent:** `lumen` → workspace `~/Workspace/Personal/Projects/lumen`, model
  `fugu-api-sakana-ai/fugu`.
- **Global agent:** `main` → workspace `~/.openclaw/workspace` (unchanged).

Config lives at `~/.openclaw/openclaw.json` (contains the gateway token — never
copy it into this repo).

## Use 1 — Notifications (ready now)

The loop can send WhatsApp to the owner via OpenClaw:

```bash
# dry-run preview (safe):
pnpm loop:notify-test

# real send (only when you want a live blocker alert):
openclaw message send --channel whatsapp --target +8801685238317 --message "test"
```

## Use 2 — Repo-scoped coding executor (configured)

Run coding turns against this repo with the **lumen** agent and **Fugu**:

```bash
cd ~/Workspace/Personal/Projects/lumen

# One-shot turn (verified 2026-07-05):
openclaw agent --agent lumen \
  --message "Read docs/project/redesign/agent-handoff.md and summarize the next ticket." \
  --json

# Explicit model override (usually unnecessary — lumen defaults to fugu):
openclaw agent --agent lumen --model fugu-api-sakana-ai/fugu --message "..."
```

From WhatsApp/chat (gateway session), spawn ACP with the native OpenClaw harness
(still uses Fugu via gateway routing):

```text
/acp spawn openclaw --mode session -- "Work on the next LUM ticket per agent-handoff.md"
```

Loop contract for any executor:

1. Read `docs/project/redesign/agent-handoff.md`.
2. Work **ONE** ticket on branch `redesign/lumen-ai-meeting-platform`.
3. Update ticket, status board, and handoff.
4. Never auto-merge.
5. Set `OPENCLAW_SESSION=1` for non-interactive gstack skills.

Until a human enables `--live` on `scripts/ai-loop/run.mjs`, keep the loop in
`--dry-run`.

## Configuration applied (owner machine, not in git)

These were set via `openclaw config set` / `openclaw agents add` on 2026-07-05:

```bash
openclaw agents add lumen --non-interactive \
  --workspace "$HOME/Workspace/Personal/Projects/lumen" \
  --model fugu-api-sakana-ai/fugu

openclaw config set skills.entries.coding-agent.enabled true
openclaw config set plugins.entries.acpx.enabled true
openclaw config set acp.enabled true
openclaw config set acp.backend acpx
openclaw config set acp.defaultAgent openclaw
openclaw config set acp.allowedAgents '["openclaw","claude","codex","opencode"]' --strict-json
openclaw config set plugins.entries.acpx.config.permissionMode approve-all
openclaw config set plugins.entries.acpx.config.nonInteractivePermissions deny
openclaw config set plugins.entries.acpx.config.probeAgent openclaw
openclaw config set plugins.allow '["acpx","whatsapp"]' --strict-json

openclaw gateway restart
openclaw models status
```

Do **not** set `acp.defaultAgent` to `cursor` when using Sakana Fugu — Cursor is
a separate ACP harness CLI. Fugu runs through OpenClaw's native agent runtime.

## Safety

- Do not commit `~/.openclaw/openclaw.json` or the gateway token.
- Notifications use the user's own gateway; no third-party keys are added here.
- The gateway is a long-running background service. Do not restart/kill it from
  inside an agent turn without telling the user — it may host the current session.
