# LUM-0300 — A voice-library name goes only on its owner's voice

**Status:** In Review
**Issue:** #438
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:** commit 09525ce64911c76b70e6a7602537d13f595d8359 (PR #446), commit a5f2b2262db5844597a2eb2b2ba33f75662a0a7a (PR #451)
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
`MIN_COHORT_Z_FOR_WELL_EVIDENCED_MATCH`, `MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z`), and, like the
matcher, never below raw cosine 0.30 (`gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT`, a tight comparison
can make a meaningless cosine look like a large z). Three details came from the independent review:

- A group refused only for not standing out still counts in the overlap rule — two groups heard at
  the same moment that both fit one person lose that person's name together. Without this, refusing
  the weaker group handed the name to the stronger look-alike (measured by the reviewer: final
  accuracy 98.9% → 64.6% on a held-out leg with C enrolled and absent).
- The refusal becomes a veto the saved meeting's re-derivation respects only when the name is
  refuted — z below 3.0 (`LIBRARY_VETO_Z`), or raw cosine below 0.30 for a group of two lines or
  more (the engine calls one line confidently different only below 0.15) — not when a match merely
  falls short of 3.5: correct one-line groups on AMI score z 3.6–4.5, just above the bar.
- With no cohort at all the other checks would decide alone; that cannot happen in production, where
  the reference set is built for the shipped embedding model (the matcher itself would fall back to a
  fixed cosine floor).

**Result** (committed evaluator, check off → on).

135 legs with profiles from another corpus (LibriSpeech readers enrolled; the six shapes' readers are
in the reference set, which flatters these numbers — see Measured above):

| Library | Legs | Wrong-name row-passes | Final correct (mean) | Live correct (mean) |
|---|---|---|---|---|
| One enrolled person who is not in the meeting | 77 | 18,655 → 0 | 85.1% → 94.9% | 82.7% → 93.0% |
| One enrolled person who is in the meeting | 47 | 3,227 → 2,244 | 91.9% → 91.9% | 87.2% → 89.0% |
| Everyone enrolled | 11 | 32 → 14 | 93.8% → 94.5% | 92.9% → 93.2% |

20 in-domain legs — the owner's case: each AMI and held-out speaker enrolled from their own
recording (same microphone and room) and removed from the meeting, so the enrolled person is absent
(the reviewer's recipe and inputs; `tools/indomain-make-inputs.py` in the run directory):

| Legs | Wrong-name row-passes | Final correct (mean) |
|---|---|---|
| All 20 | 10,331 → 1,289 (−88%) | 71.1% → 78.1% |
| The AMI meeting, 12 legs (three vendors × four speakers) | 9,087 → 214 (−98%) | |
| AMI with D enrolled and absent (B sounds like D) | 9,041 → 182 | 35.6% → 74.5% |

No in-domain leg gets worse. Of the 1,289 wrong-name row-passes left, 214 are on the real AMI
meeting (168 of them with D absent on Speechmatics' word-sized lines); the rest are on the held-out
fixture's synthetic look-alikes (A, C and D absent: 196, 82 and 233–286 row-passes), which neither
the speaker model nor the segmentation model tells apart (LUM-0303).

Where a measure falls:

- With only B enrolled on four LibriSpeech shapes, B's own-name share falls 2.3–2.6 points. Harmless:
  B's first line sits between two of A's lines and shows A's speaker in both runs; before, A's speaker
  wrongly carried B's name, which the scorer counted as B's own. B's name now first appears at 15.4 s
  instead of 6.4 s.
- Held-out degraded with only C enrolled (C present): the overlap rule now removes C's name when C's
  group and its look-alike A's collide, as it did before this change — the leg's wrong-name
  row-passes 200 (first version of this change) → 64, A's own 189 → 60; C's own lines show C's name
  less (live 59.4% → 44.7%, the base value).
- The dominant-shape legs vary by about 0.2 points between identical runs; changes that small are
  noise.

## Against the criteria (both parts)

1. Wrong names fall to zero on the registered fixture legs and by 80% overall: with the enrolled
   person in the meeting, met on AMI (−88%, part 1); not met on the held-out fixture's synthetic
   look-alikes (A and C, group-to-group z 9.5 against 7.4–9.6 for real splits; LUM-0303). With the
   enrolled person absent: met for profiles from another corpus (18,655 → 0 over 77 legs) and on the
   real AMI meeting in-domain (−98%); in-domain overall −88%, not zero, the rest on the synthetic
   look-alikes (part 2, section above).
2. Correctly named time for enrolled voices falls by no more than 2 points on any leg: not met on
   five legs — B with only B enrolled on Speechmatics' word-sized lines (−8 points, part 1: some of
   B's lines sit in groups that are mostly another person, which rightly lose B's name; that leg's
   accuracy still rises 51.8% → 75.2%), and B on four LibriSpeech shapes (−2.3 to −2.6, part 2,
   harmless as described above).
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
the naming step and the lone-line rescue (`library_match_z`). Results above. Capabilities: no
skill loaded (engine code inside the established speaker-engine patterns); the offline evaluator;
an independent reviewer before merge.

2026-09-30 — PR #451 review: changes required, all taken. (1) A group refused only by the cohort
check now still claims the name in the overlap rule; the reviewer's in-domain case (C enrolled and
absent, A its look-alike) had fallen 98.9% → 64.6% final without it and is back at 98.9%. (2) The
benchmark now includes the owner's case — 20 in-domain legs, results above; the claims about
"zero" are limited to profiles from another corpus. (3) Statements corrected: B's own-name share
falls on four LibriSpeech legs (harmless, explained above); the criteria have their own heading;
"stands aside as the matcher does" was wrong. (4) A refusal is a saved-pass veto only when refuted
(z < 3.0 or cosine < 0.30). (5) Tests: eleven in `library_cohort_tests.rs`; each of these changes
fails at least one — both bars at 3.0 or at 4.5, the reference exclusion removed, the ten-row relaxed
bar applied to every group or to none, the overlap claim removed, the veto at the bar itself.
(6) The helper's doc no longer swallows `duplicate_profile_groups`' doc. (7) The matcher's 0.30 floor
is copied (26 fewer wrong-name row-passes in the lab, none correct lost).

2026-09-30 — Delta review: approved with nits, all taken. A cosine-floor refusal is a veto only for
a group of two lines or more; four more tests pin the overlap claim with the refused line first, the
share guard on the claim, the floor in the lone-line rescue, and where the 3.0 veto bar sits (each
fails when its behaviour is changed); wording corrected (the only-C leg's counts, where the remaining
in-domain wrong names are).

2026-09-30 — Both parts landed on main under the recorded local-verification protocol (`pnpm
ci:parity` passed at the verified head, whose tree the squash commit matches; the owner's written
authorization is quoted on the PR): PR #446 (a library name only for the group that is that person)
as commit 09525ce6, and PR #451 (only for a voice that stands out as them, when that person is
absent) as commit a5f2b226. In Review: what remains is verification — criterion 3 (the read-only
replay of the reported meeting, counts only) and a native check with a partial library.
