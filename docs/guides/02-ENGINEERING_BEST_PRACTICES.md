# 13 — Engineering Best Practices (Research-Based)

This document defines the standard, professional development practices for Lumen.
It is based on widely used industry guidance (DORA, OWASP, trunk-based development,
and modern testing strategy references), then adapted for this codebase.

---

## 1) Core Principles

1. Ship in small, reversible increments.
2. Keep `main` releasable and stable.
3. Optimize for both speed and reliability (not one at the expense of the other).
4. Default to secure-by-design changes.
5. Validate every change with automated checks before completion.

---

## 2) Delivery Workflow Standard

### 2.1 Branching and integration
- Prefer trunk-based behavior: short-lived branches, frequent integration.
- Avoid long-running divergence from `main`.
- Keep PR/commit scope narrow (single responsibility per change).
- **Integrate features only through a pull request into `main`** — no direct pushes of feature work to `main`.
- **Every PR must pass all repository checks** (CI green) before merge.

### 2.2 Commit quality
- Use Conventional Commits (`feat`, `fix`, `chore`, `docs`, etc.).
- Commit message must explain user impact, not only file changes.
- No mixed "refactor + feature + unrelated fixes" in one commit.

### 2.3 CI gates (minimum)
- Frontend: `pnpm typecheck` must pass.
- Backend: `cargo check` must pass.
- Lint/format hooks must pass; do not bypass hooks.

---

## 3) Testing Strategy (Practical Pyramid)

Adopt a practical test pyramid:
- Many unit-level checks for core logic.
- Moderate integration tests for IPC/DB/sidecar boundaries.
- Minimal but critical end-to-end flows for recording/transcription/playback UX.

Rules:
- **New features must include automated tests** at the appropriate layer (see `docs/07-DEVELOPMENT.md` §4). Same expectation for substantive bugfixes when a regression test is practical.
- Add tests for bug fixes where feasible.
- Do not rely only on manual validation for cross-layer changes.
- Prefer deterministic tests over flaky UI-only assertions.

---

## 4) Security Baseline (OWASP-Aligned)

### 4.1 Input and output safety
- Validate external input at boundaries (IPC params, API responses, config).
- Avoid implicit trust in untyped payloads.
- Encode/sanitize user-visible text where context requires it.

### 4.2 Secrets and keys
- Never hardcode API keys/tokens.
- Never commit secret-bearing files.
- Keep key handling to settings/runtime injection only.

### 4.3 Error and logging hygiene
- Log enough context for debugging without sensitive data.
- Surface actionable errors to UI; avoid silent failures.

---

## 5) Reliability and Performance Rules

### 5.1 Event-driven + fallback resilience
- For real-time UI state, pair event streams with lightweight polling fallback.
- Ensure fallback does not duplicate or corrupt state.

### 5.2 Latency-sensitive paths
- Vendor-specific tuning is allowed (for ASR backends) when justified by behavior.
- Do not apply global tuning that regresses other vendors.
- Measure and validate user-perceived latency after every optimization.

### 5.3 Safe failure modes
- On provider failure/rate limit, degrade gracefully with controlled fallback.
- Keep runtime status indicators truthful to actual active backend/state.

---

## 6) Code Review Checklist (Required)

Before marking work done:
- [ ] Impact analysis completed for non-trivial changes (`docs/guides/01-DEVELOPER_GUIDE.md` §7.5): affected flows listed, regressions checked or documented.
- [ ] Scope matches user request exactly.
- [ ] TS + Rust checks pass.
- [ ] No hook-order violations (React rules of hooks).
- [ ] No dead/commented-out code added without reason.
- [ ] UI text/labels align with current product terminology.
- [ ] Error path and recovery path were tested mentally or practically.
- [ ] Cross-layer contracts still match (Rust IPC <-> TS invoke/listen payloads).

---

## 7) Documentation Rules

- Any architecture-affecting change updates docs in the same phase.
- `PROGRESS.md` is updated after substantial phases.
- New behavior affecting developer workflow must be reflected in docs.

---

## 8) Metrics We Care About (DORA-Aligned)

Track and improve over time:
- Lead time for changes
- Deployment frequency
- Change failure rate
- Failed deployment recovery time

Interpretation rule:
- Do not optimize one metric by harming reliability.
- Prefer improvements that lift speed and stability together.

---

## 9) Lumen-Specific Enforcement

For this repo, the following are mandatory for all substantial changes:
- Read relevant docs before implementation (`docs/03-ARCHITECTURE.md`, `docs/guides/01-DEVELOPER_GUIDE.md`), including §7.5 impact analysis before shipping cross-cutting edits.
- Keep backend/frontend payload shapes synchronized.
- Keep UX consistency across Pulse, Sessions, and Session Detail surfaces.
- Validate in both happy-path and fallback-path (especially transcription vendors).

---

## 10) References (Research Sources)

- DORA metrics and reports: [dora.dev](https://dora.dev/guides/dora-metrics/)
- Accelerate 2018 report (Forsgren/Humble/Kim): [PDF](https://dora.dev/research/2018/dora-report/2018-dora-accelerate-state-of-devops-report.pdf)
- OWASP ASVS: [owasp.org](https://owasp.org/www-project-application-security-verification-standard/)
- OWASP Secure Coding Practices: [owasp.org](https://owasp.org/www-project-secure-coding-practices-quick-reference-guide/stable-en/02-checklist/)
- Trunk-based development (CI): [trunkbaseddevelopment.com](https://trunkbaseddevelopment.com/continuous-integration/)
- Practical test pyramid: [martinfowler.com](https://martinfowler.com/articles/practical-test-pyramid.html)
- Conventional Commits 1.0.0: [conventionalcommits.org](https://www.conventionalcommits.org/en/v1.0.0/)

