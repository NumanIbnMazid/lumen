# LUM-0284 — Simultaneous speech is forced into a single speaker

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-04
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/401
**Landed:**
**Related:** LUM-0279, LUM-0280, LUM-0193

## Problem

The owner reported one speaker's transcription falling into another's. Measured
on AMI ES2004a against turn truth, this is the largest remaining defect in the
speaker path — and it is not an attribution error.

| vendor | named rows | rows spanning more than one truth speaker | speech filed under a non-dominant speaker |
| --- | ---: | ---: | ---: |
| ElevenLabs | 55 | 27 (49%) | **15.4%** |
| Soniox | 67 | 34 (50%) | **16.4%** |
| Speechmatics | 251 | 64 (25%) | **13.7%** |

An order of magnitude larger than the 21 unnamed rows LUM-0279 was scoped
around.

## Why every available repair fails

Splitting the row at a speaker boundary is the obvious fix and does not apply.
Of the multi-speaker rows, **0, 0 and 1 are sequential**; **27, 34 and 63 are
simultaneous**. There is no boundary inside the row, because the speakers are
not taking turns.

The window confirms it independently: **17.8% of the speech in the scored 120 s
has two or more speakers active at once**, against the 13.7-16.4% measured as
misfiled. The same quantity arriving from two directions.

The engine picks the dominant speaker, which is all a row carrying exactly one
owner can do when two people talk at once. **The error is in the shape of the
record, not in the decision.**

Every other lever is measured dead:

| lever | why it is ruled out |
| --- | --- |
| threshold changes | downstream of evidence that is not there |
| adjacency widening | 6 of 7 candidates sit in the band measured at 81% over six field recordings; LUM-0193 records the regression |
| mid-sentence suppression | every such change measured is a *real* speaker change |
| vendor diarization prior | 0 of 16 unnamed rows have a vendor label available |
| row splitting | no boundary exists inside the row |

## Scope

Let a region of audio carry more than one speaker, so simultaneous speech is not
forced into a single owner.

This touches the transcript data model, and therefore display, export, recap and
sync. **It needs an owner decision before implementation — it is a schema
change, not a fix.**

## It scales with overlap

On the committed four-reader fixture, where nobody talks over anybody, the same
engine scores **B3-F1 1.000, purity 1.000, four clusters for four truth
speakers**. This is proportional to crosstalk rather than a constant tax; a
meeting with little overlap shows little of it.

## Acceptance criteria

1. A region with two simultaneous speakers is represented as such rather than
   collapsed to the dominant one.
2. Speech time filed under a non-dominant speaker falls materially below the
   13.7-16.4% AMI baseline.
3. No regression on the non-overlapping fixtures — `meeting` keeps B3-F1 1.000
   and four clusters for four truth speakers.
4. Export, display and recap each state explicitly what they do with an
   overlapping region.
