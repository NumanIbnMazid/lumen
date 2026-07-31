# Testing Guide

This document describes the full testing strategy for Lumen, including how to run tests locally, interpret results, and extend the suite.

For native desktop/dashboard operation, test-account and bonus setup, macOS
permissions, managed/BYOK vendor switching, labelled-audio replay, UI
navigation, logs, and the all-vendor evidence record, use the canonical
[Live desktop and dashboard testing runbook](11-LIVE-DESKTOP-TESTING.md).

---

## Overview

| Layer | Framework | What it tests |
|-------|-----------|---------------|
| **Unit (TS)** | Vitest + happy-dom | Hooks, utilities, components in isolation |
| **Unit (Rust)** | cargo test / nextest | Crypto, DB, audio buffer logic |
| **E2E** | Playwright | Full UI flows against the Vite dev server |
| **Security** | pnpm audit + cargo-audit | Dependency vulnerabilities |
| **Quality** | cargo clippy | Rust code quality |
| **Coverage** | Vitest v8 | Aggregated line/branch/function % |

---

## Quick Start

### 1. Install test tooling

Run once to install optional tools (cargo-audit, tauri-driver, Playwright browsers):

```bash
bash scripts/install-test-tools.sh
```

### 2. Run unit tests

```bash
# All unit tests (TS + Rust bindings)
pnpm test

# Watch mode (re-runs on save)
pnpm test:watch

# With coverage report
pnpm vitest run --coverage
```

### 3. Run E2E tests

E2E tests start the Vite frontend dev server automatically. You do **not** need to run `pnpm dev` first.

```bash
cd tests/e2e
pnpm test                # headless Chromium
pnpm test:headed         # visible browser window
pnpm test:ui             # Playwright interactive UI
pnpm test:debug          # step-through debugging
```

To run from the repo root:

```bash
pnpm test:e2e
```

### 4. Full audit

Runs all checks (unit tests, Rust tests, Clippy, pnpm audit, cargo-audit, E2E) and generates `reports/audit.html`.

```bash
pnpm audit:full            # everything
pnpm audit:no-e2e          # skip Playwright (faster)
```

---

## Test Layers in Detail

### TypeScript Unit Tests (Vitest)

**Location:** `apps/desktop/src/**/*.test.{ts,tsx}`, `packages/*/src/**/*.test.ts`

**Runner:** `vitest` with `happy-dom` environment for React components.

**Tauri API mocking:** Tests mock `@tauri-apps/api/core` and `@tauri-apps/api/event` with `vi.mock()`. See any `hooks/*.test.tsx` for examples.

**Coverage thresholds** (enforced by CI):

| Scope | Lines | Functions | Branches |
|-------|-------|-----------|---------|
| packages | 50% | 40% | 40% |
| desktop | 30% | 20% | 20% |

Coverage reports are written to `reports/coverage/` and can be opened in a browser:

```bash
open reports/coverage/index.html
```

**Add a test:**

Create a file named `<module>.test.ts` or `<module>.test.tsx` alongside the module. The workspace config auto-discovers all `*.test.*` files.

---

### Design-system regression gates (LUM-0042)

The redesign's theming is entirely CSS custom properties (`--lumen-*`). A component that references an undefined token, or a theme/accent preset that omits one, renders an **invalid value** — silently transparent background, missing focus ring, broken accent — with no compile or runtime error. These file-scanning vitest guards (run under `pnpm test`, so enforced by `pnpm verify` and CI) lock the token system against silent regressions:

| Guard | File | Catches |
|-------|------|---------|
| Theme-token completeness | `apps/desktop/src/themes.tokens.test.ts` | A `data-theme` block missing a token another theme defines |
| Accent-preset completeness | `apps/desktop/src/themes.tokens.test.ts` | A `data-accent` preset missing a token, or a base preset with no paired `daybreak` light override |
| No dangling references | `apps/desktop/src/tokenReferences.test.ts` | A hard `var(--lumen-*)` reference (no `, fallback`, not `${}`-interpolated) to a token no CSS file declares |

When a guard fails it prints the offending token + file. Fix by defining the token (in every theme/preset) or pointing the reference at the correct existing token — do **not** paper over it with a hardcoded hex fallback. New surfaces automatically fall under these guards; no per-surface wiring needed.

---

### Rust Unit Tests (cargo test / nextest)

**Location:** Inline `#[cfg(test)] mod tests { … }` blocks throughout `apps/desktop/src-tauri/src/`.

**Runner:** `cargo nextest` (CI) or `cargo test` (local fallback).

```bash
# Run all Rust tests
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml

# With nextest (better output, parallelism)
cargo nextest run --manifest-path apps/desktop/src-tauri/Cargo.toml

# A single test module
cargo test -p lumen -- db::tests
```

**Convention:** Use the module path as the test module name, e.g. `mod tests` inside `db/mod.rs`.

---

### E2E Tests (Playwright)

**Location:** `tests/e2e/specs/`

**How it works:**

1. Playwright launches Chromium and opens `http://localhost:1420`.
2. The `beforeEach` hook in each spec calls `injectTauriMock(page)`, which injects `window.__TAURI_INTERNALS__` before any app code runs — so `invoke()`, `listen()`, and `emit()` work without a Tauri runtime.
3. The `playwright.config.ts` `webServer` block auto-starts the Vite server if not already running.

**Default mock responses** are in `tests/e2e/setup/tauri-mock.ts`. Override per-test:

```typescript
import { injectTauriMock } from '../setup/tauri-mock';

test.beforeEach(async ({ page }) => {
  await injectTauriMock(page, {
    get_meetings: [{ id: 'abc', title: 'Sprint Review', ... }],
  });
});
```

**Reports:** Playwright generates an HTML report at `reports/playwright/index.html`.

```bash
# Open the last run's report
cd tests/e2e && pnpm report
```

**Screenshots / videos** on failure are in `reports/playwright/`.

#### Adding a new spec

1. Create `tests/e2e/specs/<feature>.spec.ts`.
2. Import `injectTauriMock` and call it in `beforeEach`.
3. Write tests using `page.goto()`, `page.locator()`, `expect()`.

```typescript
import { expect, test } from '@playwright/test';
import { injectTauriMock } from '../setup/tauri-mock';

test.beforeEach(async ({ page }) => {
  await injectTauriMock(page);
});

test('my feature works', async ({ page }) => {
  await page.goto('/my-route');
  await expect(page.locator('[data-testid="my-element"]')).toBeVisible();
});
```

#### Native Tauri E2E (advanced)

For tests that require real Tauri IPC (audio device access, OS keychain, native file dialogs), use `tauri-driver` + WebdriverIO against the compiled binary. Prerequisites:

```bash
cargo install tauri-driver
cargo tauri build --debug
```

See the [Tauri WebDriver docs](https://tauri.app/develop/tests/webdriver/) for setup. This is not required for UI-layer tests.

---

### Accessibility Tests

`tests/e2e/specs/accessibility.spec.ts` runs axe-core against the main routes. To enable:

```bash
cd tests/e2e && pnpm add -D @axe-core/playwright
```

Violations are classified by impact. The spec fails on **critical** violations only; warnings are logged but do not fail the build. Adjust the impact threshold in the spec to tighten or loosen enforcement.

---

### Security Audit

#### JavaScript dependencies

```bash
pnpm audit                     # human-readable
pnpm audit --json              # machine-readable
```

#### Rust dependencies (cargo-audit)

```bash
cargo audit --file apps/desktop/src-tauri/Cargo.lock
```

First-time install: `cargo install cargo-audit`.

Audit results are embedded in the HTML report generated by `pnpm audit:full`.

---

## Reports

### Running the full audit

```bash
pnpm audit:full        # generates reports/audit.html
```

The master report contains:

- **Executive summary** (overall status badge: HEALTHY / NEEDS ATTENTION / CRITICAL)
- **Test coverage** by metric and lowest-coverage files
- **Failed unit tests** (extracted from Vitest output)
- **JavaScript vulnerabilities** (from pnpm audit)
- **Rust vulnerabilities** (from cargo-audit)
- **Clippy diagnostics** (warnings and errors)
- **Enhancement opportunities** (auto-generated from findings)

### Regenerating the report from existing data

If you already have artefacts in `reports/`, regenerate without re-running tests:

```bash
pnpm audit:report
```

---

## CI / CD

### PR checks (`pr.yml`)

Runs on every pull request to `main`:

- TypeScript lint, typecheck, unit tests + coverage
- Rust fmt, clippy, nextest

### Weekly audit (`audit.yml`)

Runs every Monday at 08:00 UTC and on manual dispatch:

- Full coverage report
- Rust quality (Clippy + nextest)
- Security audit (pnpm audit + cargo-audit)
- E2E tests (Playwright)
- Assembled HTML report uploaded as a CI artefact

To trigger manually: GitHub → Actions → "Audit" → "Run workflow".

---

## Coverage Philosophy

The current thresholds (30–50%) represent a floor, not a target. The goal is to cover:

1. **All error paths** in core business logic (audio pipeline, DB operations, sync).
2. **All IPC command handlers** (`ipc/` modules).
3. **All pure utilities** in `lib/` (100% achievable, cheapest ROI).

Component rendering tests are lower priority because:
- They duplicate what E2E tests cover.
- happy-dom doesn't reflect real browser behaviour.

When adding a new feature, write tests for the logic layer first, not the render layer.

---

## Troubleshooting

### `pnpm test` fails with "cannot find module vitest"

```bash
pnpm install  # reinstall from lockfile
```

### Playwright "No tests found"

The E2E `node_modules` may not be installed:

```bash
cd tests/e2e && pnpm install && pnpm exec playwright install chromium
```

### Playwright can't connect to http://localhost:1420

The Vite dev server failed to start. Check for a port conflict:

```bash
lsof -i :1420
```

Or set `reuseExistingServer: false` in `playwright.config.ts` to always start a fresh server.

### `cargo audit` not found

```bash
cargo install cargo-audit --locked
```
