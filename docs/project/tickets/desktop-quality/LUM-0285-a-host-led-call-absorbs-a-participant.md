# LUM-0285 — A host-led call over a degraded leg absorbs a participant

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-04
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/403
**Landed:**
**Related:** LUM-0276, LUM-0279, LUM-0280, LUM-0284

## Problem

A reproduction, in a labelled fixture, of the reported symptom "it detects
another speaker as one speaker".

The shape is a host-led call: one participant holds most of the airtime while
several others contribute short interleaved bursts — an interview, a demo, a
stand-up with a facilitator. Every existing profile gives its speakers
comparable airtime, so none of them can express a centroid that has heard one
voice for two minutes and a rival for three seconds. `brief-speaker` comes
closest and still gives its quiet participant four turns against a balanced
remainder.

## Neither condition reproduces it alone

| profile | clusters / truth | |
| --- | --- | --- |
| `dominant` — that shape, clean studio audio | 5 / 5 | correct |
| `conference` — balanced shape, degraded call | 4 / 4 | correct |
| **`dominant-conference` — both, 24k wideband-ish** | **4 / 5** | **a participant absorbed** |
| **`dominant-conference` — both, 8k narrowband** | **6 / 5** | **one participant split apart** |

Deterministic across runs. The direction flips with how degraded the far end
is, and both directions are wrong. That is why every existing leg passed while
the defect was being reported: the fixtures held one condition or the other,
never both.

## The gate could not catch it either

`clusters <= truth` is satisfied by losing a participant, so the over-split gate
**passed** on the 4/5 case. This is LUM-0280 demonstrated causing a real defect
to hide rather than argued in the abstract.

## What this ticket delivers

Reproduction only. No engine change.

- `PROFILE=dominant` and `PROFILE=dominant-conference` in
  `scripts/der-meeting-turn-benchmark.sh`.
- `scripts/speaker-harness.sh dominant-conference` — a leg with a **two-sided**
  gate that **fails on purpose**, documenting an open defect rather than
  guarding a fixed one. Deliberately excluded from the default run for that
  reason.

Existing legs are unaffected: `nspk`, `meeting`, `conference`, `single-turn` and
`live` all return identical numbers.

## Why it matters

Every fix proposal for LUM-0279 was rejected because none could be measured.
This leg is free, deterministic, and reproduces the reported symptom directly,
so a fix can be attempted against evidence instead of intuition.

## Acceptance criteria

1. `dominant-conference` reports 5 clusters for 5 participants at 24k.
2. The 8k narrowband rendering stops over-splitting.
3. No regression on `nspk`, `meeting`, `conference`, `single-turn`, `live`,
   `live-paced`.

## Verification

```bash
bash scripts/speaker-harness.sh dominant-conference   # expected to FAIL today
bash scripts/speaker-harness.sh                        # the default legs, unaffected
```
