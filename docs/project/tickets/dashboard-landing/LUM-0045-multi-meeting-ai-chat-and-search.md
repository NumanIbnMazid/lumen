# LUM-0045 — Multi-meeting AI chat and semantic search

> **SUPERSEDED (2026-07-08)** by LUM-0059 (meeting AI redesign). GitHub issue closed. Kept for history.

**Status:** Deferred (superseded by LUM-0059 (meeting AI redesign), 2026-07-08)
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #85
**Related:** docs/project/redesign/competitive-feature-matrix.md; LUM-0031; LUM-0033

## Problem

Fireflies/tl;dv-style cross-meeting Q&A is a useful differentiator after cloud sync/search foundations, but it needs a scoped ticket so it does not leak into the first desktop shell.

## Goals

- Build cross-meeting search and AI Q&A over synced transcripts, recaps, decisions, and action items.
- Preserve Lumen's bot-free/privacy-first wedge and avoid blindly cloning competitor UX.
- Convert the accepted competitive idea into a scoped implementation plan before code changes.

## Non-goals

- Do not block the first redesigned desktop/dashboard/landing ship on this later feature.
- Do not copy competitor proprietary UI, copy, or assets.
- Do not introduce new vendor contracts without a separate security/cost review.

## User stories

- As a Lumen user, I want multi-meeting ai chat and semantic search, so that meeting intelligence turns into useful work without manual copy/paste.
- As an operator, I want the feature scoped and measurable before launch, so that support, billing, privacy, and vendor costs stay controlled.

## Scope

### In scope

- Product requirements and interaction design for multi-meeting ai chat and semantic search.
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

- [ ] Requirements are written with borrow/adapt/reject rationale from `LUM-0031`.
- [ ] Privacy/security/cost implications are documented.
- [ ] Desktop/dashboard/landing/API surfaces are named before implementation.
- [ ] Verification plan covers unit tests and a manual product smoke.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.

## Risks / edge cases

- Scope creep from competitor parity can dilute Lumen's wedge; keep the first version narrow.
- External integrations may require credentials, paid plans, or account approval; document blockers rather than stopping unrelated work.

## Notes / updates

- 2026-07-05 — Created from `LUM-0031` competitive feature synthesis so accepted/later matrix rows have durable backlog owners.
