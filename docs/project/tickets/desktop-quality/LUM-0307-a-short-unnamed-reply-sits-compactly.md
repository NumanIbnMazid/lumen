# LUM-0307 — A short unnamed reply sits compactly in the transcript

**Status:** In Review
**Issue:** #462
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:** commit 42e5811af5be63dad27ff7fd9823f4bf630c5fab (PR #463)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Related:** LUM-0305, LUM-0302, LUM-0294

## Problem

A one- or two-word reply that no speaker was found for ("Yes.", "Thank you.") takes a whole
paragraph of its own: an "Unknown speaker" heading row over a one-word line. Real meetings are full
of these (LUM-0305 measured 4.7–5.9% of the AMI meeting's lines never named, mostly short rows), so
a transcript can read as a column of "Unknown speaker" headings. The owner decided on 2026-09-30
that, until LUM-0305 names such replies, an unnamed short reply should show compactly inside the
flow with a quiet unknown marker, instead of as its own "Unknown speaker" block.

## Goals

- An unnamed reply of one or two words takes one quiet row, not a heading and a line.
- It stays honestly unnamed: never shown under a neighbour's name, never merged into a neighbour's
  paragraph, and still correctable by hand.

## Scope

### In scope

- The transcript paragraph (`apps/desktop/src/components/TranscriptParagraph.tsx`) and its styles
  (`index.css`): a one-line paragraph with no speaker whose words number at most two renders its
  heading for screen readers only, and its line in a muted style with a small unknown marker.
- Every surface that renders transcript paragraphs (saved meeting, Audio tab, live panes), so they
  read the same.
- Tests and the runbook's transcript section.

### Out of scope

- Naming the replies (LUM-0305).
- Lines still waiting for a speaker in a live pane (LUM-0294 groups those under one heading).
- Longer unnamed lines, which keep their heading.

## Plan

1. Decide "short and unnamed" from the paragraph model: one line, no owner, not waiting, at most two
   words.
2. Render: heading `sr-only` (the article keeps its accessible name), the line muted with a marker,
   the line's own change-speaker action unchanged.
3. Tests for the rule's edges (two words vs three, named vs unnamed, waiting vs settled, a
   continuation after the reply); CSS pins; browser QA in Daybreak and Midnight at 960×640 and in
   the 380 px recording window.

## Acceptance criteria

1. On a transcript with unnamed one- and two-word replies between named paragraphs, each reply
   takes one row with a visible unknown marker, and no "Unknown speaker" heading row is shown for it.
2. A screen reader still hears "Unknown speaker" for the reply, and its change-speaker action still
   opens the picker.
3. Three-word or longer unnamed lines, named lines, and waiting live lines look as before.
4. Daybreak and one dark theme checked (marker, muted text, hover and focus of the line's actions).

## Verification

Focused component tests; the desktop suite; the browser design-QA lane; `pnpm ci:parity`; an
independent review.

## Notes

2026-09-30 — Opened from the owner's decision of 2026-09-30 ("Yes, show compactly": less clutter;
the reply stays honestly unnamed and can still be fixed by hand), LUM-0305's presentation option,
which that ticket left out of its own scope. Capabilities: no skill loaded (a presentation change in
the established transcript components, under `.rules/lumen-theming.mdc`); an independent reviewer
before merge.

2026-09-30 — Implemented: `isBriefUnnamedReply` (`lib/transcriptParagraphs.ts`) marks a one-line
paragraph with no owner at all whose text is at most two words and 24 characters; `TranscriptParagraph`
then renders its heading for screen readers only (no control inside it) and adds
`lumen-transcript-paragraph-row--brief-reply`, whose styles (`index.css`, theme tokens only) mute
the line and draw a small dashed ? marker as decoration (empty alternative text). The streaming tail
is left alone. Tests: the rule's edges (one and two words, three words, a long run of characters
without spaces, empty, a named line, a named slice, a live waiting group, a reply between two named
paragraphs), the component (quiet row, screen-reader heading, the line's own action kept, a
three-word line keeps its heading) and CSS pins. Undo check: without the component change its test
fails. Desktop suite 2033 passed, 76 skipped; typecheck and lint clean. Browser design-QA lane
(Vite + dev bridge, the synthetic meeting with two QA-only unnamed replies given turn keys, as
saved meetings have — a temporary mock patch, not committed; 960x640, Daybreak and Midnight): each
reply took one 27 px row instead of a 59 px block, read "Unknown speaker" as its accessible name,
showed the marker and muted text, and its change-speaker action appeared on hover and focus.
Runbook Part III §1 (live speaker names) says how such a reply reads.

2026-09-30 — Review (findings/reviewer-pr463-20260930.md): changes required, all taken. The ? marker
was too faint (2.99:1 in Daybreak, its ring ~1.2:1) and would vanish on WebKit before Safari 17.4;
it now uses the secondary text colour for the glyph and its dashed ring (measured by the reviewer
at 5.0–9.8:1 across the four themes), with a plain `content: "?"` first for older WebKit. A speaker
who talks again right after a brief reply has their name printed again (the paragraph after it is
no longer a continuation), so the reply cannot read as their own line. Words are counted with the
platform's word segmentation (`Intl.Segmenter`), so a sentence in a script without spaces is not
one word. The streaming-tail guard is tested. Runbook wording matches the screen and notes the live
collapse about 3 s after a reply appears. Undo checks: the continuation rule and the tail guard each
fail a test when removed. Desktop suite 2035 passed, 76 skipped. Browser lane (QA-only mock patch,
not committed): the reprinted name and the stronger marker in both themes.

2026-09-30 — Delta check (changes required, small): the reprint rule did not reach the newest live
line, which the live panes project on its own, so its name popped in only when the next line
arrived. `appendTailParagraph` now applies the same rule; a live test on Home, the overlay, Pulse and
the saved view pins it (undo: the three live surfaces fail). Runbook: while a reply is still waiting,
the name appears as it settles. Desktop suite passes.

2026-09-30 — PR #463's change landed on main as commit 42e5811a under the recorded
local-verification protocol (`pnpm ci:parity` passed at the verified head, whose tree the commit
matches; the owner's written authorization is quoted on the PR). GitHub answered the merge request
with an error after writing the commit and never marked the pull request merged, so it was closed by
hand with a note. In Review: what remains is the owner seeing short replies in a real meeting.
