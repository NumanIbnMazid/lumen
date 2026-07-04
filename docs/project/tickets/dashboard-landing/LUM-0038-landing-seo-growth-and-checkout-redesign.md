# LUM-0038 — Landing, SEO, growth, and checkout redesign

**Status:** Todo  
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The redesigned SaaS needs a high-converting global landing page, pricing, Paddle checkout, legal pages, language/integration SEO, and onboarding continuity into the desktop app.

## Goals

- Redesign marketing IA and pricing path.
- Plan SEO pages for languages, integrations, alternatives, and core use cases.
- Review analytics, consent, and attribution requirements.
- Connect checkout/auth/download/onboarding funnel.

## Non-goals

- Publishing misleading comparison pages.
- Adding tracking without consent/legal review.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Redesign marketing IA and pricing path.
- Plan SEO pages for languages, integrations, alternatives, and core use cases.
- Review analytics, consent, and attribution requirements.
- Connect checkout/auth/download/onboarding funnel.

### Out of scope

- Publishing misleading comparison pages.
- Adding tracking without consent/legal review.

## Implementation plan

- `apps/landing/src/*` — landing UI/routes.
- `docs/legal/*` — legal copy alignment.
- `packages/shared-contracts/src/*` — pricing/plan display contracts.
- `apps/api/src/*` — checkout/account session APIs.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] SEO page map exists.
- [ ] Checkout funnel has testable steps.
- [ ] Analytics/consent approach is documented.
- [ ] Paddle/account states are represented in UI.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
