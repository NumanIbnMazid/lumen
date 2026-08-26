# LUM-0194 — Screen readers hear transcript and session rows as one run-on word

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #255
**Landed:**
**Related:** LUM-0134 (voice tags on unnamed live speakers), LUM-0164 (live-transcript
accessibility), LUM-0190 (dashboard narrow-width and form accessibility)

## Problem

A live caption row is built from separate pieces — a timestamp, a speaker marker, the speaker's
name, an "auto-corrected" marker — laid out side by side with CSS. Nothing separates them in the
markup, so the accessible name concatenates with no spaces. A screen reader announces a caption row
as:

```
00:08?Unknown speakerAuto-corrected:
```

and a session row on the Live home as:

```
Weekly product sync4 voices32:00Oct 9, 2025
```

Sighted users see tidy columns. Anyone using a screen reader hears "sync4", "voices32",
"speakerAuto-corrected" — the words of two different fields fused into one. It is not a cosmetic
issue: the meeting title runs into the voice count, and the speaker's name runs into a status
marker, so neither field can be read reliably.

Observed directly in the running desktop frontend, and reproduced across all three session rows and
the live caption rows with a DOM scan. Both places have no `aria-label`, so the browser computes
the name from children that meet with no whitespace.

## Goals

- Every transcript and session row reads as distinct fields, in a sensible order, to a screen
  reader.
- No visual change: the fix is in what assistive technology receives, not in layout.

## Non-goals

- Redesigning the row layout or the speaker chrome.
- The unrelated question of whether unnamed speakers should be distinguishable by more than colour
  (LUM-0134), or whether the auto-corrected marker appears too often — both need real-data
  confirmation and are not this ticket.

## Scope

In scope: `apps/desktop/src/components/TranscriptSentenceRow.tsx` and the Live home session-row
component. Out of scope: everything else.

## Acceptance criteria

1. The accessible name of a caption row separates timestamp, speaker and any marker.
2. The accessible name of a session row separates title, voice count, duration and date.
3. A regression test asserts the separation and fails without the fix.
4. No visual regression: the rendered layout is unchanged.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify` before publication
- Re-scan the running frontend for run-together accessible names

## Risks / edge cases

- Adding visible separators would change the design; the fix must be invisible to sighted users.

## Notes / updates

- 2026-07-31 — Found by running the desktop frontend in a browser through `devBrowserMock` and
  reading the accessibility tree and DOM directly, during the live-caption UI pass for LUM-0191.
  Two other observations from the same pass were deliberately **not** filed because they could not
  be separated from mock fixture behaviour: every caption row showing "Unknown speaker"
  distinguished only by colour, and the "Auto-corrected" marker appearing on many rows.
