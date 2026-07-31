# LUM-0195 — A narrow window clips the home surface instead of reflowing it

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #256
**Landed:**
**Related:** LUM-0190 (the same failure on the dashboard), LUM-0019 (UI/UX consistency),
LUM-0194 (accessible names on the same rows)

## Problem

Dragging the desktop window narrow, or zooming to 200%, does not reflow the home surface — it
clips it. At a 375 px viewport the greeting was cut mid-word, two of the four Voices Library
tiles were sliced in half ("SESSIO…", "SPEAK…", "20:4…"), and the page grew a horizontal
scrollbar. The meeting title in each session row was squeezed down to a **single letter** while
"4 voices 32:00 Oct 9, 2025" kept its full width — the least important field winning against the
one a user is actually scanning for.

Measured in the running frontend rather than eyeballed. Six containers overflowed their box, the
worst by 167 px:

| container | client width | scroll width | overflow |
| --- | --- | --- | --- |
| `flex h-full flex-col overflow-y-auto px-8 …` | 263 px | 398 px | 135 px |
| `grid gap-4 lg:grid-cols-3` | 199 px | 366 px | 167 px |

Two causes, both ordinary:

1. **32 px of fixed horizontal padding.** Comfortable on a normal window, punishing on a narrow
   one — it left 263 px for content that wanted 366.
2. **Grid children default to `min-width: auto`,** so they refuse to shrink below their content
   and the row overflows instead of wrapping. This is the classic grid trap and it is why the
   greeting clipped rather than reflowing.

200% zoom halves the usable width, and WCAG 2.2 reflow (1.4.10) expects content to work at an
equivalent of 320 px, so this is a real state rather than a hypothetical one.

## Goals

- The home surface reflows at a narrow window instead of clipping or scrolling sideways.
- The meeting title keeps priority over its metadata when space is short.

## Non-goals

- Redesigning the bento layout or making the desktop app responsive as a whole. This ticket fixes
  the measured overflow on one surface; other surfaces are unmeasured.

## Scope

`apps/desktop/src/pages/Home.tsx`. Out of scope: every other page, and the dashboard (LUM-0190).

## Acceptance criteria

1. At a 375 px viewport, no container overflows its box except deliberate `truncate` ellipsis.
2. The session title renders its full text to assistive technology and ellipsises rather than
   collapsing to a single character.
3. No visual change at normal window widths.

## Verification

- DOM scan of the running frontend for `scrollWidth > clientWidth` at 375 px
- `pnpm verify`

## Risks / edge cases

- Hiding the date at narrow widths removes information. It stays in the accessible name, so
  screen-reader users lose nothing; sighted users on a narrow window trade the least important
  field for a readable title.

## Notes / updates

- 2026-07-31 — Found and fixed inside one observation loop while running the desktop frontend in a
  browser through `devBrowserMock`. The fix preceded this ticket, which inverts the usual
  ticket-first order; recording that plainly rather than back-dating the sequence. Result measured
  in the same running app: overflowing containers went from **6 (worst 167 px) to 1 (12 px, an
  intentional `truncate`)**, and session titles went from a single rendered letter to their full
  text.
