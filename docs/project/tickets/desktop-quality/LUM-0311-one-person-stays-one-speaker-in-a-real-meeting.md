# LUM-0311 — One person stays one speaker through a real meeting

**Status:** In Progress
**Issue:** #473
**Created:** 2026-09-30
**Updated:** 2026-10-01
**Landed:** commit 91c95d55 (#474; part of the work, the ticket stays open)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0103, LUM-0292, LUM-0133, LUM-0303, LUM-0305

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

2026-10-01 — Landing record: PR #474 merged as commit 91c95d55, on the owner's decision to merge with
the Linux speaker-harness check red, because it fails identically on main (LUM-0313). Before the
merge: PR Checks passed on hosted Linux, the independent review approved, and the built app's
native check on the synthetic five-voice meeting showed five speakers for five voices, each holding
one voice. The ticket stays In Progress for the fragments of a person that remain.
