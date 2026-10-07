# LUM-0320: A long talker stays one speaker when one turn call is wrong

**Status:** Done
**Landed:** commit 07d9e85f1075e1c163f5b3ca4325e6ef011ddebd (PR #507)
**Issue:** #501
**Created:** 2026-10-06
**Updated:** 2026-10-07
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0311, LUM-0303, LUM-0318

## Problem

In a live test of the real app on a whole public meeting (AMI ES2004a, 17.5 minutes, four people,
nobody enrolled), the person who talks most was saved as three speakers, holding 106 s, 66 s and
42 s of speech, each 91-95% that one person. Every saved speaker was a single person; the extra
speakers came only from that split.

The cause, reproduced offline on the app's own captured audio: grouping refuses to join two sets of
lines when a second model (the local turn model) has said, inside one 10-second stretch, that two
of their lines are different people. It spreads one such call to every pair of lines between the
two neighbourhoods of similar lines involved (`CorroboratedSeparations::conflicts`, through
`component_pairs`). In this meeting 29 of 30 such calls were right (different people). One was
wrong, two lines of the same person 5 s apart, and it alone kept the talker's two large groups
apart for good, across all 341 line pairs, although they sound far more alike than the merge bar
asks (average normalised score 7.4 against 1.8; plain cosine 0.64 against 0.55). Every true
boundary between two people had at least two calls behind it.

Replaying the same lines on the original fixture audio does not split the person. The app's audio
path (automatic gain control in the mixer, 48 kHz storage) changes the turn model's readings, so
the offline benches, which use the original audio, do not see this.

**User impact:** in real meetings the main speakers can show as two or three "Speaker N" for the
whole meeting.

## Goals

One wrong turn call no longer splits a person for the whole meeting, while the calls that keep two
different people apart still do.

## Scope

### In scope

- A lab first (keep two neighbourhoods apart only when more than one call supports it, keep only
  the called pairs apart, or let same-speaker readings outvote the calls), measured on the replay
  bench, the library bench and legs on app-captured audio. The last was chosen.
- The chosen change in
  `apps/desktop/src-tauri/src/speaker_engine/row_attribution/local_separation.rs`, with tests.

### Out of scope

- The turn model itself and the gain control.

## Acceptance criteria

1. On the captured ES2004a meeting, the main talker ends as one speaker.
2. No replay run gains wrong names or loses accuracy, with nobody, one person or everyone enrolled,
   the look-alike legs included.
3. Captured-audio legs improve or stay the same.

## Verification

Replay and library benches (run-local), captured-audio legs from native runs, focused tests with
undo checks, an independent review, CI, a native check.

## Notes

2026-10-06: Opened under the owner's unattended delegation (decide by evidence) after the live AMI
test on main showed the main talker split in three and the cause was reproduced offline.
Capabilities: the LRA replay harness with a run-local founding diagnostic, the app's own captured
recording (decrypted in-process by the harness's production path, never copied), the replay and
library benches; an independent reviewer before any merge.

2026-10-07: Diagnosed, labbed and built.

- **Diagnosis** (run-local founding diagnostic on the app's captured audio): the final pass had 5
  neighbourhoods and 30 separations. 29 separations were between different people; one was between
  two lines of the person who talked most, and it alone kept their two main groups apart. Per pair
  of neighbourhoods, separations against same-speaker readings: that person's two neighbourhoods 1
  against 23; every pair of different people 2-5 against 0.
- **Lab** on that captured meeting (final share of speech under the right speaker): today 61.5%;
  two separations needed 75.7%; only the separated pairs kept apart 75.7%; same-speaker readings
  outvoting separations 75.7% with the fewest name changes. The existing look-alike test
  (`local_change_corroborated_by_separate_anchor_groups_prevents_founder_merge`, one separation
  and nothing against it) rules out the first two, which would merge those voices.
- **The change** (branch `fix/lum-0320-one-turn-call-keeps-a-talker-whole`): the turn model's
  same-speaker readings travel with its separations, and the separations between two
  neighbourhoods count unless same-speaker readings outnumber them (a tie still counts); outvoted
  separations do not keep even their own two rows apart. The live engine applies this only in its
  final pass at Stop. `Opts::turn_agreements` turns it off. Tests in
  `row_attribution/local_separation/tests.rs` and `row_attribution/reliability_tests.rs`.
- **Every pass or only at Stop:** applied in every pass, the talker also showed as one speaker while
  the meeting ran (captured ES2004a: live share under the right speaker 66.3% -> 79.1%), but on the
  replay bench live wrong names rose slightly in 6 of 72 runs (at most 0.23 points). The owner's
  rule counts every run, and LUM-0311 left "a better average for a few slightly worse runs" to
  the owner, so the change applies only in the final pass, like the two-voice rule. Applying it in
  every pass is a follow-up choice for the owner.
- **Measured (final pass only):** replay bench, nobody enrolled, 72 runs: none differs at all.
  Library bench (one person and everyone enrolled, 102 runs): one leg differs, in both library
  conditions (ami-speechmatics, cut j100s1). With everyone enrolled its final share under the right speaker rose 4.1% -> 14.2%
  and wrong fell 94.2% -> 83.9%, with unlabelled speech up 1.68% -> 1.84% and name changes 49 -> 57;
  with one person enrolled, right unchanged at 38.3%, wrong 60.05% -> 59.89%, unlabelled +0.16
  points, name changes 36 -> 39. No run gained wrong names or lost accuracy.
- **Captured audio** (the app's own recordings of three whole public meetings, live rows): ES2004a
  final share under the right speaker 61.5% -> 78.2%, wrong 32.6% -> 15.7%, the talker one speaker
  with 94% purity instead of three; ES2002a and TS3004a unchanged. Costs on ES2004a: name changes
  362 -> 427 and returns 131 -> 165, all at Stop as the talker's second group joins the first, and
  unlabelled speech 5.88% -> 6.05%. Nothing changes on screen before Stop; the replay's live and
  first-shown measures rise (live 66.3% -> 74.9%) only because its scorer credits lines shown under
  a group the final pass later joins to the talker.
- **Saved re-derivation** (the safety net after Stop, for example past about 700 turns, and the
  manual action) applies the rule too, through the default options. Measured by the reviewer on six
  meetings: no line changes group on five; on the captured ES2004a it gains as the final pass does
  (61.4% -> 78.2% under the right speaker).

2026-10-07: Reviewed.

- **Independent review** (request changes, all small), all addressed: the strict clippy form failed
  on two functions that gained an eighth argument (now allowed, as for the module's other long
  argument lists); the runbook bullet promised a live behaviour (it now says the talker joins at Stop
  and many lines changing then is expected); the library bench, the ES2004a costs, the saved path
  and the correct count (6 of 72 runs in the every-pass variant) are recorded above; and tests now
  pin per-pair counting (a reading between two neighbourhoods never cancels a separation between
  another pair), the runtime's index shift, the app's own final pass handing the readings on, the
  live window's shift on a long meeting, the saved re-derivation, and one count per pair across
  overlapping stretches.
- **Considered, not taken:** a margin (agreements at least twice the separations). On every recorded
  per-pair count it decides the same; it is worth deciding before applying the rule in every pass,
  where counts are fewer and noisier.
- **Acceptance criterion 1** is met in the offline replay of the app's captured ES2004a recording;
  a native run of ES2004a with the fix build is the check in the app itself.

2026-10-07: Landed and closed.

- PR #507 merged on main as commit 07d9e85f, a squash of the reviewed and checked head, after an
  independent review (request changes, all small, all addressed) and an approving delta review,
  CI green including the DER regression gate, undo checks each caught, and native checks: the
  AMI ES2004a whole meeting through the app saved 4 speakers for 4 people with the main talker as
  one speaker (79.7% of speech under the right speaker, 5.8% wrong), and the five-voice fixture kept
  its five speakers.
- **Acceptance criteria met.** (1) On the captured ES2004a meeting the main talker ends as one
  speaker, offline and in the app. (2) No replay run gained wrong names or lost accuracy: none of
  the 72 nobody-enrolled runs differs, and on the library bench one leg differs, with more speech
  under the right speaker. (3) Captured legs improve (ES2004a) or stay the same (ES2002a, TS3004a).
- **Status: Done.** Follow-up for the owner to decide: applying the rule in every pass would also
  show the talker as one speaker while the meeting runs (captured ES2004a live share 66.3% to
  79.1%), at the cost of slightly more live wrong names in 6 of 72 replay runs (at most 0.23
  points). A margin (agreements at least twice the separations) would be worth adding first.
