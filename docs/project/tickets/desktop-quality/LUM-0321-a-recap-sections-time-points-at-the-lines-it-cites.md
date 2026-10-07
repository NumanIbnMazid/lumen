# LUM-0321: A recap section's time points at the lines it cites

**Status:** Todo
**Issue:** #504
**Created:** 2026-10-07
**Updated:** 2026-10-07
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P3
**Type:** bug
**Related:** LUM-0317, LUM-0316, LUM-0298

## Problem

A recap section carries a start and an end time, which the app uses to jump to that part of the
meeting. The recap model often returns times past the meeting's end. In 71 saved recaps of a public
17.5-minute meeting (AMI ES2004a, the app's managed recap request), 144 of 468 section times (31%)
were past the end, some by more than half an hour, and 51 key timestamps were too. Today the app
clamps such a section time to the meeting's last second (`normalize_anchor_time_s`), so the section
points at the end of the meeting, and leaves such key timestamps out (LUM-0317). On a 22-minute live
test that left a recap with no key timestamps at all.

Each section's points already cite transcript moments as `[mm:ss]`, and the app checks those
citations against the transcript. Of the 99 saved sections with a time past the end, 77 carry
citations, all inside the meeting.

**User impact today:** none visible. Section times are saved and synced, but no screen shows them and
no feature uses them yet (the recap tab passes them to the editor, which does not render them; the
dashboard does not read them). The citations inside the recap text, which readers see, are already
checked against the transcript. The wrong times matter once a feature shows or uses them (for example
a "jump to this moment" control or an export).

## Goals

A recap section's time points at the discussion it summarises.

## Scope

### In scope

- When a section's start or end is past the meeting's end, take both from the section's own checked
  citations (the first cited moment and the last); with no citation, leave the bad bound out rather
  than pointing at the end.
- Code in `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs`, with tests; measured on the saved
  recap answers.

### Out of scope

- The prompt wording (LUM-0316 measured two wordings; neither passed), the model choice, and key
  timestamps, which have no citations to fall back on and stay left out.

## Acceptance criteria

1. A section whose time is past the meeting's end, and that cites moments, points at its first cited
   moment and ends at its last.
2. Sections whose times are inside the meeting are unchanged.
3. On the saved recap answers, no section points at the meeting's last second unless it cites that
   moment.

## Verification

Replay of the saved recap answers through the app's repair code (run-local), focused tests with undo
checks, an independent review, CI.

## Notes

2026-10-07: Opened under the owner's unattended delegation after the live tests of three whole
public meetings showed recap times past the meeting's end in every one, and the saved recap answers
showed it in 31% of section times.
