# LUM-0110 — Dashboard-managed live transcription tuning

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P0
**Owner:** Codex
**Created:** 2026-07-17
**Updated:** 2026-07-17
**Issue:** #222
**Related:** LUM-0090, LUM-0103, LUM-0107

## Problem

Live transcription quality controls are split between dashboard-managed settings and compiled
constants. Operators cannot safely tune vendor endpoint behavior or the narrowly-scoped
Speechmatics boundary-revision guard without rebuilding every desktop client.

## Goals

- Expose product tuning values through the signed managed configuration and dashboard.
- Keep protocol, memory, and security limits compiled as non-operator safety invariants.
- Validate all values at contracts, API, dashboard, and desktop boundaries.

## Scope

### In scope

- Local acoustic rolling-context cadence, the currently evidenced high-card
  quality control (dashboard default and per-plan editing with validation).
- Follow-on Soniox meeting endpoint-detection and Speechmatics boundary-guard
  settings, once each has a labelled A/B result that warrants operator control.
- Desktop managed-config propagation and test coverage.

### Out of scope

- Removing non-tuning safety caps such as queue-memory limits or credential boundaries.

## Acceptance criteria

- [x] Operators can change the validated local-context cadence from the dashboard
  or a plan revision, with a reset-to-plan-default path.
- [x] Invalid values are rejected server-side and cannot reach a desktop client.
- [ ] A session records the effective settings used for replay evidence.
- [x] Existing deployments retain the measured 4,000 ms safe default through
  signed-config fallback and desktop defence-in-depth clamping.

## Verification

- [x] Shared-contract, API, dashboard, and desktop tests.
- [ ] Soniox and Speechmatics labelled-replay A/B using a changed managed setting.

## Notes / updates

- 2026-07-17 — Opened from owner request to replace quality-tuning hard codes with dashboard-managed controls.
- 2026-07-17 — Implemented the first evidence-backed control:
  `localContextAdvanceMs` (2,000–8,000 ms; recommended 4,000 ms). The input
  explicitly explains the 8-second overlapping-window trade-off; global
  “Reset all” clears its override and returns clients to the plan's measured
  default. Session startup freezes the signed value so an in-flight meeting
  cannot change evidence scheduling. The remaining vendor-specific fields are
  intentionally not exposed yet: they need labelled A/B evidence rather than
  speculative knobs.
- 2026-07-17 — Verification passed: shared contracts (39), billing-core (74),
  API config/routing (107 including the invalid-cadence rejection), dashboard
  typecheck, and targeted desktop live-buffer/Speechmatics/embedding-worker
  tests (81). The local API's global value was restored to 4,000 ms after the
  rejected 2,000 ms A/B. Soniox and Speechmatics replay evidence remains
  separate because the cadence changes local acoustic scheduling rather than a
  vendor-specific option.
