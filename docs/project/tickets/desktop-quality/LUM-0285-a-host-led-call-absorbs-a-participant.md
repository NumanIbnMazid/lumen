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

## Hypotheses already eliminated

Recorded so the next attempt does not re-tread them. Both were checked by
instrumenting the scorer's own clustering path against the failing fixture and
reading the numbers, then reverting the instrumentation.

**Not the distinctness bar.** The obvious explanation was that degradation
compresses cosines upward until a real participant lands in the 0.30-0.40
"same-voice drift" band and origination is refused — the more so since matching
uses a cohort-normalised bar (`MIN_COHORT_Z_FOR_CLUSTER_MATCH`) while
distinctness uses a raw one (`MAX_ACOUSTIC_COSINE_FOR_DISTINCT`), an asymmetry
that looks exactly like a bug.

It is not what happens here. Every origination candidate on the failing fixture
reads `distinct`, with the nearest existing centroid at **0.250 at worst**
against a 0.30 bar. Nothing is refused for insufficient distinctness, so
normalising that bar would change nothing on this fixture.

**Not an obviously wrong fold either.** The dominant cluster absorbs its own
turns at cosine **0.77-0.98**, which is a voice matching itself, not a rival
being swallowed. The two weakest folds observed were 0.408 and 0.492, each with
every other cluster below 0.26 — weak, but pointing the right way.

**What that leaves.** The participant is lost somewhere between "every candidate
is distinct" and "four clusters exist". The corroboration requirement is the
remaining suspect: a distinct sighting that never finds a partner within the
`MIN_ACOUSTIC_COSINE_FOR_MATCH .. MAX_ACOUSTIC_COSINE_FOR_CORROBORATION` band is
remembered rather than originated, and the stop-time drain then folds or drops
it. Confirming that needs a turn-to-truth mapping in the scorer so a refused
sighting can be named — which the fixture supports and the probe did not yet do.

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
