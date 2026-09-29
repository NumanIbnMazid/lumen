# LUM-0297 — Live captions honour a screen reader's scrolling while people speak

**Status:** Todo
**Issue:** #433
**Created:** 2026-09-27
**Updated:** 2026-09-27
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0294, LUM-0134

## Problem

Live captions follow the newest line, and they stop following only when the reader scrolls up
(LUM-0294). They recognise the reader by the input behind a scroll: trackpad or wheel, scroll keys,
the scrollbar, touch. A screen reader such as VoiceOver scrolls with no input event the page can
see. While the caption list is changing — somebody is speaking — such a scroll looks exactly like
the list moving under its own weight, and the captions put the view back on the newest line.

So a VoiceOver user cannot stay on an earlier caption while a meeting is in progress, however far
they scroll. On a quiet list the scroll is honoured once it is 96 px or more from the bottom (a
shorter one leaves the follow on, and the next caption pulls the view back), and the saved
transcript is unaffected.

The main window is worse once a session passes 200 lines: it then draws only the rows near the view,
so scrolling itself adds and removes rows and the list never counts as quiet. Measured in a test
(nobody speaking, one 150 px scroll with no input): with 30 lines the reader stays where they
scrolled; with 260 lines the view is put back on the newest line.

## Goals

A screen-reader user can read earlier live captions without being pulled back, and the layout
moves that LUM-0294 fixed still never stop the follow.

## Scope

### In scope

- A way to tell a screen-reader scroll from a layout move in the three live caption panes. One
  option from the LUM-0294 review: honour a scroll with no input that is larger than any layout
  move can produce (measured moves were 22–165 px), for example more than max(200 px, 0.75 × the
  pane's height). Another: listen for the accessibility focus moving into the list.
- Long sessions in the main window: row changes caused by the reader's own scrolling (the
  virtualized window moving) must not count as the list changing.

### Out of scope

- Everything else about following the newest line (LUM-0294).

## Plan

1. Measure how VoiceOver scrolls the caption pane on macOS: which events fire, and how far.
2. Choose the rule, with tests at the size of the largest measured layout move.
3. Verify with VoiceOver on in the watched lane.

## Acceptance criteria

1. With VoiceOver on, a reader can move to and stay on a caption from earlier in the meeting while
   captions keep arriving.
2. None of the LUM-0294 tests regress, and a native run with nobody touching the window still shows
   no unpin.

## Verification

Unit tests in `apps/desktop/src/lib/liveTailPin.test.tsx`; a watched native run with VoiceOver on.

## Notes

2026-09-27 — Opened from the second independent review of LUM-0294 (finding 3). Capabilities: none
selected yet.

2026-09-27 — The LUM-0294 re-review corrected the quiet-list sentence above and added the
long-session case.
