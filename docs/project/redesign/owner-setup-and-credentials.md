# Owner setup & credentials index

**Created:** 2026-07-05  
**Purpose:** One place listing every external account/credential the redesign
needs, whether it is configured, and the exact command/step for the owner. The
agent does as much as possible itself; anything requiring a human login or a paid
account is listed here. No secret is ever committed to the repo.

## Status snapshot (2026-07-05)

| System | Purpose | Configured? | Owner action |
|---|---|---|---|
| OpenClaw (WhatsApp alerts) | Loop → owner notifications | ✅ running, WhatsApp on, number allow-listed | none for alerts |
| OpenClaw (coding executor) | Run loop turns in repo | ⚠️ skill disabled, global workspace | `openclaw configure` (see `openclaw-setup.md`) |
| GitHub `gh` CLI | Board/PR automation (`LUM-0044`) | ⛔ token invalid | `gh auth login -h github.com` |
| Supabase (Auth + Postgres) | Cloud control plane | see `09-CLOUD_MONETIZATION_SETUP.md` | create project, set `LUMEN_*` env |
| Paddle (payments MoR) | Global subscriptions | planned (`LUM-0039`) | verify BD onboarding + payout (Payoneer/wire) |
| Turso (meeting-data sync) | Local-first sync backend | see `03-CLOUD_SYNC_SUPABASE_AND_TURSO.md` | create db, set `LUMEN_CLOUD_SYNC_*` |
| Email alerts | Loop → owner email | ⚠️ optional | set `LUMEN_NOTIFY_EMAIL_CMD` + `LUMEN_NOTIFY_EMAIL_TO` |
| Cloudflare | hosting/CDN/email (future) | not started | decide during `LUM-0038`/infra ticket |
| Google Analytics / SEO | marketing analytics | not started | `LUM-0038` (consent-gated) |
| Calendar/Meet/Zoom/Teams | integrations | planned (`LUM-0035`) | OAuth apps per provider |

## Exact owner commands (safe to run)

```bash
# 1) Unblock GitHub board + PR automation (LUM-0044)
gh auth login -h github.com

# 2) (optional) verify WhatsApp alert path end-to-end
pnpm loop:notify-test                                  # dry-run preview
openclaw message send --channel whatsapp --target +8801685238317 --message "Lumen loop test"

# 3) (optional) enable email alerts — point to your own send command
export LUMEN_NOTIFY_EMAIL_TO="numanibnmazid@gmail.com"
export LUMEN_NOTIFY_EMAIL_CMD="/path/to/your/send-mail.sh"   # receives: <to> <subject>, body on stdin

# 4) (optional) enable OpenClaw as a repo coding executor
openclaw configure          # enable coding-agent / ACP runtime
openclaw models status      # confirm provider auth
```

## Where the detailed guides live

- Cloud control plane (Supabase, admin, MFA, Paddle, release env): `docs/guides/09-CLOUD_MONETIZATION_SETUP.md`
- Cloud sync (Supabase + Turso URLs/tokens/JWKS): `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`
- Observability: `docs/guides/10-OBSERVABILITY_GRAFANA.md`
- Env reference: `.env.example`
- AI loop + notifications: `docs/project/redesign/ai-loop-engineering.md`
- OpenClaw specifics: `docs/project/redesign/openclaw-setup.md`
- Payments decision + fallbacks: `docs/project/redesign/research-findings-2026-07-05.md`

## Rules

- Never commit secrets. Use environment variables or the owner's own tool config.
- The agent will attempt configuration itself where no human login/payment is
  required, and will record any blocker here + in `agent-handoff.md`.
- Privacy/security review of all these integrations is tracked in `LUM-0041`.
