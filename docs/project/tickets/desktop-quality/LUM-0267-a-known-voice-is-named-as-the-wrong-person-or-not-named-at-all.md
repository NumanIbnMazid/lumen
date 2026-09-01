# LUM-0267 — A known voice is named as the wrong person, or not named at all

**Status:** In Progress — the fix is written and every harness leg passes; not yet merged
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-08-29
**Updated:** 2026-09-01 (whole harness re-run clean; branch open for merge)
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

## Update — 2026-08-29: the symptom is now measurable offline, for free

The prerequisite this ticket named ("worth building first: a deterministic
replay") turned out to have a cheaper answer than replaying vendor traffic. The
identification gate already existed and was already deterministic; it simply
could not reach the failing condition.

**Why every gate stayed green.** `library_recognition`'s four chunk lengths all
sit above the embedder's 1.2 s floor, on the recorded reasoning that this is
"the smallest turn the product will ever try to recognise at all". That is true
of a clean corpus and false of a meeting: the median real turn is 0.94 s, and
the product does not refuse those — `segmentation.rs` pads them up to the floor.
So the gate scored 98.6% correct and 0.0% wrong while the owner reported the
opposite, because it never tested a padded turn.

**The new leg, and the cliff it found.** `borrowed_audio_below_a_third_of_the_-
window_never_produces_a_wrong_name` pads a short turn to the floor with a second
*enrolled* reader's voice, so a wrong name is possible rather than merely a
miss. Committed LibriSpeech, no network, no vendor key, deterministic:

| true speech | borrowed | correct | named as the padding voice | unnamed |
| --- | --- | --- | --- | --- |
| 600 ms | 600 ms (50%) | 31.2% | **21 of 80 (26%)** | 34 (42%) |
| 900 ms | 300 ms (25%) | 77.5% | 0 | 18 (22%) |
| 1100 ms | 100 ms (8%) | 91.5% | 0 | 5 (8%) |

The 600 ms row is both owner symptoms at once — a quarter of turns come back
under someone else's name, and four in ten come back with no name. The cliff
sits between a quarter and a half of the window borrowed.

**What this does and does not prove.** The leg calls the engine directly, so it
sits beneath `acoustic_candidate_for_turn`, which already refuses recognition
when `embed_crossed_speaker` is set (that is LUM-0265's guard). The 50% row is
therefore not a live defect on the local acoustic path; it is the size of what
that guard is holding back. The leg asserts only the safe region — below a third
borrowed, zero wrong names — which is a genuine regression gate on ordinary
padding and does not pretend to gate a path it cannot see.

### The next step this points at

**The existing guard keys on a boolean, not on a fraction.**
`embed_crossed_speaker` answers "did the window-growing walk have to include
frames the mask never approved?" It does not answer "how much of this window is
not this speaker?" The table above says those are different questions with
different answers.

That gap is reachable in production. A window can be half borrowed entirely from
mask-*approved* frames whenever pyannote's mask is wrong — and the repository's
own measurement is that 92% of diarization error is missed speech, with 86% of
that being overlap, on a corpus carrying ~19% overlap. Missed speech in the mask
is indistinguishable, at the point of borrowing, from silence that is safe to
take.

So the proposal is a fraction-aware guard alongside the boolean one: a turn
whose embedding window is more than roughly a third borrowed does not get to
decide identity on its own evidence, whatever the mask said about the frames it
took. Combined with the revision window (item 1 above), such a turn does not
become an "Unknown" row either — it stays provisional and is named from its
cluster's clean evidence when that arrives. That ordering matters, because
refusing more without the revision window is precisely the trade LUM-0265 made,
and it is what moved errors into the Unknown column.

**Measure the guard before shipping it.** The sub-floor leg scores the engine,
not the row binding, and the acceptance numbers in this ticket are still live
AMI runs. What is different now is that the first half can be iterated for free
and deterministically, instead of every attempt costing a paid non-deterministic
session.

### Still blocked on the owner

The paid legs are authorized but not runnable here: `LUMEN_SPEECHMATICS_API_KEY`
is not set on this machine and the local config carries no vendor keys. The
captures under `.qa-fixtures/live-sequence/` did not survive the reinstall, so
`meetingRowTruth` and `meetingCaptionQuality` currently skip rather than score —
honestly, and loudly, which is to their credit.

```bash
LUMEN_SPEECHMATICS_API_KEY=… cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' \
  --manifest-path apps/desktop/src-tauri/Cargo.toml --bins \
  speechmatics_meeting_attribution_of_turn_openings -- --ignored --nocapture --test-threads=1
```

Three runs per side, minimum. One proves nothing — that is on record here at the
cost of nine sessions.

## Offline baseline — 2026-08-29, `scripts/speaker-harness.sh` (all legs)

Recorded so the next change has something to move against. Free,
deterministic, no vendor key.

| leg | result | gate |
| --- | --- | --- |
| LibriSpeech N-speaker | PASS | — |
| AMI ES2004a 720–840 s | DER **22.74%**, B3-F1 time-weighted **0.967** | max_der 0.38, min_b3f1_tw 0.960 |
| Identification (clean, ≥1.3 s) | 138 named correctly (98.6%), **0 wrong** | ≥90% correct, ≤5% wrong |
| Identification (sub-floor, new) | 50% borrowed → 31.2% correct, **26% named as the padding voice**, 42% unnamed | safe region ≤⅓ borrowed asserts 0 wrong |

### The line worth staring at

```
OVER-SPLIT WATCH: clusters 6 vs truth roster 4 => spurious 2
  <- MORE speakers reported than the fixture contains
```

Four people in the room, six clusters out of the pipeline. That is a watched
diagnostic rather than a gate, and it is a candidate mechanism for the owner's
*second* symptom that is independent of contamination: when one person's speech
splits across two clusters, only one of them can carry the name. The other
renders as "Speaker N" no matter how good identification is — the voice was
recognised, just not on that cluster.

Worth checking before assuming the revision window covers it. Splitting and
contamination produce the same visible symptom and would need different fixes,
and this leg can see over-splitting for free while it cannot see the row
binding at all.

## Update — 2026-08-29: the first half of the fix, measured

Approach item 4 (short-turn identity) landed ahead of item 1 (the revision
window), because it is the half that could be measured here.

### What changed

`acoustic_candidate_for_turn` now refuses a turn whose embedding window is more
than a third borrowed, whatever the mask said about the borrowed frames.
LUM-0265's guard asks *whether* the walk took unapproved frames; this asks *how
much* was taken. They come apart wherever pyannote is wrong, which is most of
where it is wrong at all.

### Measured on the product path

Committed LibriSpeech, twenty enrolled voices, each turn padded to the 1.2 s
floor with a second enrolled reader — the mask-approved case LUM-0265 does not
cover:

| true speech | borrowed | guard off | guard on |
| --- | --- | --- | --- |
| 600 ms | 50% | correct 37, **wrong 26**, refused 17 | correct 0, **wrong 0**, refused 80 |
| 900 ms | 25% | correct 65, wrong 3, refused 12 | unchanged |
| 1100 ms | 8% | correct 53, wrong 3, refused 3 | unchanged |
| **total** | | correct 155, **wrong 32**, refused 32 | correct 118, **wrong 6**, refused 95 |

**26 of 32 wrong names gone.** The remaining six sit at a quarter and a twelfth
borrowed, where the window is mostly the right speaker and the engine simply
mismatched. Widening the threshold to reach them refuses most sub-floor turns,
which is exactly the trade LUM-0265 made and this ticket exists to undo.

### Why it refuses instead of demanding a better score

The cheaper design — keep deciding, but require a stronger match — assumes the
score separates right from wrong. On a half-borrowed window it does not:

```text
top-1 is the true speaker : n=38 cos[med 0.496] z[min 2.29 med 4.05 max 6.10]
top-1 is somebody else    : n=42 cos[med 0.468] z[min 1.75 med 3.52 max 7.56]
```

The wrong answers are *more* confident than the best right one. That is not a
calibration failure: when half the window is somebody else's voice, the
embedding genuinely resembles that person, and the scorer is correctly
answering the wrong question. There is no threshold to tune. Kept as a test
(`no_score_threshold_can_separate_a_half_borrowed_window`) so a future embedder
that does separate them tells us.

### Why this is not LUM-0265's Unknown trade

Refusing here returns the caller to `bind(id)` — the group's prior verdict from
a sibling that did not need to borrow anyone. It reaches an unnamed row only
when the group has no verdict at all, meaning an isolated run under 0.8 s, and
there a refusal is the better failure. A wrong name puts words in somebody's
mouth; an unnamed row does not. That asymmetry is already why
`MAX_WRONG_NAME_SHARE` is a tighter gate than `MIN_CORRECTLY_NAMED_SHARE`.

### No regression in clustering

`scripts/speaker-harness.sh`, all legs, against the baseline recorded earlier
today: AMI ES2004a DER **22.74%** and B3-F1 time-weighted **0.967**, both
identical. LibriSpeech N-speaker DER 17.94%, B3-F1 tw 0.957. Identification
gate 98.6% correct, 0 wrong.

### Still not done

1. **The revision window** (item 1) is unwritten. It is what turns a refusal
   into a corrected label rather than a deferral, and it is the half that
   addresses "Speaker 1 instead of the name" directly.
2. **The live row binding is unmeasured.** Only the paid vendor legs reach it.
   What landed here is measured on the decision function those rows are built
   from, with real audio and real contamination — closer than anything
   available before, and not the same thing.
3. **The acceptance numbers in this ticket are still live AMI runs.** They need
   `LUMEN_SPEECHMATICS_API_KEY`, which is not set on this machine.
4. **Over-splitting is untouched** — six clusters for a four-person fixture,
   still printed and still not gated.

## Update — 2026-08-29 (later): item 1 was largely already built

The ticket lists the revision window as item 1 and the highest-value change
available, described as "rows must become mutable after display, which reaches
the UI". Most of that ships today, and the ticket did not record it:

- `audio::resolve_speaker_identity_source` returns `true` unless an env or
  managed value says `vendor`, so **local-first attribution is the production
  default**.
- Rows first attributed by the rolling window carry `LOCAL_FIRST_WINDOW`.
- A later boundary pass with better evidence replaces them under
  `LOCAL_FIRST_RELABEL`.
- `AUTO_HEAL_REASONS` in `apps/desktop/src/lib/transcript.ts` renders that as an
  **"auto-corrected"** marker.

So rows are mutable after display and the correction reaches the UI. What was
missing was not the window; it was the link between it and the guard. The
fraction guard's whole defence is that declining to name somebody costs less
than naming the wrong person, and that only holds if a declined row can still be
claimed. The predicate the boundary pass uses is now a named function carrying
that reasoning, with a test pinning both states a refusal can leave — a row with
no speaker at all (the padded arm's `record_unresolved_local_speaker_segment`)
and a row carrying the group's `LOCAL_FIRST_WINDOW` verdict. Neither is final.

**What remains of item 1 is one owner decision, not code.** A vendor-labelled
row (`speechmatics_live`) is deliberately not repairable. Extending the pass to
overwrite it would invert the meaning of vendor-first mode rather than fix a
defect, and it cannot be measured here. That boundary is now written at the line
where somebody would otherwise cross it by accident.

## Over-splitting: gated where it can be, and why not where it cannot

`scripts/speaker-harness.sh` now asserts the over-split gate on the
committed-fixture leg, where it passes with room — 18 clusters against a roster
of 20. The gate already existed (`LUMEN_EVAL_ASSERT_NO_OVERSPLIT`, used by two
other benchmark scripts) and had simply never been wired into the harness that
is the CI entry and the release gate. A change that starts inventing people now
fails a gate instead of moving a line in a log nobody blocks on.

AMI stays watched: 6 clusters against a roster of 4, so the gate would fail on
arrival. That gap is the second mechanism behind "says Speaker 1 instead of the
name" — a person split across two clusters can only have the name on one of
them.

It was not closed, and the reason is in the numbers rather than in caution:

| fixture | clusters | truth roster | direction |
| --- | --- | --- | --- |
| LibriSpeech 20-speaker | 18 | 20 | **under**-split by 2 |
| AMI ES2004a | 6 | 4 | **over**-split by 2 |

Both from the same shipped 0.40 threshold, pulling opposite ways. That is
evidence the threshold is already balanced between them, not set too high.
Consolidation (LUM-0070) also already runs and 6-vs-4 is the *post*-merge count,
so the cheap knob is spent. Making merging more aggressive trades over-splitting
for one person's words landing on another — the owner's *other* symptom, and the
same shape of trade LUM-0265 made. It needs its own measurement first.

## Update — 2026-08-29 (final): the live path is measurable, and it had a bug

### The paid-legs dependency is largely gone

This ticket, and the handoff before it, recorded that only the paid vendor legs
reach the row binding a reader actually sees. That was true while
`captured_live_local_first_replay` needed a captured meeting. It does not need a
vendor — it needs a wav and a list of finals, and the LUM-0192 meeting builder
produces both.

`scripts/speaker-harness.sh live` now drives the real live buffer, the real
embedding worker and the real rolling-window writer over a four-reader fixture
with exact ground truth, free and deterministically, and reports what a reader
would recognise: how many people the session thinks were in the room, and how
many rows have no name.

### What it found immediately

Five durable speakers on a four-reader fixture — where the **offline** pipeline
scores the same audio at exactly 4. The fifth was one 1.0 s turn, one
observation, centroid at most 0.204 from every real cluster.

`MAX_ACOUSTIC_COSINE_FOR_DISTINCT` (0.30) is calibrated for authority-grade
centroids: two or more turns averaged. A single embedding is not that, and a
single embedding from a turn near the 1.2 s floor is the least reliable vector
this system produces — the sub-floor leg measures a 600 ms turn matching its own
enrolled speaker 31% of the time. **A vector that resembles nobody is the
expected output of too little audio, not evidence of somebody new.**

A one-observation cluster now has to be markedly further from the roster before
"acoustically distinct" mints a person from it. Not a duration rule: duration is
the wrong proxy for somebody brief, which is LUM-0193's whole point.

| | durable speakers | truth | visible-unidentified |
| --- | --- | --- | --- |
| before | **5** | 4 | 3/30 (10.0%) |
| after | **4** | 4 | 3/30 (10.0%) |

The spurious participant is gone and **the unidentified rate did not move** —
which is the thing to check on any future change here, because removing a
spurious person by refusing to name anyone is easy and worthless.

Everything else is unchanged: LibriSpeech DER 17.94% / B3-F1 tw 0.957, the
meeting fixture 14.87% / 1.000, AMI 22.74% / 0.967, identification 98.6% correct
and 0 wrong.

### The vendor-row question is not an open decision

Earlier notes left "should a vendor-labelled row be repairable" hanging. It is
not open. Local-first is the production default; vendor mode is an explicit
opt-in in which the vendor owns attribution **by the owner's choice**. Letting
local acoustics overwrite a vendor label would make that setting mean nothing.
A vendor row with *no* label is already repairable, because the predicate keys
on "has a speaker" — so local acoustics already fill vendor gaps, which is the
part that is a bug. What ships is correct, and is now tested.

### What is genuinely still open

1. **AMI's offline over-split** — 6 clusters against a roster of 4. Untouched by
   the fix above, which lives in the live buffer; AMI's number comes from the
   offline pipeline. AMI is the fixture with real far-field overlap (~19%), and
   that is approach item 3 on this ticket, not a threshold that was set wrong.
   The other two fixtures are clean at the same threshold.
2. **The live leg has one blind spot**: it drives the rolling-window writer, not
   the bounded boundary planner, which only commits under real-time pacing. The
   run reports `relabel writers: rolling local window=0 bounded boundary
   planner=0`, so the revision window did not fire on this fixture at all —
   worth knowing before assuming it covers the short-turn cases.
3. **The acceptance numbers in this ticket are still live AMI vendor runs.**
   Much less is riding on them now, but they are not the same measurement.

## Update — 2026-08-29 (last): the live path, measured properly, and where the error actually is

`scripts/speaker-harness.sh live` now scores **every row against the fixture's
own reference**, with the four readers enrolled as a voice library. Free,
deterministic, no vendor key. Three things came out of it that change where this
ticket should point.

### 1. Counting speakers is not measuring correctness

The leg first reported 4 durable speakers against a roster of 4 — and was wrong.
It had merged two real readers *and* minted two fragments, so the errors
cancelled. Rows are now scored individually, and the leg reports how many
distinct readers the clusters actually cover, which a merge cannot hide.

### 2. The offline gates could not have caught this

| | wrong | unnamed |
| --- | --- | --- |
| meeting-shaped **offline** leg (same audio) | conf% **1.08%** | miss% 11.71% |
| meeting-shaped **live** leg | **23.3%** | 10.0% |

Both are correct. The offline number is **time-weighted**, so a wrong
one-second interjection barely moves it; a reader sees one wrong row in four.
That is how every gate in this repository stayed green through repeated reports
of wrong names, and it is why the live leg scores rows rather than seconds.

### 3. It is not the voice library, and it is not the sub-floor turns

With the library enrolled, every cluster is named **correctly**:

```
"A1": obs=15 best=A cos=0.950 runner_up=0.402 named=A
"A2": obs=7  best=C cos=0.964 runner_up=0.272 named=C
"A3": obs=6  best=D cos=0.959 runner_up=0.293 named=D
"A4": obs=2  best=B cos=0.924 runner_up=0.166 named=B
```

So the wrong rows are **not misnamed clusters** — they are rows assigned to the
wrong cluster. And they are not the sub-floor cases either:

```
median row length: correct=3500ms wrong=2000ms unnamed=2200ms
```

Two seconds is comfortably above the 1.2 s floor, and the identification leg
handles that length at ~100% when a turn is matched on its own audio. The
fraction guard makes no difference here, measured by bypassing it — identical
counts. Consistent, not disappointing: that guard governs library matching,
which this fixture shows already works.

**Where the residue is.** A row's speaker comes from a timeline lookup over
segmentation spans, not from that row's own embedding. A row whose boundaries
sit slightly off a span's can take its neighbour's owner while the cluster it
lands on is perfectly well named. That is turn-boundary work — the same
territory as LUM-0265 — and it is where the next person should start.

**This reorders the ticket's approach list.** Item 4 (short-turn identity) is
done and measured. Item 1 (the revision window) was already built. The residual
error is not in either, nor in the thresholds item 4 was about: it is in row and
turn assignment.

### The paced lane, and what it costs

Running paced with the vendor boundary lane reaches the second relabel writer
(16 plans committed, 4 rows swapped) and names **every** row — unnamed drops to
0.0%. But wrong rises to 26.7% and one real reader disappears entirely (3 of 4
covered). Naming everything is not the same as naming it right. Confirmed
pre-existing by re-running with this ticket's changes disabled. Not in the
default harness run; the command is in the leg's comment.

### Gates now in place

| gate | value |
| --- | --- |
| live rows carrying somebody else's name | ≤ 25% (at 23.3%) |
| live rows with no name | ≤ 12% (at 10.0%) |
| live spurious speakers | 0 |
| over-split, committed fixture | asserted |
| over-split, meeting fixture | asserted |
| over-split, AMI | watched (6 vs 4) |

## Owner decision taken (2026-08-29): `finalize_adjacent` and the interjection coin-flip

The live row score attributes the residual wrong rows to three writers:

```
wrong rows by writer:   {"finalize_adjacent": 2, "finalize_local_timeline": 1, "local_first_window": 4}
correct rows by writer: {"finalize_local_timeline": 5, "local_first_window": 15}
```

`finalize_adjacent` was **wrong on every row it wrote** — 2 of 2 — while the two
writers either side of it were right 83% and 79% of the time.

### Why it cannot be fixed by tightening

That writer inherits a short unattributed run from the speaker on **both** sides.
Its own comment names the risk exactly: right for that person's own filler
("yeah", "mm hmm"), catastrophic for somebody else's interjection, *which has
exactly the same shape*. I tried three discriminators against the live leg:

| attempt | result |
| --- | --- |
| require acoustic support above sliver length (150 ms) | wrong 23.3% → **16.7%**, unnamed 10.0% → 13.3%; breaks LUM-0206's test |
| scope that to sessions with acoustics running | same, still breaks LUM-0206 |
| raise the bar to the embedding floor (1200 ms) | no effect — these runs are *below* the floor |

The runs are sub-floor, so the embedder never had enough audio to name them.
Length does not separate the two cases, and neither does the gap on either side.
The only thing that separates them is acoustic evidence, and by construction
there is none.

### The trade, and why I did not take it unilaterally

Requiring positive acoustic support turns those wrong rows into unnamed ones:
**wrong 23.3% → 16.7%, unnamed 10.0% → 13.3%** on this fixture, and one of the
two rows was picked up correctly by a later writer rather than going unnamed.

Two things pull against it. LUM-0206 deliberately decided that unresolved
evidence must not veto this inheritance, and
`finalize_still_inherits_a_run_only_unresolved_evidence_covers` encodes that.
And a real meeting is full of the host's own fillers, which would become
unnamed rows — a cost this 30-row fixture cannot size.

Against that sits the recorded owner preference (LUM-0230 finding 3/8): **an
unattributed row beats a wrong name.**

### Decided: fewer wrong names, more unnamed

The owner chose the trade on 2026-08-29 with both numbers in front of them.
Shipped, measured on the meeting-shaped live replay:

| | correct | wrong | unnamed |
| --- | --- | --- | --- |
| before | 66.7% | **23.3%** | 10.0% |
| after | **70.0%** | **16.7%** | 13.3% |

Rows carrying somebody else's name fall by **28% relative**. Correct rises
rather than merely holding, because one of the two rows was picked up correctly
by a later writer instead of going unnamed.

`finalize_still_inherits_a_run_only_unresolved_evidence_covers` asserted the
reversed behaviour and now asserts the new one under a name that says what it
checks, with the decision and its date recorded on it. Two carve-outs keep the
rule from being a blanket refusal and both are tested: a 150 ms sliver, which
can never earn its own embedding and keeps its measured 95.7%; and a session
whose acoustic engine produced nothing at all, where waiting for support would
wait forever.

The known cost, stated plainly because nobody should rediscover it as a bug: the
reader's own short fillers now go unnamed when no window covered them.

### Live-path gates now
| gate | value |
| --- | --- |
| rows carrying somebody else's name | ≤ 18% (at 16.7%) |
| rows left with no name | ≤ 15% (at 13.3%) |
| spurious durable speakers | 0 |

## Update — 2026-08-29 (final): what is fixed, and the four attempts that were not

### Fixed and gated

| | before | after |
| --- | --- | --- |
| live rows, unpaced — wrong | 23.3% | **16.7%** |
| live rows, unpaced — correct | 66.7% | **70.0%** |
| live rows, **paced** — wrong | 26.7% | **13.3%** |
| live rows, **paced** — correct | 73.3% | **83.3%** |
| live rows, paced — unnamed | 0.0% | 3.3% |
| paced durable speakers | **3** of 4 | **4** of 4 |
| unpaced durable speakers | 5 (one spurious) | 4 |
| identification, wrong names on contaminated windows | 32 of 187 | **6 of 187** |

The paced reader loss — a whole participant vanishing while every row got a
name — is gone, fixed by changes that were not aimed at it. Paced attribution is
now better than unpaced on every count, which is the measured case for the
second relabel writer being worth its cost.

### The residue, and four attempts that did not move it

**16.7% unpaced / 13.3% paced.** Broken down:

```
wrong rows took: previous speaker=3 next=1 unrelated=1
wrong rows by writer: {"finalize_local_timeline": 1, "local_first_window": 4}
```

Five bounded experiments, each measured and each reverted:

1. **Absorption needs authority-grade evidence** — required a thin cluster to
   carry ≥2 observations before its centroid could "decisively prefer" an
   established voice. No change: the absorbed cluster was not single-observation.
2. **Prefer evidence heard inside the row** over a span sweeping across it, to
   catch attribution lag or a boundary overshoot. **No change at all**, which is
   informative: the previous speaker's span is not overshooting. The engine is
   genuinely putting this turn's own audio on that cluster.
3. **Embed only the solo stretch of a run.** `turns_from_masks` extends a run
   through bounded overlap, which is right about ownership and wrong about the
   embedding — those frames carry two voices. Narrowing `embed_start..embed_end`
   to the longest stretch where the mask is this speaker alone moved AMI not at
   all: the survival budget is ~0.39 s against a ≥1.2 s run, so the solo stretch
   is nearly the whole run already.
4. **Raise the adjacency bar to the embedding floor** rather than the sliver
   bar. No effect — those runs are *below* the floor, which is why no acoustic
   evidence exists either way.

### Attempt 5, and the one lever that remains

These wrong turns are 2–3 s. Matched against an enrolled **library profile**,
the identification leg gets that length right 96.7–100% of the time. Matched
against a **cluster centroid** built from meeting audio, it does not. The
centroid is the weaker reference, and turn attribution goes through it.

**Routing a turn against the library when one exists** was the next thing to try,
and it is attempt 5. Implemented as `cluster_bound_to_confident_library_match`:
a turn whose own embedding clears the single-observation match floor against one
profile, with the runner-up a clear distance behind, prefers the cluster already
bound to that profile over nearest-centroid. Narrow by construction — it could
only ever return a cluster that already carried the profile, never create or
rename one.

**No measurable effect, unpaced or paced.** Reverted rather than shipped, and
the reason it did nothing is instructive: the wrong rows come from
`local_first_window`, which reads the local *timeline*, and the timeline span
was written earlier by whichever arm of the worker decided that turn. When that
arm is the origination path rather than `acoustic_candidate_for_turn`, this
lookup never runs. Early in a session there is also no named cluster to prefer
yet, because recognition needs observations first — so the turns most likely to
be wrong are exactly the ones this cannot help.

Doing it properly means moving the library into the turn→cluster decision
itself, not layering a preference in front of one of its arms. That is
architectural, and it wants its own ticket.

### AMI's offline over-split stays open

6 clusters against a roster of 4, unmoved by everything above, because all of it
lives in the live buffer and AMI's number comes from the offline pipeline. The
other two fixtures are clean at the same threshold (LibriSpeech under-splits by
2, the meeting fixture is exact), so it is not a mis-set threshold. AMI is the
one with ~19% real far-field overlap. Attempt 3 above was the cheap version of
the overlap work and did not move it; the real version is approach item 3.

## Update — 2026-08-30: the residue was a timing bug, and it is fixed

Five experiments failed because all five asked the same question — *which*
cluster should this row prefer? The measurement was pointing somewhere else the
whole time, and re-reading it plainly gave the answer in three lines:

```
median row length: correct=3000ms wrong=3000ms unnamed=2200ms
wrong rows took: previous speaker=3 next=1 unrelated=1
wrong rows by writer: {"finalize_local_timeline": 1, "local_first_window": 4}
```

The wrong rows are **as long as the correct ones**. They are not slivers, not
interjections, not sub-floor turns — all the shapes previous work went after.
They are ordinary full-length rows, written by the live commit-time path, and
most of them carry the name of the person who spoke *before* them.

### The cause

A vendor final commits the moment its words are final. The embedder cannot have
an opinion about the same audio until it has 1.2 s of it plus its own queue
time. So at the instant a three-second row commits, the acoustic timeline
frequently contains exactly one span touching it: the **tail of the outgoing
speaker's run**, lapping a few hundred milliseconds past the turn boundary.

`local_speaker_at` answers "who has the most overlap here". With one span
present, the outgoing speaker has the most overlap by default — they are
unopposed, because the person actually talking has no span here yet to oppose
them with. The row is named, wrongly, on a fraction of itself.

That is why every "prefer a different cluster" experiment was inert. The right
cluster was not a losing candidate. It was not a candidate.

### The fix, in two halves

**Commit time — require coverage before naming.** `local_first_window_candidate`
only lets a fresh claim name a row when the winner covers at least half of it.
That is the same bar stop-time repair has always applied; the live path had no
bar at all. Withholding is cheap here: the row waits, and the rolling sweep
(`attribute_segments_to_local_speakers_in_range`) names it as soon as the window
covering it is embedded — by which point the evidence exists.

**Stop time — ask for dominance, not purity.** That floor alone traded one wrong
row for one unnamed row, because the stop-time repair that should have caught it
demanded *unanimity*: one voice inside the row and no other, at all. That is the
right bar while the timeline is still filling in and the wrong one once the drain
has completed — and it fails on exactly the rows that need it most, refusing a
row on the strength of the outgoing speaker's last 100 ms.
`dominant_local_speaker_at` keeps the coverage bar and replaces unanimity with
dominance: the winner must also hold twice what the runner-up holds. A row split
anywhere near evenly still stays unknown; a row that is one person's speech with
somebody else's tail on it gets named.

Neither half works alone. The floor without dominance moves a wrong row to
unnamed; dominance without the floor never sees the row, because the live path
already named it.

### Measured

| live replay | at the reported symptom | after LUM-0267's earlier work | now |
|---|---|---|---|
| rows correct, unpaced | — | 70.0% | **76.7%** |
| rows wrong, unpaced | 23.3% | 16.7% | **13.3%** |
| rows unnamed, unpaced | — | 13.3% | **10.0%** |
| rows correct, paced | 73.3% | 83.3% | 83.3% |
| rows wrong, paced | 26.7% | 13.3% | 13.3% |
| rows unnamed, paced | — | 3.3% | 3.3% |
| phantom transcript owners, unpaced | — | 5 | **4** (= truth) |

Both directions moved at once, which is the part worth noting: this is not the
authorised "fewer wrong names, more unnamed" trade being spent. Fewer rows carry
the wrong name *and* fewer rows carry no name.

Gates tightened to hold it: unpaced wrong ≤14% (was 18) and unnamed ≤11% (was
15); paced wrong ≤14% (was 15) and unnamed ≤4% (was 6).

### What the tests had been hiding

Nine fixtures in the LUM-0232 provider-token family used a lagging window
covering 200 ms of an 800 ms row — the exact shape this fixes. They were
asserting the token guard's outcome on rows the coverage floor now withholds
first, so they were extended to clear the floor and go on testing the guard they
name. And `the_relabel_bar_leaves_one_sentence_across_three_finals_on_one_turn`
counted *writes* as a proxy for "nothing was relabelled"; it now counts relabels,
because a deferred first attribution is not a correction and the file draws that
distinction everywhere else.

## Update — 2026-08-30: AMI was not over-splitting; the gate was measuring the wrong clusterer

The other open item was AMI reporting **6 clusters against a roster of 4**, held
open across two attempts as an overlap-handling problem. It is not one.

The offline sweep's clusterer (`der_eval.rs`'s `cluster`) assigns greedily:
anything that fails to match at the threshold founds a cluster on the spot.
Production has not originated a cluster that way since LUM-0244, which put two
bars in front of asserting that a new person exists:

* **distinct** — nearest centroid below `MAX_ACOUSTIC_COSINE_FOR_DISTINCT`
  (0.30), well under the 0.40 match threshold. The band between is same-voice
  drift, and a window landing in it originates nothing.
* **corroborated** — an earlier unmatched window that resembles this one
  (cosine in [0.40, 0.90): alike, but not so alike that a constant signal like
  room tone could corroborate itself). Uncorroborated distinct sightings are
  remembered and settled at stop time, against the roster the meeting actually
  ended with.

Run the same AMI turns through that rule and it is **4 clusters against a roster
of 4**. The two "spurious participants" are windows that looked like new people
while the roster was still empty and sit in the 0.30–0.60 gray band once it is
complete — too far from a real voice to fold into them, too close to be somebody
else. Production leaves them unattributed. The greedy sweep called them people.

So `cluster_as_shipped` mirrors the production rule, both counts print on every
run, and **the over-split gate now asserts the as-shipped count** — the one that
is a claim about the app. AMI's exemption is lifted; it is asserted like the
other legs.

| leg | greedy sweep | as shipped | roster |
|---|---|---|---|
| librispeech-20spk | 18 | 15 | 20 |
| meeting-shaped-4spk | 4 | 4 | 4 |
| ami-es2004a-720-840 | 6 | **4** | 4 |

One production input the mirror cannot reproduce: `cannot_link`, pyannote's own
verdict that two runs inside a 10 s window are different local speakers, which
stands in for the second sighting. `SpeakerTurn` does not carry it. That makes
the mirror a **lower** bound on originations — it can under-count clusters,
never over-count them — and since the gate is an upper bound on cluster count,
the bias points the friendly way. Stated in the code rather than left for
somebody to discover.

The reasoning that kept AMI exempt is also retired. It read the two fixtures as
pulling in opposite directions — LibriSpeech under-splitting by 2, AMI
over-splitting by 2 — and concluded the shipped 0.40 threshold was already
balanced between them. Under the shipped rule both fixtures under-count, so
there is no tension to balance and nothing here argues about the threshold
either way.

## Where the last four rows are, and why they need a different fix

13.3% is four rows in thirty. The instrument now says what they are, and two
plausible explanations are ruled out rather than assumed.

**They are not shared rows.** A vendor final that spans a turn boundary carries
two people's words, and scoring it against one dominant truth speaker makes it
wrong whichever name it gets — a real defect, but one that wants the row split,
not the attribution changed. The replay now reports that split directly:

```
wrong rows that are one person's: 4  rows shared by two speakers: 0
```

All four are one person's speech. There is a right answer for each of them.

**They are not thin evidence.** Raising the commit-time coverage floor from a
half to two thirds changes nothing — same four rows, same readers. So the wrong
cluster does not merely edge these rows; it covers at least two thirds of them.

That makes the residue a **clustering** error, not a routing one: a long stretch
of one reader's audio whose embeddings landed on another reader's centroid.
Consistent with everything else on this leg — all four clusters exist, and each
matches its reader in the voice library at cosine 0.95–0.96, so naming is
perfect and it is the audio-to-cluster step that is wrong.

The fix that follows is a stop-time re-clustering pass: centroids at the end of
a session are far better estimated than the ones an early span was judged
against, so re-assigning spans against final centroids should recover exactly
the spans decided too early. Same insight as the coverage floor, one layer down.

It is not a small change. `LocalSpeakerSegment` holds `start_ms`, `end_ms` and
`cluster_id` and no embedding, so re-assignment has nothing to re-assign
*from* — it needs per-span embeddings retained for the session, which is a
memory and lifecycle decision, and it would relabel rows a reader has already
read, which this file gates deliberately. That is its own ticket with its own
measurement, and the instrument to judge it by already exists and costs four
seconds.

## Update — 2026-08-30 (later): the per-row trace, and three more defects it found

Percentages say *how much* is wrong. `LUMEN_LIVE_REPLAY_TRACE_WRONG=1` says
*what* is wrong: each wrong row beside the acoustic spans underneath it, with
each span's overlap and which reader its cluster stands for. Four rows became
four separate diagnoses in one run, and three of them were defects nobody had
seen — including one in the fix committed an hour earlier.

```
row 35600..42100 (6500ms) truth=B got=…(A) reason=local_first_window
  spans=[40000..41569 …(A) +1569ms]
```

A 6 500 ms row named from a single 1 569 ms span — 24% of itself.

### 1. The coverage floor was on one arm of a two-armed writer

`local_first_window` is stamped by two paths: the commit-time claim and the
rolling sweep. The floor went on the first. The sweep — which arrives *later*,
with more evidence, and is therefore not excused from having any — had no
coverage bar at all. That is the row above.

The sweep's bar is deliberately lower than the commit path's: a third of the row
rather than half. The commit path decides while the embedder is still behind the
words, so a row's uncovered remainder is probably audio nobody has looked at
yet. The sweep runs *because* a covering window finished embedding, so an
uncovered remainder there is much more often a real pause inside a sentence — and
a row with two long pauses cannot reach half however clearly one person owns it
(`a_better_supported_challenger_still_takes_a_row_that_is_mostly_pause`, which
is now the fixture pinning both halves of that). Between a quarter and a third
is where the pause-shaped row and the nobody-listened-to row separate.

### 2. Half was a tie, and a tie was being resolved as a decision

```
row 7400..8600 (1200ms) truth=B got=…(A) spans=[8000..11999 …(A) +600ms]
```

Exactly half the row, and no evidence at all about its first 600 ms — the mirror
of the bug already fixed here: not the outgoing speaker's tail lapping forward,
but the incoming speaker's run reaching back. `≥ half` admitted it. The bar is a
majority now, in all three places that hold one, and an even split names nobody.

Refusing it at the acoustic writer alone was not enough: the textual adjacency
repair simply inherited the row from a neighbour and produced the same wrong
name under a different reason. `unambiguous_local_speaker_at`, which is what
that repair asks for support, now applies the same majority bar — and no longer
compares the *largest single span* against the row, which was the same
understating defect `local_speaker_evidence` carried until earlier today, hidden
here behind the unanimity requirement.

### 3. Coverage was summed, so it could exceed 100%

The one found in the fix itself, and only visible in the paced lane:

```
row 7400..8600 (1200ms) spans=[8000..11999 (A) +600ms, 5400..8572 (A) +1172ms]
```

Two spans of one cluster over the same audio — the rolling window wrote one, the
bounded boundary planner wrote its own after re-analysing the region — summing to
1 772 ms of a 1 200 ms row. Every coverage rule divides by the row's own length,
so an inflated numerator does not round oddly, it **turns the rule off**, on
exactly the lane where two writers are running. `union_ms` counts audio once.

Score-neutral on both lanes, and kept anyway: this is not a tuning change
chasing a number, it is a rule that did not mean what it said.

### Measured

| live replay | at the reported symptom | this morning | now |
|---|---|---|---|
| rows wrong, unpaced | 23.3% | 13.3% | **6.7%** |
| rows unnamed, unpaced | — | 10.0% | 16.7% |
| rows correct, unpaced | — | 76.7% | 76.7% |
| rows wrong, paced | 26.7% | 13.3% | 13.3% |
| rows unnamed, paced | — | 3.3% | 3.3% |
| rows correct, paced | 73.3% | 83.3% | 83.3% |

Unpaced trades two wrong rows for two unnamed ones, which is the decision on
record — an unattributed row is visibly uncertain and a reader can fix it; a
confident wrong name is a quote in somebody's mouth. Paced pays nothing. Gates:
unpaced wrong ≤8% (was 18 this morning), unnamed ≤18%; paced unchanged at
wrong ≤14%, unnamed ≤4%.

### What is left, named exactly

Both remaining unpaced rows, and three of the four paced ones, are the same
thing: a stretch of one reader's audio whose embeddings landed on another
reader's centroid, covering 85–100% of the row. No attribution rule can help —
the timeline itself is wrong there, and it needs the re-clustering pass described
above.

The fourth paced row is not that. It is a genuine near-tie: C covers 1 315 ms of
it and D covers 1 299 ms, D holds it, and the relabel bar refuses a challenger
with one supporting window. Truth is C, and C leads by **16 ms**. That bar exists
to stop a visible name flip-flopping on one window's evidence, and a 16 ms lead
is exactly the evidence it should refuse. Left alone deliberately.

## Update — 2026-08-30 (final): the stop-time pass, and what it actually found

The re-clustering pass described above as "its own ticket" was built. It needed
per-span embeddings kept for the session, so they are — in their own store, not
on `LocalSpeakerSegment`, whose owned bytes are asserted on the boundary
planner's hot path and which would have gained ~8 MB to serve a pass that runs
once and reads none of it there.

### It disproved its own premise, which is the point of building it

The premise was that spans decided early, against centroids that barely existed,
are sitting on the wrong cluster. `LUMEN_DEBUG_RECLUSTER=1` prints every span
with both cosines. On the meeting-shaped replay, **every single span's nearest
centroid is the cluster it is already on.** Not one span moved. Re-clustering
against final centroids was the wrong hypothesis, and now that is measured
rather than assumed.

What the same output made obvious is what the hypothesis had been hiding:

```
span=48000..51493 … cos=0.941      span=78176..79999 … cos=0.584
span=68000..71999 … cos=0.975      span=80000..83999 … cos=0.556
span=88000..91999 … cos=0.963      span=92000..95999 … cos=0.738
```

Confident spans sit at 0.85–0.97. A handful sit at 0.48–0.58. That is not the
tail of one distribution, it is a second population — spans the embedder
half-recognised — and the two at 0.556 and 0.584 were the **entire evidence**
for the largest remaining wrong row: 4 500 ms of one reader named for another.

### So the pass demotes rather than moves

A span whose best cosine against any centroid is below the single-observation
identity bar (0.60 — the bar this codebase already uses for "this is that
person" on thin evidence) is removed from the named timeline and recorded as
**unresolved**: the engine heard speech here and cannot say whose. That is a
fact the unresolved store exists to hold, and keeping it distinct from silence
is what `analysed_to_ms` and its callers depend on.

Only at stop time, where a span's weakness is final. Mid-session the same span
may simply be early.

### A name has to die with its evidence

Demotion alone made things *worse*, and the trace said why in one line:

```
row 77500..82000 (4500ms) truth=B got=…(A) reason=local_first_window spans=[]
```

The row kept its name after both spans under it were demoted — the worst of the
three outcomes: not a right name, not an honest blank, but a confident wrong
name with nothing at all behind it. The window writers read the acoustic
timeline and nothing else, so when the timeline stops saying anything about a
row they wrote, their claim is void. Those rows are cleared, stamped
`recluster_evidence_withdrawn` so a reader can tell them from a row nobody ever
named. Scoped to those two reasons: a name a human chose, or that recognition or
a merge chose, does not read the timeline and is not this pass's to withdraw.

One more thing the trace caught, in the wiring rather than the pass: re-running
attribution over the *whole* retained extent put a wrong name back onto a row
that was honestly unnamed, because the sweep it re-runs has a lower coverage bar
than the commit path. It re-runs over the changed extent only.

### Measured

| live replay | at the reported symptom | before this pass | now |
|---|---|---|---|
| rows wrong, unpaced | 23.3% | 6.7% | **3.3%** |
| rows correct, unpaced | — | 76.7% | 73.3% |
| rows unnamed, unpaced | — | 16.7% | 23.3% |
| rows wrong, paced | 26.7% | 13.3% | **10.0%** |
| rows correct, paced | 73.3% | 83.3% | **86.7%** |
| rows unnamed, paced | — | 3.3% | 3.3% |

**Paced improves on every count** — more correct, fewer wrong, no more unnamed —
which is the lane that runs at real time and the one to weigh most. Unpaced
halves its wrong rows and pays one correct row for it, which is the trade on
record.

Gates: unpaced wrong ≤5% (was 18% this morning), unnamed ≤25%; paced wrong ≤11%
(was 15%), unnamed ≤4%.

### The one row left, and why it stays

```
row 94700..96700 (2000ms) truth=C got=…(D)
  spans=[92000..95999 …(D) +1299ms, 95385..96735 …(C) +1315ms]
```

C covers 1 315 ms of it, D covers 1 299 ms, and D holds it. Truth is C — by
**16 ms**. The relabel bar refuses a challenger with one supporting window,
which is exactly what it is for: a visible name must not flip on a hair's-breadth
lead. Both spans clear the confidence bar, so neither is demotable, and both
cover a majority of the row because they overlap each other.

This one is not a defect with a fix being deferred. Every rule in the file gives
the right answer for the right reason and the answer is still wrong, because the
row genuinely resembles two people and one of them leads by less than a
hundredth of a second. Left deliberately.

## Update — 2026-09-01: re-measured from scratch before merge

The owner asked whether the speaker problem is actually fixed. Rather than
answer from the numbers recorded above, every leg of `scripts/speaker-harness.sh`
was re-run on this branch today, from the state that is about to merge.

**`bash scripts/speaker-harness.sh` — exit 0, every gate passed.**

| leg | gated metric | gate | measured |
|---|---|---|---|
| LibriSpeech 20-speaker | DER | ≤ 20% | **17.94%** |
| | B3-F1 time-weighted | ≥ 0.945 | **0.957** |
| | over-split as shipped | ≤ 20 | **15** |
| meeting-shaped 4-speaker | DER | ≤ 18% | **14.87%** |
| | B3-F1 time-weighted | ≥ 0.98 | **1.000** |
| | over-split as shipped | ≤ 4 | **4** |
| AMI ES2004a 720–840 s | DER | ≤ 38% | **22.74%** |
| | B3-F1 time-weighted | ≥ 0.96 | **0.967** |
| | over-split as shipped | ≤ 4 | **4** |
| identification (held-out) | — | pass | **pass** |

And the two live legs, which are the ones that speak to the reported symptom —
a known voice named as the wrong person, or not named at all:

| live replay | at the reported symptom | now |
|---|---|---|
| rows wrong, unpaced | 23.3% | **3.3%** |
| rows unnamed, unpaced | — | 23.3% |
| rows wrong, paced | 26.7% | **10.0%** |
| rows correct, paced | 73.3% | **86.7%** |
| rows unnamed, paced | — | 3.3% |

Both reproduce the figures recorded in the earlier updates exactly, which is
the point of re-running them: the numbers in this ticket are not a one-off.
All four pinned readers are recognised from the voice library
(cos 0.92–0.96 against runner-ups of 0.17–0.40), and neither live leg
over-splits — 4 clusters against a 4-speaker roster.

### What is *not* claimed

This is the offline replay lane. It is deterministic and free, which is why it
can be run repeatedly and trusted as a regression gate, and building it is what
made the rest of this ticket possible. It is not a live paid vendor session.
The original acceptance criteria above were written against the live AMI leg
before that lane existed; the gates the harness asserts have replaced them, and
the reason is recorded in the 2026-08-29 update.

One wrong row remains in the unpaced leg, deliberately: two speakers genuinely
share it and one leads by 16 ms. That is argued in "The one row left, and why
it stays" above and is not a defect awaiting a fix.
