# LUM-0318 — A new speaker appears only once they have talked enough

**Status:** Done
**Landed:** commit 115de1c2d1a1f19c68799a2d90f90149a86a7108 (PR #496)
**Issue:** #494
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0311, LUM-0299, LUM-0310, LUM-0193

## Problem

On real meetings Lumen shows many more speakers than were present. In the owner's live test on
2026-10-06, a 15.6-minute meeting showed 13 speakers: four held the talk, and nine held between 2
and 9 seconds each. The replay bench shows the same shape: on three whole public meetings (AMI), 71
of 81 extra "Speaker N" groups hold under 10 seconds of speech, while every real person there holds
over 20. Today a new speaker is numbered once the speaker engine gives it about 2 seconds of speech
(`MIN_ATTRIBUTOR_SPEECH_MS` in `apps/desktop/src-tauri/src/live_transcript_buffer.rs`, LUM-0299).

Attribution fixes for these fragments were measured and deferred (LUM-0311): each made some test
runs worse.

**User impact:** a meeting of four people reads as a meeting of thirteen, live and after Stop.

## Goals

Far fewer phantom speakers on screen and in saved meetings, with a clear, measured cost to brief
real participants.

## Scope

### In scope

- A lab first: an eval-only setting in the replay harness
  (`apps/desktop/src-tauri/src/speaker_engine/live_rows/eval.rs`) that shows an anonymous group only
  once its lines hold a talk-time floor, live and at Stop, with its lines counted as "Unknown
  speaker" until then; named (enrolled) groups are unaffected.
- Measure floors of 2 (today's numbering), 5, 10 and 20 seconds on the replay bench, and the floor
  that grows with the meeting.
- The app change the owner chose on the numbers (2026-10-06): in
  `apps/desktop/src-tauri/src/live_transcript_buffer.rs`, an anonymous speaker the live row
  attributor founded is numbered once its lines hold 3% of all line time so far, at least 2 s and
  at most 20 s, with no other route numbering it; once the meeting has finished, such a speaker is
  judged again over the whole meeting and saved as "Unknown speaker" (provisional, its lines keeping
  their speaker) if it holds less than that floor; Stop then tells the open views to read the
  speakers again (`apps/desktop/src-tauri/src/ipc/recording.rs`). Tests and the runbook.

### Out of scope

- Attribution changes (LUM-0311).
- Named speakers, including a library name on a tiny group (LUM-0315), speakers a reader moved a
  line onto, and the grid's speakers (the attributor off): they keep today's rules.
- The post-stop re-derivation, which runs only when the final pass did not cover the whole meeting;
  it does not apply the floor.

## Plan

1. The eval-only setting and a unit test.
2. The replay bench (72 runs, nobody enrolled): groups shown, right, wrong and Unknown speech, live
   and final, and how long a real newcomer waits for a label; then the library bench if it helps.
3. The numbers to the owner, with the trade-off stated.
4. With the owner's choice: the growing floor in the roster gate
   (`snapshot_speakers_for_ui_limited`), the fresh judgement once the meeting has finished, the Stop
   event, tests in `apps/desktop/src-tauri/src/live_transcript_buffer/row_attribution.rs`, undo
   checks, the full suite and clippy, an independent review, CI, and a native check (the synthetic
   five-voice fixture keeps its five speakers and the recap saves).

## Acceptance criteria

For the lab:

1. Per floor: how many extra groups it hides, how many real people it hides or delays and for how
   long, and how right, wrong and Unknown speech move.
2. The numbers reach the owner before anything ships.

For the app change:

3. While a meeting runs, an anonymous speaker the attributor founded is numbered once its lines hold
   3% of all line time so far, at least 2 s and at most 20 s, and not before by any other route;
   once numbered it keeps its number while the meeting runs.
4. Once the meeting has finished, meaning Stop's speaker drain completed in time, such a speaker
   holding less than the whole meeting's floor is saved as "Unknown speaker" with its lines still
   pointing at it, and the open views are told to read the speakers again. After a drain timeout
   the speakers numbered while recording are saved as they were, and the older post-stop pass runs.
5. Named speakers, speakers a reader moved a line onto, and the grid's speakers keep today's rules.
   A speaker whose library name is withdrawn keeps its place while recording if it held the floor
   while named; otherwise the floor applies to it like any unnamed speaker.
6. Tests pass with undo checks caught, an independent review approves, CI is green, and the native
   lane keeps the synthetic five-voice fixture's five speakers.

## Verification

`cargo test --bin lumen -- live_rows::eval`; the replay bench (`tools/regress-bench.py` in the run
directory) with the setting at each floor. For the app change:
`cargo test --bin lumen -- live_transcript_buffer::row_attribution`, the full suite and both clippy
forms, undo checks, CI, and the driven native lane on the synthetic five-voice fixture.

## Notes

2026-10-06 — Opened from the owner's live test and the bench measurement of fragment sizes. The
owner chose "Lab the floor next": measure a talk-time floor before a new Speaker N appears, live and
at Stop, bench first, numbers before anything ships. Capabilities: none loaded for the lab (an
eval-only change and bench runs); an independent reviewer before anything ships.

2026-10-06 — Lab measured.

- **Fixed floors** (replay bench, 72 runs per floor, nobody enrolled; 2 s is today's rule). On three
  whole public meetings of four people, a floor hides most phantom speakers and no real person:
  speakers shown at Stop fall from 16-19 to 6-8 at 10 s and to 4-5 at 20 s; speakers ever shown live
  fall from 23-32 to 6-10 and to 4-5. Right speech is unchanged there (every hidden group was
  wrong), so wrong speech becomes "Unknown speaker". But a fixed floor hides everyone who talks less
  than it in total: at 10 s, every person in 16 short test meetings (4-8 s each); at 20 s, 28 of 30
  people in the held-out legs; from 5 s up, the 6.8 s speaker in the 2-minute meeting slices.
- **A floor that grows with the meeting** (replayed offline from the same runs; the replay
  reproduces the bench's fixed-floor results exactly): a group shows once it holds 5% of the talk so
  far, at least 3 s and at most 20 s, and the saved transcript is judged again at Stop over the
  whole meeting. On the whole meetings it matches the 20 s floor at Stop (4.3 and 4.7 speakers for 4
  people, right speech unchanged), with 7.7 speakers ever shown live (today 23 and 32). It hides
  nobody in the short meetings, 1 of 30 held-out people, 7 brief people in the shape legs and the
  6.8 s speaker in 3 of 4 slices. Nearby settings give the same picture; a 30 s cap starts hiding a
  real person.
- **Not yet measured:** the growing floor in the real scorer over every jittered run, and the app
  itself. Details: run directory findings/lum0318-floor-lab-20261006.md.

2026-10-06 — Confirmed, chosen and built.

- **Confirmed in the real scorer** (72 runs per setting, every jittered cut; the uncut runs
  reproduce the offline replay exactly). At 3% of the talk so far, from 2 s to 20 s, with the saved
  transcript judged again at Stop: the whole meetings save 4.9 and 5.2 speakers for 4 people (17.2
  and 19.4 before), right speech unchanged, wrong speech 25.6% to 17.5% and 29.3% to 17.0%; speakers
  ever shown live 9.3 and 10 (23 and 32). The short meetings and the held-out legs are exactly
  unchanged. Cost: 6 brief people hidden (the 6.8 s speaker in 2 of 4 two-minute slices, 4 people
  with 2.6-3.2 s in the dominant-speaker shapes); 10 runs lose 1.3-5 points of right speech. A 5%,
  from-3 s setting gave a cleaner live view (7.7 speakers ever shown) but slowed short meetings
  (new-voice wait 2.4 s to 6.3 s) and hid 11 people.
- **Owner decisions** (2026-10-06): "Confirm growing floor (Recommended)", then "3%, from 2 s
  (Recommended)", with the app change built with tests, a review, CI and a real-app check, and the
  merge the owner's.
- **How the app numbers speakers today** (read-only code map in the run directory): six routes
  numbered an anonymous speaker, one with no minimum (a voice unlike the others), and the save at
  Stop reused the live verdicts. The change makes the growing floor the only route for speakers the
  attributor founded, and judges them again once the meeting has finished. Capabilities: a read-only
  explore agent for the code map; writing-for-humans for what the owner reads; a fresh reviewer
  agent before merge.

2026-10-06 — Measured in the headless native core (fast mode), reviewed and fixed.

- **The cost in "Unknown speaker"** (the real scorer, every cut): on the whole meetings the unnamed
  share at Stop goes from 9.3% to 17.4% and from 13.5% to 25.8% of the talk, and while recording
  from 9.0% to 16.4% and from 8.4% to 21.8%. That is the wrong speech above turning into honest
  "Unknown speaker"; LUM-0154 records the trade.
- **The headless native core, fast mode** (the captured-replay harness running the real live buffer,
  attributor, roster gate and Stop drain, not the desktop UI; three whole public meetings, turn and
  stamped lines, before and after the change): saved speakers 15-24 become 4-5 for 4 people, every
  person keeps a saved speaker in all six runs, and what remains extra is one group above the 20 s
  cap in three runs. The harness's own gate of no extra speaker at all failed all six runs before
  (11-20 extra) and passes three of six after; its no-one-missing count passes in every run. The
  talk under no saved speaker rises by 5.3 to 12.4 points, and the share of lines reading "Unknown
  speaker" goes from 20-55% to 44-63% (in one run from 20% to 62%, 55 to 171 of 276 lines), because
  the hidden groups are mostly short replies of 1-2 s. The native interactive check is still
  pending.
- **Independent review** (request changes, small): two of the switched-off routes were not pinned by
  a test (more than 5 s across three lines; two lines of 5 s), the check at Stop is skipped when
  Stop's speaker drain times out (now stated in criterion 4 and the runbook), and a speaker whose
  library name is withdrawn lost its place while recording. Fixed: tests for both routes and for a
  lone voice among unowned lines; a speaker that held the floor while named keeps its place when the
  name goes; the docs say how much "Unknown speaker" grows and that numbers close up when a speaker
  leaves at Stop.

2026-10-06 — Landed and closed.

- PR #496 merged on main as commit 115de1c2, a squash of the reviewed and checked head, after an
  independent review (request changes, all fixed) and a follow-up review (approve with nits,
  applied), CI 14 of 14 including the DER regression gate, and a native check of that build (driven
  native core lane, background variant, the registered five-voice fixture, managed Soniox, launched
  with the owner's consent): five saved speakers for five voices, all numbered, none taken away at
  Stop, and the recap saved with no banner.
- **Acceptance criteria met.** (1) The lab measured every floor against today's rule, and (2) the
  numbers reached the owner, who chose the floor that grows with the meeting, before anything
  shipped. (3) While recording, an anonymous speaker the attributor founded is numbered on the
  growing floor alone and keeps its number (tests for the floor, the cap and every grid route). (4)
  Once Stop's speaker drain has finished, such a speaker under the whole meeting's floor is saved as
  "Unknown speaker" with its lines still pointing at it, and the views re-read (tests; the drain
  condition is stated). (5) Named, reader-touched and grid speakers keep today's rules, and a
  withdrawn library name keeps its place only if it held the floor while named (tests). (6) Undo
  checks caught, two reviews, CI green, and the native lane kept the fixture's five speakers.
- **Status: Done.** Next: the owner's own live meeting on the new build. Reconsider the trigger at
  Stop if drain timeouts turn out to be common on long meetings, and the live view if about nine
  different speakers over a long meeting of four is still too many.
