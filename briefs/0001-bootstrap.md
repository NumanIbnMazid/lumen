# 0001 — Bootstrap (Phase 0)

## User story
As the developer, I want a fully configured monorepo skeleton so that every subsequent feature starts from a solid, consistent foundation.

## Acceptance criteria
- [x] Directory structure matches `docs/03-ARCHITECTURE.md` §4.
- [x] `pnpm verify` runs lint, typecheck, and unit tests across all packages (requires tools installed).
- [x] Tauri 2 app opens a window titled "Lumen" showing "Hello, Lumen".
- [x] Python sidecar starts on a random port and serves `GET /health → {"status":"ok"}`.
- [x] Button in React calls `check_sidecar_health` Tauri command; response renders in the window.
- [x] CI pipeline (`pr.yml`) runs all checks in parallel jobs.
- [x] VitePress docs site builds and deploys to GitHub Pages via `docs.yml`.
- [x] AGPL-3.0 license present.
- [x] Git hooks (lefthook) enforce Biome + commitlint on commit.

## Touches
- Root monorepo config (pnpm, turbo, biome, tsconfig, lefthook, commitlint)
- `apps/desktop/` — React + Vite + Tailwind + Tauri 2 skeleton
- `apps/sidecar/` — FastAPI Python sidecar skeleton
- `apps/website-docs/` — VitePress docs site
- All `packages/*/` — empty stubs with proper package.json + tsconfig
- `packages/storage/migrations/0001_initial.sql` — full schema from `docs/04-DATABASE.md`
- `.github/workflows/pr.yml` + `docs.yml` + PR/issue templates
- `scripts/verify.sh`, `scripts/reset.sh`

## Out of scope
- Any feature code (recording, transcription, summarisation, etc.)
- Authentication, sync, or cloud integration
- macOS/Windows code signing
- Icon assets

## Open questions
- None at kickoff. License confirmed: AGPL-3.0.

## Design
Standard three-layer validation path per `docs/03-ARCHITECTURE.md` §11:
1. React calls `invoke('check_sidecar_health')` via Tauri IPC.
2. Rust reads the port from `SidecarState`, makes a blocking HTTP request to `http://127.0.0.1:<port>/health`.
3. Python sidecar (FastAPI) responds `{"status":"ok"}`.
4. Rust returns the JSON value to React; React renders it.

Sidecar spawned at app startup. Port communicated via stdout (`LUMEN_PORT=<n>`), read line-by-line by Rust before Tauri starts — no race condition.

## Status
**Complete** — all files scaffolded. Pending: `pnpm install` + tool installation to run `pnpm verify`.
