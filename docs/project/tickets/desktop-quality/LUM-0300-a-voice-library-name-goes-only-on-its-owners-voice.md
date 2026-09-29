# LUM-0300 — A voice-library name goes only on its owner's voice

**Status:** In Progress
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

## Cause (measured 2026-09-30)

Offline, on the AMI four-person meeting (Soniox, Speechmatics and ElevenLabs lines with their real
arrival times) and the registered held-out fixture, with the library holding everyone, nobody, or just
one of the people in the meeting:

- With one person enrolled, the voice that sounds most like them took their name for most of the
  meeting, live and after Stop. With only speaker D enrolled, speaker B's group took D's name on
  every vendor; final accuracy fell from about 80% to 52–58%.
- Why: a group gets a library name when its cosine to the profile clears a floor of 0.25 and beats
  the runner-up *profile* by a margin. With one person enrolled there is no runner-up, so the margin
  always passes, and B's group (cosine 0.26–0.30 to D's profile, against 0.80–0.90 for D's own
  group) took the name. A profile may name several groups on purpose — one person split in two stays
  one name — and the live view then merged B and D into one speaker.
- Cohort-normalised scores (z against the reference cohort) do not separate right from wrong here:
  true matches score z 9–15 on AMI and 2–3 on the synthetic meetings. Raw cosine does not transfer
  either (see `asnorm`).

## Decision

A profile names a group only when that group fits it at least a share of what the best-fitting group
in the same meeting does — a comparison inside one recording, so its scale does not matter:

- Groups of at least 4 rows need 0.6 of the best fit. Measured over every live pass of the AMI legs,
  other people's well-heard groups reached at most 0.50 and the enrolled person's own at least 0.75.
- Groups of 1–3 rows need 0.4. Their fit rests on too little audio: the enrolled person's own short
  fragments reached as little as 0.43 and other people's as much as 0.61, so nothing separates them,
  and a strict bar strips the enrolled person's own short lines (−15.6 points on one leg at 0.5).
- The best fit is taken per enrolled *person*: every enrolment of one voice (profiles at 0.80 cosine
  or more, `duplicate_profile_groups`) shares one, and only groups that fit that person better than
  anyone else count toward it. A group refused by this rule carries the refusal, for every
  enrolment of that person, on its rows, so a later saved-meeting pass cannot hand the same stored
  speaker back to it. Brief groups refused below 0.4 carry it too, on purpose: the enrolled
  person's own short fragments measured 0.43 or more. The refusal lives only in that meeting's
  rows; nothing writes it into the voice library.
- Caveat: the three numbers (0.6, 0.4, 4 rows) were chosen on the same two-minute AMI window the
  results below are reported on; the synthetic legs and the held-out fixture are the only
  out-of-sample checks.

## Result (offline benchmark, 2026-09-30)

With one of four people enrolled (12 AMI legs, 8 held-out legs), rule off → on. Library-mode
accuracy here is scored as since commit 559b4821: an anonymous speaker counts as correct, one to one,
for a person nobody enrolled. Library-mode figures in tickets before that commit gave it no credit,
so they cannot be compared with these.

| Leg | Final correct | Live correct | Wrong-name row-passes |
|---|---|---|---|
| AMI Soniox, only D | 58.3% → 79.4% | 50.5% → 83.3% | 1,492 → 72 |
| AMI Speechmatics, only B | 51.8% → 75.2% | 47.6% → 78.5% | 3,003 → 66 |
| AMI Speechmatics, only D | 53.0% → 76.2% | 49.3% → 77.2% | 7,459 → 1,317 |
| AMI ElevenLabs, only D | 52.4% → 82.9% | 47.7% → 84.1% | 1,128 → 14 |
| Held-out clean, only D | 65.7% → 99.2% | 55.0% → 83.5% | 183 → 77 |
| Held-out clean, only A | 72.7% → 99.2% | 58.5% → 82.4% | 98 → 98 |
| Held-out clean, only C | 76.3% → 99.2% | 81.2% → 70.2% | 59 → 155 |
| Held-out adverse, only D | 42.7% → 67.3% | 49.7% → 63.1% | 83 → 93 |
| Held-out adverse, only C | 67.3% → 70.6% | 64.8% → 44.7% | 77 → 64 |

Across the AMI legs, the time an unenrolled voice spends under an enrolled name falls 88% (13,137 →
1,524 row-passes; a row-pass is one line shown one way for one pass, about a second), and the lowest
final accuracy with one person enrolled rises from 51.8% to 73.5%. With everyone or nobody enrolled,
and on the six synthetic meeting shapes, nothing changes beyond the replay's own run-to-run noise of
a few tenths of a point. Across the eight held-out legs wrong names are flat (636 → 626 row-passes):
the D legs improve, and on the clean only-C leg the unenrolled voice A shows C's name for more
passes (56 → 152) — the harm this ticket targets, on the look-alike pair described below.

**The enrolled person absent from the meeting (independent review, 2026-09-30).** When the
enrolled person is not in the meeting — or not yet in the live window, early in a meeting or
after they go quiet — a similar stranger's group is its own best fit, so this rule cannot refuse it
and only the 0.25 raw floor stands in the way. Measured by the reviewer with the committed evaluator
on the LibriSpeech meeting shapes, enrolling one reader who is not in the meeting: in 5 of 11 legs
an unenrolled reader carried the absent person's name (92–664 row-passes); in the worst (balanced,
reader 1320) one speaker kept that name in the saved result too (final accuracy 66.6%). Rule on or
off made no difference there. Most enrolled people are absent from any given meeting, so this case
matters as much as the one fixed here; it is fixed by the cohort check in the next section. (The
direction first suggested — calibrating each profile against its own enrolment audio — needs audio
the library does not keep: each profile stores one averaged voiceprint. The matcher's existing
cohort check works without it.)

## The enrolled person absent (cause and fix, 2026-09-30)

**Cause.** The older voice-library matcher (`library_match.rs`, `gates::cohort_normalised_match`)
names a voice only when the match stands out from people it is not: its cosine to the best profile,
in standard deviations above its cosines to every other enrolled person — padded with the reference
voices that ship with the app when fewer than five others are enrolled — must reach z 3.5 (3.3 for a
well-heard group). That bar was measured against real recordings when it was set (every supported
name at 3.44 or more, every refuted one at 3.12 or less). The live row attributor, which now names
every live and saved group, never applied it: its naming step (stage 4) and its rescue of a lone line
the library vouches for (stage 3d) used only the 0.25 raw floor and the margin over a rival profile.
With the enrolled person absent there is no rival and no better group, so a stranger who resembles
them took their name.

The cause section above says cohort-normalised scores do not separate right from wrong; that was
the symmetric score the grouping uses (`asnorm`, the ten nearest references on both sides), asked
to tell a present look-alike from the person. The matcher's one-sided score against all impostors
separates the absent case cleanly (below), and does not separate the present look-alike, which the
share rule above handles.

**Measured** before choosing (temporary logging in a scratch copy, never committed), over every
naming candidate in 135 offline legs — the AMI meeting on three vendors, the held-out fixture clean
and degraded, the six LibriSpeech meeting shapes; everyone enrolled, one person, or one reader who is
not in the meeting:

- every group the current rules named correctly scored z 3.60 or more (AMI groups of 1–3 lines: 3.60;
  of 4+ lines: 5.31 or more; the other fixtures 4.40 or more);
- every group named after an absent person scored 2.90 or less;
- lone lines the library vouched for: 535 correct at z 4.40 or more, 230 absent-person at 1.99 or less.

The LibriSpeech readers of the six shapes are themselves in the reference set, which pulls a
stranger's score down; recomputed with each voice's own reference left out, 185 of the 11,635
absent-person row-passes (two legs, groups of one or two lines) would still clear 3.5. AMI and the
held-out fixture are not in the reference set, so their result needs no such correction.

**Decision.** Stage 4 and stage 3d apply the matcher's own rule and cohort (`library_match_z`):
z 3.5, or 3.3 for a group of ten rows or more (`gates::MIN_COHORT_Z_FOR_MATCH`,
`MIN_COHORT_Z_FOR_WELL_EVIDENCED_MATCH`, `MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z`). A group refused
this way carries the refusal like a share refusal. Without a cohort (a reference set from another
embedding model and fewer than five other people) the check stands aside, as the matcher's does.

**Result** (committed evaluator, check off → on, all 135 legs), by library condition (mean over
legs):

| Library | Legs | Wrong-name row-passes | Final correct | Live correct |
|---|---|---|---|---|
| One enrolled person who is not in the meeting | 77 | 18,655 → 0 | 85.1% → 94.9% | 82.7% → 93.0% |
| One enrolled person who is in the meeting | 47 | 3,227 → 2,410 | 91.9% → 91.9% | 87.2% → 89.3% |
| Everyone enrolled | 11 | 32 → 14 | 93.8% → 94.5% | 92.9% → 93.2% |

The real-meeting legs with an absent person enrolled: AMI Speechmatics 43.5% → 73.5% final (6,073
wrong-name row-passes → 0) and 64.0% → 73.5%; AMI ElevenLabs 51.9% → 81.5% (847 → 0) and 71.6% →
81.5%; AMI Soniox 52 → 0 wrong-name row-passes, accuracy unchanged. No correct name was lost on any
leg; every one-enrolled AMI leg is unchanged. One leg is worse on one measure: held-out degraded
with only C enrolled, where the look-alike voices A and C sit in one group (LUM-0303). That group
is now named C more often, so C's own lines show C's name far more (13 → 122 row-passes) and A's
lines show it more too (60 → 189); the leg's live accuracy still rises (44.7% → 59.4%).


Against the criteria:

1. Met on AMI (−88%) when the enrolled person is in the meeting. Not met on the held-out fixture:
   two of its synthetic voices (A and C) are as alike to the embedding model as one real person's
   split groups (group-to-group z 9.5, against 7.4–9.6 for real splits), so while groups are still
   short no naming rule can tell them apart; the saved result on clean audio is right (99.2%) but live
   accuracy on the only-C legs falls 81.2% → 70.2% (clean) and 64.8% → 44.7% (degraded). With the
   enrolled person absent, met: 18,655 → 0 wrong-name row-passes over 77 legs (the cohort check
   below).
2. Not met on one leg: with only B enrolled on Speechmatics' word-sized lines, B's own-name share
   falls 8 points (every other leg within 2), because some of B's lines sit in groups that are mostly
   another person, and those groups rightly lose B's name. That leg's overall accuracy still rises
   51.8% → 75.2%.
3. Not yet run: a replay of the reported meeting needs a harness that reads the private meeting in
   place, read-only, without copying audio, rows or voiceprints anywhere; not built yet.

## Verification

`live_rows::eval` and saved-row benchmark legs with a partial library; focused Rust suites; the
speaker-harness legs; a native run with part of the fixture's voices enrolled; independent review.

## Notes

2026-09-30 — Opened from the 2026-09-29 real-meeting report and the LUM-0287/LUM-0292 measurements.
Capabilities: none selected yet; the offline evaluator, an implementer and an independent reviewer
are expected, as for LUM-0296.

2026-09-30 — In Progress. Measured the cause and the fix with the committed offline evaluator, which
now also scores each voice (first own label, borrowed, unknown and wrong-name row-passes; see
commit 559b4821). Capabilities: no skill loaded (engine code inside the established speaker-engine
patterns); the offline evaluator; an independent reviewer before merge. Temporary engine logging used
to read scores during measurement was never committed.

2026-09-30 — PR #446 review: changes required. Fixed: the best fit was kept per library entry, so a
person enrolled twice let a similar stranger take the second enrolment's name (now per person, with
a test); a group refused by the rule now carries the refusal so the saved-meeting pass cannot
reinstate the name (test); the split test now builds a real split (two groups at 0.41 to each other,
0.64 to the profile) and a new test pins the 0.6 bar for well-heard groups; the result above now
lists every changed leg and the look-alike regressions. Recorded, not fixed: the absent-person case
(above) — this ticket stays open after this change lands.

2026-09-30 — Delta review: approved with nits, all taken. The refusal now names every enrolment of
the refused person (test); a new test splits one person unevenly (0.71 and 0.53 to the profile) so
the settled share cannot be raised past the enrolled person's own spread without a failure; the
comments say which rows a group's size counts and that brief refusals are recorded on purpose.
Follow-up for the absent-person work: a group's size counts every row recognised into it, but its
voice centroid is built only from the rows that founded it, so a group can count as well heard
while its centroid rests on one or two rows. Choosing the brief or settled share by the centroid's
own rows (or voiced audio) would match the reason for the split; it changes which share applies,
so every leg would need re-measuring. It can only ever drop a name, never add a wrong one.

2026-09-30 — Part 2, the enrolled person absent: found that the older library matcher's cohort
check (z 3.5 against every other enrolled person and the bundled reference voices) was never
applied by the live row attributor; measured it over every naming candidate in 135 offline legs
with temporary logging in a scratch copy (never committed) before choosing it; implemented it in
the naming step and the lone-line rescue (`library_match_z`), with four tests that each fail when
the check is removed from the step they cover, and two that fail when the bar is set far too high.
Results above. Capabilities: no skill loaded (engine code inside the established speaker-engine
patterns); the offline evaluator; an independent reviewer before merge.
