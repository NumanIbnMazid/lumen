# LUM-0319: An enrolled person keeps their name when a small fragment overlaps their lines

**Status:** Done
**Landed:** commit 8503712525e325976e520550f62261a3ff17333c (PR #505)
**Issue:** #500
**Created:** 2026-10-06
**Updated:** 2026-10-07
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0300, LUM-0315, LUM-0311

## Problem

With a voice library, the naming step gives an enrolled person's name to their main group, and then
the overlap rule (LUM-0300) can take it away again: when two groups heard at the same moment both
fit one person, both lose the name. The rule exists so that two people who both resemble an
enrolled voice cannot get that name. On whole public meetings, though, the competing group is
usually a small fragment (2.9-16 s, often crosstalk) that overlaps the person's own lines, and it
takes the name off hundreds of seconds of that person's speech.

Measured on the library bench (per-group diagnostics, run-local, never committed): on AMI ES2004a
with everyone enrolled, B (334 s), D (224 s) and C (127.5 s) were each named and then lost the name
this way; on AMI ES2002a, B (386 s) and D (296 s). LUM-0315 fixes the part caused by crosstalk
groups kept for the library; ordinary small groups remain.

**User impact:** with enrolled voices, a meeting's main speakers often read as unnamed or
"Speaker N" for nearly the whole meeting.

## Goals

A group that holds far more of a person's speech than a small overlapping group keeps that person's
name; groups of similar size heard at the same moment still both lose it.

## Scope

### In scope

- A lab first: a ratio of held line time above which the larger group keeps a contested name, with
  and without a condition that the larger group also fits the person at least as well, measured on
  the library bench with one person and everyone enrolled.
- The chosen rule in `apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs` (the overlap
  rule), with tests at the row-attribution layer.

### Out of scope

- The naming bars and the two-voice rule.
- Meetings with nobody enrolled: the overlap rule only concerns library names.

## Acceptance criteria

1. On the library bench, the whole meetings' main groups keep their enrolled names where only small
   overlapping groups that fit the person no better competed.
2. No run gains wrong names or loses accuracy, with one person or everyone enrolled; nobody
   enrolled is unchanged.
3. The LUM-0300 identity tests keep passing: two similar-sized groups heard at once still both lose
   the name.

## Verification

`tools/library-bench.py` and the replay bench (run-local); focused Rust tests with undo checks; an
independent review; CI; a native check.

## Notes

2026-10-06: Opened under the owner's unattended delegation (decide by evidence) after the LUM-0315
diagnosis showed main groups losing their names in the overlap rule to small ordinary groups.
Capabilities: the library bench with run-local per-group diagnostics; an independent reviewer
before any merge.

2026-10-07: Labbed, decided and built.

- **Lab** (library bench, on top of LUM-0315's fix; run-local): the larger group keeps a contested
  name when it holds at least N times the other's line time, optionally only when it also fits the
  person at least as well. Against the LUM-0315 fix, with everyone enrolled, accuracy on the whole
  meetings (lines as Soniox stamps them / each speaker's own turns): N = 10, 48.3% / 41.3%; N = 20,
  43.5% / 27.3%; N = 10 with the fit condition, 43.5% / 37.0% (from 19.3% / 13.8%). With one person
  enrolled, N = 10 with or without the condition: 54.5% / 47.4% (from 39.0% / 30.6%). No variant
  lost accuracy or gained wrong names in any run; the look-alike legs did not change. Name changes
  rose in four to seven runs per variant and library (by 1 to 35); for the chosen rule, five runs
  with each library (by 5 to 25 with everyone enrolled, 1 to 20 with one person).
- **Decision** (owner's unattended delegation; the standing rule that unnamed beats wrong): N = 10
  with the fit condition, the more cautious variant: the larger group keeps the name only when it
  also fits the person at least as well as the smaller one. That stops a talkative sound-alike from
  keeping an enrolled person's name when the person's own lines fit their enrolment better; it does
  not when the person's group is short, or mixed with the sound-alike's voice, and fits worse. The
  bench has no such meeting. Cost: in two ES2002a runs with everyone enrolled a small overlapping
  group fits the person better than their own main group, so both still lose the name (39.2% and
  33.8% without the condition against 10.5% and 7.8% with it); no cost with one person enrolled.
- **The change** (branch `fix/lum-0319-main-group-keeps-its-name`): `OVERLAP_DOMINANCE` (10) and
  `Opts::overlap_dominance` in the overlap rule of
  `apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs`; LUM-0315's rule still comes first
  (a group kept only for the library gives the name up alone). Tests in
  `apps/desktop/src-tauri/src/speaker_engine/row_attribution/overlap_dominance_tests.rs`.

2026-10-07: Reviewed.

- **Independent review** (request changes, small), all addressed: a test with the fragment's line
  first (the second branch of the decision was untested); the comment and this ticket now say what
  the fit condition does and does not protect against; acceptance criterion 1 reworded to match the
  chosen rule (the main groups of the two ES2002a runs above still lose the name to a small group
  that fits better); the name-change counts corrected. Also: the decision moved into a small
  function with its own test; a group that only contests the name can no longer keep it (the more
  cautious reading, so its lines keep the refusal as before; nothing the bench measures changes);
  the size test is pinned to line time, not line count; each group's fit is computed once inside
  the work budget; the replay knob refuses ratios below 1.
- **This branch's build at commit b2197955** on the full library bench reproduced the lab build
  exactly (0 of 102 runs differ); the later review fixes change refusals only, not the names any
  pass shows.
- **Follow-up to consider:** a look-alike leg in which an enrolled person speaks briefly over a
  talkative look-alike, measured with and without the rule and with and without the fit condition.

2026-10-07: Landed and closed.

- PR #505 merged on main as commit 85037125, a squash of the reviewed and checked head, after an
  independent review (request changes, all addressed) and an approving delta review, CI 14 of 14
  including the DER regression gate, undo checks each caught (seven, then eight on the reworked
  code), a library bench run of its build at commit b2197955 that reproduced the lab build's
  results (the later fixes change refusals only), and native checks of the builds at
  commit b2197955 and commit d335db60 (driven native core lane, background variant, the registered
  five-voice fixture, managed Soniox): five saved speakers for five voices, none taken away at Stop,
  and the recap saved both times.
- **Acceptance criteria met.** (1) On the library bench the whole meetings' main groups keep their
  enrolled names where only small overlapping groups that fit the person no better competed
  (accuracy with everyone enrolled 19.3% to 43.5% and 13.8% to 37.0%; with one person enrolled
  39.0% to 54.5% and 30.6% to 47.4%). (2) No run lost accuracy or gained wrong names with one person
  or everyone enrolled; nobody enrolled is unchanged because the rule only concerns library names.
  (3) The LUM-0300 identity tests pass: two similar-sized groups heard at once still both lose the
  name.
- **Status: Done.** Follow-up to consider: the look-alike leg in the note above.
