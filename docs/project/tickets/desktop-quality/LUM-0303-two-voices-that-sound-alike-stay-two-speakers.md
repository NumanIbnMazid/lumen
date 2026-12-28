# LUM-0303 — Two voices that sound alike stay two speakers

**Status:** Done
**Issue:** #448
**Created:** 2026-09-30
**Updated:** 2026-10-07
**Landed:** commit f25538b2 (PR #455), confirmed on main through commit 1255d60a
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0300, LUM-0299, LUM-0292, LUM-0287

## Problem

Two people whose voices sound alike can end up as one speaker: both people's lines sit under one
"Speaker N", live and in the saved meeting, and the reader has to split them by hand. It is one
form of the owner's 2026-09-29 report that "multiple speakers" were wrong in a real meeting of four
or more people.

Measured on the registered synthetic five-voice fixture in the real desktop binary (driven lane,
nobody enrolled): voices A and C were saved as one speaker in 5 of 10 runs — 3 of 6 with LUM-0299's
roster change and 2 of 4 without, so that change is not the cause (its independent review found no
path from the roster back into grouping). Offline, the embedding model rates A and C as alike as the
two halves of one real person split in two (group-to-group z 9.5, against 7.4–9.6 for real splits;
LUM-0300), and whether they merge depends on timing.

## Goals

- Two different people stay two speakers, including when their voices are alike.
- One person is not split in two to achieve that.

## Scope

### In scope

- Measure the merge rate offline (the evaluator's replay of captured vendor lines with their arrival
  times, `speaker_engine::live_rows::eval`) and natively (driven lane).
- Find which step joins the two groups — founding, recognition of short rows, or a later merge
  (`apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs`, `live_rows/`).
- Try evidence the runtime does not use yet: local speaker-change evidence, which the evaluator can
  already feed (`LUMEN_LRA_SEPARATIONS`), and turn-level cues that one voice stopped and another
  started.

### Out of scope

- Which library name a group gets (LUM-0300); how fast a new voice is labelled (LUM-0299); where
  turns begin and end (LUM-0292).

## Plan

1. Reproduce offline: count, per pass, when the A and C rows share a group, and which stage put
   them there.
2. Measure candidate evidence against the same question on real splits of one person (AMI, the
   LibriSpeech shapes), so a fix does not trade merges for splits.
3. Implement with regression tests that fail before the fix; confirm offline and natively.

## Acceptance criteria

1. On the registered fixture, A and C stay separate in at least 9 of 10 native runs.
2. Saved speaker counts stay at or below the true count on every fixture (no new over-splits).
3. On the offline benchmark, no leg's final accuracy falls.

## Verification

Offline evaluator legs; native driven-lane runs; focused Rust suites; the speaker harness;
independent review.

## Notes

2026-09-30 — Opened from PR #447's independent review, which asked for the A/C merge seen in the
LUM-0299 native runs to be tracked on its own: nobody was enrolled in those runs, so it is a
grouping problem, not LUM-0300's naming problem. Capabilities: none selected yet; the offline
evaluator and an independent reviewer are expected.

2026-09-30 — In Progress. Measured the lead offline (committed evaluator, nobody enrolled): the
live row attributor is called with no local speaker-change evidence (`live_rows/runtime.rs`, both
the live passes and the final pass at Stop), although the saved-meeting pass computes it — and that
pass is skipped whenever the live final pass has decided every row, which is the normal case. Fed
the evidence (`LUMEN_LRA_SEPARATIONS=1`: the pyannote segmentation model marks two voices inside
one window as different people), the held-out degraded leg keeps A and C apart (final accuracy
74.8% → 97.5%, groups 4 → 5 of 5; live 75.8% → 89.1%), and the other ten legs — the AMI meeting on
three vendors, the six LibriSpeech shapes, held-out clean — are unchanged (no new splits). Plan:
compute the evidence in the live attributor, cached per window, for its passes and its final pass;
measure CPU and pass time natively and the A/C rate over ten runs. Capabilities: no skill loaded
(engine code in the established live-rows patterns); the offline evaluator; an independent
reviewer before merge.

2026-09-30 — Implemented (PR #455): the live attributor now segments each 10 s window of audio
once, as it arrives (live passes stop at the last 5 s hop; the final pass reads everything), and
passes the unit pairs heard as different voices to its passes. Native A/B on the registered fixture
(driven lane, 5 alternating pairs of builds identical but for this change): A and C saved as one
speaker in 2 of 5 runs with it, 1 of 5 without — no improvement. A temporary log of the final pass's
separations (never committed; 4 runs) shows why: each run found 15 pairs — A–B 7, C–E 4, D–E 2,
A–D 2 — and never A–C, although A and C share three 10 s windows with more than 1.2 s each. The
segmentation model hears these two synthetic voices as one local speaker, just as the speaker model
rates them as alike as one person's halves. So the change helps where the segmentation model can
hear the change (offline, held-out degraded: 74.8% → 97.5% final, groups 4 → 5), costs nothing on
the other ten legs, and cannot fix this pair. Criterion 1 is not met by it. What could: a stronger
speaker-embedding model (a separate decision: download size, CPU, re-enrolment of every profile), or
accepting that two voices both models confuse stay one speaker until the reader splits them.
Cost, measured natively with a temporary timer (never committed; optimized build, 82 s fixture, 75
passes, 2 runs): finding the separations took 6.4–6.9 ms per pass on average and 33–39 ms at most
(a pass that reads a new window), about half a second over the whole recording — under 1% of one
core.

2026-09-30 — PR #455 review, two rounds: changes required each time; fixed in the same PR. What
changed, and three corrections to the notes above:

- **Cost, corrected.** The note above timed only the step that finds the separations, on an 82 s
  recording. On a synthetic long meeting (optimized build; a 2.6 s line every 3 s, six voices, warm
  cache) a full live pass with separations took 108 ms at 30 minutes and 137–149 ms from one hour,
  against 58 / 79 ms without: over the 120 ms pass budget, so from about an hour the live window
  shrank from 700 to 525 units for the rest of the meeting. The extra time was corroboration
  computing every long pair's cosine again. Now the pass keeps the cosines it already computes, and
  the scan covers only the newest 700 units (no pass uses older ones): 65 ms at 30 minutes and
  88 ms at one, two and four hours (79 ms without), with a warm window cache and no model.
- **The model's time, not charged to the window.** With the real segmentation model, a pass that
  reads new audio (two windows every 5 s, about 15 ms each) went over the 120 ms budget from about
  40 minutes, and the window still dropped to 525 units for good (the reviewer's measurement). The
  window caps only the clustering, so now only the clustering is timed against the budget: with the real model at 40,
  60 and 120 minutes (180 live passes each, optimized build), the passes that read new audio took
  about 118 ms in all (at most 121 ms), their clustering about 88 ms, and the window stayed at 700.
  That is about a tenth of one core, as the budget intends.
- **Tests for the wiring.** The pass now runs through `Session::attribute`, which takes the window
  reader, so a test checks that two look-alike voices stay two speakers only when the change between
  them reaches the pass; reading a window from the tap is its own function, tested at the capture
  rate (48 kHz): samples from the right place, and nothing for a window missing its start or its end.
  Every undo experiment tried (the reviewer's 15, among them the pass given no separations, a partly
  held window accepted, the wrong clock, "heard" from line starts, no cut at the stream, the scan
  over every unit or from the first window, the cosine floor read from the normalised score, a model
  error neither recorded nor cached; and the model's time charged to the window) fails a test.
- **The last windows at Stop.** "Heard" is now cut at the audio actually streamed, so a last final
  that ends a few ms past it no longer makes the final pass skip its last windows. A model error on a
  window is logged once; loading the model is logged.
- **The diagnosis, corrected.** The note above says the segmentation model hears A and C as one
  speaker. Offline, on the same clean audio, it separates them in one of the three windows they
  share (the reviewer's check). What explains the native result is the units: with the speech
  service's own row shapes as units (Soniox: 43 rows, mostly under 2 s, median 1.4 s, from the
  2026-09-26 headless captures), A and C merge with or without separations (75.6%, 4 of 5 groups;
  one group holds 12 of A's rows and 9 of C's), and the native logs show no separated pair near the
  stretches where A and C meet. In the one clean-audio window where the model separates A from C
  (65–75 s), none of A's Soniox rows has 1.2 s inside it, so no A–C separation forms there; around
  20–35 s the rows are long enough, but the model hears no change. The pair also sits at the edge of
  what the current voice model can tell apart: the reviewer moved the sentence units' edges (12
  variants jittered by up to 250 ms, 4 moved by 150 or 300 ms) and A and C merged in 10 of 16
  variants without separations (3 of 16 with them). Grouping a voice's consecutive rows, even with
  perfect knowledge of who spoke, did not keep them apart (Soniox merged in 5 of 8 cut variants, 3
  of 8 with separations; ElevenLabs got worse, 4 of 8 against 1–2 of 8 as plain rows), while
  grouping short rows regardless of voice did best here (no A–C merge in 31 of 32 runs, but another
  pair merged in some). No unit shape tried keeps the pair apart reliably on its own. A stronger
  voice model stays an option; the unit-shape options are to be measured on all legs, with several
  row cuts, before choosing.
- **The other legs, corrected.** "The other ten legs are unchanged" came from another branch's tree.
  At this PR's head, with and without the evidence (11 legs):
  final accuracy and group counts are unchanged on the ten other legs, and live accuracy moves
  by at most 0.1 point: AMI Speechmatics 75.7% → 75.6% (unnamed 4.2% → 5.0%, stable across runs).
  Live accuracy on the dominant-speaker shape varies between 95.7% and 95.9% from run to run, with
  or without the evidence (five runs each way). Held-out degraded is as before
  (final 74.8% → 97.5%, groups 4 → 5, live 75.8% → 89.1%). Measured on top of #446, #447 and #451.
  Capabilities for this round: no skill loaded (engine code in the established live-rows patterns);
  the offline evaluator and a run-local timing harness; the same independent reviewer for the delta
  check.

2026-09-30 — PR #455 landed on main as commit f25538b2 (a partial fix: the live engine now uses the
voice changes the segmentation model hears; held-out degraded audio keeps its look-alike voices
apart). This ticket stays In Progress for the clean look-alike pair.

2026-09-30 — Measured both levers before building either (the owner chose this step). Nobody was
enrolled. Everything ran through the committed live replay, which plays a recorded transcript and
its audio through the real live speaker engine. New test-only settings let it move every line's
start and end by a small random amount (a "jittered cut": another place a service might have cut
the same speech; the same seed always gives the same cut), and swap in a candidate voice model whose
reference voices are rebuilt from the committed LibriSpeech fixtures by the shipped recipe. Each
test recording was run on its exact cut and on jittered cuts; "separations" is the #455 evidence
from the speech-change model, run off and on.

- **Unit shape** (270 runs; a "unit" is the stretch of audio the engine judges as one voice sample:
  each vendor line on its own, short lines grouped with their neighbours regardless of voice, or
  the vendor's own turn). No shape wins everywhere.
  - On the real AMI meeting the vendor turns the app uses are best for Soniox (72.0% of speech with
    the right speaker at the end, against 64.5% as single lines) and Speechmatics (66.2% against
    55.4% grouped). Speechmatics lines on their own are not an option: they are word-length, so the
    engine cannot tell them apart (6.1%, 124-125 groups). ElevenLabs does better as lines or grouped
    (72.8% / 73.5% against 66.2%).
  - On the look-alike fixture with Soniox's line shapes, grouping short lines lifts the result from
    84.6% to 90.3% and removes the merges on clean audio, but splits some cuts, and on the degraded
    copy it raises merges from 1 to 2 of 5 cuts. On two of the six LibriSpeech test meetings it costs
    1.7 and 2.9 points; the other four are unchanged.
  - Separations matter only with sentence-length units (held-out clean 81.0% → 94.0%, degraded
    79.7% → 96.8%).
- **A stronger voice model** (from the same public release as the shipped model: wespeaker
  ResNet152-LM and ResNet293-LM against the shipped ResNet34-LM; 33 runs each, separations on).
  - The look-alike fixture with Soniox's line shapes improves (87.9% → 94.2% / 94.0%, merged in 1 of
    3 cuts → none), but the real AMI meeting does not (68.1% → 66.6% / 68.2%), and the held-out
    recordings split more often (5 → 7 of 18 cuts).
  - Each voice sample costs 3.7x / 7.3x as much CPU (23.7 → 87.2 / 172.1 ms for a 2.6 s turn). The
    model files are 79 MB and 114 MB against the shipped model's 27 MB, and a switch invalidates
    every voice profile.
  - The candidates ran with the similarity thresholds tuned for the shipped model; re-tuning them
    was out of scope, so part of the missing AMI gain may be the thresholds. Given the cost and
    re-enrolment, still not worth it now.
- **What the measurements point at instead.** On the real AMI meeting, 26 of the 27 model runs split
  the four people, into 5-11 groups (one ResNet293 run found exactly four), and about 30% of the
  speech gets a wrong speaker. Splitting one person into several speakers is the larger
  real-meeting error; the look-alike merge is a synthetic edge case at the voice model's limit. The
  next step here is to measure and reduce the splits.
- **A caveat on jittered cuts.** Each line's start and end move independently, so neighbouring lines
  can overlap by up to about 0.2 s, which no service does; at a speaker change both lines then carry
  a little of the other voice. Comparisons made under the same jitter stay fair, but merge and split
  counts on jittered cuts may be slightly worse than a real re-cut would give.

Evidence (run directory): bench/unit-shape-a and bench/model-b with their summaries, and
bench/model-b.embed-cost.txt. Capabilities: no skill loaded; the offline evaluator; an independent
reviewer for the tooling change (its review corrected the split counts, the shape costs and the
model sizes above, and asked for the threshold and jitter caveats).

2026-10-07: Closed on evidence from the native runs since the partial fix.

- **Acceptance criterion 1 is met.** In all 11 native runs of the registered five-voice fixture
  since 2026-10-01 (driven native core lane, managed Soniox, nobody enrolled, a fresh data root each
  time, builds from PR #474 to the current main code), A and C ended as two different saved
  speakers, and every voice's lines sat under exactly one speaker: 5 saved speakers for 5 voices
  each time. The 5-in-10 merge rate was measured before PR #455 gave the live engine the
  speaker-change model's evidence; every run after it kept the pair apart.
- **Criterion 2** holds: on the current main code the five-voice fixture saves 5 speakers for 5
  voices and the whole public meeting ES2004a saves 4 speakers for 4 people (both 2026-10-07).
  Earlier the same day, on main before LUM-0320, TS3004a saved 4 for 4 and ES2002a fewer than its
  4 people (the speaker floor holds back two brief speakers on purpose); replaying those two
  recordings with the later fixes leaves their saved result unchanged. The one over-split seen
  since, the main talker of ES2004a saved as three speakers on 2026-10-06, was fixed by LUM-0320.
- **Criterion 3** applied to PR #455, which kept every bench leg's final accuracy (recorded above).
  The speaker changes that landed after it were each measured on the same benches in their own
  tickets (LUM-0311 carries the exceptions the owner accepted).
- **Status: Done.**
