# OpenClaw setup for the Lumen AI loop

**Created:** 2026-07-05  
**Related:** `LUM-0040`, `docs/project/redesign/ai-loop-engineering.md`

OpenClaw is the user's orchestrator. This doc records the verified local state and
the exact, minimal steps to use it as an optional loop executor and notifier —
without putting any secret in the repo.

## Verified state (2026-07-05)

- Binary: `/opt/homebrew/bin/openclaw` (v2026.6.11).
- Gateway: local, running, `ws://127.0.0.1:18789` (LaunchAgent loaded).
- Model: `anthropic/claude-opus-4-7` configured.
- Channels: `whatsapp` enabled, DM allow-list includes `8801685238317`.
- `coding-agent` skill: disabled.
- Agent workspace: global `~/.openclaw/workspace` (not repo-scoped).

Config lives at `~/.openclaw/openclaw.json` (contains the gateway token — never
copy it into this repo).

## Use 1 — Notifications (ready now, no new setup)

The loop can already send WhatsApp to the owner via OpenClaw:

```bash
# dry-run preview (safe):
pnpm loop:notify-test

# real send (only when you want a live blocker alert):
openclaw message send --channel whatsapp --target +8801685238317 --message "test"
```

If that real send works, WhatsApp blocker alerts are fully wired.

## Use 2 — Repo-scoped coding executor (optional, do later)

To let OpenClaw run coding turns against this branch, a human should:

1. Enable a coding runtime/skill:
   ```bash
   openclaw configure           # enable coding-agent / ACP runtime
   openclaw models status       # confirm provider auth is healthy
   ```
2. Point a spawned session at this repo (working dir = repo root) on branch
   `redesign/lumen-ai-meeting-platform`.
3. Give it the loop contract: read `docs/project/redesign/agent-handoff.md`, work
   ONE ticket, update ticket/board/handoff, never auto-merge.
4. Set `OPENCLAW_SESSION=1` so gstack skills run in non-interactive mode.
5. Test with a throwaway ticket in `--dry-run` semantics before unattended use.

Until steps 1-5 are done and verified, keep `run.mjs` in `--dry-run`.

## Safety

- Do not commit `~/.openclaw/openclaw.json` or the gateway token.
- Notifications use the user's own gateway; no third-party keys are added here.
- The gateway is a long-running background service. Do not restart/kill it from
  inside an agent turn without telling the user — it may host the current session.
