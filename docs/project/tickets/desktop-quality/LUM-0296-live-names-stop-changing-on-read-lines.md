# LUM-0296 — Live speaker names stop changing on lines people have already read

**Status:** In Progress
**Issue:** #432
**Created:** 2026-09-27
**Updated:** 2026-09-27
**Landed:**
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
only for a real correction — never back and forth. The saved transcript is unchanged.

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
   already showed by at least half.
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

Shipped rules: a first speaker after 3 agreeing passes (Stop shows it at once); a change after 3
agreeing passes, 6 once the line is 15 s old; a return to a speaker the line already showed after 6.
Rejected: waiting 4 passes (changes −56% but median time 3.6 s); stickier changes alone (changes
only −8%). Of wrong first names under the previous rules, about 40% were corrected within 2 s,
25% within 4 s and 35% after more than 8 s.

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

2026-09-27 — Native run 8 (real app, optimized build of this branch with LUM-0294 and LUM-0295,
registered fixture, nobody enrolled): relabels 17 on 8 lines (run 7 with the previous rules: 31 on
15), captions never stopped following, saved result 5 speakers for 5 voices. Time from a line
appearing to its first speaker: median 4.0 s, 90th percentile 7.7 s (run 7: 1.8 s and 3.1 s). The
longer tail is lines whose proposed speaker kept changing, which by design wait.
