# LUM-0047 — Meeting clips and shareable moments

**Status:** Done
**Track:** dashboard-landing  
**Priority:** P2  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #87
**Related:** docs/project/redesign/competitive-feature-matrix.md; LUM-0031; LUM-0034

## Problem

Fathom/tl;dv-style clips are useful for sharing key moments, but they depend on strong timestamps, permissions, and transcript/audio integrity.

## Goals

- Add highlights/clips only after transcript timestamps, retention, permissions, and export surfaces are robust.
- Preserve Lumen's bot-free/privacy-first wedge and avoid blindly cloning competitor UX.
- Convert the accepted competitive idea into a scoped implementation plan before code changes.

## Non-goals

- Do not block the first redesigned desktop/dashboard/landing ship on this later feature.
- Do not copy competitor proprietary UI, copy, or assets.
- Do not introduce new vendor contracts without a separate security/cost review.

## User stories

- As a Lumen user, I want meeting clips and shareable moments, so that meeting intelligence turns into useful work without manual copy/paste.
- As an operator, I want the feature scoped and measurable before launch, so that support, billing, privacy, and vendor costs stay controlled.

## Scope

### In scope

- Product requirements and interaction design for meeting clips and shareable moments.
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
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.

## Risks / edge cases

- Scope creep from competitor parity can dilute Lumen's wedge; keep the first version narrow.
- External integrations may require credentials, paid plans, or account approval; document blockers rather than stopping unrelated work.

## Notes / updates

- 2026-07-05 — Created from `LUM-0031` competitive feature synthesis so accepted/later matrix rows have durable backlog owners.

## Notes / updates (2026-07-25)

- **Requirements delivered, moved In Review** on `feat/board-batch-todos`:
  `docs/project/research/meeting-clips-requirements-2026-07-25.md`. A clip = a *rendering* of a
  LUM-0053 highlight annotation, not a new entity. C1 ships local-only ("Copy moment" + WAV clip
  export via the existing `extract_wav_range_ms`, audited via `export_log` with an additive
  `'clip'` kind). C2 cloud share links deliberately deferred — the ticket's own robustness
  precondition is unmet and link-sharing needs owner-reviewed retention/permission/revocation
  infra. Rejected: AI "best moments" reels (wedge dilution) and video clips (Lumen captures
  audio). No cloud egress, no new vendor, no billing change in C1.

- 2026-07-25 — **Owner reviewed → Done.** Delivered via PR #152 (merged `fee67d5`).
