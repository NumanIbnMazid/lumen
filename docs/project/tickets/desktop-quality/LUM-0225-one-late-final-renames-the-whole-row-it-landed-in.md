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

## Candidate (d) was implemented and measured. It does not dominate, and it does not land.

Two things this ticket said above are wrong, and correcting them is most of the finding.

**The committed captures do carry the acoustic verdict.** Not on the row artifacts — on the
manifest. Every `final` event in `<vendor>-meeting-evidence.json` carries `local_candidate_result`
(`supported` | `ambiguous` | `rejected` | `unavailable`) and, when there is an owner,
`local_candidate_token`, and every one of them joins to a captured row exactly on
`(start_ms, end_ms)`: 264 of 264, 59 of 59, 61 of 61, no misses. The token namespaces agree —
`speaker_token` and `local_candidate_token` share a suffix on all 145 finals carrying both, none
disagreeing — so the tokenised owner translates back to a real cluster id. So the rule *is*
scoreable here, and it was scored.

**Clauses 1 and 2 cannot fire. Not on this fixture — at all.** Both require a run of finals whose
`speaker_id` is null to hold a member whose verdict is `supported`. That state cannot be produced:
`LocalRangeEvidence::Unique(owner)` — the only verdict that maps to `supported` — needs a timeline
segment with positive overlap of the span, and `local_speaker_at` returns the greatest-overlapping
cluster whenever any segment overlaps at all. Unique therefore implies `local_speaker_at` is `Some`,
which is what sets the display owner on the local-first path. `supported` implies named, by
construction. Measured over all 384 settled finals on the three vendors: 145 `supported`, of which
145 named and 0 null; 78 null-speaker finals, of which 0 `supported`. The regenerated replay
capture, which carries the real `acoustic_verdict` field on the rows themselves, reports the same
zero on all three vendors.

So the rule's two positive-evidence arms are unreachable code, and its fall-through arm takes the
work. Per vendor, over all 501 frames, decisions per arm:

| arm | speechmatics | soniox | elevenlabs |
| --- | --- | --- | --- |
| 1 — supported, owner is the open speaker → stay | 0 | 0 | 0 |
| 2 — supported, different owner → own named row | 0 | 0 | 0 |
| 3 — ambiguous / rejected → own row, still unnamed | 0 | 0 | 1 958 |
| 4 — unavailable / absent → today's rule | **5 762 (100 %)** | **293 (100 %)** | 2 420 (55 %) |

On the settled frame that is 22 of 22 unattributed runs in arm 4 on speechmatics, 4 of 4 on soniox,
and 12 of 21 on elevenlabs. This ticket's own disqualifier applies: a rule landing in arm 4 for most
holes is the old rule wearing a new name.

Clause 3 is the only arm that does anything, and what it does is measurably worse. It is not a
no-op — the ledger already opens a turn *at* a `rejected` final (`reserve` closes the active key on
`Ambiguous | SweepContradiction`) but keeps the named speech that follows in that same new turn;
clause 3 additionally separates the rejected final from it. Nine such rows on elevenlabs, and
nothing on the other two:

| metric (speechmatics / soniox / elevenlabs) | before | after candidate (d) |
| --- | --- | --- |
| interjection row recall | 2/2, 1/2, 0/1 | 2/2, 1/2, 0/1 — **unchanged** |
| interjection rows with no owner | 1, 1, 0 | 1, 1, 0 — unchanged |
| impure rows | 5 / 0 / 3 | 5 / 0 / 3 — unchanged |
| rendered rows | 15 / 39 / 19 | 15 / 39 / **28** ✗ |
| rows with no speaker | 1 / 5 / 0 | 1 / 5 / **9** ✗ |
| mislabelled rows | 2 / 1 / 1 | 2 / 1 / **2** ✗ |
| rows per monologue span, mean | 1.36 / 1.95 / 2.71 | 1.36 / 1.95 / **4.00** ✗ |
| rows per monologue span, max | 4 / 5 / 5 | 4 / 5 / **7** ✗ |
| monologue spans with a repeated header | 0 / 1 / 0 | 0 / 1 / **4** ✗ |

Strictly worse on six metrics, better on none, and it does not buy the recall it was for. That is
the fragmentation-for-recall swap this repository has already made twice. Candidate (d) is
therefore recorded here and **not landed**; nothing in `transcriptTurns.ts`, `transcript.ts` or the
ledger changed for it.

## Which of the 18 failures any row rule could ever reach

Rows are turn keys, so a TypeScript rule can sub-divide a backend turn and nothing more. Sorting the
failures by what each would actually need:

- **Nine `meetingCaptionQuality` failures** (four speechmatics, four soniox, one elevenlabs) reduce
  to rows that stay unnamed, plus one capture-expressiveness guard. Fixing them means *naming* an
  unattributed run, not splitting one. Every null-speaker final on speechmatics (52 of 52) and
  soniox (5 of 5) has verdict `unavailable` — the acoustic layer looked and heard nothing. There is
  no evidence to name them with. The elevenlabs one ("has a capture that can express an unpromoted
  speaker", expected 0 to be > 0) is a property of the fixture and no code change can move it.
- **Four name-gate and interjection failures are misattribution, not membership.** Every mislabelled
  row on all three vendors holds zero null-speaker finals — each is a row whose finals are all
  positively named to the wrong cluster. Soniox's missed interjection is the same defect twice: A's
  35.18–38.06 s *does* get a row of its own, and it is scored as missed only
  because that row carries the same cluster as the row after it. These need the speaker engine to
  cluster differently. Neither layer of the row code can reach them.
- **Speechmatics row purity (5 rows) needs better diarization too.** Removing every null-speaker
  final from each of the five leaves all five still impure: 9, 7, 10, 4 and 13 minority words are
  carried by finals that are positively named to the wrong cluster. The one split point that would
  help — 15.00 s in the 0–19.2 s row — is contradicted by the acoustic layer itself, which reports
  `supported` for the outgoing speaker on the finals just after it.
- **Two elevenlabs impure rows are the only ones a membership rule could reach**, and only by moving
  null-speaker runs. The third (93.7–106.3 s) is not: 10 of its 16 minority words are on named
  finals.
- **Speechmatics' unnamed interjection row already exists.** 96.40–97.24 s is its own turn key; the ledger separated it. The failure is only that it has no name, and its verdict is
  `unavailable`.

## Why implementing in the ledger instead is not measurable either

The gates' input is a *recording* of the ledger's output, taken at capture time. Changing
`reserve()` cannot change a byte of `<vendor>-meeting-…-rows.json`; only a new capture can, and a
paid capture is the only kind that preserves turn grouping. The free replay lane does not: measured
on the parked regeneration, it mints one turn key per final — 264, 59 and 32 keys for 264, 59 and 32
finals, against the paid captures' 15, 39 and 19. Under it no row can hold two finals at all, so
every metric in this ticket becomes a statement about a product that does not exist.

## What is still open

This ticket does not fix the defect the owner reported four times. The row that swallows A's
96.27–98.96 s interjection is one turn key by the ledger's own decision, and the acoustic layer's
verdict on the final carrying those words is `unavailable` on both vendors that transcribed them —
it heard nothing there to separate them with. Closing it needs one of:

1. a diarization change that puts A's interjection in its own cluster, which is where four of the
   remaining failures live too; or
2. an acoustic timeline that reaches a verdict on these spans at all, so that `supported` on an
   unattributed run stops being an unreachable state; and
3. either way a fresh **paid** capture, because a replay cannot express turn grouping.

Until one of those exists, any rule claiming to fix interjection absorption from the row layer is
either unmeasurable or measurably worse.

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

## 2026-08-13 — the acoustic-evidence route is closed, and here is the proof

An attempt was made to remove the two blockers named above and fix interjection
absorption properly. Both premises turned out to be wrong, and the rule itself is
unreachable. Nothing was landed. The measurements are the deliverable.

### Premise 1 was wrong: the captures already carry the acoustic verdict

Not on the row artifacts — on the manifest. Every `final` event in
`<vendor>-meeting-evidence.json` carries `local_candidate_result`
(`supported` | `ambiguous` | `rejected` | `unavailable`) plus a candidate token
when there is an owner, joining a captured row exactly on `(start_ms, end_ms)`:
264/264, 59/59, 61/61, zero misses. So the rule was scoreable all along, and the
segment-payload plumbing built to unblock it was not needed.

### Premise 2 was wrong in the other direction: the rule cannot fire

The proposed rule opens a row for an unattributed run when the acoustic layer
says it belongs to somebody other than the open speaker. **That state cannot
exist.** `supported` implies named: `LocalRangeEvidence::Unique(owner)` — the only
verdict mapping to `supported` — requires a timeline segment with positive
overlap, and `local_speaker_at` returns the greatest-overlapping cluster whenever
any segment overlaps at all, which is exactly what names the row.

Measured over 384 settled finals across the three captures:

| | count |
| --- | --- |
| finals with verdict `supported` | 145 |
| of those, finals that are **named** | 145 |
| of those, finals that are **unattributed** | **0** |
| unattributed finals | 78 |
| of those, `supported` | **0** |

The final behind the reported failure carries `unavailable`. If the acoustic
layer knows who spoke, the row already has that name; where the row has no name,
the acoustic layer does not know either. There is no evidence left over for a
boundary rule to use.

### The regeneration lane cannot measure this defect either

Regenerating destroys turn grouping. Distinct raw row ids are identical paid vs
replay (264/264, 59/59), but distinct **turn keys** go 15 → 264, 39 → 59 and
19 → 32: every final becomes its own turn. That is a pre-existing property of
`push_recovered_final`, which hands the engine a synthetic provider label per
final because the source capture never persisted the vendor's diarization tag.
So in a regenerated capture rows never merge, and the contamination defect
**literally cannot occur** — three gates fall back to a can't-express guard.

### One hazard found and not landed

The regeneration script was changed to publish into the live fixture directory by
default, which would have made the documented no-flag invocation **overwrite the
three paid evidence manifests**. Those are git-ignored and cannot be rebuilt
without paying a vendor. Caught in review; the whole change was reverted.

### What this means for the defect

Interjection absorption is not fixable at the row-boundary layer with the
evidence that exists today. The engine cannot separate two speakers it did not
hear as two speakers, and every layer above it inherits that. The next honest
step is upstream — segmentation that does not merge a short alternation into one
run (LUM-0192) — not another boundary rule.
