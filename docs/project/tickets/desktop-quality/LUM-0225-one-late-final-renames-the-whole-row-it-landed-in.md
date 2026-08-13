# LUM-0225 — One late final renames the whole row it landed in

**Status:** In Progress
**Issue:** #287
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-13
**Updated:** 2026-08-13
**Related:** LUM-0205 (live words appear under Unknown speaker then move — one end of the lever this
ticket deliberately does not touch), LUM-0207 (one speaker's monologue shatters into many rows — the
other end), LUM-0191 (live and saved transcripts disagree — why the naming rule has to be one rule
on both grouping paths), LUM-0208 (correcting one speaker row relabels its neighbours)

## Problem

A rendered transcript row is a claim that one named participant spoke every word in it. Which name
gets printed on a keyed row was decided by `applyKeyedSpeakerChrome`
(`apps/desktop/src/lib/transcript.ts`): whichever member final carried the newest
`speaker_updated_at` won, regardless of how many finals disagreed with it.

One final therefore outvoted every other final in its row. Measured on
`.qa-fixtures/live-sequence/`, speechmatics row 0.0–19.2 s holds 41 finals, 30 of them one cluster.
The forty-first is the word "don't" at 18.92–19.16 s — the next person starting to talk — and
because its timestamp was the newest, the whole nineteen-second row printed that second person's
name.

Scored across the three committed captures (speechmatics / soniox / elevenlabs):

- **4 / 0 / 1** rows were named by a final in the minority of their own row.
- **6 / 1 / 2** rows printed one person's name over another person's words (`meetingRowTruth`'s
  `mislabelledRows`).
- Over the 501-frame replay a reader watched a row change whose name it printed **8** times
  (7 speechmatics, 1 elevenlabs).

## What this ticket is not

It is not a third swing at the rule that has been reversed twice. That rule —
`resolveTurnIdentities`, `opensNewTurn`, `SEAM_FRAGMENT_MAX_WORDS` in `transcriptTurns.ts` — **does
not execute on current data at all.** Every final in all three captures carries a valid `turn_key`
(264 / 59 / 61 of 264 / 59 / 61) and distinct keys equal rendered rows (15 / 39 / 19), so row
boundaries are the Rust turn ledger's and the keyless lane is never entered. Reproduce with the
snippet now recorded at the top of `transcriptTurns.ts`.

The change here moves no boundary, so it can neither absorb one person's words into another's row
(LUM-0205) nor shatter one person's turn (LUM-0207). Both are out of its reach by construction, and
the captures confirm it: rendered rows and rows-per-monologue-span are unchanged to the decimal.

## The contract

Written into `transcriptTurns.ts` in full so the next reader inherits the decision rather than the
swing. Its corollary is what this ticket implements: **a row's name is a property of the turn, not
of its newest member.** A single late-attributed final may never rename the row it sits in; if a
final's own identity contradicts the row's, the answer is a new row, never a new name on the old one.

## The trade-off table

Every column measured in this tree on all three captures, speechmatics / soniox / elevenlabs.

| candidate | reachable? | M1 interjection row-recall | M2 impure rows | M4 rows per span (max) | M5 mislabelled rows | name changes a reader sees |
| --- | --- | --- | --- | --- | --- | --- |
| (a) continue the open row — shipped, LUM-0205 | keyless lane only, never runs | — | — | — | — | — |
| (b) hole gets its own identity — shipped, LUM-0207 | keyless lane only, never runs | — | — | — | — | — |
| (c) seam / word-count rule — HEAD | keyless lane only, never runs | — | — | — | — | — |
| (d) decide from the acoustic timeline | **not implementable**: `LocalRangeEvidence`, `local_speaker_at`, `unresolved_local_speech_at` stop inside `live_transcript_buffer.rs`; no acoustic field reaches the frontend and the captures carry none | unmeasurable | unmeasurable | unmeasurable | unmeasurable | unmeasurable |
| (e) split turns in the ledger | implementable, **provably a trade** (below) | — | — | — | — | — |
| (f) name the row for its **newest** final — shipped | runs | 2/2, 1/2, 0/1 | 5 / 0 / 3 | 4 / 5 / 5 | 6 / 1 / 2 | 8 |
| (f) name the row for the final it **opened** with | runs | **1/2**, 1/2, 0/1 ✗ | 5 / 0 / 3 | 4 / 5 / 5 | 4 / 1 / 1 | **0** |
| (f) name the row for its **plurality** — landed | runs | 2/2, 1/2, 0/1 | 5 / 0 / 3 | 4 / 5 / 5 | **2 / 1 / 1** | **2** |

Plurality is better than the shipped rule on every measured axis and worse on none, which is why it
landed. Two further numbers moved with it, both improvements: unknown-speaker dwell runs on
speechmatics 14 → 12, and elevenlabs monologue spans containing a row named for somebody else 2 → 1.
Row churn (`captionRowStability`) stayed at `rowRewrites=0 charsRemoved=0` on both measurable vendors.

### Why "the name the turn opened with" lost, though the contract asks for it literally

It is the only rule under which a name a reader has already read never changes, and it is wrong
wherever a turn opens on a stray final belonging to the *previous* speaker. Speechmatics 74.8–83.6 s
opens with a single final of the outgoing speaker and then holds 17 of the incoming one; 83.6–86.0 s
opens two against four. Both would print the wrong name permanently. End to end it also took
interjection row-recall from 2/2 to 1/2 on speechmatics, because a row whose neighbour now shares
its name stops reading as a separate turn at all.

Plurality pays for that with the thing the fixed rule buys: a row's name can still change as finals
land. Measured, twice in the speechmatics meeting against the shipped rule's eight, and both times
it is a row correcting a stray opening final within a second or two.

### Why candidate (e) is a trade, measured

Moving the split decision into the ledger is the same lever one layer down, and both of its ends are
live at once on these captures:

- **speechmatics is under-split** — 15 rows over 264 finals, 7 of them holding two named clusters,
  the longest 25.4 s.
- **soniox is over-split** — 39 rows over 59 finals, and its rows-per-monologue-span gate is
  **already red**: `86.0-92.2s A talking without stopping, 5 rows, 3 headers`.

Any single threshold that helps one vendor there hurts the other, today. Whoever opens that lane
owes the run M1 *and* M4 from the same command, plus a capture that can express the acoustic fields
— not one of the two numbers again.

## What is still open

This ticket does not fix the defect the owner reported four times. The row that swallows A's
96.27–98.96 s interjection is one turn key by the ledger's own decision, and no name printed on it
separates those words. Closing that needs candidate (d) or (e), which means:

1. `acoustic_verdict` / `acoustic_owner` / `acoustic_overlap_ms` on the segment payload, from
   `LocalRangeEvidence::candidate_result()`; and
2. a fresh generation-bound capture that carries them, because the three committed ones cannot
   express a field that did not exist when they were recorded.

Until both exist, any rule claiming to fix interjection absorption is unmeasurable in this tree.

## Verification

Run from the repo root with `.qa-fixtures/` present.

```bash
cd apps/desktop && pnpm exec vitest run --reporter=basic
cargo test --bin lumen
pnpm exec biome check apps/desktop/src
cd apps/desktop && pnpm exec tsc --noEmit -p tsconfig.json
node scripts/check-repository-privacy.mjs
```

Recorded on this tree: desktop **18 failed / 1577 passed / 13 skipped** — the same 18 failures as
before the change, five new tests added and passing, no new failure. Rust **1286 passed** when
green; `paused_boundary_planner_releases_session_and_exits_after_teardown` alternates pass and fail
on clean `HEAD` too (LUM-0222), measured 2 failures in 4 runs on each of `HEAD` and this tree.
Biome clean over 310 files, `tsc` exit 0, privacy exactly the six pre-existing findings.
