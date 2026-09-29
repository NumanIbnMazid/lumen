# LUM-0295 — Name the first speakers within seconds, not half a minute

**Status:** In Review
**Issue:** #430
**Created:** 2026-09-26
**Updated:** 2026-09-30
**Landed:** commit ce89f0e117971a53674ec3c6aa6bdf95d4029f8b (PR #434)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287, LUM-0292, LUM-0294

## Problem

In the real app on 2026-09-26 (native run 4: the registered five-voice fixture played as the
microphone, Speechmatics, nobody enrolled), no caption line had a speaker until 25 seconds into the
meeting. Every line before that waited 6–25 seconds and then all of them were named at once. A
second stall came later: lines spoken between 39 s and 60 s waited 16–25 seconds and were again
named together. Between the stalls, a new line was named in about 1.5 seconds, which matches the
headless measurement recorded for LUM-0287.

So for the first half-minute of a meeting, and in bursts after that, the reader sees only
"Unknown speaker".

The run used a debug build, so the same fixture was run again in an optimized build (native run 5):
the first names still arrived 27 seconds in. The delay is not build speed.

**Measured cause: two defects, both in how the captions read the backend.** Replaying run 5's
exact lines, arrival times and turns offline through the same speaker attributor names a new line in
0.85 s (median; 1.9 s at the 90th percentile), with 92.7% of speech correct and five speakers for five
voices. So the engine decides quickly; its answers did not reach the screen.

1. **The recording window never polled** (the 25 s). The live captions pick up names through a poll
   every 400 ms. The recording window is built hidden at launch, so its poll was requested while
   hidden, recorded as running although no timer started, and the request made when the window was
   shown matched that record and did nothing. Names reached that window only when an unrelated
   relabel forced a full refresh — the bursts at 27 s and 49 s in run 5 each coincide with one. Run 6
   (with only the second fix below) still showed first names at 26 s, and the saved database showed
   the backend had named early lines 0.2–3 s after they arrived, which isolated this cause.
2. **A poll could skip a name.** The backend stamps a speaker change just before it takes the
   transcript's write lock, while a new line is stamped inside it, so a poll can return a newer line
   before a name stamped a moment earlier lands. The poll then read on from past that name and never
   saw it.

## Goals

The first speaker is named within a few seconds of having said enough to recognise, and a live
line never waits more than a few seconds for its speaker, in a build that performs like the shipped
one.

## Scope

### In scope

- Live captions pick up every speaker change the backend has made — first names included — within
  about a second, without re-reading the whole transcript.
- Measured natively in an optimized development build on the registered fixture.

### Out of scope

- How captions are laid out while they wait (LUM-0294).
- Where turns begin and end (LUM-0292), unless the measurement shows that is the cause.

## Plan (as shipped)

- `apps/desktop/src/hooks/useTranscript.ts`, `setPollInterval`: record a poll interval only when its
  timer is actually running, so a window that is shown after being built hidden starts its poll.
- Same file, `pollDelta`: while captions are live, read from 2 s below the newest cursor
  (`LIVE_READ_OVERLAP_MS`), which covers the stamp-before-lock gap; the overlap's rows merge as
  no-ops, so nothing re-renders. Saved transcripts keep reading from the newest cursor.
- No new reads on "speakers changed" and no coalescing were needed: the 400 ms live poll already
  existed, it just never ran in the recording window.
- Rejected: sending "speaker heal" on every attributor pass. That makes the captions re-read the
  whole transcript every second, a cost that grows with the meeting.
- Tests in `useTranscript.liveReadCursor.test.tsx`, each on its own meeting: a name stamped just
  before a newer line a poll already returned is shown on the next poll; a saved transcript polls
  from exactly its newest cursor; a window built hidden starts its live poll when shown.

## Acceptance criteria

1. On the registered fixture in an optimized build with nobody enrolled, the live captions show a
   line's speaker within 3 s of the backend deciding it, and the first names of the meeting appear
   within 10 s of the start. **Status:** the first half is met (run 7: a line's speaker showed a
   median 1.8 s after the line appeared, 3.1 s at the 90th percentile, 6.5 s at worst, against about
   25 s before). The second half is not: in run 7 the first speaker still read "Unknown speaker" for
   about 14 s, because the transcript's speaker roster keeps a new group provisional until it passes
   its evidence bars — a separate rule, carried forward in LUM-0299.
2. No full-transcript re-read per attributor pass; unchanged lines keep their rendered objects.
3. Existing transcript-store tests pass.

## Verification

Focused vitest on the transcript store; desktop suite; native interactive run with per-line
timing (temporary logging, never committed).

## Notes

2026-09-26 — Opened from LUM-0287's native acceptance (run journal entry 16:50Z). Capabilities:
none selected yet.

2026-09-26 — Root cause measured (run journal 17:35Z). In Progress on branch
`fix/lum-0295-live-names-arrive`, stacked on LUM-0294's branch. Capabilities: no skill loaded
(a change inside an existing store); the same independent reviewer process as LUM-0294.

2026-09-26 — Native runs 6 and 7 (optimized build, fixture, nobody enrolled). Run 6 had only the
read-cursor change: first names still at 26 s, while the saved database showed the backend had named
early lines 0.2–3 s after they arrived — isolating the hidden-window poll. Run 7 had both changes:
zero follow losses; 37 lines named, a median 1.8 s after appearing, 90th percentile 3.1 s, worst
6.5 s; the poll log shows names applied every ~0.4 s. Run 8 (with LUM-0296's stricter naming rules)
named lines a median 4.0 s after appearing, by design.

2026-09-30 — Independent review (third reviewer, `findings/reviewer-lum-0295-20260929.md` in the run
directory): changes required, tests and text only. Fixed: the first test now models the real race
(the pushed line carries no cursor, a poll returns the newer line, then the name lands stamped
before it) and fails on the old code and with the overlap removed; each test runs on its own
meeting, the saved-cursor test asserts the exact cursor, and the hidden-window test asserts the name
is absent before the window is shown; the redundant second cursor was removed and the comments name
the real race; this ticket and the runbook now describe what shipped. Each rewritten test was shown
to fail against the change it guards. First-name criterion carried to LUM-0299.

2026-09-29 — Landed on main as commit ce89f0e1 (PR #434) under the recorded local-verification
protocol: clean-commit `pnpm ci:parity` passed at the verified head, whose tree the squash commit
matches, after the independent review and its delta check (approve with nits, both addressed). In
Review; the first-name criterion continues in LUM-0299.
