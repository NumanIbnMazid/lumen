# LUM-0267 — A known voice is named as the wrong person, or not named at all

**Status:** Ready — next immediate task
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-08-29
**Updated:** 2026-08-29
**Issue:** #340
**Landed:**
**Related:** LUM-0265 (merged, and measured worse on exactly these two
symptoms), LUM-0192, LUM-0193, LUM-0206, LUM-0199

## Problem

Owner report after using the app on `main` with LUM-0265 merged:

> And still speaker identification is incorrect. Identifying one speaker as
> another wrong speaker like speaker x as speaker y. Also sometimes not
> identifying speaker name, instead saying just speaker 1 instead of the name.

Two distinct failures:

1. **Wrong person.** An enrolled voice is attributed to a different enrolled
   voice.
2. **No name.** A voice that IS in the library renders as "Speaker 1" rather
   than the person's name.

## This is expected, and it is measured

LUM-0265 was merged on owner instruction against the measurement. Nine live
Speechmatics runs on the AMI ES2004a slice, against a `main` baseline stable
across four runs:

| | main (4 runs) | LUM-0265 (5 runs) |
|---|---|---|
| rows mixing two people | 5, 5, 4, 4 | 4, 4, 4, 4, 4 |
| **rows with the wrong name** | 1, 1, 1, 1 | **2, 2, 2, 2, 3** |
| **rows that stayed Unknown** | 3, 3, 3, 3 | **4, 5, 5, 5, 4** |

The owner's two symptoms here are precisely the two columns that got worse.
This ticket is the accepted regression coming back as a report, not a new
mystery.

## The cause, as far as it is understood

Splitting at an unproven speaker handoff stops the incoming speaker's words
being buried in the previous speaker's row — but the row it opens is **short**,
and short rows are where identity is least reliable. So it gets the wrong name
or no name. The error was moved out of "rows mixing two people" and into "wrong
name" and "Unknown".

Underneath that sits the number that governs everything, measured from the AMI
truth layer by `scripts/speaker-harness.sh`:

**Median turn in a real meeting is 0.94 s. The embedder's minimum is 1.2 s.**

More than half of all real turns cannot produce a clean voice fingerprint of
their own. Sub-floor turns are padded with neighbouring audio, and
`segmentation.rs` states in its own comment that it will borrow **another
person's voice** when clean audio runs out. That is a direct route to "speaker X
identified as speaker Y".

## Approach — do these in order

1. **The revision window.** This is the missing half of LUM-0265 and the single
   highest-value item. Emit a provisional label, then re-decide and correct it
   1–3 s later once the embedding covering those words has actually run. diart
   measures 2.9 DER points on AMI from look-back alone. Detail and citations:
   `research-diarization.md` in the LUM-0265 run directory, recommendation 1.
   Rows must become mutable after display, which reaches the UI.
2. **Re-measure and decide on LUM-0265.** Once (1) lands, re-run the leg and
   scorers. **Wrong-name should return to 1 and Unknown to 3.** If they do not,
   revert LUM-0265 rather than build further on it — that instruction is already
   recorded on issue #336.
3. **Overlap.** pyannote `segmentation-3.0`'s powerset output carries up to
   three concurrent speakers and the pipeline emits one, which makes missed
   speech mathematically equal to overlap duration. A repository measurement
   found 92 % of diarization error is missed speech and 86 % of that is overlap.
   AMI carries ~19 % overlap.
4. **Short-turn identity.** Multi-exemplar enrolment instead of a single
   averaged centroid, and score normalisation, so a 0.9 s turn is judged against
   a per-condition noise floor rather than an absolute cosine.

## Non-goals

- 100 % accuracy as a literal target. It is not reachable and claiming it would
  be dishonest: published offline systems sit at 11–20 % DER on meeting corpora
  and streaming adds 5–8 points. The reachable goal is the two named symptoms at
  or below the `main` baseline, then below it.
- Loosening an evidenced gate to make a symptom smaller. Lowering
  `MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH` was already swept (0.60 → 0.50 →
  0.40) and changed nothing, because the cohort z-score path supersedes it.

## Acceptance criteria

1. On the AMI leg, rows with the wrong name ≤ 1 and rows that stayed Unknown
   ≤ 3, sampled over at least **three** runs per side.
2. `meetingRowTruth.test.ts` and `meetingCaptionQuality.test.ts` improve against
   fresh captures, not stale ones.
3. No regression in rows mixing two people.

## Verification

Measure with at least three runs per side; a single live vendor run proves
nothing (this was learned expensively — a one-run pair suggested "unattributed
8 → 4" and three further runs of the same code gave 8, 8, 8).

```bash
cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' \
  --manifest-path apps/desktop/src-tauri/Cargo.toml --bins \
  speechmatics_meeting_attribution_of_turn_openings -- --ignored --nocapture --test-threads=1
cd apps/desktop && pnpm exec vitest run src/lib/meetingRowTruth.test.ts src/lib/meetingCaptionQuality.test.ts
```

Refresh every vendor capture before scoring — the scorers read
`.qa-fixtures/live-sequence/`, and stale captures silently score old code.

**Worth building first:** a deterministic replay that drives a fixed captured
vendor response through the live buffer. Today every end-to-end measurement
costs a paid, non-deterministic session, which is why the LUM-0265 verdict
needed nine of them.
