# LUM-0294 — Live captions keep up with the newest line, and waiting lines stop repeating their label

**Status:** In Review
**Issue:** #429
**Created:** 2026-09-26
**Updated:** 2026-09-30
**Landed:** commit d5b100a5f28f00eeb6c0077bae0e8feb50f753cf (PR #431)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287, LUM-0230, LUM-0192, LUM-0134, LUM-0295, LUM-0297

## Problem

Found during native desktop acceptance of LUM-0287 on 2026-09-26: the real app, the registered
five-voice fixture played as the microphone, Speechmatics through the managed route.

**1. The recording window's captions stop following new lines within seconds.** About six to
eight seconds into every recording, the captions pane in the floating recording window stops
moving and shows "Jump to bottom" although nobody touched it. From then on every new caption
arrives below the visible area.

Measured cause (temporary logging in the real app, runs 3 and 4): each time a caption line is
finalised, the list is drawn twice about two milliseconds apart, and the first drawing is a little
shorter than the second. WebKit, the engine the macOS app runs on, pulls the scroll position up to
fit the shorter list. The scroll handler reads that move a moment later — after the list has grown
back — finds the view 82–106 px above the bottom, and applies its rule "96 px or more from the
bottom means the reader scrolled away". Nothing was throttled: the window was visible and drawing
60 frames a second throughout. The main window's live captions and the caption overlay use the
same rule, so they are exposed to the same mistake. Also measured: this WebKit has no CSS scroll
anchoring (`overflow-anchor`), which some comments in this code rely on.

**2. Lines still waiting for a speaker repeat their label.** Every line the speaker engine has not
yet decided prints its own "Unknown speaker" heading, its own timestamp, and then a chip that says
"Unknown speaker · 00:04" again — three rows of labels over a two-word fragment. One person talking
for several seconds before being named shows up as a stack of identical headings, which is the
"repeated names and timestamps" reported earlier.

## Goals

- Captions follow the newest line until the reader scrolls up — an upward wheel or trackpad
  scroll, an upward scroll key aimed at the page or the captions, dragging the scrollbar, touch —
  and follow again once the reader returns to the bottom or presses "Jump to bottom". The list
  changing size is never mistaken for the reader scrolling, and neither is the reader scrolling
  back down.
- In live captions, consecutive lines that nobody has decided yet sit together under one
  "Unknown speaker" heading. A line that has a speaker — or that the engine or the reader decided
  belongs to no one — never joins them.
- A chip row appears only when a line really holds more than one speaker.

## Scope

### In scope

- The captions pane of the recording window, the main window's live captions, and the caption
  overlay.
- Paragraph grouping in live captions, and the per-line chip row everywhere.
- Tests and the runbook.

### Out of scope

- The words "Unknown speaker": they stay. The owner chose them over "Identifying…" in commit
  `11d2d37` (2026-07-25), and this ticket does not reopen that.
- Grouping in saved transcripts: unchanged.
- How quickly the engine names a line (LUM-0295) and where turns begin and end (LUM-0292).

## Plan

- `apps/desktop/src/lib/liveTailPin.ts` (new): one decision shared by the three live surfaces —
  given how far the view is from the bottom, whether the reader touched a scroll input in the last
  second, and whether the list changed since the previous scroll event, decide whether captions
  keep following and whether to snap back to the bottom. A small hook records reader input that
  can move the view up (upward wheel and keys, pointer, touch, focus) and list changes (a
  `MutationObserver`); a list change also brings the newest line back while following. Every
  follow re-checks that the pane still follows at the moment it writes.
- `apps/desktop/src/windows/PulseTranscriptPanel.tsx`, `components/LiveTranscript.tsx`,
  `components/TranscriptOverlay.tsx`, `components/LiveTranscriptCaptionCore.tsx`: use it.
- `apps/desktop/src/lib/transcriptReading.ts` and `lib/transcriptParagraphs.ts`: say which lines
  are still waiting, and group consecutive waiting lines when a live lane asks for it;
  `components/LiveTranscriptPartialLayer.tsx` asks for it, including for the in-progress line.
- `apps/desktop/src/components/TranscriptOwnership.tsx` and `TranscriptSentenceRow.tsx`: no chip
  row for a line whose parts all share one speaker, named or not.
- `docs/guides/11-LIVE-DESKTOP-TESTING.md`: what an operator should see.

## Acceptance criteria

1. On the native lane with the registered fixture, the recording window's captions stay on the
   newest line for the whole recording with no operator input, and scrolling up still shows
   "Jump to bottom".
2. Automated tests: a change in the list's size with no reader input never stops following; a
   reader scroll of more than 24 px does, and is not undone by later captions or by a follow that
   was already queued; input that moves the view down (a downward wheel or its momentum, End,
   Page Down) is not a reader scroll, and neither is a key on another control; pressing
   "Jump to bottom" forgets the reader's earlier input; returning within 8 px of the bottom
   follows again; each of the three surfaces keeps following after a simulated shrink-and-grow;
   saved transcripts keep their old 8/96 px rule.
3. In live captions, consecutive waiting lines share one heading, and that heading offers no
   one-click speaker change for the whole group; each line stays correctable on its own, including
   lines joined into one printed row. A line with a speaker, a line the engine
   withdrew, and a line the reader marked unknown each keep their own heading. Saved transcripts
   group lines as before.
4. No chip row repeats the heading above it.
5. Typecheck, lint and the affected test suites pass; changed states checked in daybreak and a
   dark theme.

## Known limits

- **Screen readers while people speak.** A scroll that arrives with no input event — VoiceOver's,
  for instance — cannot be told apart from a layout move, so while the list is changing it is put
  back on the newest line. Keyboard, trackpad, scrollbar and touch scrolling are unaffected. On a
  quiet list such a scroll is honoured once it is 96 px or more from the bottom — except in the
  main window once a session passes 200 lines, where scrolling itself redraws rows and the list
  never counts as quiet. Follow-up: LUM-0297.
- **Reader checks natively.** The background replay lane sends no input events, so trackpad,
  keyboard and scrollbar behaviour in the real window needs the watched lane. Whether WebKit reports
  a press on the scrollbar itself (which the follow relies on while dragging) is not yet verified.
- **Windows.** WebView2 was not exercised.

## Verification

Focused vitest suites, then the desktop suite; `pnpm typecheck` and `pnpm lint`; a native
interactive run on the registered fixture with window screenshots; `pnpm ci:parity` before merge.

## Notes

2026-09-26 — Opened from LUM-0287's native acceptance. Evidence is in the run journal
(`.plumbline/runs/20260908-speaker-provider-continuity/journal.md`, entries 16:33Z and 16:44Z).
Capabilities: no skill loaded — the change stays inside established frontend patterns; an
independent reviewer agent (not the author) reviews before merge; the native lane uses
`scripts/agents/native-lane/`.

2026-09-27 — Two independent reviews. The first was cut off by a usage limit; its notes were fixed
in commit 81fb299a. The second found a one-click speaker change on the waiting group's heading, scroll keys
on other controls counting as the reader, reader scrolls swallowed during the follow's own 180 ms
window, a changed rule for saved transcripts, and missing tests. All fixed, each with a test that
fails on the earlier code. Native run 5 (optimized build of commit 438ef671, before these fixes) had 0
unpins over two minutes; runs 6–8 (optimized builds with LUM-0295 and LUM-0296 on top of commit 2f97e16a)
had none either.

2026-09-27 — Native run 8 ended with the recording window 35 px short of the bottom once speech
stopped: a speaker label grew the list and no caption event followed it. Every live pane now follows
the newest line on any change to its list while it is following (commit 899d1019).

2026-09-27 — Re-review of the fixes: changes required, all small, all now fixed with tests that fail
when the fix is undone. A reader who scrolled back down to the bottom could lose the follow at the
next caption, because a downward wheel, its momentum, End or Page Down counted as the reader
leaving — only input that can move the view up counts now. A follow queued just before a reader's
scroll could still pull the reader back — every follow now re-checks at the moment it writes. A
wheel from just before "Jump to bottom" was pressed could undo the jump — the press now forgets it.
Lines joined into one printed row while waiting for a speaker had no speaker control when they
carried no ownership detail — "Correct a part" now lists each of them. A pointer released with the
view on the newest line (a click on a caption, the scrollbar dragged back down) no longer counts as
the reader leaving. The recording window's and the overlay's own wheel handlers duplicated the
scroll rule and were removed; the main window keeps its handler, which only changes what saved
transcripts do, and it now has a test.

2026-09-27 — Native run 9 (optimized build of commit 5dc88952, background replay lane, registered
fixture, Speechmatics): 100 s with nobody touching the window, 55 two-second samples, never a follow
loss, and the view ended exactly on the newest line once speech stopped. The reader checks with
real input (trackpad, keys, scrollbar, the pill) are scripted for the watched lane and run when the
machine is free; results go here.

2026-09-27 — Independent review of the fixes: approve with nits, no regression against main. Fixed
from it: a touch now counts only when it drags the view up, so a swipe back down to the newest line
keeps the follow (touchscreens; a Mac trackpad sends wheel events). LUM-0297's example now uses a
scroll that shows the difference.

2026-09-29 — Landed on main as commit d5b100a5 (PR #431) under the recorded local-verification
protocol: clean-commit `pnpm ci:parity` passed at the verified head, whose tree the squash commit
matches, after three independent reviews. In Review until the reader checks with real input run in
the watched lane.

2026-09-30 — Follow-up from native run 9: a plain click on a caption (for example to change its
speaker) counted as the reader holding the list, so a caption committed during the click moved the
view and stopped the follow. A press now counts as reader scrolling only on the list itself (its
scrollbar) or once it drags 4 px (a text selection carries the view along). Two tests fail on the
code before the fix. Branch `fix/lum-0294-caption-click-follow`.

2026-09-30 — Independent review of that follow-up: approve with nits. Also fixed: a click on the
list's empty padding (for example the strip under the newest line) no longer counts as a scrollbar
press — only a press right of the list's content box does, which a WebKit probe confirmed is where
the scrollbar's presses land; a click that moves focus into a list the focus rescue made focusable
no longer counts; and tests pin that a released or lost press is forgotten. Still open: a keyboard
speaker change hands focus back into the list when its picker closes, which counts as reader input
for one second.
