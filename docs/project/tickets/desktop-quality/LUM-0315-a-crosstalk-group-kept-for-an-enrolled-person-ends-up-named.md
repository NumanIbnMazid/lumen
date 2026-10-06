# LUM-0315 — A crosstalk group kept for an enrolled person ends up named

**Status:** In Progress
**Issue:** #484
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0311, LUM-0300

## Problem

The two-voice rule (LUM-0311) dissolves, at Stop, a founded group made only of lines that were at
least 40% two people talking at once. To protect an enrolled person's named lines it keeps such a
group when the voice library's naming test approves it at the moment groups are founded. Later
steps still leave many of these groups unnamed. On the replay bench, at one cut per leg:

- one person enrolled: 8 groups kept, 3 named, 5 anonymous "Speaker N" groups;
- everyone enrolled: 8 kept, none named.

The anonymous ones give back part of the rule's gain: groups shown per whole meeting of four people
are 20.3 against 18.7 without the exemption (one person enrolled), and 23.2 against 19.5 (everyone
enrolled). A kept group that resembles a person also marks that person as taken, which stops the
library vouching for their lone lines.

With everyone enrolled the kept groups change the names of far more speech than they hold — the
clearest lead to the later step. Speech under the right person per run (each speaker's own turns):

| Run | Rule off | Rule alone | Rule with the exemption |
| --- | --- | --- | --- |
| ES2004a, as built | 6.70% | 17.52% | 6.70% |
| ES2004a, edges moved (seed 1) | 1.41% | 11.73% | 1.47% |
| ES2004a, edges moved (seed 2) | 0.34% | 11.52% | 0.34% |
| ES2002a, as built | 8.40% | 8.03% | 36.48% |

On ES2004a, as built, about 25 s sits in kept groups while about 130 s of other lines lose the
name of one enrolled person; on ES2002a, as built, about 304 s of other lines gain the name of
another. No run falls below the rule off.

The naming test itself is shared with the naming step (`library_name_holds`) and run with the bars
the naming step would pick for the group's founders, so the refusal comes from a later step: the
overlap rule, a better fit found later among corroborated groups, refusals through recognised
rows, or naming clashes. Which one is not known yet.

## Goals

Every group the two-voice rule keeps for the library ends named, so the exemption protects enrolled
people's lines without keeping phantom groups.

## Scope

### In scope

- Per-group diagnostics on the library bench (run-local, never committed) to find the step that
  leaves a kept group unnamed.
- A change that keeps only groups that end named — for example, dissolving after the naming step a
  group kept only for the library that stayed anonymous — in
  `apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs`, with tests at the row-attribution
  layer.

### Out of scope

- The naming step's own bars, and the two-voice bar.

## Plan

1. Log, per kept group, the naming step's verdict and the step that refuses it, on the library
   bench with one person and everyone enrolled.
2. Choose the change the evidence supports; record the alternatives.
3. Measure with nobody, one person and everyone enrolled, against the rule as merged in #483.

## Acceptance criteria

1. On the library bench every group the rule keeps for the library ends named.
2. Compared with the rule as merged in #483, no run loses accuracy or gains wrong names, with or
   without a library.
3. Nobody enrolled: unchanged.

## Verification

`tools/library-bench.py` and the replay bench (run-local); focused Rust tests with undo checks; an
independent review before merge.

## Notes

2026-10-06 — Opened on the owner's decision to keep the library exemption in LUM-0311 ("Keep the
exemption"), as the follow-up the second independent review of PR #483 pointed to. Capabilities:
the replay bench with enrolled libraries and run-local diagnostics; an independent reviewer before
any merge.

2026-10-06 — Started: diagnosed and built.

- **Diagnosis** (per-group diagnostics on the library bench, run-local, never committed; one cut per
  leg and every cut, rule at its default): with everyone enrolled, 30 groups were kept for the
  library: 4 ended named, 6 were refused for fitting the person far worse than their own group, and
  20 lost the name in the overlap rule. With one person enrolled, 25 were kept: 7 named, 4 refused
  for the share, 14 lost to the overlap rule. In almost every overlap conflict the other group was
  the person's own main group, holding 100-390 s, and it lost the name too: two groups heard at the
  same moment that both fit one person lose the name together, and a crosstalk group overlaps the
  person it resembles by nature. That is the "far more speech than they hold" in the problem above.
- **The change** (branch `fix/lum-0315-kept-groups-end-named`): a group kept only because the
  library approved it gives up a contested name alone when the other group is an ordinary one (two
  kept groups, or two ordinary groups, still both lose it); and a kept group that ends without the
  name is dissolved after naming (its rows left unowned, open to neighbour fill; a group holding a
  row a reader decided is left alone), with no gap left in the group numbers. Nobody enrolled: no
  group is kept this way, so nothing changes. Tests in
  `apps/desktop/src-tauri/src/speaker_engine/row_attribution/kept_group_tests.rs`; four undo checks,
  each caught.
