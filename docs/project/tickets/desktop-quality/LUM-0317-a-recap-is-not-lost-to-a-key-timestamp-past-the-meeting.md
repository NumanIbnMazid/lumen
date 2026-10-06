# LUM-0317 — A recap is not lost to a key timestamp past the meeting

**Status:** In Progress
**Issue:** #491
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0298, LUM-0316, LUM-0172

## Problem

A recap lists key timestamps: moments a reader can jump to. The desktop
(`apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs`) refuses the whole recap when any of them
is empty or points past the end of the captured meeting ("a key timestamp is empty or outside the
captured meeting"), and gives the model one repair. On a real meeting the model often writes key
timestamps past the end (for example 1260 or 1580 s in a 1050 s meeting, from writing minutes and
seconds as digits), and the repair rarely fixes them.

Measured for LUM-0316 on the public AMI ES2004a meeting (17 min) at the managed setting, through
the desktop's whole repair pipeline: 3 of 10 recaps lost with today's prompt, and every lost recap
(7 of 7 across both prompts tried) had key timestamps past the meeting; in 6 of 7 the repair still
had them or added another fault.

**User impact:** the recap fails after a real meeting ("Recap remained invalid after one bounded
repair attempt"), the owner's main recap complaint; the extra repair call also makes recaps slower.

## Goals

A recap is never lost to a bad key timestamp: the bad entry goes, the recap stays.

## Scope

### In scope

- Leave out a key timestamp that is empty, not a number, before the start, or past the captured
  meeting, instead of refusing the recap, for every template, with a log line that names no meeting
  content.
- Tests at the parser; a replay of the LUM-0316 measurement's lost recaps; a native check.

### Out of scope

- Guessing a corrected time: a value like 1260 is not a valid minutes-and-seconds reading.
- The prompt (LUM-0316 measured two wordings; neither helped).
- Section citations and section anchors (anchors are already clamped).

## Plan

1. In `parse_recap_json_response_with_contract_and_source`, filter the key timestamps against the
   meeting's length as they are read, logging how many went and why.
2. Keep the validator's key-timestamp check as a backstop, documented as such.
3. Tests; replay the LUM-0316 saved answers through the whole-pipeline measurement test; CI; an
   independent review; a native check.

## Acceptance criteria

1. A recap whose only fault is such a key timestamp is stored, with in-range key timestamps kept in
   order, without a repair call.
2. Every other check is unchanged; a recap with no other tie to the recording is still refused.
3. Replaying the 7 lost recaps of the LUM-0316 measurement through the new code stores them.
4. Tests pass, and the native lane saves a complete recap.

## Verification

`cargo test --bin lumen -- assemblyai_gateway_recap`; the LUM-0316 pipeline measurement test over
the saved answers; the full suite and clippy; CI; a native check (driven native core lane).

## Notes

2026-10-06 — Opened from LUM-0316's whole-pipeline measurement. The owner chose "Fix key moments
first": leave out key moments that point past the meeting instead of losing the recap, built now
with tests, a review, CI and a native check. Capabilities: writing-for-humans for anything the
reader sees; a fresh reviewer agent before merge.

2026-10-06 — Built and measured.

- **The change** (branch `fix/lum-0317-keep-recap-without-bad-key-timestamp`): the parser leaves out
  a key timestamp that is empty, not a number, before the start, or past the captured meeting when
  its length is known, for every template, and logs only how many went and the meeting's length. The
  validator's check stays as a documented backstop. In-range entries keep their order, and a recap
  that only a bogus key timestamp tied to the recording is still refused.
- **Replay** of the LUM-0316 measurement (40 recaps: today's prompt and a candidate, the registered
  fixture and the public AMI meeting, with their saved repair answers) through the whole-pipeline
  measurement test: all 40 are kept, including the 7 that were lost; on the real meeting with
  today's prompt, 4 of 10 first answers are now stored without a repair call (2 before).
- **Evidence:** two new tests; 56 recap tests pass; the full suite passes (2119); both clippy forms
  clean; four undo checks (entries past the meeting kept, an empty label kept, a time before the
  start kept, an unknown length dropping everything), each caught by a test. The runbook notes that
  a recap may carry fewer key timestamps.
