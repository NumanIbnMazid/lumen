# AGENTS.md — working in the Lumen monorepo

This file orients AI agents and engineers across all apps in this single repo.
Keeping everything in one monorepo is deliberate: it lets tooling and agents see
every cross-app contract at once, so the desktop, backend, dashboard, and
landing page never drift.

## Apps and packages

- `apps/desktop` — Tauri 2 + React 18 + Rust host (the product). Local-first.
- `apps/api` — Lumen cloud control + data plane (TypeScript/Hono). Holds vendor
  keys, mints short-lived Speechmatics tokens, proxies batch/recap/chat, signs
  entitlements, ingests usage, processes Paddle webhooks.
- `apps/dashboard` — Next.js admin panel (plans, config, users, usage, finance,
  rate cards, audit). Admin-only auth + MFA.
- `apps/landing` — Next.js marketing + pricing + Paddle checkout + legal.
- `apps/website-docs` — VitePress docs site.
- `packages/shared-contracts` — **single source of truth** for cloud data
  shapes (plans, entitlements, managed config, usage, providers, signed
  envelopes). zod schemas; consumed by api/dashboard/landing and mirrored into
  the desktop Rust host. Change a shape here first, then propagate.
- `packages/billing-core` — pure pricing/COGS/margin/quota/grandfathering/drift
  logic. No HTTP/SQL/framework imports. The same enforcement functions run on
  the client (UX) and server (authoritative).
- `packages/core`, `storage`, `ai-providers`, `exporters`, `ui`, `i18n`,
  `config` — desktop domain/support packages.


## Project planning and tickets (mandatory)

- The canonical project-management area is `docs/project/`.
- Read `docs/project/README.md`, `docs/project/ROADMAP.md`, and `docs/project/status-board.md` before starting non-trivial work.
- Every feature, bug fix, audit finding, product gap, or refactor must have a ticket in `docs/project/tickets/` before implementation unless it is a trivial one-line cleanup.
- Use the ticket template at `docs/project/templates/ticket-template.md` and the status vocabulary in `docs/project/PROCESS.md`.
- Keep ticket status and `docs/project/status-board.md` updated in the same change as code. If implementation is partial, mark the ticket `In Progress` and write the remaining work explicitly.
- PRs/branches should reference ticket ids (for example `LUM-0017`) and update related briefs/audits/plans when scope changes.

## Cross-app contracts (read these first)

- `packages/shared-contracts/src/*` — the canonical schemas.
- `packages/billing-core/src/*` — enforcement and economics.
- `docs/phase2/10`, `docs/phase2/11` — economics + cloud platform design.
- `briefs/0025-cloud-monetization-platform.md` — the program brief.

## Non-negotiables

- Security: vendor API keys never reach the desktop client, `config.json`,
  Postgres plaintext, or logs. Entitlements delivered to clients are signed.
- Delivery: PR to `main`, tests, green CI, Conventional Commits, no AI/tool
  attribution in any artifact (see `.cursor/rules/git-and-authorship.mdc`).
- Desktop UI uses `--lumen-*` theme tokens across midnight/eclipse/daybreak.
- New features ship with automated tests (Vitest / cargo / etc.).

## Commands

- `pnpm test` — Vitest across packages + apps.
- `pnpm typecheck` / `pnpm lint` — turbo + Biome.
- `pnpm dev:cloud` — API + admin dashboard + landing (local); see `docs/guides/09-CLOUD_MONETIZATION_SETUP.md`.
- `pnpm --filter @lumen/api dev` — run the cloud API only.

## gstack (AI engineering workflow)

gstack is installed at `~/gstack` and registered for AI agents in `~/.codex/skills/`,
so its skills are available in agent sessions here. Use it for structured
planning, review, QA, and release work — while still honoring the ticket,
testing, and authorship rules above.

- Planning: `/office-hours`, `/plan-ceo-review`, `/plan-eng-review`,
  `/plan-design-review`, `/autoplan`, `/spec`.
- Implementation + review: `/review`, `/investigate`, `/qa`, `/qa-only`,
  `/design-review`, `/browse`.
- Release + ops: `/ship`, `/land-and-deploy`, `/health`, `/cso`, `/retro`,
  `/document-release`.
- Safety: `/careful`, `/freeze`, `/guard`, `/unfreeze`.
- Full skill list and details: `~/gstack/AGENTS.md`.

Rules for this repo:
- Any non-trivial change surfaced or produced via gstack still needs a ticket in
  `docs/project/tickets/` and a `docs/project/status-board.md` update.
- `/ship` and release skills must follow the delivery non-negotiables: PR to
  `main`, green CI, Conventional Commits, and no AI/tool attribution.
- Prefer gstack `/browse` for web browsing tasks.
