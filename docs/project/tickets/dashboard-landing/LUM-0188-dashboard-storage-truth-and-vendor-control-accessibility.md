# LUM-0188 — Dashboard storage truth and vendor-control accessibility

**Status:** In Progress
**Track:** dashboard-landing
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #249
**Landed:**
**Related:** LUM-0037, LUM-0043, LUM-0142, LUM-0189

## Problem

The admin dashboard infers the control-plane storage backend from the
authentication mode. A local admin session is always labelled
`Local dev · in-memory store`, even when the API is connected to PostgreSQL.
This can mislead an operator about whether a routing change is durable.

The per-capability primary-vendor selects also have no accessible names. A
screen-reader user encounters several anonymous combo boxes and cannot tell
which capability each control changes. Routing errors and completed previews
are not announced as dynamic status.

## Goals

- Render storage identity from an API-owned backend enum, never from auth mode.
- Give every routing control a unique, purpose-and-capability accessible name.
- Announce validation failures assertively and preview results politely.

## Non-goals

- Exposing database hosts, connection strings, credentials, driver errors, or
  other topology details.
- Redesigning the full dashboard form system in this ticket.
- Changing routing semantics; LUM-0189 owns fail-closed route invariants.

## User stories

- As an operator, I want the dashboard to identify durable PostgreSQL versus
  temporary memory storage accurately, so I know whether my changes survive a
  restart.
- As a keyboard or screen-reader user, I want each vendor control to name its
  capability and purpose, so I can change the intended route safely.

## Scope

### In scope

- An authenticated, typed backend-status field with only `postgres`, `memory`,
  or `unknown`.
- Truthful sidebar copy for local and Supabase-authenticated sessions.
- Native select labels, error association, focus behavior, alert semantics, and
  polite preview status.
- Unit/component and live browser verification against PostgreSQL and memory.

### Out of scope

- Publishing backend topology on the unauthenticated `/health` endpoint.
- A repository-wide dashboard form accessibility migration.

## Implementation plan

- `apps/api/src/app.ts` and `apps/api/src/server.ts` — carry the resolved store
  backend into an authenticated admin response.
- `apps/dashboard/src/lib/admin-api.ts` — type the safe backend enum.
- `apps/dashboard/src/App.tsx`,
  `apps/dashboard/src/components/layout/DashboardLayout.tsx`, and
  `apps/dashboard/src/components/layout/Sidebar.tsx` — render backend truth
  independently of identity/auth mode.
- `apps/dashboard/src/pages/VendorRoutingPage.tsx` — label each select with its
  purpose and capability and add dynamic error/status semantics.
- Focused API and dashboard tests — cover authorization, copy, accessible
  names, and the absence of topology or credential details.

## Data model / migrations

None. The backend enum is runtime metadata and is not persisted.

## Acceptance criteria

- [ ] A PostgreSQL-backed API renders `PostgreSQL store`; a memory-backed API
      renders `Temporary in-memory store`.
- [ ] Auth mode or signed-in email cannot change the backend label.
- [ ] Loading/unavailable backend state is explicit and never guessed.
- [ ] Every routing combo box has a unique accessible name containing its
      capability and purpose.
- [ ] Invalid routing controls reference descriptive error text and expose
      `aria-invalid`.
- [ ] Validation failures use alert semantics and async preview results use a
      polite status region.
- [ ] The API response exposes no DSN, host, credential, or raw error.

## Verification

- [ ] Focused API and dashboard unit/component tests.
- [ ] Dashboard typecheck, lint, and production build.
- [ ] Browser accessibility readback for every routing row, keyboard operation,
      focus visibility, 375 px viewport, and 200% zoom.
- [ ] Live PostgreSQL and memory stack readback comparing API truth with sidebar
      copy.
- [ ] Repository privacy, ticket, rule, and full verification gates.

## Risks / edge cases

- The dashboard may render before backend metadata loads. It must say storage
  status is being checked rather than display a guessed backend.
- Public health remains topology-generic; backend identity is admin-only.
- Shared form primitives contain broader accessibility debt. Track that
  separately rather than silently expanding this ticket.

## Owner review / decision

None needed. The change replaces false operational copy with API-owned truth and
applies native accessible labelling without changing product policy.

## Notes / updates

- 2026-07-30 — Skills selected: accessibility — native semantics, unique
  label/role/value, focus, descriptive errors, and live-region behavior are the
  core acceptance criteria.
- 2026-07-30 — Independent dashboard, architecture/security, and process audits
  confirmed the live PostgreSQL stack is labelled in-memory and all four
  per-capability primary selects are unnamed. Ticket and Project synchronization
  precede implementation.
- 2026-07-30 — The first implementation slice now carries the store backend
  from the resolved API factory into the authenticated admin overview as only
  `postgres`, `memory`, or `unknown`. The sidebar renders authentication
  identity and storage status independently; public health remains
  topology-generic. Focused API tests prove PostgreSQL/memory enum behavior,
  admin authorization, and the absence of DSNs, hosts, and credentials.
- 2026-07-30 — Each capability's primary-vendor select now has a unique
  `Primary vendor for …` accessible name and explanatory description. Chain
  failures set `aria-invalid`, reference the alert text, and block preview/save;
  successful previews use a polite semantic output region. Dashboard tests pass
  19 files / 70 tests, API focused tests pass within the 131-test slice, both
  app typechecks pass, touched-file Biome passes, and the production dashboard
  build passed before the final accessibility association edit.
- 2026-07-30 — Live PostgreSQL browser readback now says `PostgreSQL store` and
  reports unique names for Batch transcription, Live transcription, Recap
  (LLM), and Chat (LLM). Promoting Soniox visibly changes the live fallback to
  Speechmatics; the draft was not saved and stored policy v61 remains
  unchanged. Memory-stack readback, keyboard/focus verification, and the final
  full gate remain open.
- 2026-07-30 — The 375 px pass exposed broader layout/form-system debt outside
  this focused repair. It is captured as LUM-0190/#251, synchronized Todo,
  rather than silently expanding this ticket.
- 2026-07-30 — Final live error-state readback used a synthetic 422 response:
  only the Live transcription select reported `aria-invalid=true`, its
  description referenced both capability help and `routing-errors`, and the
  alert exposed the descriptive duplicate-fallback problem. The draft was
  cancelled without a policy write.
- 2026-07-30 — The first uninterrupted full repository gate passes: 30/30
  agent-contract tests, Biome over 709 files, 14/14 typecheck tasks, 1,797
  Vitest tests with one intentional skip, Rust format/Clippy, and 965/965
  executed Rust tests with nine intentional skips. The post-edit dashboard
  production build passes over 273 modules with the existing large-chunk
  warning; privacy, all 188 ticket issue/status checks, all 25 rule entrypoints,
  and diff check pass. This evidence append is tracked, so one final
  documentation-inclusive full gate is required before commit.
- 2026-07-30 — Frozen-tree accessibility review found that client-side chain
  validation set `aria-invalid` and referenced `routing-errors` before the
  corresponding alert existed. The page now renders the deduplicated union of
  local and server problems through one stable alert component. Server-rendered
  component tests prove a malformed initial policy exposes the alert, marks the
  affected select invalid, and associates both capability help and error text.
  The repaired dashboard suite passes 20 files / 72 tests and typecheck passes.
- 2026-07-30 — The shared server-binding successor passes the complete
  repository gate: 30/30 agent contracts, Biome over 710 files, 14/14
  typechecks, 1,816 Vitest tests with one intentional skip, Rust format/Clippy,
  and the complete native suite. This evidence append requires the final
  documentation-inclusive rerun and fresh exact-tree reviews before publication.
