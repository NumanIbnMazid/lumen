# LUM-0317 — A recap is not lost to a key timestamp past the meeting

**Status:** Done
**Landed:** commit a1caddf74c1685ad61a6df3c344dfd83632aa335 (PR #493)
**Issue:** #491
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0298, LUM-0316, LUM-0172

## Problem

A recap carries key timestamps, meant as moments to jump to; the app saves them but does not show
them yet (the Recap tab reads them only to tell an empty recap). The desktop
(`apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs`) refused the whole recap when any of them
was empty or pointed past the end of the captured meeting ("a key timestamp is empty or outside the
captured meeting"), and gave the model one repair. On a real meeting the model often places its last
key timestamps after the meeting ends (for example 1260 or 1580 s in a 1050 s meeting), and the
repair often does not fix them: asked to, it fixed them in 2 of 7 cases on the real meeting and 4 of
9 overall.

Measured for LUM-0316 on the public AMI ES2004a meeting (17 min) at the managed setting, through
the desktop's whole repair pipeline: 3 of 10 recaps lost with today's prompt, and every lost recap
(7 of 7 across both prompts tried) had key timestamps past the meeting; 6 of 7 repairs still had
them, and the seventh failed for another reason.

**User impact:** the recap fails after a real meeting ("Recap remained invalid after one bounded
repair attempt"), the owner's main recap complaint; the extra repair call also makes recaps slower.

## Goals

A recap is never lost to a bad key timestamp: the bad entry goes, the recap stays.

## Scope

### In scope

- Leave out a key timestamp that is empty, before the start, or past the captured meeting, instead
  of refusing the recap, for every template, with a log line that names no meeting content. (A time
  that is not a number still fails the whole answer as malformed; none of the measured answers did
  that.)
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
2. Every other check is unchanged; a recap with no other tie to the recording is still refused (for
   custom templates this refusal is new; see the note).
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
  a key timestamp that is empty, before the start, or past the captured meeting when its length is
  known, for every template, and logs only how many went and the meeting's length; it does so on the
  first check (no repair call is spent on it) and on the second (a repair, or a first answer kept
  after a failed repair). The validator's check stays as a documented backstop; in-range entries
  keep their order. On a transcript of 120 words or more, a recap that only a bogus key timestamp
  tied to the recording is refused: as before for built-in templates, and newly for custom
  templates, whose key timestamps were never checked. On a shorter transcript such a built-in recap
  is now stored without the entry, as LUM-0129 allows for thin audio.
- **Why on the first check:** key timestamps are not shown anywhere yet, and a repair costs a paid
  call and about 20 s and often does not fix them. Revisit if key timestamps are ever displayed.
- **Replay** of the LUM-0316 measurement (the same 40 recaps that exposed the problem: today's
  prompt and a candidate, the registered fixture and the public AMI meeting; the 20 refused on their
  first answer each have one saved repair answer) through the whole-pipeline measurement test: all
  40 are kept, including the 7 that were lost; with today's prompt on the real meeting, 4 of 10
  first answers are now stored without a repair call (2 before). 11 of the 40 still go through a
  repair, each resting on one saved repair answer.
- **What was traded:** 7 recaps that were already saved now store a different answer. 4 keep the
  first answer instead of the repair, and in 3 of those the repair had more valid key timestamps (5
  to 3, 5 to 3, and 7 to 0 on the short fixture, whose first answer had all three past its 81 s
  end). 3 keep the repair instead of the first answer trimmed in place. Two of the seven lose their
  "left out" banner, because the answer now stored needed no trimming. A recap with no key
  timestamps was already valid everywhere.
- **Evidence:** four new tests (the first check with both edges of the range, the second check on a
  repair and on a kept first answer, and a recap tied only by a bogus key timestamp); 58 recap tests
  pass; seven undo checks, each caught by a test; an independent review (approve once the
  second-check test was added) and a follow-up review of the fixes (approve, with wording nits now
  applied). The runbook notes that key timestamps are saved but not shown, and that one may be left
  out.

2026-10-06 — Landed and closed.

- PR #493 merged on main as commit a1caddf7, a squash of the reviewed and checked head, after an
  independent review and a follow-up review of the fixes (both approve), CI 13 of 13, and a native
  check of that build (driven native core lane, background variant, the registered five-voice
  fixture, managed Soniox, launched with the owner's consent while the Mac was in use): five
  speakers for five voices, and the recap saved 29 s after Stop with five sections, one action item,
  eight key timestamps all inside the 81 s recording, and no banner, from a single recap call.
- **Acceptance criteria met.** (1) A recap whose only fault is such a key timestamp is stored
  without a repair call, with in-range entries kept in order (tests on the first and second checks,
  both edges of the range). (2) Every other check is unchanged; a recap tied only by a bogus key
  timestamp is still refused on transcripts of 120 words or more, now for custom templates too. (3)
  Replaying the LUM-0316 measurement stores all 40 recaps, including the 7 that were lost. (4) The
  full suite passes (2121 tests) and the native lane saved a complete recap.
- **Status: Done.** If key timestamps are ever shown in the app, revisit leaving them out on the
  first check instead of asking the repair to fix them.
