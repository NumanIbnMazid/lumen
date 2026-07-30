# LUM-0037 — Admin dashboard redesign as operator console

**Status:** In Progress
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #77
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The admin dashboard must manage users, subscriptions, plans, usage, vendors, margins, support, audit logs, and launch operations at professional SaaS quality.

## Goals

- Redesign dashboard IA and core surfaces.
- Include vendor routing, utilization, COGS/margins, usage, audit, support export, and config studio.
- Benchmark against competitor/admin SaaS expectations where visible.

## Non-goals

- Public customer billing portal implementation unless part of a separate ticket.
- Manual production data edits without audit trails.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Redesign dashboard IA and core surfaces.
- Include vendor routing, utilization, COGS/margins, usage, audit, support export, and config studio.
- Benchmark against competitor/admin SaaS expectations where visible.

### Out of scope

- Public customer billing portal implementation unless part of a separate ticket.
- Manual production data edits without audit trails.

## Implementation plan

- `apps/dashboard/src/*` — dashboard UI/routes.
- `packages/shared-contracts/src/*` — admin API shapes.
- `apps/api/src/*` — admin endpoints.
- `packages/billing-core/src/*` — economics.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Dashboard IA covers operator workflows.
- [ ] Every privileged action has audit/error states.
- [ ] Usage and COGS views are backed by shared contracts.
- [ ] Performance and cancellation requirements are specified.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Cross-link: dashboard must expose the Vendor Registry + Routing Policy UI from `LUM-0043` (hot-swap vendors per capability with margin-impact preview, pricing pull, and canary rollout).

## Notes / updates

- 2026-07-12 — **Moved Todo → In Progress. First slice: operator command palette (5eb69f2).** Added the professional-SaaS ⌘K / Ctrl+K jump-to the console lacked: a fuzzy palette over all 15 dashboard destinations (arrow keys + Enter to navigate, Esc/backdrop to close), mounted once in `DashboardLayout` so it works everywhere. Ranking is a pure `lib/command-palette.ts` (tiered exact > label-prefix > word-start > substring > subsequence, label weighted over description) that filters the existing `NAV_ITEMS` registry, so it can never drift from the sidebar. 5 unit tests + dashboard 39 green, tsc+biome clean, prod build. **Remaining (broad ticket):** IA/visual redesign pass across the core surfaces (users/finance/vendor/config), competitor benchmarking, support-export polish — larger, design-gated increments.
- 2026-07-12 — **Command palette gains recency ordering (54e8a8d).** On an empty query the palette now lists recently-visited destinations first (then registry order), so the operator's common jump between a few pages is one keystroke; a typed query still ranks purely by relevance. Pure `orderByRecency` + `pushRecent` (dedupe-to-front, capped 5) added to `command-palette.ts`; the component persists recents to localStorage (best-effort). 4 new tests, dashboard 47 green, tsc+biome clean, build. **Remaining (broad ticket):** IA/visual redesign pass across the core surfaces, competitor benchmarking, support-export polish — larger, design-gated increments.
- 2026-07-12 — **Accessibility: skip-to-content link on the console shell.** The operator console had a `<main>` but no skip link and no `id` target, so keyboard operators had to tab the full sidebar on every page load (WCAG 2.4.1 Bypass Blocks, Level A — the same gap fixed on the landing shell). Added a skip link to `DashboardLayout` as the first focusable element (off-screen `-top-16` → `focus:top-4` reveal, indigo-on-white) targeting `#main`, and marked the content `<main>` with `id="main"` + `tabIndex={-1}` (so activation moves focus INTO content, not just scrolls). Locked with `DashboardLayout.test.tsx` (3 tests, `renderToStaticMarkup` with the auth/router-bound children mocked out): skip link present + targets `#main`, main is the focusable landmark, skip link precedes content in DOM order. dashboard 53 green (+3), tsc 0, biome clean, prod build. **Remaining (broad ticket):** IA/visual redesign pass across core surfaces, competitor benchmarking, support-export polish.
