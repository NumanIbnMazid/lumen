# LUM-0306 — Naming an unnamed speaker from one of their lines takes one step

**Status:** In Review
**Issue:** #460
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:** commit 58c979e3452d5079c837786786337b53604b5a29 (PR #461)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Related:** LUM-0302, LUM-0101

## Problem

Naming a speaker nobody has named yet ("Speaker 3") from one of their transcript lines takes two
steps. The line's speaker picker opens with "Apply to every line from Speaker 3" ticked (LUM-0302),
the reader types a name and presses Enter or Save, and a warning then asks them to confirm that the
change rewrites every line of that speaker. Naming the same speaker from their chip at the top of the
transcript is already one step. The owner decided on 2026-09-30 that a brand-new name for an
unnamed speaker should not ask.

## Goals

A brand-new name typed for an unnamed speaker, with "Apply to every line" ticked, names that speaker
on every line at once, as the chip does.

## Scope

### In scope

- `apps/desktop/src/components/SpeakerQuickPicker.tsx`: in line scope with "Apply to every line"
  ticked, a typed name that belongs to nobody else, for a speaker that has no name yet, commits the
  rename without the confirmation banner, and announces it like any other correction.
- Tests in `SpeakerQuickPicker.interaction.test.tsx`; the runbook's speaker-correction section.

### Out of scope

- Everything that still asks first: moving lines to a person already in the meeting or the voice
  library (picking an option), a typed name that belongs to another speaker or profile (the identity
  merge confirmation, LUM-0101 SC2), and renaming a speaker who already has a name from a line.
- The picker's layout and the chip's rename field.

## Plan

1. Decide "unnamed" from the speaker the line wears, with the same test the transcript uses to tick
   "Apply to every line" by default.
2. Change `submitDraft`: skip `requestTarget` for that case and call the rename directly.
3. Tests: one step for an unnamed speaker; the confirmation kept for a named speaker, for picking a
   person, and for a colliding name.

## Acceptance criteria

1. On a line of an unnamed speaker, with "Apply to every line" ticked, typing a new name and pressing
   Enter or Save names them on every line with no confirmation, and the change is announced.
2. The confirmation still appears for a named speaker's line, for picking an existing person, and
   for a name that already belongs to someone else.
3. Existing picker tests pass, updated only where they pinned the old behaviour for an unnamed
   speaker.

## Verification

Focused picker tests, the desktop suite, the browser design-QA lane in Daybreak and Midnight,
`pnpm ci:parity` before merge, and an independent review.

## Notes

2026-09-30 — Opened from the owner's decision of 2026-09-30 ("Skip it": one step, the same as the
chip; moving lines to an existing person still asks first). The confirmation came from an
independent review on 2026-08-13 that found a typed name renamed every line with no signal at all;
the announcement that now follows every correction answers that concern, and the reader chose "every
line" by leaving the box ticked. Capabilities: no skill loaded (a small change in an established
component); an independent reviewer before merge.

2026-09-30 — Implemented: `SpeakerQuickPicker` skips the every-line confirmation for a typed name
that belongs to nobody else when the line's speaker has no name yet, and dispatches the same
rename the confirmation would (`applyTarget` with a new name), announced as "Speaker corrected on
every line from Speaker N." Tests: one step for an unnamed speaker by Enter and by Save; the
confirmation kept for a named speaker (Enter and Save) and for a colliding name; the box unticked
still names one line. Undo check: without the change both one-step tests fail. Desktop suite 2027
passed, 76 skipped; typecheck clean. Browser design-QA lane (Vite + dev bridge, synthetic meeting,
960x640, Daybreak and Midnight): line 6 of the unnamed Speaker 3 opened with every line ticked;
a typed name and Enter closed the picker with no confirmation and the announcement above; a named
speaker's line with the box ticked still showed "This changes every line from Rashid Khan … Move
every line". Runbook Part III §6 item 4 updated.

2026-09-30 — Review (findings/reviewer-pr461-20260930.md in the run directory): approve with nits.
The one-step rule also covered a provisional "Unknown speaker" voice when the reader ticked the
box by hand; it now uses exactly the test the transcript uses to tick the box by default (a
numbered voice with no name, not provisional), and a test pins that a provisional voice still asks
(undo check: with the broader rule it fails). The branch is rebased onto main after #455.

2026-09-30 — PR #461 landed on main as commit 58c979e3 under the recorded local-verification
protocol (`pnpm ci:parity` passed at the verified head, whose tree the squash commit matches; the
owner's written authorization is quoted on the PR). In Review: the code is in; what remains is the
owner naming an unnamed speaker this way in a real meeting.
