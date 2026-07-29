# LUM-0048 — Audio preprocessing and noise reduction strategy

**Status:** Done
**Track:** desktop-quality  
**Priority:** P2  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #88
**Related:** docs/project/redesign/competitive-feature-matrix.md; LUM-0031; LUM-0032

## Problem

Krisp owns deep noise cancellation. Lumen should not clone that category, but should define a safe integration/pre-processing strategy for noisy meeting audio.

## Goals

- Evaluate OS/vendor/pre-processing hooks and decide whether Lumen partners, integrates, or offers a minimal local preprocessing path.
- Preserve Lumen's bot-free/privacy-first wedge and avoid blindly cloning competitor UX.
- Convert the accepted competitive idea into a scoped implementation plan before code changes.

## Non-goals

- Do not block the first redesigned desktop/dashboard/landing ship on this later feature.
- Do not copy competitor proprietary UI, copy, or assets.
- Do not introduce new vendor contracts without a separate security/cost review.

## User stories

- As a Lumen user, I want audio preprocessing and noise reduction strategy, so that meeting intelligence turns into useful work without manual copy/paste.
- As an operator, I want the feature scoped and measurable before launch, so that support, billing, privacy, and vendor costs stay controlled.

## Scope

### In scope

- Product requirements and interaction design for audio preprocessing and noise reduction strategy.
- Data/privacy/cost review for the feature surface.
- Implementation plan that maps desktop, dashboard, landing, and cloud/API work.

### Out of scope

- Production implementation before the design and architecture are reviewed.
- Broad CRM/noise/video platform rewrites unrelated to this feature.

## Implementation plan

- `docs/project/redesign/competitive-feature-matrix.md` — keep decision rationale linked.
- `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md` — update phase plan if priority changes.
- App/API/package paths to be named by the follow-up design/engineering review.

## Data model / migrations

TBD by implementation plan. Update `packages/shared-contracts` first if cloud data shapes change.

## Acceptance criteria

- [x] Requirements are written with borrow/adapt/reject rationale from `LUM-0031`.
- [x] Privacy/security/cost implications are documented.
- [x] Desktop/dashboard/landing/API surfaces are named before implementation.
- [x] Verification plan covers unit tests and a manual product smoke.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.

## Risks / edge cases

- Scope creep from competitor parity can dilute Lumen's wedge; keep the first version narrow.
- External integrations may require credentials, paid plans, or account approval; document blockers rather than stopping unrelated work.

## Notes / updates

- 2026-07-25 — **Strategy doc delivered, moved In Review** on `feat/board-batch-todos`:
  `docs/project/research/audio-preprocessing-noise-reduction-strategy-2026-07-25.md`.
  Decision: do NOT clone Krisp; do NOT denoise the model feed (2025–26 evidence: enhancement
  degrades modern ASR 1.1%–46.6%, and NS artifacts risk shifting Lumen's acoustic embeddings past
  the 0.45 voiceprint floor — our sharpest exposure). Adopt: (1) OS Voice Isolation surfaced as a
  user-controlled capture option (same audio seen by vendors + voiceprints — no dual-reality),
  (2) shipped AGC stays the only model-feed preprocessing, (3) optional `nnnoiseless` (BSD, pure
  Rust) "enhance playback" on the human-listening path only, OFF by default. Defer DeepFilterNet;
  reject WebRTC APM (build burden, duplicate AGC, no AEC need) and Krisp SDK (vendor/cost/wedge).
  Hard gates defined for ever touching the model feed: WER (LUM-0056 fixtures) + DER/identity
  (LUM-0074) + live two-vendor replay (LUM-0088). Surfaces named (mixer tap point, settings
  toggle, managed-config default, one contract boolean). Implementation ticket to be filed when
  prioritized — explicitly does not block current redesign ships.

- 2026-07-05 — Created from `LUM-0031` competitive feature synthesis so accepted/later matrix rows have durable backlog owners.

- 2026-07-25 — **Owner reviewed → Done.** Delivered via PR #152 (merged `3424542`).
