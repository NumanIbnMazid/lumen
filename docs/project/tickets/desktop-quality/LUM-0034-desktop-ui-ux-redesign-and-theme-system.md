# LUM-0034 — Desktop UI/UX redesign and theme system

**Status:** In Progress (themes built; phase B IA design done; phases C–F build remain)  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The current app does not meet the desired professional product quality. Desktop IA, live meeting UX, speaker repair, settings, and all themes need a cohesive redesign.

## Goals

- Redesign desktop information architecture.
- Implement token-driven Midnight, Eclipse, and Daybreak themes.
- Create Live Meeting, Meetings Library, Speaker Studio, Automations, and Settings surfaces.
- Retire or reconcile conflicting current setup.

## Non-goals

- Mobile app implementation.
- Vendor benchmark implementation except surfaces needed to expose decisions.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Redesign desktop information architecture.
- Implement token-driven Midnight, Eclipse, and Daybreak themes.
- Create Live Meeting, Meetings Library, Speaker Studio, Automations, and Settings surfaces.
- Retire or reconcile conflicting current setup.

### Out of scope

- Mobile app implementation.
- Vendor benchmark implementation except surfaces needed to expose decisions.

## Implementation plan

- `apps/desktop/src/*` — React app routes/components.
- `packages/ui/src/*` — tokens/components.
- `apps/desktop/src-tauri/*` — window/state integration only as needed.
- `briefs/0009-app-redesign.md` — supersede/update.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] All new colors use `--lumen-*` tokens.
- [ ] Navigation works across redesigned surfaces.
- [ ] Live meeting UX handles active/idle states.
- [ ] Speaker repair UX supports reassign/merge/split flows at design level.
- [ ] Design review screenshots are captured before marking done.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Coverage verification (decision 2b87adaf): the THEME SYSTEM goal is ALREADY BUILT —
  `packages/ui/src/tokens.ts` (glass aesthetic + 8 accent colors) and desktop
  `useTheme`/`documentTheme` with `system|midnight|eclipse|daybreak` keys (Phase A/A.5 work).
  Remaining scope = information architecture + the five surfaces (Live Meeting, Meetings Library,
  Speaker Studio, Automations, Settings) — phases B–F. This is the active next phase after the
  paid-path spine; run `/plan-design-review` on the surface plan before implementation, and keep
  copy multilingual-first (decision 53c773e8). Status Todo → Ready.
- 2026-07-06 — Phase B DONE (devkit loop, decision 2026-07-06 design pass): five-surface IA design
  doc at docs/project/redesign/desktop-ia-design.md — Live Meeting / Meetings Library / Speaker
  Studio / Automations / Settings, each with job/reuse-map/deep-dive-UX-requirements/states, plus
  the phase C-F build sequence. Key call: re-IA reusing existing components under new routes (NOT a
  rewrite). Phase C = nav shell + five routes + surface scaffolds (first buildable slice). Status
  Ready → In Progress.
- 2026-07-06 — Phase C DONE (devkit loop, commit 352e730): five-surface nav shell — Sidebar reshaped
  to Live/Meetings/Speakers/Automations/Settings (exported NAV_DESTINATIONS), existing route paths
  kept + new-IA aliases added + /automations scaffold with empty state. 361 desktop tests pass.
  Next: phase D Live Meeting surface (language chip first).
- 2026-07-06 — Phase D (start, devkit loop, commit 5a4429b): LanguageChip built — languageLabel()
  helper + read-only chip surfacing the detected language for auto ("Auto · Bengali"). 367 desktop
  tests. Next: place it on session detail + thread detectedLanguage from the LUM-0051 batch response.
