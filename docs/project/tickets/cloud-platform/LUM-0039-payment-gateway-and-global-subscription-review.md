# LUM-0039 — Payment gateway and global subscription review

**Status:** Todo  
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #79
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The user is based in Bangladesh and wants global subscription purchase. Payment gateway choice must support global buyers, tax/compliance, subscriptions, and realistic payout/onboarding from Bangladesh.

## Goals

- Verify Paddle onboarding/payout feasibility.
- Compare Stripe, Lemon Squeezy, and fallback options.
- Document tax/MoR implications and checkout flows.
- Update billing-core assumptions if pricing changes.

## Non-goals

- Switching payment providers without verified account feasibility.
- Storing payment secrets in repo.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Verify Paddle onboarding/payout feasibility.
- Compare Stripe, Lemon Squeezy, and fallback options.
- Document tax/MoR implications and checkout flows.
- Update billing-core assumptions if pricing changes.

### Out of scope

- Switching payment providers without verified account feasibility.
- Storing payment secrets in repo.

## Implementation plan

- `briefs/0025-cloud-monetization-platform.md` — payment decision update.
- `packages/billing-core/src/*` — plan/economics assumptions.
- `apps/landing/src/*` — checkout UX.
- `apps/api/src/*` — billing webhook/session APIs.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Payment decision doc names default and fallback.
- [ ] Global buyer/payment method requirements are documented.
- [ ] Tax/MoR responsibilities are explicit.
- [ ] Implementation tickets exist for any provider change.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Loop checkpoint (Fugu/Codex): payment research recorded in `docs/project/redesign/research-findings-2026-07-05.md`. Decision: keep Paddle (MoR) as default; payout from Bangladesh via Payoneer/wire, ~5%+$0.50. Fallbacks: Lemon Squeezy, Polar. Remaining (needs owner): verify Paddle KYC/onboarding + Payoneer payout from BD.
