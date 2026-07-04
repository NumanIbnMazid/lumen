# Requirements traceability — redesign prompts → tickets/docs

**Created:** 2026-07-05  
**Purpose:** Independently re-derived checklist of every requirement in the three
redesign prompts, mapped to where it is owned. Prevents silent scope loss across
agent/model handoffs. Update this when a requirement's owner changes.

Legend: ✅ owned + underway · 📝 planned (ticket exists) · ⛔ blocked (owner action).

## Prompt 1 — initial redesign brief

| # | Requirement | Owner | State |
|---|---|---|---|
| 1 | Redesign app "from scratch" using gstack plan→ship | `LUM-0030`, `gstack-workflow.md` | ✅ |
| 2 | Resumable across agent/model/provider switches | `LUM-0040`, `agent-handoff.md`, `scripts/ai-loop` | ✅ |
| 3 | Survive token-limit mid-execution (checkpoints) | `LUM-0040` (checkpoint + run log) | ✅ |
| 4 | Absorb best features of the 7 competitors | `LUM-0031`, `competitive-feature-matrix.md` | ✅ |
| 5 | Redesign complete UI/UX + all themes | `LUM-0034` (Midnight/Eclipse/Daybreak) | 📝 |
| 6 | Re-evaluate vendors (Speechmatics/AssemblyAI/…) | `LUM-0032`, `research-findings-2026-07-05.md` | ✅ |
| 7 | Bengali + multilingual/code-switching support | `LUM-0032` (benchmark gates) | ✅ |
| 8 | Low-latency live transcription, best accuracy | `LUM-0032`, `LUM-0018` | ✅/📝 |
| 9 | Speaker id, reassign, learn-from-reassign, voice match | `LUM-0017`, `LUM-0025`, `LUM-0034` (Speaker Studio) | ✅/📝 |
| 10 | Cloud-synced data + subscriptions | `LUM-0033`, existing cloud platform tickets | 📝 |
| 11 | Vendor pricing/usage analysis in vendor choice | `LUM-0032`, `LUM-0039`, `billing-core` | ✅ |
| 12 | Analyze competitor dashboards/admin + landing | `LUM-0031`, `LUM-0037`, `LUM-0038` | ✅/📝 |
| 13 | Desktop (Mac/Linux/Windows) redesign | `LUM-0034` | 📝 |
| 14 | Mobile/Tab/iOS/Android | `LUM-0036` (staged strategy) | 📝 |
| 15 | Admin dashboard redesign | `LUM-0037` | 📝 |
| 16 | Landing page redesign | `LUM-0038` | 📝 |
| 17 | Global payments from Bangladesh | `LUM-0039` (Paddle MoR) | ✅ |
| 18 | SEO + marketing | `LUM-0038` (SEO page map) | 📝 |
| 19 | Meeting app integrations (Meet/Zoom/Teams) | `LUM-0035` | 📝 |
| 20 | Mute-state reflection from meeting apps | `LUM-0035` (scoped per-platform) | 📝 |
| 21 | Calendar integration + meeting-start notifications | `LUM-0035` | 📝 |
| 22 | Free PM board + automated tickets/PRs | `LUM-0044`, `project-board-automation.md` | ⛔ (gh auth) |
| 23 | Self-configure tools + document (payments/db/cloudflare/analytics) | `owner-setup-and-credentials.md`, `09-CLOUD_MONETIZATION_SETUP.md`, `LUM-0041` | ✅ (documented) |
| 24 | Give owner clear instructions when blocked | `agent-handoff.md` notification policy, `notify.mjs` | ✅ |
| 25 | New repo vs branch decision | `2026-...redesign.md` (branch chosen) | ✅ |
| 26 | Loop Engineering research + AI Loop (blend gstack) | `ai-loop-engineering.md`, `LUM-0040` | ✅ |
| 27 | Auto-continue after credit reset | `budget.mjs` (reset parse + retry), gated `--live` | ✅ (logic) / ⛔ (unattended enable) |
| 28 | WhatsApp/email owner alerts w/ identifying subject | `notify.mjs` (OpenClaw WhatsApp + email cmd) | ✅ (WhatsApp ready) |
| 29 | Configure OpenClaw (installed, unconfigured) | `openclaw-setup.md`, `LUM-0040` | ✅ (notify) / 📝 (executor) |
| 30 | Support Codex-fugu now, Claude/Cursor later | `agent-handoff.md`, executor-agnostic loop | ✅ |

## Prompt 2 — vendor configurability

| # | Requirement | Owner | State |
|---|---|---|---|
| 31 | Change/configure vendors any time from dashboard | `LUM-0043`, `vendor-routing-architecture.md` | ✅ (contracts+billing) / 📝 (dashboard UI in `LUM-0037`) |
| 32 | Do not hamper any user flow when switching | Capability routing + signed config + offline grace | ✅ (design) |
| 33 | Multiple vendors for multiple purposes | `Capability` + `VendorRoutingPolicy` (per-capability) | ✅ |
| 34 | Modular, configurable, well-architected code | `packages/ai-providers` registry + open `VendorId` | ✅ |
| 35 | All side effects reflected (pricing pull, plan/margin) | `previewVendorChangeSideEffects` (`billing-core`) | ✅ |

## Prompt 3 — automation first

| # | Requirement | Owner | State |
|---|---|---|---|
| 36 | Do automation (AI loop) before feature work | This session (`LUM-0040`) | ✅ |
| 37 | Strictly follow gstack rules | `gstack-workflow.md`, tickets-first process | ✅ |
| 38 | Set up OpenClaw | `openclaw-setup.md` | ✅ (notify) / 📝 (executor) |
| 39 | Project management board | `LUM-0044` | ⛔ (gh auth) |
| 40 | Manage tokens/usage; auto-resume when available | `budget.mjs`, `run.mjs` | ✅ (logic) |
| 41 | Save checkpoint when usage about to die | `context.mjs` checkpoint + `shouldCheckpoint` | ✅ |
| 42 | Then run the loop so it continues | `pnpm loop` (dry-run now; `--live` gated) | ✅ (dry-run) / ⛔ (unattended) |

## Open gaps / blockers (owner action)

- ⛔ `LUM-0044` GitHub board + PR automation — run `gh auth login -h github.com`.
- ⛔ Unattended `--live` loop — requires the enablement checklist in
  `ai-loop-engineering.md` (executor choice, per-ticket allow, verified alerts, caps).
- 📝 Large product surfaces (`LUM-0034/0037/0038/0035/0033/0036`) are specced but
  should pass the `/autoplan` gate before broad implementation.

## Notes

- "📝 planned" is not a miss — the redesign is deliberately staged so each surface
  is implemented one resumable ticket at a time (Prompt 1 requirements 2 & 3).
- This matrix is the fast way for the next agent to confirm nothing was dropped.
