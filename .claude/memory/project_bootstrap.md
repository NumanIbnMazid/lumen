---
name: Lumen Phase 0 bootstrap
description: Current state of the Lumen project — what was scaffolded in Phase 0 and what's pending
type: project
---

Phase 0 scaffolding is complete. All files written and committed to the initial git commit.

**Why:** This is the foundation for all subsequent feature work. No feature code starts until Phase 0 is merged.

**How to apply:** When resuming work, check git log to confirm Phase 0 is merged before starting Phase 1 (recording engine).

## What was done
- Full monorepo directory structure (apps/desktop, apps/sidecar, apps/website-docs, packages/*)
- Root tooling: pnpm workspaces, Turborepo, Biome, TypeScript strict, Vitest workspace, lefthook, commitlint, Changesets, rustfmt
- apps/desktop: Tauri 2 + React 18 + Vite + Tailwind CSS v4 skeleton
- apps/sidecar: FastAPI Python sidecar with /health endpoint + pytest tests
- apps/website-docs: VitePress docs site stub
- packages/core, ai-providers, ui, storage, exporters, i18n, config: empty TS stubs with proper package.json + tsconfig
- packages/storage/migrations/0001_initial.sql: full schema from docs/04-DATABASE.md
- .github/workflows/pr.yml: parallel CI (TS lint/typecheck/test, Rust lint/test, Python lint/test)
- .github/workflows/docs.yml: VitePress deploy to GitHub Pages
- PR template, bug.yml, feature.yml issue templates
- scripts/verify.sh, scripts/reset.sh
- briefs/0001-bootstrap.md: MAAGS brief for this phase
- LICENSE: AGPL-3.0

## Three-layer stack validation (1.3)
React → invoke('check_sidecar_health') → Rust reads port from SidecarState → HTTP GET http://127.0.0.1:<port>/health → FastAPI → {"status":"ok"} → displayed in React.

## What's pending (tool installation required)
- pnpm, Rust 1.78+, Python 3.11, uv — user needs to install these
- `pnpm install && pnpm sidecar:install` to install deps
- `pnpm verify` to run all checks
- Push to GitHub + open PR `chore: bootstrap repository (Phase 0)`
- Phase 1 (recording engine) starts ONLY after Phase 0 PR is merged
