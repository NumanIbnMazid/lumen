# LUM-0325: A stronger voice model keeps one person together

**Status:** In Progress
**Issue:** #518
**Created:** 2026-10-08
**Updated:** 2026-10-08
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** research
**Related:** LUM-0311, LUM-0303, LUM-0245, LUM-0324

## Problem

In real meetings the app still shows one person as two speakers, or never shows a quiet person,
when pieces of that person's voice score just under the bar that keeps two groups apart (plain
similarity 0.55 with the shipped voice model, wespeaker ResNet34-LM). Lowering the bar joins
strangers whose voices sound alike (LUM-0311). On a new capture of the public meeting AMI ES2002a
in the app, one person showed as two speakers and two people stayed hidden; their pieces scored
0.50 to 0.54.

A larger voice model from the same public release, wespeaker ResNet152-LM, separates voices more
finely. On the app's own recordings of ES2002a it lifts the share of speech under the right speaker
from about 82-87% to 89%. But with every threshold still tuned for the shipped model it makes 42 to
43 of 72 replay runs worse on some measure: with a lower bar the look-alike recordings merge more
often, and one whole-meeting run drops 6 points.

**User impact:** in real meetings some people appear as two speakers or not at all, and their
lines read "Unknown speaker" or carry the wrong name.

## Goals

Learn whether ResNet152, with its own thresholds, keeps one person together in real meetings
without joining look-alike strangers, and what a switch would cost.

## Scope

### In scope

- Measurement only. Find the thresholds that depend on the voice model's similarity scale for
  ResNet152, under which no replay run, no library run and none of the app's own recordings get
  worse; or show that no such set exists.
- Lab switches in the replay harness (`apps/desktop/src-tauri/src/speaker_engine/live_rows/eval.rs`
  already takes `LUMEN_LRA_EMBEDDER_MODEL`, `LUMEN_LRA_COHORT_DIR` and the founding bars) on a lab
  branch, never merged; run-local tools in the run directory.
- The costs: CPU per voice sample, model size, the voiceprint rebuild.

### Out of scope

- Switching the shipped model. That is the owner's decision after the measurements: it would
  download about 80 MB, cost about 4x CPU per voice sample, and rebuild every stored voiceprint
  from retained audio (LUM-0245 found 3 enrolled voices with none left).
- ResNet293 (about 7x CPU), unless ResNet152 fails for a reason a larger model would fix.

## Plan

1. Score distributions: for the shipped model and ResNet152, the plain similarity and the
   normalised score of pairs of founding groups, split into one person and two people, on the
   app's own recordings of three public meetings and on the bench's look-alike recordings. Where
   the two-people tail of each model sits decides the bars.
2. Map each scale-dependent bar (the founding group floor and pairwise floor, the small-group
   join's similarity, the library floors) to ResNet152 at a matched rate of joining two people.
3. Sweep around those values: the look-alike family first, then the whole replay bench, the
   app's own recordings, the library bench.
4. Measure the costs and write the recommendation.

## Acceptance criteria

1. A threshold set for ResNet152 under which no replay run (72) or library run (102) loses
   accuracy or gains wrong names (at Stop, live or first shown), and the app's own recordings of
   public meetings do not get worse; or a measured statement that no such set was found, and why.
2. The costs measured: CPU per voice sample, model size, the voiceprint rebuild.
3. A recommendation to the owner with the trade-off.

## Verification

Replay and library benches (run-local), captured-audio legs, an independent review of the method
and the results.

## Notes

2026-10-08: Opened on the owner's choice ("Re-tune the bigger model", after the LUM-0324 work and
two measurements: agreement-vouched founding relax failed the bench, and ResNet152 as-is made 42
to 43 of 72 runs worse). Capabilities: the LRA replay harness with its model switches, the app's
own recordings of public meetings (decrypted in-process by the harness's production path, never
copied), the replay and library benches, the founding diagnostic on the lab branch
`spike/es2002a-split-diag`; an independent reviewer (a general-purpose agent briefed with
`.plumbline/agents/reviewer.md`) for the method and results; the writing-for-humans skill for
owner-facing text. The models are the public wespeaker releases already verified in LUM-0303
(checksums against the release's checksum file), kept outside the app's own folders.
