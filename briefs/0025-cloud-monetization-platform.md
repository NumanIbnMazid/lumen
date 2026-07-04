# Brief 0025 — Cloud Monetization Platform

**Status:** In implementation
**Date:** 2026-06-14
**Author:** Numan Ibn Mazid
**Tracks:** docs/phase2/04, 05, 10, 11 · Plan: Lumen Cloud Monetization Platform

---

## Goal

Convert Lumen from a BYOK (bring-your-own-key) local app into a secure, metered
SaaS. Vendor API keys move server-side; users buy plans; usage is metered and
enforced; an admin dashboard manages plans, settings, finance, and provider
rate cards; a landing page sells plans via Paddle. The desktop fetches
admin-managed settings and signed entitlements, and degrades safely offline.

---

## Locked decisions

- Market: global, USD.
- Payments: Paddle (Merchant of Record) — global tax handled, works from BD.
- Providers: fully managed. Vendor keys live only in the backend. Live STT uses
  short-lived per-session Speechmatics temporary tokens; batch STT + recap +
  chat are proxied through `apps/api`.
- Repo: single monorepo. New apps `apps/api`, `apps/dashboard`, `apps/landing`.
  Cloud source-of-truth: Supabase Postgres (control plane). Meeting-data sync
  stays on Turso initially; consolidation is a later phase.

---

## Scope

**In (this program, phased):**
- `packages/shared-contracts` — zod schemas (plans, entitlements, config,
  usage, providers, signed envelopes). Single source of truth.
- `packages/billing-core` — pure COGS/margin/quota/grandfathering/drift logic.
- `apps/api` — control + data plane: `/me/config`, `/me/entitlements`,
  `/session/token`, `/transcribe/batch`, `/recap`, `/chat`, `/usage/ingest`,
  `/billing/webhook`.
- Postgres schema + RLS (control plane).
- `apps/dashboard` — admin panel (plans, config, users, usage, finance, rate
  cards, audit) with admin auth + MFA.
- `apps/landing` — marketing + pricing (from plan revisions) + Paddle checkout
  + legal pages.
- Desktop integration: managed config + signed entitlement cache + offline
  grace + enforcement UI; remove vendor keys.

**Out:**
- Turso → Postgres meeting-data consolidation (separate later brief).
- Mobile apps, public API, plugin marketplace.

---

## Architecture

See the program plan and `docs/phase2/11` for diagrams. Core invariant: the
desktop is untrusted; entitlement/quota decisions are authoritative server-side.
The same `@lumen/billing-core` checks run on both client (UX) and server (truth).

### Provider COGS basis (2026)

- Speechmatics: real-time enhanced $0.56/hr, standard $0.24/hr; batch enhanced
  $0.40/hr, standard $0.24/hr; per-second billing.
- AssemblyAI LLM Gateway: zero-markup pass-through (gpt-5-nano $0.05/$0.40 per
  1M in/out; gemini flash-lite tier $0.10/$0.40).
- COGS lever: stop auto re-running batch on every stop (currently ~doubles STT).

---

## Task list (by phase)

- P0 Scaffolding: shared-contracts, billing-core, app shells, CI, this brief.
- P1 Identity + control-plane DB + signed `/me/*`.
- P2 Paddle billing + plan revisions + grandfathering.
- P3 Managed providers (temp tokens + proxy) + remove desktop keys.
- P4 Metering + enforcement + AI-credit abuse controls + double-transcription fix.
- P5 Admin dashboard.
- P6 Desktop integration + offline.
- P7 Landing + checkout.
- P8 Legal + compliance.
- P9 Hardening + launch.

---

## Risks

- Temp-token TTL too long → abuse window. Mitigate: ≤60s, one per session.
- Offline grace abuse → cap window + signed snapshot.
- Provider price spikes → grandfather existing subs; admin-confirmed revisions.
- Trial abuse → email verify + device fingerprint + one-per-identity.

---

## Future work

- Turso → Postgres consolidation; org/seat pooling; enterprise BYOK mode; SSO.
