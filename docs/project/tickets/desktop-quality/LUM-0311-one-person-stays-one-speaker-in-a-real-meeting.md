# LUM-0311 — One person stays one speaker through a real meeting

**Status:** Deferred
**Issue:** #473
**Created:** 2026-09-30
**Updated:** 2026-10-08
**Landed:** commit d233d470 (#474), commit 28c9dce2 (#483); parts of the work, the rest deferred
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0103, LUM-0292, LUM-0133, LUM-0284, LUM-0303, LUM-0305

## Problem

After a real meeting the owner reported that "multiple speakers" is still wrong: one person shows
up as two or three speakers, or their lines land under someone else. The owner chose this as the
next focus on 2026-09-30.

What is measured so far covers only two minutes of one public meeting (AMI ES2004a, 720–840 s,
four people), replayed offline through the live speaker engine with nobody enrolled, at the
speech services' own line cuts:

| Service | Final speech under the right person | Groups for 4 people |
| --- | --- | --- |
| Soniox (managed, the owner's setup) | 85.8% | 4 |
| Soniox (own key) | 77.6% | 6 |
| ElevenLabs | 81.5% | 5 |
| Speechmatics | 73.5% | 8 |

Where the rest goes (a run-local breakdown, `tools/loss-decompose.py` in the run directory): lines
that hold more than one person's speech lose 12–16% on every service, because a line carries one
name; extra groups lose 0–6%; lines under another person's group lose 0–3%; unnamed lines about 1%.
Moving every line edge by up to 100 ms, a stand-in for where a service happens to cut, drops the
three non-managed legs to 57–73% with up to 11 groups, while managed Soniox holds 85%. Two
minutes is too short to show what builds up over a meeting, and real meetings run far longer.

## Goals

- Measure how accuracy is lost over whole meetings, not two minutes, and on more than one group
  of people.
- Fix the largest part the measurement finds, so one person's speech ends up under one speaker.

## Scope

### In scope

- Offline replay legs of whole registered AMI meetings (ES2004a, ES2002a, TS3004a; public,
  CC BY 4.0) with lines built from the corpus's own word timings, in two shapes: lines that end
  only at a pause (so they can hold two people, as a service's lines do) and lines that also end
  at every change of speaker (what a perfect line cut would give).
- The same breakdown on those legs, per category and over time.
- A real managed Soniox capture of a whole meeting if the offline legs point at something only a
  real service's lines can show.
- The fix, with tests at the narrowest layer, measured on every existing replay leg as well.

### Out of scope

- Naming people from the voice library (LUM-0300).
- Other people's one-word replies (LUM-0305).
- Two look-alike voices (LUM-0303).
- Cutting a service's line into two when two people share it, unless the measurement shows it is
  the largest part; that work belongs to LUM-0292 and LUM-0133.

## Plan

1. Build the whole-meeting legs (a run-local script; audio and truth stay in the evaluation cache,
   never in git) and record their provenance and checksums.
2. Replay them with today's engine and break the loss down by category, by meeting and by line
   shape.
3. Choose the change the numbers support; record the alternatives and why they lost.
4. Build it with tests; measure it on the whole-meeting legs and on every existing leg (AMI on
   three services plus managed Soniox, the LibriSpeech shapes, the look-alike legs, the composed
   meetings of LUM-0310).

## Acceptance criteria

1. The whole-meeting breakdown is recorded here: per meeting and line shape, the share of speech
   under the right person, the unnamed share, extra groups and lines under another person's group.
2. A shipped change raises final accuracy on the whole-meeting legs, and no existing leg loses
   final accuracy or gains groups or name changes.
3. The live display rules are unchanged, or a change to them is measured the same way.

## Verification

`live_rows::eval` replay legs (the LUM-0303, LUM-0309 and LUM-0310 tooling); focused Rust suites;
the desktop suite if the display changes; the native lane; an independent review before merge.

## Notes

2026-09-30 — Opened after the owner chose "One person, many speakers" as the next focus.
Capabilities: the session catalog lists no skills; the offline replay evaluator and run-local
scripts for the measurement (no model spend); a paid vendor session only if the offline legs call
for it; an independent reviewer (a separate agent) before any merge.

2026-10-01 — Measured on whole meetings, root cause found, fix built. Offline replay of the live
speaker engine (separations on, nobody enrolled) on three whole registered AMI meetings — ES2004a,
ES2002a and TS3004a, 17–22 minutes, four people each; audio and the corpus's word-level truth in
the evaluation cache, never in git — with lines cut from the corpus's word timings in two shapes:
each speaker's own turns, and the same turns with a reply said over someone shrunk to a 60 ms stamp
as managed Soniox stamps them ("stamped"). Each at three cuts (as built, and every line edge moved
by up to 100 ms with two seeds). Run-local tools: `whole-meeting-legs.py`, `regress-bench.py`,
`loss-decompose.py` and `founding-lab.py` in the run directory.

- **Whole meetings fragment.** Today's engine shows 13–31 speakers for four people and keeps adding
  new "Speaker N" labels all meeting (40 different labels on ES2004a and TS3004a with each
  speaker's own turns). Final speech under
  the right person, stamped lines: ES2004a 71.8%, ES2002a 77.5%, TS3004a 41.7% (as built). On TS3004a
  the main speaker is spread over six or more groups. The two-minute clip hid this (4–8 groups).
- **Cause.** Founding (the step that decides who exists) merged two groups only if every pair of their
  rows had a plain cosine of at least 0.45. Over a whole meeting a person's groups hold hundreds of
  pairs, and one noisy or talked-over line kept them apart for good. On these meetings the normalised
  score does not separate people at all (different people's groups score z 5–8), so the plain cosine
  is what decides. Turning the floor off halves the extra groups but merges the two look-alike test
  voices (look-alike legs 89.5% → 67.3%); a softer per-pair penalty (3, 10, 30) does too (76–84%).
  Turning stage-3 corroboration off or raising its bar left final accuracy on the whole meetings
  unchanged.
- **Fix.** Founding now judges the plain cosine between two groups on average — 0.55 over every pair
  of their rows — instead of every pair (`FOUND_GROUP_RAW_FLOOR`, `Opts::found_group_raw_floor`; the
  linkage gained a gate whose sums are exact integers, so the decision does not depend on the order
  rows joined). One person's split groups average 0.60–0.63 on these meetings; two people 0.53 or
  less; the look-alike test pair 0.49–0.53, so 0.55 keeps them apart by as little as 0.02.

  | Replay family (runs) | Before | Group floor 0.45 | 0.50 | **0.55 (shipped)** | 0.60 |
  | --- | --- | --- | --- | --- | --- |
  | Whole meetings, stamped (9) | 59.3% | 66.3% | 65.7% | **64.8%** | 62.8% |
  | Whole meetings, own turns (9) | 52.1% | 57.6% | 57.1% | **56.4%** | 54.9% |
  | AMI two minutes, four services (12) | 72.4% | 74.2% | 74.2% | **73.3%** | 70.6% |
  | Look-alike legs (18) | 89.5% | 79.9% | 87.9% | **91.1%** | 91.1% |
  | LibriSpeech shapes and twenty readers (8); composed meetings (16) | 99.7%; 96.5% | same | same | **same** | 95.7% composed |

  At 0.55 the first name shown is right more often on the look-alike legs (75.6% → 84.5%) and names
  change less often (172 → 131 changes; whole meetings 1,537 → 1,011 stamped). The speech shown
  under an extra group falls on every whole meeting (stamped, as built: ES2004a 9.1% → 5.1%, ES2002a
  7.8% → 6.2%, TS3004a 25.4% → 9.8%), because the large pieces of one person now join.
- **Not met, recorded honestly.** Criterion 2 asks that no existing leg lose final accuracy or gain
  groups or name changes. Per cut, 7 of the 54 existing-leg runs are worse on at least one of the
  three:
  - AMI Speechmatics, one cut (j100s2), lost 1.3 points (59.7% → 58.4%) with one more group; its
    other two cuts are unchanged.
  - AMI Soniox gained a group on one cut (9 → 10) and name changes on two (3 → 6, 3 → 7), while its
    accuracy rose on all three.
  - The adverse look-alike Soniox-row leg gained a group on every cut (5 → 7; 4 → 5, the right count
    for five people; 6 → 7) and name changes on two (8 → 11, 8 → 10), with accuracy up on every cut.
  - The clean look-alike Soniox-row leg's uncut run went from 4 groups to the right 5, with one more
    name change (accuracy 75.6% → 96.1%).

  Summed over each leg's three cuts, only AMI Speechmatics (66.2% → 65.8%, one more group) and the
  adverse Soniox-row leg (groups beyond the right count 1 → 4) are worse, and no leg has more
  name changes. Everything else has the same accuracy and groups and no more name changes: the
  LibriSpeech shapes, the twenty readers, the 16 composed meetings, managed Soniox, ElevenLabs on
  AMI and the other look-alike legs, which have fewer name changes on 11 of their 14 runs.
- **The floor is also stricter for small groups.** For two single lines the average over every pair
  is their own cosine, so two founding lines now need 0.55 to join where 0.45 was enough, and a line
  only moderately like its person can stand alone. On the whole meetings groups still rose on 11 of
  18 runs (own turns 200 → 218 extra groups; stamped 144 → 142). That is mostly groups that were
  already separate breaking into smaller ones, not lines leaving their person: on the six uncut
  runs, of the 93 founded extra groups at 0.55, 39 were the same lines at base, 25 came from a base
  extra group that broke up, 28 were rearranged across several base groups, and 1 line left its
  person's main group (19 more came from corroboration, which the floor does not touch; 114 → 112
  extra groups in all). Small fragments of a person stay separate because a fragment only moderately like its person
  cannot be told from a look-alike stranger, and keeping two people apart is the recoverable side (a
  library names both pieces alike). Those fragments, and the "Speaker N" labels they create, are the
  next step here.
- **Other costs.** On the AMI two-minute legs, lines first shown under a wrong name rose 209 → 222,
  all of it on AMI Speechmatics j100s2 (first name right 67.9% → 64.1% there; AMI overall 75.5% →
  75.2%). One whole-meeting run fell slightly (ES2002a own turns, one cut: 66.7% → 66.6%, groups
  19 → 22, name changes 274 → 290); the other 17 rose. The number of different "Speaker N" labels
  shown is not reduced on own-turn lines (ES2004a 40 → 42, ES2002a 23 → 28, TS3004a 40 → 39;
  stamped 25 → 22, 16 → 18, 35 → 30).
- **Saved meetings.** The saved meeting's re-derivation uses the same rule; it is measured only on
  the six speaker-harness shapes (unchanged), not on a whole meeting.
- **Also found, separate ticket next:** on TS3004a, 15–20% of the speech is never heard at all —
  lines quieter than the embedder's absolute silence floor (RMS 0.0018), though they pass the
  speech-shape check (49 lines over 1 s, all four people).
- Tests: the reference linkage gained the same gate and the equivalence test runs every random case
  again with a random gate (including non-numbers and infinities); two linkage cases (one poor pair
  keeps two groups apart only without the gate; groups under the floor on average stay apart even
  with one pair above it) and two founding cases (a split person ends in one group; two moderately
  alike people stay two, where the per-pair floor merged them). Undo checks — the old default, the
  gate ignored, a floor of 0.45, merged blocks forgetting their gate sums, a non-number gate score
  not barring its pair — each fail a test. Full Rust suite: 2,080 passed.
- Capabilities, re-checked 2026-10-01 and again when work resumed after the afternoon pause: the
  catalog lists skills (engineering, design, code review and others); none changes this measurement
  work. The independent review stays a separate agent in the reviewer role, as for #470 and #472.

2026-10-01 — Landing record: PR #474 merged as commit d233d470, on the owner's decision to merge with
the Linux speaker-harness check red, because it fails identically on main (LUM-0313). Before the
merge: PR Checks passed on hosted Linux, the independent review approved, and the built app's
native check on the synthetic five-voice meeting showed five speakers for five voices, each holding
one voice. The ticket stays In Progress for the fragments of a person that remain.

2026-10-01 — Fragments of one person: a rule built and measured, not shipped.

The owner chose "Build and measure it" for this rule: when a small group of lines (at most three
lines and ten seconds of speech) sounds strongly like a speaker already on screen, show its lines
as "Unknown speaker" instead of as a new "Speaker N". The owner's condition: ship only if no replay
leg loses accuracy or gains wrong names, live or final, with tests and an independent review, and
report how much more speech shows as Unknown.

Why this rule and not moving the pieces to their person: on the three whole meetings the voice
cannot say whose a fragment is. The closest established speaker is someone else for about one
fragment in four, so the honest answer for a fragment is "unknown". The offline estimate (final
groups of the uncut runs only) said a strictness of 8 would hide about 3% of the speech, all of it
wrong, and no real person.

What the full replay bench found (72 runs per setting: AMI on four services, the LibriSpeech
shapes and twenty readers, the held-out look-alike legs, the 16 composed meetings and the whole
meetings, live display included):

- Strictness 6, 8 and 10 all fail. On the held-out look-alike legs, a genuine person with a
  look-alike voice who says little can end a cut with a small group of their own, and the rule
  hides it. At 10, accuracy falls on four runs (adverse ElevenLabs-shaped lines 77.9% → 74.9% and
  79.5% → 72.7%; adverse Soniox-shaped lines 86.4% → 83.9% and 83.1% → 80.6%), wrong live speech
  rises on four, and a new voice waits longer for its own label there (3.2 s → 5.1 s on average).
  The offline estimate missed this because it saw neither the cut variants nor the live passes.
- On the whole meetings at 10, accuracy is unchanged on all 18 runs. Wrong speech falls (final
  27.0% → 25.9% on stamped lines and 36.0% → 32.2% on each speaker's own turns; live 26.9% → 25.5%
  and 34.0% → 30.5%), groups fall (19.8 → 17.9 and 28.2 → 23.2 per meeting), and Unknown rises
  (8.2% → 9.3% and 7.6% → 11.4%).
- Lines blinked. Run at every live pass, the rule hid a small group in one pass and not the next,
  so its lines lost and regained a speaker: on one meeting, lines went from a speaker to Unknown 71
  times instead of 13. Changed so that while the meeting runs a line keeps the speaker it already
  shows, and Stop leaves it unnamed.
- Stricter settings, tried first on the seven runs that failed: 12 still loses 6.8 points on one,
  and 14 loses nothing on any. Offline, 14 hides one fragment in the six uncut whole meetings
  (0.04% of their speech), against 33 at 8.

The full bench with the no-blink change, at 12, 14 and 16:

- 12 fails: one look-alike run loses 6.8 points again, and wrong live speech rises on three
  look-alike runs.
- 14 loses accuracy nowhere, but wrong live speech rises on two look-alike runs (14.7% → 16.1% and
  8.7% → 8.8%), so it fails too. What it buys on the whole meetings is small: about half a group
  fewer per meeting (19.8 → 19.4 on stamped lines, 28.2 → 27.7 on own turns), wrong speech at the
  end 27.0% → 26.5% and 36.0% → 35.4%, Unknown up 0.2 and 0.4 points, and no more name changes.
  The blinking is gone: lines go from a speaker to Unknown about as often as without the rule.
- 16 changes almost nothing anywhere (whole-meeting groups 28.2 → 28.0 at best).

Under the owner's condition the rule does not ship: every setting that changes anything either
hides a genuine quiet speaker with a look-alike voice or shows more wrong names while the meeting
runs. The branch stays for reference, not merged (`feat/lum-0311-hide-lookalike-fragments`, at
commit 03342a28).

Where the fragments come from. On the whole meetings, 74.7% of the speech in extra groups is
crosstalk (lines where two people talk at once, each for at least a fifth of the line), against
24.4% in people's main groups. A crosstalk line's voice is a mix of two people, so it founds a
group of its own. A rule that looks only at how much a group sounds like someone cannot tell such
a group from a quiet person with a look-alike voice.

One scorer detail, recorded rather than argued away: on one whole-meeting run (ES2002a, own turns,
one cut) the scorer's accuracy fell 1.7 points at strictness 6 and 8, while a strict
one-label-per-person count is identical with and without the rule (64.9%). The difference is the
scorer's credit for leftover lines still showing a label that was merged into a person's main
label earlier; the rule moved exactly those lines to Unknown. The run counts as a loss under the
owner's condition.

Tests (branch only): eight cases at the row-attribution layer, the saved-meeting case, and a live
case (a shown line keeps its speaker until Stop), with an undo check for each. Capabilities: the
replay bench and run-local measurement tools; no paid vendor sessions; the independent review
only if a change is proposed for merge.

2026-10-05 — Next: lines where two people talk at once (the owner's choice).

Asked what to do after the look-alike rule failed, the owner chose "Try two-voices signal". The
segmentation model (pyannote segmentation-3.0, which marks who is speaking in every 17 ms frame)
already marks the frames where two voices overlap, but it uses them only to end a turn. Founding,
the step that decides who exists, never learns how much of a line was two voices at once.

Plan, in order:

1. An offline check, with no change to the app. On the three whole meetings: each line's share of
   overlapped frames, and how well that share separates the lines in extra groups from the lines
   in each person's main group. On the look-alike legs and the composed meetings: how often a
   genuine new speaker's first lines would be flagged. If the marks do not pick out the fragment
   lines, stop and report.
2. If they do: a rule, off by default, that a line which is mostly two voices cannot start a new
   speaker. It can still join a speaker it matches; otherwise it shows as Unknown speaker. The
   share is measured from the segmentation masks (`speaker_engine/segmentation.rs`) where a line's
   audio is embedded, live (`speaker_engine/live_rows/runtime.rs`) and saved
   (`speaker_rederivation/row_replay.rs`), and founding (`speaker_engine/row_attribution.rs`)
   reads it.
3. Measured on every replay leg under the owner's rule (no leg loses accuracy or gains wrong
   names, live or final), with tests, undo checks and an independent review. The Unknown-speaker
   increase and a new voice's wait for its own label are reported, because a new person whose
   first words overlap someone else's may wait longer.

Capabilities, re-checked at the resume: the replay bench and run-local tools for the measurement;
the plain-language writing skill for owner-facing text; the independent reviewer (a separate agent
in the reviewer role) before any merge; no paid vendor sessions.

2026-10-06 — Lines where two people talk at once: built, measured in three forms, accepted for
review.

The offline check passed first, with no change to the app. The segmentation model's marks for
overlapping voices, read over the same ten-second windows the live passes already read, pick out
the fragment lines. On the three whole meetings, 45% of the speech in extra groups is in lines at
least 30% two voices, against 11% in people's main groups; at 50%, 34% against 3%. Judged from each
line's own audio instead, the noisy look-alike legs read as two voices for 37–80% of their speech,
so the rule uses the windows.

Three forms, each measured on every replay leg (72 runs):

1. Keep such lines out of founding altogether: fails at 0.3, at 0.5 and at Stop only. A person's
   own long lines heard as partly two voices could then only be recognised, which a line
   resembling two people rarely is decisively; 3–6 such lines per whole meeting (25–40 s) fell to
   Unknown and accuracy dropped.
2. Let them take part in founding and dissolve only a group made of them alone, in every pass: no
   run loses accuracy, but a new voice waited longer on the noisy look-alike legs (3.2 s → 4.7 s on
   average at 0.3; a live pass judges the newest lines from a window cut at the last 5-second
   step), and lines changed speaker more often while the meeting ran.
3. The same at Stop only, with such lines kept out of corroboration. This is the shipped form, at
   0.4 (`TWO_VOICE_BAR`). No run loses accuracy, and nothing changes while a meeting runs: new-voice
   wait, name latency and lines never named are identical on every run. After Stop, on the whole
   meetings (each speaker's own turns; lines as managed Soniox stamps them):

   | Measure (average per run) | Before | After |
   | --- | --- | --- |
   | Speech under the right person | 56.4%; 64.8% | 57.2%; 65.1% |
   | Wrong speech | 36.0%; 27.0% | 29.3%; 25.6% |
   | Speech shown as Unknown speaker | 7.6%; 8.2% | 13.5%; 9.3% |
   | Groups per meeting (four people) | 28.2; 19.8 | 19.4; 17.4 |
   | Name changes per meeting (the extra ones at Stop) | 271; 112 | 318; 121 |

   AMI two minutes on four services: accuracy unchanged, wrong 24.4% → 23.0%, groups 7.17 → 6.67,
   name changes 16.9 → 19.0. The look-alike legs, the composed meetings and the LibriSpeech shapes
   are unchanged. At 0.3 and at 0.5 one whole meeting (ES2002a, own turns, one cut) lost 0.1 and
   0.3 points of accuracy.

The exception, accepted by the owner on 2026-10-06 ("Accept, take to review"): one AMI Speechmatics
cut (line edges moved by up to 100 ms, seed 1) gains 0.6 points of wrong names, about 0.7 s. Short
one-voice lines once recognised into the dissolved group corroborate with three short lines of
another person into a mixed group. A first version also let the dissolved group's own two-voice
lines gather again in corroboration (0.9 points); keeping them out of corroboration fixed that.

Criterion 2 is therefore not fully met: groups fall everywhere, but name changes rise (all at Stop)
and the one cut above gains wrong names.

The saved pass applies the rule too. A saved meeting attributed again with the speaker models
(the whole ES2004a meeting, each speaker's own turns): groups 32 → 22, unnamed lines 31 → 53.

How it works: one run of the segmentation model per window now gives both the turns that keep two
lines apart and each frame's voice count (`ContextReading`); each line carries its one-voice and
two-voice speech (`VoiceCounts`); founding dissolves a group with no one-voice founder; such lines
take no part in corroboration; the live attributor passes the rule to its final pass only. The
replay harness now reads those windows on the live runtime's timing (finals identical on all 72
runs; one run's live numbers moved slightly).

Tests: row-attribution cases (a group of two-voice lines alone is no speaker; a two-voice line
joins its person through founding; corroboration takes none; a two-voice line may join a group
others corroborate; a dissolved group does not gather again around another line; no gap in group
numbers; the default; the share), voice counting per window, the runtime's per-unit counts, the
final-pass-only rule, a final pass over a meeting longer than the window, and a model-backed check
of the saved pass. Undo checks: 17 for the rule (16 caught by the unit tests; the saved pass's
wiring caught by the model-backed check). Capabilities: the replay bench and run-local tools; the
plain-language writing skill for owner-facing text; an independent reviewer (a separate agent)
and a native app check before merge.

2026-10-06 — Two independent reviews, and the rule with a voice library.

The first independent review (a separate agent, the reviewer role) approved with nits and found no
defect in the code. Its medium finding was a gap in the evidence: every replay ran with nobody
enrolled. Measured with a voice library — everyone enrolled, and only the most talkative person
enrolled (the usual case: the owner) — the rule cost accuracy with one person enrolled: four AMI
cuts lost 1.3–1.8 points, because a crosstalk group the library named as that person was dissolved
and its lines lost the name. A look-alike run also lost 1.5 points with one person enrolled, for a
different reason: one 1.1 s line heard as two voices takes no part in corroboration and goes from
its speaker to unnamed. The exemption below does not change that run.

The fix keeps a founded group made only of two-voice lines when the library's naming test approves
it at the moment groups are founded. A first version asked only that a profile be the group's clear
best match. The second review found that too loose: with one person enrolled there is no rival
profile, so nearly any crosstalk group resembling them was kept, and most kept groups stayed
anonymous "Speaker N" groups. The naming step's test — standing out from the reference voices above
the raw floor, a fair share of the best fit, and no rejection — is now one function shared with the
naming step, run with the bars the naming step would pick for the group's founders. Later steps
still leave some kept groups unnamed: on the library bench, with one person enrolled 3 of the 8
groups kept at one cut per leg end named and 5 stay anonymous; with everyone enrolled none of 8.
Which later step refuses them is not known; LUM-0315 follows it up.

Family averages on the whole meetings, with the rule off, the rule alone, and the rule with the
exemption (accuracy / wrong speech / groups shown for four people):

| Library | Line shape | Rule off | Rule alone | Rule with the exemption |
| --- | --- | --- | --- | --- |
| One person | Own turns | 29.8% / 62.7% / 27.7 | 30.6% / 55.7% / 18.7 | 30.5% / 56.6% / 20.3 |
| One person | Stamped | 38.5% / 53.2% / 18.3 | 39.0% / 51.8% / 15.9 | 38.9% / 52.1% / 16.6 |
| Everyone | Own turns | 3.7% / 94.1% / 26.8 | 9.0% / 84.3% / 19.5 | 8.4% / 86.1% / 23.2 |
| Everyone | Stamped | 18.8% / 78.4% / 17.0 | 19.2% / 77.4% / 15.0 | 19.0% / 77.9% / 16.3 |

On the AMI two-minute legs with one person enrolled, accuracy is 64.5% with the rule off, 64.0%
with the rule alone and 64.5% with the exemption. With everyone enrolled the scorer credits only
library names, so absolute accuracy is low in every column; the comparison between columns holds.
The averages hide large swings there: kept groups change the names of far more speech than they
hold. On ES2004a (own turns) the rule alone named 17.5%, 11.7% and 11.5% of the speech right on the
three cuts and the exemption brings it back to the rule-off 6.7%, 1.5% and 0.3% (about 130 s of
other lines lose a name at one cut); on ES2002a one cut goes from 8.0% to 36.5% (304 s of other
lines gain one). No run falls below the rule off.

Per run against the rule off, with the exemption:

| Library | Accuracy lost | Wrong names gained |
| --- | --- | --- |
| Nobody enrolled (72 runs) | none | one AMI cut, 0.6 points |
| One person enrolled (54 runs) | the look-alike run above, 1.5 points; two whole meetings, 0.03–0.04 points | none |
| Everyone enrolled (48 runs) | one whole meeting, 0.03 points | none |

With nobody enrolled the change is identical to the version measured before (all 72 runs). The
whole-meeting enrolment clips were cut from inside the scored meetings, which flatters absolute
accuracy but not the comparison; one meeting (TS3004a) could not enrol a speaker whose speech sits
under the embedder's silence floor, so "everyone" leaves it out.

The owner decided on 2026-10-06: first "Accept, continue" for the exceptions above, then, shown the
rule-alone column, "Keep the exemption" — on the bench no line the library named as an enrolled
person is lost, at the cost of fewer phantom groups removed — with LUM-0315 as the follow-up.

The reviews' other findings are fixed: the group counts are all groups shown for four people (not
extra groups; extra groups go from about 24 to 15 with nobody enrolled); the replay no longer reads
past the end of the audio; the runbook says what share of two voices takes a speaker away and that
a library-approved group can stay; and a unit test drives the saved pass with made-up readings, so
CI guards its wiring; a test pins the share bar chosen for a crosstalk group's founders. Undo
checks: 25 for the rule, 24 caught by tests; the trim of frames past the audio cannot be told apart
because the turn cutter already stops at the audio's end.

2026-10-06 — Landed: PR #483 merged as commit 28c9dce2, a squash of the reviewed head
(commit b68dc134), with every check green including the Linux speaker harness. Before the merge the
native app check ran twice (driven native core lane, background variant; a build of commit b68dc134;
the synthetic five-voice fixture; managed Soniox; nobody enrolled; a fresh data root each time).
Both runs saved 32 lines, 27 with a speaker, and found 5 speakers for 5 voices, each speaker holding
only its own voice's lines; no speaker disappeared at Stop, which the runbook treats as a defect on
this fixture. The first run was closed 51 s after Stop, before its recap arrived; in the second the
recap was saved 24 s after Stop (5 sections, 4 action items, no warning banner). The ticket stays In
Progress: small fragments of one person remain on real meetings, and LUM-0315 follows up the
crosstalk groups kept for the library that still end unnamed.

2026-10-06 — Measured, not shipped: judging a line by its main voice. After #483, leftover "Speaker
N" fragments still held 9.1% of the speech on the three whole public meetings (81 groups across six
runs). About half of that sat in groups that are one person split off; most of it sat in lines where
someone else talks underneath, too little of the line for the 40% rule. The owner chose an offline
lab: build each line's voice fingerprint without the moments the segmentation model hears two
voices, so a line with a voice underneath counts as its main speaker.

The first form cut every moment any window heard as two voices. It lifted whole-meeting accuracy
(stamped lines 65.1% to 66.7% right) and cut fragments to 7.2% of the speech, but it broke the
look-alike legs: the synthetic look-alike meeting has no overlapping speech, yet in its noisy
version some window hears two voices in 12.5% of the audio, so the cut removed real speech (one run
fell from 92.2% to 62.6% right). Requiring every window that covers a moment to agree removes those
false cuts (0.3% of that audio, and nothing with a 200 ms minimum) while keeping about half of the
real overlap in the AMI meetings (a two-minute cut: 11.4% to 5.7% of the audio; whole ES2004a: 8.4%
to 4.7%).

With agreement and the 200 ms minimum, the look-alike legs, the composed meetings and the
LibriSpeech shapes come out exactly as before, and the averages still improve: whole meetings,
stamped lines 65.1% to 66.6% right and 25.6% to 23.7% wrong, own turns 57.2% to 58.7% right, with
fewer groups and label changes. But 13 of 72 runs get worse on accuracy or wrong names (up to 2.1
points more wrong names at Stop, and 4.7 points more shown live on one two-minute AMI cut), and a
new voice waits longer for its label on some whole meetings. That misses the bar that no run loses
accuracy or gains wrong names, so it is not shipped and the lab code stays off main.

Found along the way: the 40% rule from #483 counts every window, so noise heard by one window can
mark a solo line as two voices (2 of 41 and 1 of 43 lines in the noisy look-alike legs). Next, the
owner's choice: measure the rule counting only the moments every covering window agrees on.

2026-10-06 — Measured, not shipped: the 40% rule counting only agreed moments; and the decision:
Deferred.

- **The change tried** (in the replay only, not merged): the rule counts a moment as two voices only
  where every window covering it hears two voices, and as one voice elsewhere. The rule judges
  voices only at Stop, when every window has been read, so the replay sees what the app would. With
  it off, the result equals today's on every field.
- **Result.** It recovers the one look-alike run accepted for #483 (one person enrolled, noisy
  ElevenLabs rows: 66.1% back to 67.6% right, as with the rule off). But real crosstalk is often
  heard by only one window, so the rule misses it and phantom groups return on real meetings: 14 of
  72 replay runs gain wrong names with nobody enrolled, 13 of 54 with one person enrolled and 12 of
  48 with everyone enrolled (for example whole ES2004a, own turns, one cut: 23 to 28 groups for four
  people and 40.8% to 42.9% wrong). Today's rule stays.
- **Decision (owner, 2026-10-06): Deferred.** Every measured way to shrink the remaining fragments
  (about 9% of the speech on the whole public meetings) makes some replay runs worse while improving
  the average: hiding small look-alike groups, judging each line by its main voice, and this rule.
  Reconsider with a new approach, such as a voice model that keeps one person's voice together more
  reliably across a meeting, or if the owner decides that a better average is worth a few worse
  runs. LUM-0315 stays open as a separate follow-up.

2026-10-07: A new approach measured, not shipped: let two very similar groups join below the plain
floor. The ticket stays Deferred.

- **Why it was tried:** on the app's own recording of the public meeting ES2002a, one person's lines
  (77 s of talk) sat in four small groups under the speaker floor, so that person never showed as
  a speaker. Their two largest pieces scored 6.05 on the normalised similarity (joining needs 1.8)
  but 0.502 on average plain similarity, under the 0.55 floor. The B fragments there looked the
  same (6.5 to 7.5, and 0.50 to 0.51).
- **The rule tried** (lab branch `spike/lum-0311-z-relax`, not pushed): after groups form, two of
  them join when their average normalised score reaches a high bar (5 or 6) and their plain
  similarity a lower floor (0.50 or 0.45), and no pair of their lines is held apart.
- **On the app's own recordings** it looked strong: ES2004a 78.3% to 84.8% of speech under the
  right speaker and 15.7% to 9.4% under a wrong one, 13 groups to 8, and wrong names while the
  meeting ran nearly halved; TS3004a 83.5% to 86.7%, 8 groups to 5. The joined groups were each one
  person's.
- **On the replay bench** (72 runs) it failed: 28 to 37 runs got worse depending on the setting.
  The look-alike recordings, two different people with similar voices, were joined into one
  speaker: on one run 92.2% to 66.0% of speech under the right speaker, and wrong names while the
  meeting ran rose from under 1% to about 18% on the clean look-alike runs. Several whole meetings
  also gained name changes.
- **Guards tried, none enough:** asking the turn model to have heard the two groups as one person
  at least once still joined the look-alikes (8 of 18 look-alike runs worse); at least three times
  protected them but then changed nothing anywhere; no separation at all between the groups still
  let them join (15 of 18 worse).
- **So** neither the similarity scores nor the turn model can tell a person's own fragment from a
  stranger who sounds alike. Joining two people under one name is the error the owner ranks worst,
  so this is not offered as a trade. The reconsideration condition above stands: a voice model
  that keeps one person's voice together more reliably.

2026-10-07 (later): the turn model's guard tried once more, with the usual normalised bar. Not
shipped; the ticket stays Deferred.

- **The rule:** after groups form, two of them whose average plain similarity is between 0.50 and
  the 0.55 floor may join when the turn model heard at least one pair of their lines as one speaker
  and nothing keeps them apart (lab branch `spike/es2002a-split-diag`, not pushed).
- **Why:** on a new capture of ES2002a in the app, one person showed as two speakers. Their main
  group and a small piece of them scored 8.1 on the normalised similarity but 0.507 on plain
  similarity, with one same-speaker reading and nothing separating them. On the app's own
  recordings of the three public meetings, every pair of groups at plain similarity 0.40 or more
  was one person.
- **Result:** on that capture it joined the piece back (81.9% to 86.0% of speech under the right
  speaker, 12.1% to 7.4% under a wrong one). On the replay bench it failed as before: 20 of 72 runs
  got worse, the look-alike recordings joined two people (one run fell from 98.3% to 90.8% under
  the right speaker); keeping it to the pass at Stop left 12 runs worse; asking for two readings, 8.
- **So** the turn model's same-speaker readings are fooled by look-alike voices as the voice
  embeddings are. The reconsideration condition above stands.

2026-10-08: the stronger voice models re-measured on today's engine (LUM-0303 had compared them
with every bar tuned for the shipped model). Not shipped; the ticket stays Deferred.

- **On the app's own recordings** both larger wespeaker models helped the meeting that splits
  most: ES2002a rose from 81.9-86.6% to 89.0-89.6% of speech under the right speaker with ResNet152
  or ResNet293 and a founding floor of 0.50. But ES2004a's second capture fell from 85.8% to 82.7%
  with ResNet152 (wrong names while the meeting ran 7.5% to 12.2%), and TS3004a gained a little
  wrong.
- **On the replay bench** ResNet152 made 42 to 43 of 72 runs worse on some measure, with or
  without the lower floor. It lifted the composed meetings (96.5% to 99.3-99.7%) and the whole
  meetings slightly (66.3% to 68.0-68.7% as stamped lines), but with the lower floor the
  look-alike recordings merged more often (wrong names while the meeting ran 8.5% to 12.6%).
- **So** a stronger model is not a drop-in improvement: it would need the bars that depend on its
  similarity scale re-tuned and measured again, and switching rebuilds every stored voiceprint from
  retained audio (LUM-0245 found 3 enrolled profiles with none left). That is a project of its own,
  and the owner's to start.
