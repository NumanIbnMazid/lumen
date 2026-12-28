# LUM-0296 — Live speaker names stop changing on lines people have already read

**Status:** In Review
**Issue:** #432
**Created:** 2026-09-27
**Updated:** 2026-09-30
**Landed:** commit 77b488ca5edf5f3299511f45c7ee68b6f284b3ce (PR #435)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287, LUM-0295, LUM-0292

## Problem

Once live captions received the speaker engine's answers promptly (LUM-0295), a real recording
with nobody enrolled (native run 7, the registered five-voice fixture, Speechmatics) showed names
changing on lines the reader had already read: 15 of 37 lines changed speaker after first being
named, 31 changes in two minutes, up to five on one line. Before LUM-0295 the same changes happened,
but out of sight and in bursts.

Measured on run 5's exact lines replayed offline through the same engine: one line in five (36 of
168) was first shown with the wrong speaker. Of the 51 later changes, 34 corrected a wrong name, 12
replaced a right name with a wrong one, and 13 went back to a speaker the line had already shown.

Why: when a new voice starts talking, the engine has no group for it yet, so its first lines are
shown under the most similar voice it already knows. Its own group forms 2–3 seconds later and the
lines move. As more voices accumulate, groups are re-formed and some older lines swing between two
speakers for up to 25 seconds.

## Goals

A live line shows a name only once the engine is sure enough of it, and a name, once shown, changes
only for a real correction — never back and forth. The Stop pass is unchanged; a line it cannot
place and never heard keeps what it showed live, which under these rules is more often nobody.

## Scope

### In scope

- The live display rules in `apps/desktop/src-tauri/src/speaker_engine/live_rows/stable_ids.rs` and
  `live_rows.rs`: when a line first shows a name, and when a shown name may change.
- An offline benchmark: native runs 5 and 7 (exact lines, arrival times, turns) and the AMI four-person
  meeting (Soniox, Speechmatics, ElevenLabs lines), each with and without an enrolled library.

### Out of scope

- The decision function shared with the saved transcript (`row_attribution.rs`), and the Stop pass.
- Where turns begin and end (LUM-0292).

## Plan

1. Measure candidate display rules on the benchmark (time to first name, wrong first names, changes
   after first display, returns to an earlier speaker, share of speech named correctly while live,
   final accuracy).
2. Implement the chosen rule with unit tests in `stable_ids.rs`.
3. Confirm on a native run.

## Acceptance criteria

On the benchmark, against the previous rules:

1. Speaker changes after first display fall by at least 40%, and returns to a speaker a line
   already showed by at least half. (Met with three passes on the original benchmark: −46% and
   −60%. Revised on 2026-09-30 by the owner's choice of two passes after seeing the AMI trade-off:
   on the AMI legs that can still be re-run, changes fall 28 → 22 and 28 → 23 on Speechmatics, about
   −20%, and are unchanged on Soniox and ElevenLabs, where there were few to begin with; the
   original native-run legs no longer exist to re-measure.)
2. Wrong first names fall. (First written as "by at least half"; the measurement below shows the
   display rules cannot get there without a wait no reader would accept — the remaining wrong first
   names are the engine being confidently wrong for longer than eight seconds, which needs work on
   the engine itself, LUM-0292. Revised on 2026-09-27 with that evidence.)
3. Final accuracy unchanged on every leg.
4. Median time to a first name stays at or under 3.5 s.

A native run on the registered fixture shows the same direction.

## Result (offline benchmark, 2026-09-27)

Ten legs: native runs 5 and 7 (Speechmatics, the five-voice fixture) and the AMI four-person meeting
on Soniox, Speechmatics and ElevenLabs lines, each with and without an enrolled library.

| | Previous rules | Shipped rules |
|---|---|---|
| Speaker changes after first display | 192 | 103 (−46%) |
| Returns to a speaker already shown | 20 | 8 (−60%) |
| Wrong first names | 175 | 127 (−27%) |
| Final accuracy | — | identical on every leg |
| Median time to a first name (per leg) | ~0.85 s | ~2.6 s |
| Live time with no name shown (mean) | 1.7% | 5.3% |

Rules chosen then: a first speaker after 3 agreeing passes (Stop shows it at once); a change after 3
agreeing passes, 6 once the line is 15 s old; a return to a speaker the line already showed after 6.
Rejected: waiting 4 passes (changes −56% but median time 3.6 s); stickier changes alone (changes
only −8%). Of wrong first names under the previous rules, about 40% were corrected within 2 s,
25% within 4 s and 35% after more than 8 s.

## Reproduced with the committed evaluator (2026-09-30)

The benchmark scripts behind the table above were lost with a temporary folder, so the evaluator now
counts returns and wrong first names itself (`live_rows::eval`, `Score::returns` and
`Score::wrong_first_rows`). Re-run on the six AMI legs that survive (Soniox, Speechmatics and
ElevenLabs lines, with and without an enrolled library; the native-run legs are gone), live
accuracy, first-name time and churn, previous rules against shipped ones:

| AMI leg | Median first name | Live correct | Wrong first names | Changes |
|---|---|---|---|---|
| Soniox, library | 0.7 s → 2.5 s | 85.5% → 83.0% | 3 → 3 | 3 → 3 |
| Soniox, none | 0.7 s → 2.5 s | 82.7% → 80.4% | 6 → 6 | 3 → 3 |
| Speechmatics, library | 0.8 s → 2.6 s | 81.0% → 78.8% | 19 → 14 | 28 → 20 |
| Speechmatics, none | 0.8 s → 2.6 s | 76.7% → 74.5% | 25 → 23 | 28 → 18 |
| ElevenLabs, library/none | 0.05 s → 2.0 s | 85.2% → 82.0% | 1 → 1 | 0 → 0 |

Final accuracy is identical on every leg. On this real meeting the wait pays off only on
Speechmatics' word-sized lines; on Soniox and ElevenLabs it is two seconds of `Unknown speaker` with no
fewer wrong or changing names, and live accuracy falls by the time lines wait. A first show after 2
agreeing passes (changes still sticky) keeps most of the Speechmatics gain (wrong first names 15 and
23, changes 22 and 23) at a median of 1.0–1.7 s. The six synthetic meeting shapes do not separate the
rules at all. Owner decision, 2026-09-29: ship a first show after **2** agreeing passes (changes 3,
6 once read, returns 6). A first show that depends on how much audio a line has, rather than a fixed
count, is the next step (LUM-0299).

## Verification

Offline replay benchmark (`live_rows::eval`), focused Rust suites, the speaker-harness legs, a native
interactive run with per-line logging (temporary, never committed).

## Notes

2026-09-27 — Opened from LUM-0295's native verification (run journal 21:40Z). Capabilities: no skill
loaded; the offline evaluator in `speaker_engine/live_rows/eval.rs`; an independent reviewer agent
before merge.

2026-09-27 — Benchmark and decision recorded (run journal 22:00Z). Evaluator tooling: display
rules are a `DisplayRules` value the offline evaluator can override
(`LUMEN_LRA_FIRST_PASSES`, `…_CHANGE_PASSES`, `…_SETTLED_PASSES`, `…_SETTLED_MS`,
`…_RETURN_PASSES`), and its dump now records each pass's reason and score per line. Full Rust suite
under nextest: 2000 passed, 72 skipped.

2026-09-30 — Independent review (`findings/reviewer-lum-0296-20260930.md` in the run directory):
changes required. Fixed: rows waiting to show a speaker counted agreement on a temporary id, so a
pass that only renumbered the groups — or a one-pass split of a shown speaker — restarted every
waiting row's count; a waiting or changing row's pending id now chooses among the spare ids for its
group (two tests reproduce the reviewer's probes and fail without the fix). The measured counts are
now asserted as numbers (three undo experiments that survived before now fail). The evaluator
counts returns and wrong first names. A row that lost its speaker gets one back like a first show
(now 2 passes, not the 6 of a return between two names), now documented. On the AMI legs the fix changes
nothing measurable.

2026-09-27 — Native run 8 (real app, optimized build of this branch with LUM-0294 and LUM-0295,
registered fixture, nobody enrolled): relabels 17 on 8 lines (run 7 with the previous rules: 31 on
15), captions never stopped following, saved result 5 speakers for 5 voices. Time from a line
appearing to its first speaker: median 4.0 s, 90th percentile 7.7 s (run 7: 1.8 s and 3.1 s). The
longer tail is lines whose proposed speaker kept changing, which by design wait.

2026-09-30 — Delta check of the fixes (the same reviewer): approve with nits. Addressed: tests now
also cover a shown row counting toward a change (its pending id keeps its spare) and votes weighed
by audio, not counted by rows (each fails when its rule is undone); criterion 1 records the owner's
two-pass decision. Still owed: a native run of the shipped rules with display timing — the
background-lane windows were covered by other windows in native runs 10a and 10b, so they did not
paint and no timing was captured; the watched run LUM-0294 needs will measure both.

2026-09-29 — Landed on main as commit 77b488ca (PR #435) under the recorded local-verification
protocol, with the owner's written authorization (2026-09-29) and the two-pass first show the owner
chose: `pnpm ci:parity` passed at the verified head, whose tree the squash commit matches, after an
independent review and a delta check of its fixes. In Review until a watched native run records the
time to a first name under the shipped rules.
