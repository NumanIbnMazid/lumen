# 08 — Development

> All conventions, workflows, and toolchain setup. New contributors (including future-you-on-mobile) read this first.

---

## 1. Local environment

### Prerequisites

| Tool | Version | Why |
|---|---|---|
| Node.js | ≥ 20 LTS | Frontend build |
| pnpm | ≥ 9 | Monorepo package manager |
| Rust | ≥ 1.89 stable | Tauri backend |
| Tauri CLI | 2.x | Installed by the workspace with pnpm |
| ffmpeg | system install | Video encoding |
| **Mac:** Xcode CLT | latest | Code signing, ScreenCaptureKit |
| **Win:** Visual Studio Build Tools | 2022 | Rust MSVC linker |
| **Win:** WebView2 Runtime | latest | Tauri rendering |

### 1.1 Windows: Smart App Control, local builds, and signed releases

**End users** install **release installers** from GitHub (`.msi` / `*-setup.exe`). They should **not** compile Rust locally. Microsoft expects third-party desktop apps to ship as **Authenticode-signed** binaries so **Smart App Control** and **SmartScreen** can trust them without turning off Defender.

**Developers on Windows** may see Rust fail inside crates.io dependencies (`can't find crate for derive_more_impl`, etc.). Common causes:

1. **Smart App Control** blocking **unsigned proc-macro DLLs** under `target/deps/`.
2. **OneDrive / cloud sync** on the repo (or `target/`) corrupting or locking those DLLs — often shows up *suddenly* after enabling sync on `Projects`.
3. **Stale artifacts** after a blocked compile (SAC quarantined `derive_more_impl-*.dll` but Cargo did not rebuild it).

This is not a bug in `derive_more` source. Fix without disabling Defender:

```powershell
# From repo root (PowerShell)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/repair-rust-build.ps1
scripts\build.cmd
```

`pnpm build` and `scripts\build.cmd` set `CARGO_TARGET_DIR=%LOCALAPPDATA%\lumen\cargo-target` (outside the git tree) and `CARGO_BUILD_JOBS=1` (avoids Windows proc-macro races; see [cargo#15137](https://github.com/rust-lang/cargo/issues/15137)).

| Goal | Command / path |
|------|----------------|
| Full monorepo build (docs + desktop installer via `tauri build`) | `pnpm build` from repo root |
| Production installers for all platforms | Push tag `v*` → [`.github/workflows/release.yml`](../.github/workflows/release.yml) |
| Windows installers users can trust | Configure CI secrets `WINDOWS_CODESIGN_PFX_BASE64` + `WINDOWS_CODESIGN_PASSWORD`; CI runs [`scripts/sign-windows-installers.ps1`](../scripts/sign-windows-installers.ps1) |
| Desktop frontend only (no `cargo`) | `pnpm --filter @lumen/desktop build:frontend` |
| Desktop dev (`tauri dev`) on SAC-on Windows | Prefer **macOS/Linux**, or download a **signed** release build; local `pnpm build` / `cargo` may be blocked until SAC allows your toolchain |

`scripts/start.cmd` prints a warning when SAC enforcement is detected (registry `VerifiedAndReputablePolicyState = 2`).

Do **not** ask users to disable Defender or add folder exclusions for `.cargo` / `target` — ship **signed installers** instead.

### One-shot setup

```bash
# Clone
git clone git@github.com:<you>/lumen.git
cd lumen

# Install everything
pnpm install --frozen-lockfile # JS deps across all workspaces
pnpm run doctor               # read-only prerequisite checks
pnpm start                    # personal desktop only

# Verify
pnpm verify                   # runs all linters, typecheck, unit tests
```

### Daily commands

```bash
pnpm dev                      # personal desktop with hot reload (same as pnpm start)
pnpm test                     # all tests across all packages
pnpm test:watch               # watch mode (per-package)
pnpm typecheck                # tsc --noEmit across all packages
pnpm lint                     # workspace TypeScript/JavaScript checks
pnpm format                   # auto-fix
pnpm dev:docs                 # optional documentation site
```

There is no Python sidecar or Docker requirement for personal use. No Lumen account or `.env` file is needed. Configure providers in Settings, and open Settings → Help for bundled guidance. The doctor does not install anything, open the library, test credentials or certify recording permissions.

Optional services have explicit commands: `pnpm dev:api`, `pnpm dev:dashboard`, `pnpm dev:landing`, `pnpm dev:docs`. `pnpm dev:all` retains the all-workspace startup and needs each service’s configuration. Use `pnpm dev:managed-desktop` for the separately configured managed desktop.

### Logging and error reporting

Rotating log files, Help → diagnostics, and how UI errors reach disk are documented in [`docs/12-LOGGING-AND-ERRORS.md`](./12-LOGGING-AND-ERRORS.md).

### Session Trash (soft delete)

[`docs/13-SESSION-TRASH.md`](./13-SESSION-TRASH.md) describes `deleted_at`, retention, and IPC.

### Cloud sync (Supabase + Turso)

Optional env-driven remote libSQL and Supabase password sign-in are documented end-to-end (dashboard clicks, CLI, JWKS, troubleshooting) in [`docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`](./guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md).

### Database migrations (SQLite + Turso)

Local `user_version` migrations, file layout, and how to pair Turso DDL without wiping user data are covered in [`docs/guides/04-DATABASE_MIGRATIONS.md`](./guides/04-DATABASE_MIGRATIONS.md).

---

## 2. Repository structure recap

```
lumen/
├── apps/
│   ├── desktop/              # Tauri app (React + Rust)
│   ├── api/                  # Optional managed service
│   ├── dashboard/            # Optional service administration
│   ├── landing/              # Website
│   └── website-docs/         # Current user documentation
├── packages/                 # Shared libs
├── docs/                     # Specs (this folder), VitePress source
├── scripts/                  # CI/build helpers
├── briefs/                   # Per-feature MAAGS briefs
├── .github/workflows/        # CI/CD
└── ...
```

---

## 3. Branching & Git

### Branch model

Trunk-based. One long-lived branch (`main`). Feature branches short-lived (≤ 3 days), squash-merged via PR.

```
main                          ← protected, always green, deployable
├── feat/transcription-stream
├── feat/floating-window
├── fix/win-loopback-glitch
└── chore/upgrade-tauri
```

### Commit messages: Conventional Commits

```
feat(transcription): add WhisperLocalTranscriber stub
fix(audio): handle empty mic input on Windows
docs(architecture): clarify sidecar lifecycle
test(diarization): add Bengali fixture
chore(deps): bump tauri to 2.0.5
```

Enforced by **commitlint** in a pre-commit hook.

### PR rules

- **Feature work merges only via PR into `main`.** Do not merge features by pushing directly to `main`. Bugfixes and chores follow the same PR path unless an emergency process is documented elsewhere.
- Every PR links a `briefs/<slug>.md`.
- PR description uses the template from `06-MAAGS.md` §5.
- 1 reviewer required (you can self-approve initially; add a peer once you have one).
- **All CI checks must pass** on the PR before merge (lint, typecheck, tests, and any other workflows configured for the repo). No bypassing failing checks.
- Squash merge only — keeps `main` linear.

---

## 4. Test-driven development

### TDD discipline

For **every** functional change:

1. **Red** — write a failing test
2. **Green** — minimal code to pass
3. **Refactor** — clean up, keep tests green

The MAAGS Atomize step turns acceptance criteria into test cases. Claude Code is instructed to start with the test.

### New features and tests (required)

- **Every new feature must ship with automated test coverage** appropriate to the change: unit tests for pure logic (Vitest / `cargo test` / pytest), and integration or component tests when the feature crosses IPC, DB, or UI boundaries. Pure documentation-only changes are exempt; everything else is not.
- If a feature is not reasonably testable automatically, document why in the PR and list what was validated manually (this should be rare).

### Test layers

```mermaid
flowchart BT
    Unit[Unit Tests<br/>fast, isolated] --> Integration[Integration Tests<br/>real DB, real sidecar]
    Integration --> E2E[E2E Tests<br/>full app via Playwright]
    E2E --> Manual[Manual smoke tests]
```

| Layer | Tool | Scope | Run when |
|---|---|---|---|
| Unit (TS) | **Vitest** | Pure functions, use cases with mocked ports | Every save (watch mode) |
| Unit (Rust) | **cargo nextest** | Pure functions, IPC handlers with mocked state | Every save |
| Unit (Python) | **pytest** | Pure functions in sidecar | Every save |
| Component (React) | **Vitest + Testing Library** | UI components | On change |
| Integration | **Vitest** + real SQLite + real sidecar | DB queries, sidecar HTTP, encrypt/decrypt cycles | Pre-commit, CI |
| E2E | **Playwright + tauri-driver** | Click record → see transcript | CI, nightly |
| Performance | custom harness | Latency, memory, startup | Nightly |

### Coverage targets

- `packages/core`: **≥ 90%** statements (this is your domain — bugs here are expensive).
- `packages/ai-providers`: **≥ 80%**.
- `apps/desktop/src` (UI): **≥ 60%** (UI tests are expensive; not all of it is worth covering).
- `apps/desktop/src-tauri`: **≥ 70%**.
- `apps/sidecar`: **≥ 80%**.

CI fails on coverage drops > 2% from baseline.

### Test fixtures

- `tests/fixtures/audio/` — short test clips: 30s English, 30s Bengali, 30s code-switched, 60s multi-speaker
- `tests/fixtures/transcripts/` — expected outputs as JSON
- `tests/fixtures/meetings/` — synthetic full-meeting payloads for export tests

---

## 5. Code conventions

### TypeScript

- **strict** mode; no implicit any.
- All exports named; only one default export per module (rare).
- Interfaces over type aliases for object shapes.
- Use **branded types** for IDs: `type MeetingId = string & { readonly __brand: 'MeetingId' }`.
- Prefer `Result<T, E>` (via `neverthrow`) over throws for known error paths.
- Async-first; never `.then()`.
- Pure functions over classes unless lifecycle / state truly justifies a class.
- File naming: `kebab-case.ts`, components `PascalCase.tsx`.

### Rust

- `#![warn(clippy::pedantic)]` at crate root.
- Errors as enums implementing `thiserror::Error`.
- No `unwrap` in non-test code; `expect("static reason")` in `main` only.
- IPC commands return `Result<T, AppError>` so the frontend gets typed errors.
- Module structure: one folder per domain (`audio/`, `video/`, `crypto/`).

### Python

- 3.11+, PEP 695 generics where possible.
- **Type-checked with mypy** in strict mode.
- **ruff** for lint+format.
- All public functions have docstrings (Google style).
- Pydantic models for FastAPI request/response.
- Async endpoints; sync only for CPU-bound (run in threadpool).

### Commenting

Per `06-MAAGS.md` §10 rule 7: comments explain **why**, not **what**.

```typescript
// BAD
// Increment counter
counter += 1;

// GOOD
// Whisper rounds to 30s windows; we throttle UI updates to avoid
// re-render storms when partials arrive every 200ms (see NFR-3).
counter += 1;
```

---

## 6. CI/CD pipeline

### GitHub Actions workflows

```
.github/workflows/
├── pr.yml                    # On every PR: lint, typecheck, test
├── nightly.yml               # Performance + e2e on Mac+Win
├── release.yml               # On tag: build, sign, publish
├── docs.yml                  # On main change: rebuild docs site
└── codeql.yml                # Weekly security scan
```

### PR pipeline (target: < 8 min)

```mermaid
flowchart LR
    Push[Push to PR] --> Lint
    Lint --> Type[Typecheck TS]
    Type --> UnitTS[Unit TS]
    Push --> Cargo[cargo check + clippy]
    Cargo --> UnitRust[Unit Rust]
    Push --> Py[ruff + mypy]
    Py --> UnitPy[Unit Python]
    UnitTS --> Integration[Integration Tests]
    UnitRust --> Integration
    UnitPy --> Integration
    Integration --> Coverage[Coverage gate]
    Coverage --> Pass([Pass])
```

Parallelism: TS, Rust, and Python jobs run concurrently. Integration runs only if all units pass.

### Nightly pipeline

- E2E on `macos-14-arm64` (M1) and `windows-2022`
- Performance benchmarks; alert if regression > 10%
- Security audits (`pnpm audit`, `cargo audit`, `pip-audit`)

### Release pipeline (triggered by `git tag v*`)

```mermaid
flowchart TB
    Tag[Tag pushed] --> Verify[Re-run all PR checks]
    Verify --> BuildMac[Build Tauri macOS<br/>arm64 + x64]
    Verify --> BuildWin[Build Tauri Windows<br/>x64 + arm64]
    BuildMac --> SignMac[Sign with Developer ID]
    SignMac --> NotMac[Notarize via notarytool]
    NotMac --> StapleMac[Staple ticket]
    BuildWin --> SignWin[Sign with EV cert]
    StapleMac --> Manifest[Generate updater manifest<br/>signed with Ed25519]
    SignWin --> Manifest
    Manifest --> Release[Create GitHub Release<br/>upload artifacts]
    Release --> Updater[Update auto-update channel]
    Release --> Changelog[Generate CHANGELOG via Changesets]
```

Secrets needed in GitHub:

- `APPLE_CERTIFICATE` (base64 .p12)
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_SPECIFIC_PASSWORD`
- `WINDOWS_CERTIFICATE` (base64 .pfx)
- `WINDOWS_CERTIFICATE_PASSWORD`
- `TAURI_PRIVATE_KEY`, `TAURI_KEY_PASSWORD` (Ed25519 for updater)

---

## 7. Performance discipline

- Add a `bench/` folder per package with benchmarks for the hot paths.
- Track in CI; fail on regression > 10% (configurable per metric).
- Tracked metrics:
  - Cold app start
  - Recording start latency
  - Streaming transcription end-to-end latency
  - Search response time over 10K segments
  - Memory after 1-hour recording

---

## 8. Security & compliance checklist

A PR that touches any of {keychain, encryption, network, IPC, sidecar} must additionally:

- [ ] Add or update a security note in PR description
- [ ] Run `cargo audit` and `pnpm audit` and resolve criticals
- [ ] No secrets in test fixtures or commit history (`gitleaks` runs in CI)
- [ ] All new HTTP calls use the configured proxy/timeout policy
- [ ] No new IPC command without an `#[specta::specta]` annotation
- [ ] Tauri allowlist updated (if needed)

---

## 9. Documentation discipline

- **In-repo docs** (`docs/01..10`): updated in the same PR that changes behavior. CI fails if a code change in `apps/` or `packages/core/` doesn't touch any doc and isn't tagged `chore` or `internal`.
- **Public docs** (`docs/public/` rendered by VitePress): updated for any user-facing change. PR template asks "Does this change require a docs update?"
- **CHANGELOG**: auto-generated by **Changesets**. Every PR adds a `.changeset/*.md` describing the user-visible change.
- **Architecture Decision Records (ADRs)**: `docs/adr/NNNN-title.md` for any significant architectural decision. Format: Context, Decision, Consequences.

---

## 10. Observability (opt-in)

When the user opts in, anonymous telemetry is sent. Schema is **public** in `docs/public/telemetry.md`.

Captured (with explicit opt-in only):
- App version, OS, locale (no PII)
- Anonymous install ID (rotating)
- Feature usage: counts of recordings, exports, theme changes
- Crash reports (with stack, no recording content)

NEVER captured:
- Audio content
- Transcript content
- Summary content
- API keys
- File paths beyond top-level data dir name

Stack: **Sentry** for crashes, **PostHog** (self-hosted) for product events.

---

## 11. Issue triage

GitHub Issues with labels:

- `type:bug` / `type:feature` / `type:question`
- `priority:p0` / `p1` / `p2` / `p3`
- `area:audio` / `area:transcription` / `area:ui` / etc.
- `os:mac` / `os:windows`
- `good-first-issue`

P0 = data loss or crash on launch. P1 = blocks a documented feature. P2 = degraded UX. P3 = nice to have.

A bug template asks for: OS, app version, repro steps, expected vs actual, logs (`~/.lumen/logs/<date>.log`), and a redacted recording if relevant.

---

## 12. Local quick-reference

```bash
pnpm run doctor               # read-only source-build prerequisites
pnpm start                    # personal desktop
pnpm desktop:personal frontend # browser UI development, no native capture
pnpm desktop:personal build   # personal installer for this platform
pnpm format                   # format workspace source
pnpm gen:bindings             # regenerate Rust-to-TypeScript bindings
```
