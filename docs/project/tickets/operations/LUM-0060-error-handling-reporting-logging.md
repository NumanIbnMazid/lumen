# LUM-0060 — Error handling, safe error reporting, and structured logging (app + dashboard + landing)

**Status:** In Progress
**Track:** operations
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Related:** LUM-0022 (observability), LUM-0041 (privacy/compliance); `apps/desktop`, `apps/dashboard`, `apps/landing`, `apps/api`

## Problem

Owner directive (2026-07-08): the app needs proper error handling, a user-facing error-reporting feature, and proper logging/event tracking — across desktop app, dashboard, and landing. The hard requirement: user-facing errors and reports must **never expose sensitive data** (transcripts, names, audio, tokens, PII) yet must carry **enough context that a user can just hit "report" and we can investigate**.

## Goals

- Consistent error handling everywhere (no swallowed errors, no raw stack traces shown to users).
- A one-click "Report a problem" flow that sends a **redacted** diagnostic bundle + a correlation ID; the user can see exactly what's sent before sending.
- Structured logging + event tracking (recording start/stop, sync, vendor calls, auth, errors) for investigation.
- Zero sensitive data in user-facing messages, telemetry, or logs.

## Non-goals

- Full APM/tracing waterfalls (later; start with error tracking + structured logs).
- Shipping any third-party error SDK that phones home by default without redaction.

## Design (research-grounded, 2026)

- **Backend: self-hosted GlitchTip** (Sentry-wire-compatible, Django, cheap, private) as the error sink, behind our managed cloud — so we keep the mature Sentry SDKs but own the data. Keys never on clients; desktop/web report through our own DSN/proxy. (Sentry self-host is the fallback if we later need Session Replay/profiling.)
- **Error taxonomy + stable codes:** every error carries a stable `code` + `category` (network, auth, vendor, sync, storage, internal). The **user-facing message is safe + actionable** ("Couldn't reach transcription service — retry, or report with code SYNC-402"); full detail stays server-side keyed by the correlation ID.
- **Correlation/trace ID:** generated per session/operation, shown in the error UI. The user's report and our logs join on it — the user shares an ID, not their data.
- **Redaction is client-side and default-deny:** a `beforeSend` scrubber strips transcripts, speaker names, audio, tokens, emails, file paths, and free-text before anything leaves the device; allowlist the safe fields (app version, OS, error code, breadcrumb types, timings). Never log secrets/PII. Short retention (30–60d).
- **"Report a problem" UX:** bundles correlation ID + the redacted snapshot; **shows the user the exact payload** and requires explicit send (consent, and it proves we're not exfiltrating their meetings).
- **Structured logging:** JSON logs with levels + breadcrumbs on all surfaces — desktop (Tauri logging plugin + Rust `tracing`, sentry-tauri for panics/native crashes), dashboard + landing (Sentry SDK → GlitchTip, `beforeSend` redaction). Key events tracked for investigation without payloads.

## Scope

- Error taxonomy + code registry in `shared-contracts`; a common result/error type each surface maps to.
- Desktop: Rust `tracing` structured logs + Tauri logging plugin; panic/crash → sentry-tauri → GlitchTip; frontend error boundary + report flow.
- Dashboard + landing: React error boundaries; Sentry SDK → GlitchTip with `beforeSend` redaction.
- API: request-scoped correlation IDs, structured logs, redaction on log + response.
- Self-hosted GlitchTip provisioning (documented, keys server-side); retention + data-scrubbing config.

## Skills to apply

engineering-advanced-skills:observability-designer (logging/error architecture) + engineering-skills:senior-security (redaction, no-secret-leak) + ra-qm-skills:gdpr-dsgvo-expert (retention/PII) + /spec then /plan-eng-review.

## Acceptance criteria

- [ ] A user-facing error shows a safe message + a correlation ID + a report button; no stack trace, no sensitive data.
- [ ] The report payload is redacted (no transcript/name/audio/token/PII) and shown to the user before sending; verified by inspecting a real captured event.
- [ ] Structured logs + tracked events exist on all three surfaces and join to a report by correlation ID.
- [ ] GlitchTip (self-hosted) receives events; retention + scrubbing configured; no keys on clients.

## Verification

- [ ] /spec + /plan-eng-review pass; a forced error on each surface produces a safe user message + a redacted, correlation-joined server event.

## Notes / updates

- 2026-07-08 — Created from owner directive. Design-first. Research: GlitchTip self-host is the privacy-first, low-cost fit; redaction is client-side `beforeSend` default-deny. Sources: glitchtip.com; sentry PII scrubbing docs; Tauri logging plugin.
- 2026-07-09 — **Redaction foundation hardened** (does not pre-empt the design gate; the report-flow/taxonomy/GlitchTip work still needs /spec + /plan-eng-review). Closed a real leak in the already-shipped `@lumen/observability-core` `redactMetadata` (used by `apps/api` call-log recorder): it was KEY-name-only and `JSON.stringify`'d nested values, so a transcript under an innocent key (`text`) or nested one level down flowed into the log. Now default-deny on both axes — expanded sensitive keys + value-based detection (emails, JWTs, bearer tokens, filesystem paths, long opaque tokens, free text > 200c) + recursive sanitize-before-serialize; functions/symbols never emitted; safe context (region/provider/status/timings) unchanged. 15 tests. This is the reusable scrubber the client-side `beforeSend` and API log/response redaction will build on.
- 2026-07-11 — **Null-return hardening (2 landed).** Guarded null Tauri returns that threw uncaught TypeErrors on load: `useCloudEntitlements` (cloud_refresh_platform/cloud_get_status → `.managedMode`, 739b55b) and `useSyncStatus` (get_sync_status_summary → `.status`, 119c0e3). Both browser-verified (console errors gone; sync degrades to "Sync status unavailable"). **Remaining:** a residual "Something went wrong" modal on the dev browser mock persists from another unhandled promise rejection during bootstrap (the mock returns null for commands a real backend answers). It's sanitized in the modal + not in storage + a survive-reload capture couldn't pin it; dev-QA-only (prod returns real data). Tracked for a source-level audit of remaining unguarded bootstrap invokes.
- 2026-07-12 — **Residual modal-storm ROOT-CAUSED + FIXED (autopilot iter 5, 78a92cd).** It was never the null-return path (those were correctly guarded) — the sanitized modal hid the real stack. A temporary raw-`event.reason` log in the `unhandledrejection` handler surfaced it: `TypeError: Cannot read properties of undefined (reading 'unregisterListener')` at `_unlisten` (`@tauri-apps/api` event) from `useSpeakers`/`useVoiceLibrary`. Tauri v2's `listen()` cleanup calls `window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener(...)` **directly** (not via `invoke`), but the dev browser mock only ever shimmed `__TAURI_INTERNALS__`. React 18 StrictMode's dev mount→unmount→remount fires every `listen()` cleanup on cold boot → undefined deref → unhandled rejection → the global modal. **Prod unaffected** (real Tauri defines the plugin internals; production React has no StrictMode double-invoke). Fix: `installDevBrowserMock` now also installs a no-op `__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener`. Browser-verified: cold boot + route unmount, zero unhandled rejections, no modal (screenshot). Design-QA is now unblocked. The report-flow/taxonomy/GlitchTip work remains design-gated.
- 2026-07-12 — **Error taxonomy + stable code registry landed in `shared-contracts` (07efd59)** — the first Scope item. `packages/shared-contracts/src/errors.ts`: six closed categories (network/auth/vendor/sync/storage/internal), an append-only `PREFIX-NNN` code registry (18 starter codes, e.g. `SYNC-002`, `VENDOR-001`) each with a safe PII-free `userMessage`, `retryable`, and a remediation `action` (`retry`/`sign_in`/`upgrade`/`free_space`/`wait`/`report`/`none`). **`SafeError`** is the *only* client-facing envelope (code + category + safe message + action + optional correlationId) — deliberately **no free-text `detail`**, so nothing carrying a transcript/name/token/path can reach a UI or report bundle; server detail stays keyed by the correlation id (satisfies the "safe by construction" + correlation-join design points). Pure zod + helpers (`describeError`/`toSafeError`/`isKnownErrorCode`); `toSafeError` falls back to `INTERNAL-001` for unknown codes. 8 tests (registry integrity, prefix↔category consistency, closed-shape, unknown fallback, safe override); shared-contracts 32 green, tsc + biome clean. Codes are append-only (documented invariant). **Remaining:** per-surface mapping onto `SafeError` (API response bodies + request-id as correlationId; desktop/dashboard/landing error boundaries + report flow), client-side `beforeSend` redaction, structured logs, and self-hosted GlitchTip provisioning — those remain design-gated (/spec + /plan-eng-review) and partly owner-gated (GlitchTip infra).
- 2026-07-12 — **First surface wired onto the taxonomy: API safe 500 handler (8fc35c4).** Added `app.onError` — any error that escapes a handler becomes a JSON 500 carrying a `SafeError` (`INTERNAL-001` + the request id as `correlationId`) instead of Hono's default raw stack/message, so no server internals reach the client and the report flow has its join key. Also closed an access-log gap: a thrown request previously skipped its log line (it sat after `await next()`); the access-log middleware now logs in a `finally` with status 500 before re-throwing, so 500s are observable. **Additive + non-breaking** — existing `c.json({ error: '…' })` bodies are untouched; the full per-endpoint `SafeError` migration is a coordinated cross-surface (desktop Rust + dashboard + landing parse `error`/`reason` strings today) change and stays design-gated (/spec + /plan-eng-review). Test forces a handler throw, asserts a redacted 500 (no stack/secret in body), the echoed correlation id, and the status-500 access-log line. api 210 green, tsc+biome clean. **Remaining:** the coordinated per-endpoint SafeError body migration (with client parsers updated in lockstep), desktop/dashboard/landing error boundaries + report flow, client `beforeSend` redaction, structured logs, self-hosted GlitchTip (infra owner-gated).
- 2026-07-12 — **Dashboard React error boundary (75b4011)** — second surface onto the taxonomy. The admin console had no boundary, so any page's render crash white-screened the whole app. `AppErrorBoundary` now wraps the app root and shows a safe fallback (stable `INTERNAL-002` code + a client-minted correlation id + Reload), never a stack trace. Mapping lives in a pure `lib/error-view.ts` (mirrors `health-view.ts`) so the safe-by-construction behavior is unit-tested — the thrown error's message/stack never reaches the view (test seeds a fake `postgres://` secret and asserts absence). `componentDidCatch` logs a code + correlation-id breadcrumb only. 3 lib tests + dashboard 34 green, tsc+biome clean, prod build bundles it. **Remaining:** same boundary for landing + desktop frontend, the network report path (client `beforeSend` redaction + payload preview + GlitchTip send), coordinated per-endpoint API `SafeError` bodies, structured logs.
- 2026-07-12 — **Landing React error boundary (e36a3d5)** — third surface onto the taxonomy. Landing (public marketing/checkout) had no boundary; a render crash white-screened the site. `AppErrorBoundary` now wraps the app root (AuthProvider + App) with the same safe fallback as the dashboard (`INTERNAL-002` + client-minted correlation id + Reload), landing-styled. Pure `lib/error-view.ts` unit-tested for no message/stack leak. 3 lib tests + landing 14 green, tsc+biome clean, prod build. **Both browser surfaces now have boundaries; desktop frontend already has a global "Something went wrong" modal (iter 5).** **Remaining:** the network report path (client `beforeSend` redaction + payload preview + GlitchTip send) — the report-a-problem feature proper; coordinated per-endpoint API `SafeError` bodies; structured logs.
- 2026-07-12 — **Redacted `ProblemReport` payload + builder (c644a8a).** The security crux of "report a problem": `shared-contracts/problem-report.ts` defines `ProblemReport` — the ONLY shape that leaves a device on a report, and the exact object the UI shows the user before sending (consent). **Allowlist by construction** — a `.strict()` zod object of just `correlationId` + taxonomy `code`/`category` + `surface` + `appVersion` + `platform` + `createdAt` + an optional capped (≤1000) user note. `buildProblemReport` assembles it from a `SafeError` + safe app context and parses through the strict schema, so any stray field on the inputs (transcript/email/token) is dropped, not forwarded; returns `null` when there's no `correlationId` to join to. 5 tests incl. a PII-laden input proving only declared keys survive; contracts 37 green, tsc+biome clean. **Remaining:** per-surface report UI (wire the boundary "Report" button → build + show payload → confirm) and the network sink (self-hosted GlitchTip — infra owner-gated); coordinated per-endpoint API `SafeError` bodies; structured logs.
