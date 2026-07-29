# LUM-0038 — Landing, SEO, growth, and checkout redesign

**Status:** In Progress  
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #78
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

## Notes / updates

- 2026-07-12 — **Moved Todo → In Progress. First slice: social share image + canonical/OG SEO tags (0379fd6).** The landing head declared `twitter:card=summary_large_image` but shipped no image, so every social/link-unfurl preview rendered blank. Added a self-contained branded 1200×630 `public/og-image.svg` (brand mark, gradient headline, multilingual language chips — no external fonts/images) and wired the full tag set in `document-head.ts`: `og:image` + `twitter:image` (+ alt + 1200×630 dims), `og:site_name`, `og:locale`, an explicit `robots` directive, and a canonical `<link>` (buildHeadTags now returns `links[]`; applyDocumentHead upserts it). `LandingMeta` gained `ogImage`/`ogImageAlt`/`locale`. Rendered the SVG to confirm no text overflow at 1200px. 2 new head tests + landing 16 green, tsc+biome clean, prod build copies the asset. **Remaining:** swap the SVG for a rasterized PNG for max crawler coverage (owner/design — SVG OG images render in Slack/Discord/Telegram but Facebook/LinkedIn prefer PNG); per-route meta (pricing/legal titles+descriptions); sitemap freshness; growth/checkout-redesign scope (larger, design-gated).
- 2026-07-12 — **Accessibility QA pass on the public landing + fixed the one real finding (skip-to-content link).** Ran a structured a11y audit on the rendered landing (browser harness at :1450, added a `landing` entry to `.claude/launch.json`): heading order (1 h1, no level jumps), all 13 links have accessible names, `lang="en"`, no unlabeled inputs, no missing alt, no mobile (375px) horizontal overflow, and a contrast sweep — the only contrast "failures" were **false positives** from an oklch-blind detector (Tailwind v4 CTAs like `bg-indigo-600` = `oklch(...)` with white text are fine). **One genuine WCAG 2.4.1 (Bypass Blocks, Level A) gap:** the site had **no skip-to-content link**, so keyboard/screen-reader users had to tab through the full header nav on every page load. Added a `SiteHeader` skip link (first focusable element; off-screen `-top-16` → `focus:top-4` reveal, indigo-on-white) targeting `#main`, and a reusable `PageMain` landmark component (`id="main"` + `tabIndex={-1}` so activation moves focus INTO content, not just scrolls) — swapped all 10 scattered `<main>` tags across the 5 pages + AuthGate to it, so the skip target is centralised and a new page can't silently ship without one. Verified functionally in-browser (skip link is the first focusable element; activating it moves focus to `#main`; page renders clean, not the error boundary) — note the *visual* focus reveal can't be exercised via programmatic `.focus()` in the harness (it sets `activeElement` but doesn't engage the `:focus` pseudo-class), but `focus:top-4` overriding `-top-16` is standard Tailwind. Locked the reusable skip-*target* contract with a `PageMain` render test (id + tabindex + single-landmark). landing 32 green (+2), tsc 0, biome clean, prod build ✓. **Remaining unchanged:** rasterize the OG image to PNG (owner/design); growth + checkout-redesign scope (design-gated).
- 2026-07-12 — **Per-route meta + noindex on private pages (330d3ec).** Only the home page set any document head; `/login`, `/account`, `/checkout`, `/legal/:slug` inherited stale/global meta — so private pages were indexable and legal pages shared home's title. Added per-route metas (`makeRouteMeta` helper + `LOGIN/ACCOUNT/CHECKOUT_META` + `legalMeta(slug,title)`) and wired each page to `applyDocumentHead`. `robots` is now per-meta: auth/account/checkout are `noindex, nofollow` (thin/private, must never rank); home + legal stay indexable, each with its own title/description + self canonical (no more duplicate-of-home). 2 new head tests + landing 18 green, tsc+biome clean, prod build. **Remaining:** rasterize the OG image to PNG for full crawler coverage (owner/design); larger growth + checkout-redesign scope (design-gated).
