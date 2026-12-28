# LUM-0209 — The speaker release gate scored a threshold nobody ships

**Status:** Blocked
<!-- Not In Review: the gate fix below (4871f16) is committed on this branch but not merged
     into `main`. `git merge-base --is-ancestor 4871f16 main` fails, so the guard's own rule
     (a status of In Review/Done must name a commit reachable from the integration branch) is
     not satisfied yet. Setting this ticket to In Review would be the exact defect LUM-0147
     exists to prevent. Acceptance criterion 4 is also still open (owner decision below). -->
**Landed:** <not merged — committed as 4871f16 on `feat/phase1-app-hardening`; `main` is at 1b01946 and is not a descendant>
**Track:** desktop-quality
**Priority:** P1
**Type:** test
**Owner:** Unassigned
**Created:** 2026-08-07
**Updated:** 2026-09-26
**Issue:** #273
**Related:** LUM-0119 (the gate), LUM-0206 (phantom clusters), LUM-0200 (the probe that scored unplayed audio)

## Problem

`der_gate_verdict` asserted the **sweep-best** DER and B-cubed F1 — the best score at any
threshold in `SWEEP`, and the two can come from different thresholds, neither of them the
one the product runs. So the harness was making a claim about a configuration nobody ships,
and printing PASS.

It was not a hypothetical risk. It was already hiding a floor violation.

## Measured, 2026-08-07, `scripts/speaker-harness.sh`

**AMI ES2004a, 4 real participants** (floor: B³-F1 ≥ 0.90, DER ≤ 38%):

| threshold | clusters | B³-F1 | DER % | |
| --- | --- | --- | --- | --- |
| 0.40 | 6 | 0.905 | 27.65 | sweep-best — **the number every report has quoted** |
| **0.45** | **7** | **0.876** | **28.79** | compiled default, `gates.rs` — **below the floor** |
| **0.55** | **9** | **0.864** | **30.06** | what a plan actually ships, `catalog.ts` — further below |

**LibriSpeech, 20 committed readers** (floor: B³-F1 ≥ 0.93, DER ≤ 20%):

| threshold | clusters | B³-F1 | DER % | |
| --- | --- | --- | --- | --- |
| 0.45 | 18 | 0.944 | 17.94 | compiled default — passes, but merges two readers |
| 0.50 | 20 | 0.967 | 14.37 | sweep-best — **the number every report has quoted**; 20/20 |
| 0.55 | 22 | 0.929 | 15.39 | plan value — **0.929 against a 0.93 floor**, and splits into 22 |

## Three numbers, not one

There is no single "shipped threshold", which is itself part of the defect:

1. `SWEEP` best — what the gate asserted, and what every status report quoted.
2. `gates::MIN_ACOUSTIC_COSINE_FOR_MATCH = 0.45` — the compiled default.
3. `packages/billing-core/src/catalog.ts` `acousticMatchThreshold: 0.55` — the plan value,
   which wins at runtime via `audio/mod.rs`. This is what a real user gets.

The gate asserted (1). Users get (3). Nothing ever scored (3).

## What this changes about earlier reports

Two claims made to the owner during this run were measured at a threshold the product does
not run and are withdrawn:

- "AMI B³-F1 0.905 against a 0.90 floor, a thin margin worth watching" — the product scores
  **0.876** at 0.45 and **0.864** at 0.55. It is not a thin margin. It is under the floor.
- "Six engine clusters for four people" — six is the count at 0.40. The compiled default
  gives **seven**, and the plan value gives **nine clusters for four people**. That is the
  phantom-participant problem, larger than reported.

## Fix (this ticket)

`der_gate_verdict` now asserts the pair at `SHIPPED_THRESHOLD`, carries the sweep-best
alongside as diagnostics, and names the winning threshold on every line so a silent drift
away from the shipped one is visible in the log rather than deducible from it. A failure
message states both numbers and says which one is the product.

With the gate corrected, `scripts/speaker-harness.sh` **fails on the AMI leg**, exit 1. That
is the correct result, and it is the first time the harness has told the truth about the
shipped configuration.

## What it does not fix — owner decision needed

Which threshold should ship. The two fixtures disagree, and the disagreement is the real
finding:

- **0.40 clears both floors** (LibriSpeech 0.944 / 17.94%, AMI 0.905 / 27.65%).
- But `catalog.ts` records why 0.55 was chosen: *"the labelled native 15-reader Soniox
  replay merged two adjacent readers at 0.50. Raising to 0.55 restored 15/15."* Lowering to
  0.40 would merge more, which is the same failure that got `consolidate_local_first`
  rejected — it lost 2 of 15 real readers.

So a lower threshold is better on natural meeting audio (overlapping, short turns) and
worse on clean multi-reader audio. A threshold that has to be tuned in opposite directions
by fixture shape is compensating for evidence quality, not expressing a preference.

**Recommendation:** do not pick a new global number. Take the evidence-quality route first
— LUM-0210 (pyannote's own local speaker index is computed and discarded, so the
must-link/cannot-link evidence never reaches clustering). If a number must move before
that lands, 0.40 is the only value in the sweep that clears both published floors, and the
Soniox 15-reader replay must be re-run before it is believed.

## Acceptance criteria

1. The gate asserts the score at the threshold the product runs. ✅
2. A better score elsewhere in the sweep can never make the gate pass. ✅ pinned by
   `der_gate_judges_the_shipped_threshold_not_the_sweeps_best_moment`, where both bounds
   are met somewhere in the sweep and violated where it matters.
3. The log names which threshold each printed score belongs to. ✅
4. The shipped threshold clears both published floors. ❌ **open — owner decision above.**

## Notes / updates

- 2026-08-07 — Found by the six-lens gap hunt (lens `engine-accuracy-headroom`), confirmed
  by an independent refuter, then re-measured here from a clean harness run. The refuter's
  numbers for 0.45/0.55 match this run exactly.
- 2026-08-07 — Status corrected from In Review to In Progress: the gate fix is written, tested,
  and committed on this branch, but it has not been merged into `main`, so it is not yet
  evidenced as landed. The owner decision on which threshold ships (acceptance criterion 4)
  is also still open.
- 2026-08-11 — GitHub issue #273 and every required Project field were synchronized. The scorer
  work selected `ai-regression-testing` for shipped-threshold and false-green sweep mutations.

## Board sync — 2026-09-26

Blocked: Needs an owner decision: The gate-honesty fix is merged, but the ticket's own acceptance criterion 4 says the shipped threshold still fails an accuracy floor — decide which threshold ships: 0.40 (clears both floors, risks merging readers on clean multi-speaker audio) vs the current 0.55 (fails both floors), or fund the evidence-quality fix first
