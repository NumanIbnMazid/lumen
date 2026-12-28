# LUM-0276 — A second speaker can be structurally unable to exist

**Status:** In Review — landed on main; needs a real call to confirm
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-02
**Updated:** 2026-09-02 (cause corrected after measurement)
**Issue:** #360
**Landed:** commit 82ba671b
**Related:** LUM-0137 (clean fixtures hide natural-meeting accuracy), LUM-0267
(the row-level attribution fix that landed on top of this), LUM-0071
(the threshold this ticket argues was calibrated on the wrong distribution)

## Problem

Owner report, 2026-09-02: speaker identification detects the wrong speaker,
merges two people into one, and leaves speakers that cannot usefully be named.

The session behind the report is 127 seconds long with 43 transcript rows and
four speakers. Its shape is the whole story:

| speaker | rows | speech | span |
|---|---:|---:|---|
| named A | 33 | 80.0 s | 1.1 s → 118.8 s |
| named B | 3 | 6.9 s | 70.2 s → 116.3 s |
| unnamed (provisional) | 1 | 1.1 s | 117.0 s → 118.1 s |
| unnamed (unknown) | 4 | 5.9 s | 119.6 s → 126.8 s |

One cluster holds 85% of all speech and spans the entire meeting. The other
three are fragments, two of them confined to the last ten seconds. That is one
cluster absorbing the room, plus tail over-splitting — exactly the two symptoms
reported, in one recording.

## Cause: the provenance is computed 50 times a second and thrown away

Lumen records two physically separate sources:

- the **microphone**, which is the person at this machine, and
- **system audio**, which is every remote participant.

Which channel a sound arrived on is the single most reliable speaker signal the
product has. It is exact, it costs nothing, and it needs no model. Lumen
destroys it before diarization begins.

`Mixer::drain_one_chunk` sums both sources into one mono stream, and the
speaker engine only ever sees the sum:

```rust
for (dst, &src) in mixed.iter_mut().zip(mic_chunk.iter())  { *dst  = src * mic_g; }
for (dst, &src) in mixed.iter_mut().zip(sys_chunk.iter())  { *dst += src * sys_gain; }
```

The cruel detail is that the same function **already computes exactly what the
engine needs**, every 20 ms tick:

```rust
*state.mic_rms_out.lock().unwrap() = mic_rms;
*state.sys_rms_out.lock().unwrap() = sys_rms;
```

Those two numbers are a per-tick answer to "who could this possibly be". They
are written into a `Mutex<f32>` that is overwritten fifty times a second, and
the only reader in the entire codebase is the UI level meter:

```rust
.map(|a| a.mixer.mic_rms().max(a.mixer.system_rms()))
```

Nothing timestamps them. Nothing retains them. Nothing downstream can ask
"was this window the local microphone or the far end?" — so nothing stops the
engine putting the owner and a remote participant in the same cluster, and no
cosine threshold can recover information that was discarded upstream.

Per-source AGC compounds it: `update_agc` runs on the mic and the system chunk
independently before summing, so one speaker's level is rescaled as the *other*
source gets louder or quieter. The same voice lands at different levels within
a single turn, which moves its embedding.

## Why every gate is green while this happens

The harness fixtures are stitched single-channel LibriSpeech read speech. They
have no channel structure to lose and no codec degradation, so a fixture built
from them cannot express this failure. That is why LUM-0267 could measure wrong
rows down to 3.3% and the owner still sees the product merge two people: the
benchmark and the product are not recording the same thing. LUM-0137 made the
same argument for transcription accuracy; this is its diarization half.

The 0.40 cosine floor (`MIN_ACOUSTIC_COSINE_FOR_MATCH`) was swept on
LibriSpeech-20 and AMI. Neither is a close-talking microphone summed with
codec-compressed conference audio, which is what Lumen actually records.

## Approach, in order

1. **Make the real condition measurable.** A `conference` profile for the
   meeting fixture: one reader rendered as a clean local mic, the rest bandpass
   filtered and codec round-tripped as a far end, then summed the way the mixer
   sums them. Ground truth is unchanged, so the number is directly comparable to
   the existing meeting leg. Until this exists, nothing here can be shown to
   help.
2. **Retain the provenance.** A timestamped channel track written by the mixer
   beside the audio, queryable for any window, carrying the mic and system
   energy fractions the mixer already computes.
3. **Use it as a constraint, not a hint.** Two windows whose provenance is
   confidently opposite cannot be the same speaker. This is a hard rule; it does
   not compete with the cosine and cannot be tuned away.
4. **The local speaker is known.** Mic-dominant audio is the device owner. One
   identity, nameable once.
5. **Re-derive the thresholds** on the conference fixture, and record what the
   old ones were actually measuring.

## Out of scope

- Replacing the embedder or the segmenter. Both are adequate; the input is not.
- Any change to the vendor transcription path. This is diarization only, and it
  is vendor-independent by construction — the provenance track is Lumen's own
  audio, so it applies identically to every vendor.
- The naming UI. It was tested during this investigation and works: renaming a
  "Speaker N" chip through the quick picker calls `speaker_rename` and the name
  persists. The reason names felt unassignable is upstream — when one cluster
  holds 85% of the meeting, naming it labels several people at once and there is
  no correct name to give it.

## On "100% perfect"

Worth stating plainly once, because it shapes what is worth building. No
diarization system is perfect; state of the art on natural meetings is roughly
10–20% DER, and overlapping speech is unsolved in the general case. What is
achievable, and what this ticket is for, is that Lumen stops making the
*avoidable* errors — and the largest avoidable error in the product today is
throwing away a perfect channel label before it decides who is speaking.

## Acceptance criteria

1. A `conference` fixture profile exists, with the same ground truth as the
   balanced meeting profile, and the current engine's score on it is recorded.
2. Channel provenance is retained per window and readable by the speaker engine.
3. Two windows of confidently opposite provenance are never assigned the same
   speaker.
4. On the conference fixture: wrong-speaker time and the largest cluster's share
   of total speech both improve against the recorded baseline, and no existing
   harness leg regresses.
5. The existing legs (LibriSpeech-20, meeting, AMI, live, live-paced) stay
   inside their gates.

## Verification

- `scripts/speaker-harness.sh` — every leg, before and after.
- The new conference leg, baseline recorded first, then re-measured.
- `cargo nextest run` for the desktop binary.

---

## Update — 2026-09-02: the mixer hypothesis is wrong, and here is the real cause

Everything above the line was written before any of it was measured. The
headline claim — that summing the microphone and system audio is what merges two
people — **is false**, and the measurement that disproved it is the reason this
ticket now has a real cause instead of a plausible one.

### What was built to test it

`PROFILE=conference` in `scripts/der-meeting-turn-benchmark.sh`: the same turn
table and therefore the same ground truth as `balanced`, but rendered the way
Lumen records — reader A as a clean local microphone, readers B/C/D band-limited
to 200–3800 Hz and round-tripped through Opus at 24 kbit/s as a far end, summed
with `amix=normalize=0` exactly as `Mixer::drain_one_chunk` sums them.

The fixture is honest: measured per channel, a local turn reads
`mic_rms=1792.7 / sys_rms=0.1` and a far-end turn reads
`mic_rms=0.0 / sys_rms=1071.0`.

### What it showed

| | clean `balanced` | `conference` |
|---|---:|---:|
| DER (shipped threshold) | 14.87% | **18.10%** |
| B3-F1 time-weighted | 1.000 | **1.000** |
| clusters (truth 4) | 4 | **4** |
| purity | 1.000 | **1.000** |
| confusion% | — | **2.46%** |

And on the live lane — the one the product actually runs — the conference
fixture is indistinguishable from the clean one: 4 clusters, 73.3% correct,
3.3% wrong, all four readers recognised from the library.

Channel mixing plus codec degradation costs about three points of DER, and
**all** of it is miss (speech attributed to nobody), not confusion. Clustering
stays perfect. So the mix is not what merges two people, and the provenance work
proposed above would not have fixed the reported bug. Building it first would
have been weeks of work aimed at the wrong thing.

### The real cause: the origination gate has a hole a person can fall into

`SpeakerEngine`'s assignment path has two thresholds:

- **match** an existing cluster: cosine ≥ `MIN_ACOUSTIC_COSINE_FOR_MATCH` = **0.40**
- **originate** a new one: cosine < `MAX_ACOUSTIC_COSINE_FOR_DISTINCT` = **0.30**,
  *and* corroboration — either the segmenter's `cannot_link` or a second,
  mutually similar unmatched window.

A voice that sits between 0.30 and 0.40 of an existing cluster can do neither.
It is not similar enough to join and not distinct enough to originate. And
because the corroboration call is behind a short-circuiting `&&`:

```rust
let distinct = nearest < gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT;
let corroborated = distinct && (cannot_link || st.corroborate_pending_voice(&incoming));
```

`corroborate_pending_voice` is **never called** for such a window, so it is never
even remembered. The comment says so outright: "the gray zone below the distinct
floor is forgotten outright". The speakers who most need corroboration are the
only ones denied every chance to accumulate it. They can enter the meeting only
if pyannote happens to emit a `cannot_link`, and otherwise they do not exist.

**0.30–0.40 is not a rare band. It is where a real second speaker lives.** The
harness prints its own runner-up cosines every run, on pristine studio readers:

```text
"A1": best=A cos=0.969 runner_up=0.311
"A2": best=C cos=0.889 runner_up=0.257
"A3": best=D cos=0.923 runner_up=0.294
"A4": best=B cos=0.854 runner_up=0.334
```

Three of those four runner-ups are at or above the 0.30 distinctness floor —
on clean LibriSpeech, which is the easiest material that exists. On voices
sharing one conference codec, between-speaker similarity only goes up.

### It matches the reported session exactly

From the desktop log for the reported meeting:

```text
11:03:40  acoustic-first cluster 'A1' created
11:04:01  merged cluster … (manual_meeting_speaker_reassign)
11:05:36  acoustic-first cluster 'A3' created
11:05:39  acoustic-first cluster 'A4' created
11:05:39  acoustic-first cluster 'A5' created
```

One cluster for 116 seconds of a 127-second meeting, then three in the last
three. Everyone in the room was funnelled into A1 because no one else was
allowed to come into existence, and the tail clusters appeared only once
conditions finally produced corroboration. The database agrees: one speaker
holds 33 of 43 rows and 80 s of ~94 s of speech.

The renames tell the same story from the owner's side — five manual corrections
in ninety seconds, three of them on the same cluster. That is someone naming a
speaker, watching the next person's words land under that name, and naming it
again.

### The fix

Split the one threshold that is answering two different questions.

"Is this window unlike everyone known?" gates **origination**. "Is this window
worth remembering?" gates the **pending store**. Only the first needs the 0.30
floor. A gray-zone window is remembered, and may originate a cluster when a
later unmatched window corroborates it acoustically.

The obvious risk is the reason the floor was drawn there: same-voice drift also
lives in the gray zone, and two drifted windows of one person must not mint a
duplicate. So gray-zone origination additionally requires a **margin** — the two
windows must resemble each other substantially more than either resembles the
nearest known cluster. Two windows at 0.75 to each other and 0.35 to A1 are a
coherent voice that is not A1; two drifted A1 windows are not.

Room tone is already excluded by machinery this does not touch:
`corroborate_pending_voice` has a 0.90 *ceiling*, because a constant signal
matches itself at ~0.97 while a person saying two different things sits at
0.70–0.82. That protection is independent of the distinctness floor and stays
exactly as it is.

### What survives from the original plan

The provenance finding is real and stays on the record: the mixer computes
`mic_rms` and `sys_rms` every 20 ms and discards both into a mutex the level
meter overwrites. It is a genuine unused signal and it would help with
*overlapping* speech, which no fixture here yet models. It is simply not the
cause of this bug, and it is now out of scope for this ticket rather than the
centrepiece of it.

---

## Update — 2026-09-02 (later): the origination fix is wrong too, and here is what worked

The gray-zone origination fix proposed above was built and measured. **It does
not work**, and it is worth recording why before recording what does.

### Attempt: let gray-zone sightings corroborate each other

Built as described: remember gray-zone windows, and let two that resemble each
other far more than either resembles the nearest cluster originate a speaker.

| live leg | correct | wrong | unnamed |
|---|---:|---:|---:|
| baseline | 73.3% | **3.3%** | 23.3% |
| gray-zone origination | 73.3% | **6.7%** | 20.0% |

It converted an honest blank into a wrong name, which this repository has
already decided is the worse of the two outcomes. Worse, on the degraded
conference fixture — the one built specifically to reproduce the owner's bug —
it made no difference at all: 3 of 4 readers still missing, 5 wrong rows still
wrong.

Two things were learned dismantling it. Sharing one pending store between the
distinct and gray lanes changed the *distinct* lane's behaviour, because
gray-zone sightings are often the same voice drifted and they corroborated
windows they had no business corroborating; separating the stores restored it.
And with gray-zone origination made unreachable, the numbers were identical —
so the path never fired on any fixture and the whole mechanism was inert.

Reverted in full.

### The fixture that finally reproduced the bug

`PROFILE=conference` at **8 kbit/s narrowband** — an ordinary VoIP leg, not a
pathological one. Against the shipped engine:

```text
live row truth: rows=30 correct=18 (60.0%) wrong=5 (16.7%) unnamed=7 (23.3%)
                distinct-readers-covered=3/4
  "A2": obs=13 best=C cos=0.568 runner_up=0.525
```

One cluster holding 13 turns, five rows given to the wrong person, and **a
participant who does not exist at all**. That is the owner's report, reproduced
offline and deterministically for the first time.

### The real cause: a raw cosine floor cannot transfer between conditions

`A2` scored 0.568 against its best match and 0.525 against the runner-up. Both
clear `MIN_ACOUSTIC_COSINE_FOR_MATCH` (0.40) comfortably, so the floor matched
whichever happened to be nearer. On a degraded leg every cosine compresses
upward and the absolute floor simply stops discriminating — the same 0.568 that
is decisive when its rivals sit near 0.2 is a coin flip when they sit at 0.525,
and no fixed threshold can tell those apart.

The engine already knows this. `acoustic_library_match_iter` judges the *naming*
decision with a cohort-normalised score — the best cosine measured against the
candidate's own noise floor — precisely because the cosine scale does not
transfer (LUM-0245 is named for it). That machinery was never applied to the
decision that matters more: **which cluster a turn joins**, asked before
origination is ever reached, where a wrong answer welds two people together for
the rest of the meeting and no later gate can undo it.

### The fix

Cluster assignment now computes the turn's similarity to every other cluster —
that spread is its own noise floor — and refuses the match when the winner's
lead does not clear `MIN_COHORT_Z_FOR_CLUSTER_MATCH`. The reference cohort fills
in when too few clusters exist to estimate a floor, and when normalisation is
impossible the absolute gate is untouched.

The bar is 2.0, its own constant rather than the naming bar of 3.5. The two
decisions have different costs: refusing to assign leaves one unnamed row that
the stop-time passes can still resolve, while assigning wrongly is unrecoverable.
Swept on the conference fixture — 3.5 refused 60% of rows; below 2.0 nothing
changed at all; the cliff is sharp.

### Measured

| leg | before | after |
|---|---|---|
| LibriSpeech-20 | DER 17.94%, B3-F1 0.957, 15 clusters | **unchanged** |
| meeting-shaped | DER 14.87%, B3-F1 1.000, 4 clusters | **unchanged** |
| AMI ES2004a | DER 22.74%, B3-F1 0.967, 4 clusters | **unchanged** |
| live | 22 / 1 wrong / 7 unnamed, 4/4 readers | **unchanged** |
| live-paced | 26 / 3 wrong / 1 unnamed, 4/4 readers | **unchanged** |
| conference 24k | 22 / 1 wrong / 7 unnamed, 4/4 readers | **unchanged** |
| **conference 8k** | 18 / **5 wrong** / 7 unnamed, **3/4 readers** | 17 / **0 wrong** / 13 unnamed, **4/4 readers** |

Every clean leg is untouched, which is the right shape: normalisation only
engages once the scale has actually compressed, and that is exactly when the
absolute floor stops working.

`scripts/speaker-harness.sh conference` is now a gated leg. It asserts zero
wrong rows and, separately, that **every participant exists** — a leg can score
well on DER while a person is missing, and that is the complaint. Verified to
fail without the fix and pass with it.

### What this does and does not buy

It removes the failure the owner reported: one cluster no longer absorbs the
meeting, and a speaker who was invisible now appears and can be named. What it
buys that with is honest blanks — unnamed rows rise from 23% to 43% on the
degraded fixture. That is the trade this repository has already chosen ("not a
right name, not an honest blank, but a confident wrong name" is the outcome it
calls worst), and the stop-time passes still resolve some of those rows.

It is not perfection and does not claim to be. On a heavily degraded leg the
embedder genuinely cannot separate some voices, and no decision rule downstream
can recover information the audio does not carry. What it can do — and now
does — is refuse to guess instead of merging two people.

---

## Update — 2026-09-02 (last): the unnamed rate is not a stale-verdict problem

The fix above trades wrong names for honest blanks, and on the degraded fixture
that raised unnamed rows from 23% to 43%. Those rows are the obvious next thing
to win back, so the obvious mechanism was built and measured.

### Attempt: promote refused spans at stop time

The reasoning was sound and is worth keeping. A span is refused when the engine
cannot say whose it is *at that moment*, judged against centroids that early in
a meeting barely exist. `reconcile_local_timeline_against_final_centroids`
already acts on exactly that asymmetry — but only in one direction, demoting
spans whose evidence has weakened by the end. Nothing ever reconsidered a span
the engine could not place at second twenty and could place easily two minutes
later.

It could not even try: the refusal sites in `embedding_worker` recorded the
span's time range through `record_unresolved_local_speaker_segment` and dropped
the embedding on the floor, so the verdict was permanent however much the engine
learned afterwards.

Built: the embedding retained in its own store, a `cluster_for_settled_span`
judgement applying the same absolute floor and the same cohort-normalised lead
as live assignment, and a promotion half running before demotion (and
snapshotting first, so the two halves cannot hand each other the same span).

**It works mechanically and changes nothing measurable.**

```text
[recluster] promoted 9 of 9 unresolved span(s) against final centroids
```

Every refused span was placed, and every number was identical to the run
without it — 17 correct, 0 wrong, 13 unnamed, `visible-unidentified` 13/30,
5 distinct owners. Not a single row moved.

Reverted, on this repository's own standard: a change that cannot be shown to
help does not ship, however good its argument. LUM-0267 recorded four such
attempts for the same reason.

### What it ruled out, which is the useful part

The remaining unnamed rows are **not** rows waiting for a cluster. They already
have one — 9 of them gained an owner and stayed unnamed. So the bottleneck is
downstream of assignment, in one of two places, and a future attempt should
establish which before writing anything:

- **Library naming of small clusters.** `visible_unidentified` counts a row as
  unidentified when its speaker is not *durable* — `match_source ==
  "provisional"`. In this run `A3` has one observation and is
  `named=None match_source=unknown`, so its rows read as unnamed no matter how
  confidently they are attributed. The row has an owner; the owner has no name.
- **The attribution sweep's coverage bar.** LUM-0267 already found that
  re-running attribution over a changed extent uses a lower coverage bar than
  the commit path, and deliberately scoped the re-run because of it. Promoted
  spans may simply not cover enough of a row to claim it.

Both are testable cheaply, and neither is what this attempt assumed.

### Tested, and it is the second one — measured, not guessed

`visible_unidentified` now reports which of the two failures it is, because the
sum was sending attempts at the wrong half:

```text
conference (degraded): 13 row(s) with no owner at all, 0 owned by a cluster that has no name
live (clean):           7 row(s) with no owner at all, 0 owned by a cluster that has no name
```

**Every unnamed row on both fixtures is unowned.** Not one is a row whose
cluster exists and lacks a name. The library-naming hypothesis above — which
this ticket listed first, on the strength of `A3` sitting at `named=None` — is
wrong: `A3` has a name-less cluster, but no *row* depends on it.

So the whole unnamed rate is an attribution problem: rows the acoustic timeline
does not cover enough of to claim. That also explains why promoting refused
spans moved nothing. It put nine spans on the timeline, and coverage still did
not reach whatever bar the row writers hold — placing evidence is not the same
as covering a row, and this attempt conflated them.

The next attempt should start at the coverage bar itself
(`attribute_segments_to_local_speakers_in_range`, and LUM-0267's note that the
re-run sweep holds a lower bar than the commit path), not at assignment and not
at naming. Both of those are now ruled out by measurement.

---

## Update — 2026-09-02 (final): where the unnamed rows actually are

The unnamed rate is what the fix paid for its accuracy, and two attempts at
winning it back both moved nothing. This is the third measurement, and unlike
the attempts it produced a precise answer rather than another dead end.

Two diagnostics, both now printed on every run of the live legs:

```text
unowned split:   5 row(s) the timeline never covered, 8 covered but refused by the bars
refusal reason:  0 ambiguous (two clusters), 9 thin/absent coverage, 0 swept-across,
                 4 had a unique owner the writer still did not use
```

Three things fall out of that, and the third is the one worth acting on.

**Nothing is ambiguous.** Zero rows are refused because two clusters contest
them. Every idea aimed at disambiguation — including the channel-provenance
constraint in LUM-0277, whose whole job is removing impossible candidates — has
nothing to bite on here. That is why it changed no number.

**Five rows have no acoustic evidence at all.** Nothing downstream can name
them; they would need attribution to reach further, not a bar to relax.

**Four rows have a unique, unambiguous owner that the writer never used.** These
are not a bar being careful. `local_range_evidence` and the commit-time writer
apply the *same* 50% coverage bar, so a row that reads `Unique` at the end
should have been claimable — and was not, because it was decided while the
timeline was still being built. The stop-time sweep after re-clustering only
revisits the extent that *changed*, so a row whose evidence arrived from
somewhere else is never looked at again.

### The attempt, and why it is not shipped either

A "fill the blanks" pass was built: one sweep at stop time over the whole
retained extent, restricted to rows with **no owner at all**. That restriction
is what makes it safe — LUM-0267 scoped its re-run because a wide sweep put a
wrong name back onto an honestly unnamed row, and that risk lives entirely in
*revising*; a pass that can only fill a blank cannot reintroduce it.

It claimed **1 row of the 4**, and the row did not survive the finalize passes
that run after it. No metric moved. Reverted, on the same standard as the two
attempts before it.

What is left behind is the measurement, which is the part with value: the next
attempt knows there are exactly four rows in this fixture with a unique owner
going unused, that ambiguity is not involved anywhere, and that the remaining
five are beyond any decision rule because there is no evidence under them at
all. That is a much smaller and better-specified problem than "43% unnamed".

### Closing the loose end: nothing was clearing the row

The note above said the filled row "did not survive the finalize passes", which
implied a pass was undoing legitimate work. That was an assumption, and it was
wrong. Traced:

```text
after recluster+sweep:      15 unowned
fill claimed 1
after fill:                 14 unowned
after provider-correlated:  14 unowned
after adjacent-fragments:   13 unowned
```

Nothing clears anything. `finalize_adjacent_unattributed_fragments` recovers the
row the fill would have recovered — the two passes reach the same endpoint,
because the existing pipeline already handles that case. **The fill was
redundant, not defeated**, and there is no defect hiding behind it.

That closes the question the way it should be closed. The remaining unnamed rows
are not a plumbing failure, not a pass fighting another pass, and not a bar that
is merely mis-set. They are the honest price of refusing to guess:

- **5 rows** have no acoustic evidence under them at all,
- **9** are covered too thinly for any writer to claim,
- **0** are ambiguous,
- and the 4 with a unique owner are already reached by the pipeline that exists.

Winning them back requires naming rows the engine cannot justify naming, which
is the trade this ticket declined and which is the owner's to make, not this
ticket's.

---

## Update — 2026-09-02: it is not the embedder, and that was worth checking before believing it

Every decision-rule avenue is now closed by measurement, so the next suspect was
the model: three far-end voices sharing one codec that the embedder cannot
separate. "Integrate a better embedder" is the obvious next project, it is
expensive, and it would have been started on an assumption.

The assumption is wrong. Run the threshold sweep on the degraded conference
fixture with **reference** segment boundaries — the embedder judged on its own,
with segmentation removed from the picture:

```text
thresh  clusters   B3-P    B3-R   B3-F1   purity
  0.40         4   1.000   1.000   1.000    1.000
  0.50         4   1.000   1.000   1.000    1.000
  0.60         4   1.000   1.000   1.000    1.000
=> best B3-F1 1.000 @ thresh 0.40  (ref speakers=4)
```

**Perfect.** Four clusters for four readers, purity 1.000, across the whole
usable threshold band — on 8 kbit/s narrowband audio that has been through Opus.
The embedder is not confused by these voices at all.

Now the same audio with the pipeline's own boundaries:

```text
[PIPELINE seg=pyannote emb=wespeaker-resnet34-lm-v1] 44 turns → 44 embedded
thresh  clusters   B3-F1   purity     DER%    miss%      FA%    conf%
  0.40         5   0.855    0.818    39.41    16.84     1.95    20.61
  0.50         9   0.845    1.000    26.23    16.84     1.95     7.44
```

Purity 0.818 at the shipped threshold.

**The paragraph that stood here was wrong**, and the correction matters more
than the original claim. It read the drop in purity as proof that the segments
themselves span two speakers — that the boundaries are in the wrong places. They
are not, and the same table says so two rows down:

```text
thresh  clusters   B3-F1   purity     DER%   conf%
  0.40         5   0.855    0.818    39.41   20.61
  0.45         7   0.770    0.818    43.39   24.59
  0.50         9   0.845    1.000    26.23    7.44
  0.60        12   0.789    1.000    28.67    9.88
  0.90        37   0.249    1.000    67.37   48.57
```

Purity reaches **1.000 at 0.50 and holds there for every threshold above it**. A
segment containing two speakers would pollute whichever cluster it landed in at
*any* threshold, so purity could never reach 1.000 — the segments are pure, and
the impurity at 0.40 is the **clusterer merging two different people**.

### What this rules out and what it points at

- **A better embedder buys nothing here.** It is already perfect on this
  material given correct boundaries. That project can be closed before it is
  started, which is the most expensive thing this measurement saves.
- **Decision rules are exhausted at the row level**, as the updates above
  established: nothing ambiguous, no plumbing failure, no pass fighting another.
- **There is no good fixed threshold on pipeline segments.** With *reference*
  boundaries, 0.40 is perfect. With the pipeline's own, 0.40 merges people
  (purity 0.818, confusion 20.6%) and 0.50 stops merging only by over-splitting
  four speakers into nine. The pipeline's segments are shorter and offset from
  the true boundaries, which makes their embeddings noisier and compresses the
  similarity scale — the same compression a codec causes, arriving by a
  different route.

That last point is the useful one, and it is the opposite of a dead end: a scale
that shifts with segment quality is exactly what a fixed cosine cannot follow and
what a cohort-normalised score is for. The fix that landed in this ticket already
does that for cluster assignment. Extending the same treatment to the decisions
that still use a raw floor is a better-supported next step than rebuilding
segmentation, and it is cheaper.

One more thing the same table says, which is a free consistency check on the
work that landed: at the shipped 0.40 the pipeline scores DER 39.41% with
confusion 20.61%, and at 0.50 it scores DER 26.23% with confusion 7.44%. A
*higher* effective bar is better on degraded audio — which is precisely what
cohort normalisation does adaptively, and independent confirmation that it moves
in the right direction rather than merely a safe one.

### The next ticket

Not segmentation, and not the embedder. The gap between the two tables is real
and is the size of the prize, but it is a *scale* problem rather than a boundary
problem: the same voices that separate perfectly on reference segments merge on
pipeline segments at the shipped floor, and separate again at a floor that
over-splits. No constant sits in between.

Extending cohort normalisation to the remaining raw-floor decisions is the
cheapest thing that addresses that directly, and this fixture measures it.

### On the correction

This update originally concluded the opposite — that segmentation draws
boundaries through speaker changes — and would have sent the next person to
rebuild a component that is not at fault. The evidence against it was in the
same table, two rows below the one being read. Worth recording as a reminder
that a single row of a sweep is not a finding; the shape of the whole sweep is.

---

## Update — 2026-09-02: the last raw floor, and the first strict improvement in a while

The correction above pointed at extending normalisation to the decisions still
using a raw cosine floor, rather than at segmentation. There was one left on this
path, and it was doing real damage.

The stop-time demotion asked `nearest_cosine < 0.60` and nothing else. On the
degraded conference fixture **9 of 37 spans fall under that constant** while
sitting clear of every rival cluster — demoted for a reason that is about the
codec, not the speaker, and every one of them costs its row a name.

### It could not simply be lowered

Tried first, because it is the obvious move. The floor is load-bearing on clean
audio for exactly the reason LUM-0267 recorded: two spans at 0.556 and 0.584
were the entire evidence for a 4 500 ms row named after the wrong reader.
Lowering the constant to 0.50 puts that row back — measured, clean live leg,
wrong rows **1 → 2**, and the gate failed.

### So normalisation is a rescue underneath it, not a replacement for it

The constant stays exactly as it was, as the confident path. A span below it
survives only when it is decisively closer to its own cluster than to anything
else, at a bar deliberately *taller* than assignment's — because this rescues a
span the confident path has already rejected.

That distinction is the whole idea: **weak but unambiguous** is what a compressed
scale produces in bulk, and **weak and contested** is what the constant was drawn
to catch. A single cosine cannot tell them apart; a normalised score can.

Swept on both legs at once, which is the only way this could be chosen:

| rescue z | conference (degraded) | live (clean) |
|---|---|---|
| 2.5 | 18 / 0 wrong / 12 | 23 / **2 wrong** / 5 |
| **3.0** | **18 / 0 wrong / 12** | **22 / 1 wrong / 7 — baseline exactly** |
| 3.5 | 18 / 0 wrong / 12 | 22 / 1 wrong / 7 |
| 4.0 | 18 / 0 wrong / 12 | 22 / 1 wrong / 7 |

### Measured

| leg | before | after |
|---|---|---|
| **conference (degraded)** | 17 correct / **0 wrong** / 13 unnamed | **18 correct / 0 wrong / 12 unnamed** |
| live (clean) | 22 / 1 / 7 | **unchanged** |
| live-paced | 26 / 3 / 1 | **unchanged** |
| LibriSpeech-20 | DER 17.94% | **unchanged** |
| meeting | DER 14.87% | **unchanged** |
| AMI | DER 22.74% | **unchanged** |

A correct row gained and an unnamed row lost on the degraded leg, wrong rows
still at zero, and nothing else moved at all. No trade — which is the first time
that has been true since the ticket's original fix, and it is only true because
the rescue is bounded by the constant instead of replacing it.

## Follow-on — a third gray zone, found by the same pattern, and not fixed here

The two fixes on this ticket share one shape: **a constant doing a job a
constant cannot do**. Assignment had one; the stop-time demotion had one. An
audit for others found a third, in the stop-time drain of remembered first
sightings (`embedding_worker.rs`):

```rust
cosine >= MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH  (0.60) => Fold
cosine <  MAX_ACOUSTIC_COSINE_FOR_DISTINCT          (0.30) => Originate
otherwise                                                  => Skip
```

The band between them is a dead zone: a remembered sighting landing there is
discarded outright. The drain's own log says so, from the reported session
itself:

```text
[speaker-engine] stop-time drain: 3/4 remembered first sighting(s) recorded,
                 1 refused (gray zone or unusable)
```

On a degraded leg every cosine compresses into that band, so the brief speaker
this drain exists to rescue is exactly the one it throws away.

### Why it is not fixed here

The rescue was written — fold a sighting that is weak but unambiguous, using the
same `settled_span_still_belongs` rule the demotion now uses, with `Originate`
deliberately unreachable from that band because minting a participant on a
vector close to a known voice is the expensive direction.

**No fixture executes this path.** Both live legs are byte-identical with and
without it, and the drain logs nothing at all during a replay: there are no
remembered first sightings to drain. Shipping it would mean changing a live
decision nothing here can exercise, which is worse than an ineffective change —
it is an untested one.

So it is reverted, and what stays is the location and the evidence. Unlike the
other dead ends on this ticket, **this one has a real-world sighting**: the log
line above is from an actual meeting rather than a fixture, which is why it is
worth writing down rather than dismissing.

The fixture it needs is one where a speaker's first sighting is remembered and
never corroborated — a brief participant whose only turns are short. The
`brief-speaker` profile already builds that shape; what does not exist is a
replay lane that drives the drain.

## Follow-on — a fixture that reproduces "cannot assign a name to Speaker N"

The drain gray zone above was left with "no fixture executes this path". One now
does, and it found something better than the thing it was built for.

`PROFILE=single-turn` adds a fifth pinned reader who speaks **exactly once**, for
1.3 seconds. One turn is the point: two would corroborate each other and the
sighting would never reach the stop-time drain. It is also, straightforwardly,
the person on a call who says one thing all meeting.

### What it shows

```text
live row truth: rows=31 correct=26 (83.9%) wrong=2 (6.5%) unnamed=3 (9.7%)
                distinct-readers-covered=5/5

  "A1": obs=12 best=A cos=0.949 runner_up=0.397 named=Some("A")  match_source=voice_library
  "A2": obs=8  best=C cos=0.966 runner_up=0.214 named=Some("C")  match_source=voice_library
  "A3": obs=8  best=D cos=0.960 runner_up=0.284 named=Some("D")  match_source=voice_library
  "A4": obs=2  best=B cos=0.908 runner_up=0.262 named=Some("B")  match_source=voice_library
  "A5": obs=1  best=E cos=0.684 runner_up=0.114 named=None       match_source=provisional
```

Reader E **is** detected. Their cluster exists, holds their row, and matches
their enrolled profile at 0.684 against a runner-up of 0.114 — a margin of 0.57,
unambiguous by any measure, and comfortably past the 0.60 single-observation
naming floor that exists precisely for this case.

**And they are never named.** `named=None`, `match_source=provisional`. In the
app that row reads "Speaker 5" and stays that way.

That is the owner's second complaint, reproduced deterministically for the first
time: not a wrong name, not a merged cluster — a speaker the engine has
correctly separated, correctly matched, and will not name.

### Where it is not

The obvious suspect was the naming path preferring its cohort-normalised verdict
over the raised single-observation floor. Instrumented, that is wrong: every
verdict the path reaches is `Match`, including a one-observation cluster at
best=0.848 / z=9.2. **There is no verdict logged for 0.684 at all** — the library
match is never *attempted* for that cluster.

So the defect is upstream of the decision, in whatever gates which clusters get
offered to library recognition. That is a much narrower place to look than
"naming is broken", and it is where the next attempt should start.

### Shipped as a fixture, not a fix

The profile is committed because it reproduces a reported symptom that nothing
else here could, and because a defect with a deterministic reproduction is a
different kind of problem from one described in a sentence. No behaviour changed.

## Fixed — a detected speaker is now offered a name

The fixture above localised the defect to "the library match is never
*attempted* for that cluster". Traced the rest of the way:

```text
distinct clusters offered to recognition: 4
was A5's cluster offered?                 0 times
```

`apply_acoustic_recognition` is only ever called for clusters the
re-attribution sweep hands back (`embedding_worker.rs`, the `local_clusters`
loop). A cluster whose only row was claimed at commit time by
`local_first_window`, and which no later sweep revisits, is never in that list.
A speaker with many turns is swept eventually; a speaker with one turn may never
be.

Nothing about the naming rules was responsible. Instrumented, every verdict that
path reaches is `Match` — including a one-observation cluster at 0.848 with
z=9.2. The rules were simply never asked.

### The fix

`recognise_unnamed_row_owners` offers **every cluster that owns a transcript
row** to library recognition once, at stop time, before re-clustering reads the
timeline.

Safe to call broadly because it decides nothing itself:
`apply_acoustic_recognition` keeps every bar it already had — a manual name is
never eligible, an `Auto` name that reached authority is left alone, and an
unconvincing match still returns `Unknown`. All that changes is *which* clusters
get asked.

### Measured

```text
late recognition: 1 cluster(s) named at stop time

  "A5": obs=1 best=E cos=0.684 runner_up=0.114
        named=None       match_source=provisional     <- before
        named=Some("E")  match_source=voice_library   <- after
```

| | before | after |
|---|---|---|
| durable speakers (truth 5) | 4 | **5** |
| readers covered | 5/5 | 5/5 |
| visible-unidentified | 4/31 (12.9%) | **3/31 (9.7%)** |

Every other leg unchanged: LibriSpeech-20, meeting, AMI, live, live-paced,
conference. `cargo nextest run` 1567 passed.

`scripts/speaker-harness.sh single-turn` is a gated leg, and it asserts the
thing that matters rather than a rate: **five readers speak, so five speakers
must end the meeting durable.** Verified to fail without the fix —
*"a missing person is never tolerated"* — and to pass with it.

## Correction — the two coverage rules are not the same bar

An earlier update said the remaining unowned rows should be claimable because
"`local_range_evidence` and the commit-time writer apply the *same* 50% coverage
bar, so a row that reads `Unique` at the end should have been claimable". That
is wrong, and the measurement that shows it is the second attempt at the
fill-the-blanks pass.

Rebuilt after the late-recognition fix, sweeping the **whole** retained timeline
and restricted to rows with no owner at all — so nothing could be revised, only
filled. It claimed **zero rows**, while the diagnostic on the same run reports:

```text
refusal reason: 0 ambiguous, 7 thin/absent coverage, 0 swept-across,
                5 had a unique owner the writer still did not use
```

Five rows that `local_range_evidence` calls `Unique`, and the writer refuses
every one of them. So the two rules genuinely disagree, and the earlier
explanation — "the row was decided before the timeline was complete" — cannot be
the whole story, because this pass runs against the final timeline and still
gets nothing.

Where they differ, on inspection rather than measurement:

- `local_range_evidence` accepts at `coverage * 2 >= duration`; the writer
  refuses at `overlap * 2 <= row_ms`. At exactly half a row they disagree by
  construction, though that alone would not account for five rows.
- `local_range_evidence` drops a long span that *sweeps across* a short row from
  the candidate set entirely; `local_speaker_evidence` takes the strongest
  overlapping observation regardless, so the two can be looking at different
  clusters for the same row.

Which of those accounts for the five is not established here, and guessing has
already cost this ticket two reverted passes. **The next attempt should start by
printing both verdicts side by side for the same row**, rather than by assuming
they agree — which is what the diagnostic added in #364 and #369 makes cheap.

Reverted. What stays is the correction: `Unique` from the diagnostic is not a
promise that the writer would claim the row, and any future pass built on that
assumption will claim nothing, exactly as this one did.

## The five unowned rows: six hypotheses eliminated, and the anomaly stated exactly

The correction above ended by saying the next attempt should print both verdicts
for the same row rather than assume they agree. Done, and it turned the question
into a much sharper one.

```text
TWO-VERDICTS row=1000ms range=Unique writer=Some(obs=1, overlap=661ms,  66%) refused_by_bar=false
TWO-VERDICTS row=3000ms range=Unique writer=Some(obs=1, overlap=2396ms, 80%) refused_by_bar=false
TWO-VERDICTS row=1500ms range=Unique writer=Some(obs=1, overlap=1500ms, 100%) refused_by_bar=false
TWO-VERDICTS row=1000ms range=Unique writer=Some(obs=1, overlap=600ms,  60%) refused_by_bar=false
```

**Four rows where both rules agree and neither refuses** — one at 100% coverage
— and every one of them ends the meeting with no owner. This is no longer "the
coverage bars disagree". Coverage is not involved at all.

### What has been eliminated, by measurement

- **All three coverage bars.** `local_range_evidence` (1/2), the commit-time
  writer (1/2), and the sweep (1/3). The rows clear every one of them; the sweep's
  is the most permissive and they clear it by 2-3x.
- **The relabel evidence gate.** `may_replace_visible_speaker` returns `true`
  immediately when there is no incumbent, which is the case for an unowned row.
- **The provider-token withhold.** `local_first_window_claim_withheld` returns
  early without a provider turn, and this fixture has none.
- **The revision counter.** `advance_row_speaker_revision` only fails on integer
  overflow.
- **Pass ordering.** A fill pass restricted to unowned rows was run both before
  and after every finalize pass. Neither position claims them.
- **The timeline extent.** First attempt computed it from `front()`/`back()` of a
  deque in push order; corrected to min/max. No change, so that was a defect in
  the probe rather than the explanation.

A fill pass over the whole timeline, restricted to rows with no owner so it could
only add and never revise, moves the count **14 → 13** when run early and
**12 → 12** when run last. The one row it does claim is recovered anyway by
`finalize_adjacent_unattributed_fragments`, which is why no metric ever moved.

### What is left

Something between "the sweep evaluates this row" and "the row is assigned" that
none of the six above accounts for — or the sweep is not evaluating these rows
at all, for a reason that is not the extent check. The next probe is a print
*inside* the sweep loop, for each unowned row, saying which `continue` it took.
That is a five-line change and it will end the question, where six inferences
from outside the loop did not.

Nothing shipped from this investigation. What it produces is the elimination
list: the next person does not need to re-test coverage, relabel evidence,
withholding, revisions, ordering, or extent, all of which look plausible from
the outside and are all wrong.

## Answered: there is no missing recovery pass

The probe named above — print which `continue` each unowned row takes, from
*inside* the sweep loop — was written. It ends the question.

Across the session's per-job sweeps, unowned rows exit like this:

```text
209  skip=out_of_context      <- expected: each job sweeps only its own extent
 36  reached_evidence
 27  passed_coverage
  5  skip=no_evidence
  4  skip=sweep_coverage
```

And a single **full-extent** sweep, where `out_of_context` cannot apply:

```text
SWEEP-ALL context=371..108305 unowned_before=14
SWEEP-ALL done                unowned_after=12
```

**The sweep works.** It claims what its rules allow — two rows — and the rows it
passes on coverage carry no further skip, so nothing downstream is silently
refusing them.

### Why every attempt showed no change

`finalize_adjacent_unattributed_fragments` already recovers the same two rows a
moment later. That is why three separate passes built over three rounds — span
promotion, fill-the-blanks early, fill-the-blanks last — each moved either one
row or none, and never moved a metric. **They were all redundant with a pass that
already exists.**

So the answer to "is a recovery pass missing?" is no. The pipeline already
extracts everything these rules can extract, and the search for a missing pass
is closed.

### The one thing left unexplained, stated honestly

The end-of-run diagnostic reports four rows as `local_range_evidence == Unique`
with the writer's own bar satisfied, and those rows are not claimable. Since the
sweep demonstrably reaches, evaluates and assigns rows under exactly those
conditions, the two functions must be measuring subtly different things on the
same timeline — the diagnostic's `Unique` is not the writer's `Unique`.

That is a discrepancy between a **diagnostic and a writer**, not a defect in the
product's behaviour. Its cost is that the "had a unique owner the writer still
did not use" counter overstates what is recoverable, which is worth knowing
before anyone builds a fourth pass on it. Chasing it further would improve a
measurement, not a transcript.

### What this closes

The 40% unnamed on the degraded fixture is not a missing pass, not a mis-set
coverage bar, not ambiguity, and not the embedder. It is rows the acoustic
timeline genuinely does not cover well enough for any of the three existing
writers to claim without guessing — which is the trade this ticket declined at
the outset, and which remains the owner's to make.

## The diagnostic now says what it measures

One loose end from the above was mine to clean up rather than research.

The counter added while investigating this read **"had a unique owner the writer
still did not use"**. That claimed more than it knew. It reports
`local_range_evidence`'s verdict, which is not the rule any writer applies — and
once the in-loop probe showed the sweep reaching, evaluating and assigning rows
under exactly those conditions, the wording became actively misleading: it reads
as a count of recoverable rows, and it is not one.

Three passes were built on that reading before it was disproved, and all three
were redundant with `finalize_adjacent_unattributed_fragments`. A measurement
that sends work in the wrong direction three times is worse than no measurement.

Renamed to **"the range rule alone calls unique"**, which is exactly what it
counts. Kept rather than deleted: the range rule and the writers disagreeing on
the same timeline is a real thing to know about. It is just not a list of rows
anybody can go and claim.
