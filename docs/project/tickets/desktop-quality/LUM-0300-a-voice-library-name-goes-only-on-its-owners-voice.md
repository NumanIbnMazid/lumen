# LUM-0300 — A voice-library name goes only on its owner's voice

**Status:** Todo
**Issue:** #438
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Related:** LUM-0287, LUM-0292, LUM-0299, LUM-0245

## Problem

A real meeting reported on 2026-09-29 (four or more people, few of them in the voice library)
"identif[ied] wrong speaker as one speaker from library but the voice is not that speaker's": a
person's lines carried the name of someone in the library who was not speaking. That meeting ran an
older build (commit 3b1a3f0f, before the live redesign), but the current code has the same failure
on record:

- Headless real-vendor runs with a held-out library (LUM-0287, 2026-09-05/06): an unfamiliar voice
  received an enrolled person's name for 2.2–3.5 s live and 5.6–6.0 s in the saved transcript.
- One of six paid Speechmatics runs of the live redesign showed the unenrolled control voice under an
  enrolled person's name (LUM-0292).

In a meeting where most people are not enrolled, every unenrolled voice is another chance for this.
A wrong name is worse than no name: the reader believes it, and then has to find and fix it by hand —
which is what happened during that meeting.

## Goals

- A library name appears on a line only when the voice matches that person decisively; otherwise the
  line gets an anonymous label ("Speaker 3") that the reader can name.
- An unenrolled voice is never shown under an enrolled person's name.
- Enrolled people are still named about as quickly and as often as today.

## Scope

### In scope

- The decision that names a live or saved group from the enrolled library: cohort-normalised scores,
  the margin over the next candidate, and agreement across passes
  (`apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs`, `library_match.rs`,
  `library_recognition.rs`, `reference_cohort.rs`, and the live display rules in
  `live_rows/stable_ids.rs`).
- Measurement with a partial library — some voices enrolled, others not — on the offline benchmark,
  the registered held-out fixture (it has an unseen control voice), and a read-only replay of the
  reported 2026-09-29 meeting, where the manual corrections made live away from a library name mark
  likely false names (owner-approved; counts only, nothing published).

### Out of scope

- How fast a new voice gets its own label: LUM-0299.
- Where turns begin and end: LUM-0292.
- The voice-library and enrolment screens (the UX pass).

## Plan

1. Measure per voice: seconds an unenrolled voice spends under an enrolled name (false name), and
   seconds an enrolled voice spends unnamed or under another enrolled name, live and saved.
2. Examine the scores behind each false name against those behind correct names at the moment the
   name was shown, and choose a rule that separates them — measured, never a raw-cosine threshold.
3. Implement with regression tests that fail before the fix; confirm on the benchmark and natively.

## Acceptance criteria

1. On the benchmark with a partial library, time an unenrolled voice spends under an enrolled name
   falls to zero on the registered fixture legs and by at least 80% overall.
2. Correctly named time for enrolled voices falls by no more than 2 points on any leg.
3. The reported meeting's replay shows fewer library names on lines corrected away from them by hand
   (counts only).

## Verification

`live_rows::eval` and saved-row benchmark legs with a partial library; focused Rust suites; the
speaker-harness legs; a native run with part of the fixture's voices enrolled; independent review.

## Notes

2026-09-30 — Opened from the 2026-09-29 real-meeting report and the LUM-0287/LUM-0292 measurements.
Capabilities: none selected yet; the offline evaluator, an implementer and an independent reviewer
are expected, as for LUM-0296.
