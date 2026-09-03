# LUM-0285 — Two brief speakers merge on a degraded host-led call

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

## Located: two brief speakers merge with each other

The turn-to-truth mapping the previous revision called for has now been run, and
it corrects the framing this ticket opened with. Mapping every embedded turn's
truth speaker to the cluster it lands in at the shipped threshold:

| truth speaker | turns | speech | landed in |
| --- | ---: | ---: | --- |
| 0 (dominant) | 31 | 80.4 s | `c0` — correct |
| 1 | 6 | 8.3 s | `c1` — correct |
| **2** | 3 | 2.2 s | **`c3` ×2, unclaimed ×1** |
| **3** | 2 | 5.0 s | **`c3` ×1, unclaimed ×1** |
| 4 | 2 | 2.0 s | `c2` — correct |

**The dominant speaker is not the attractor.** It takes 31 of its own turns and
nothing else. What actually happens is that **truth 2 and truth 3 merge into one
cluster** — two brief participants collapsing into each other, with one turn
from each left unclaimed.

That is a different defect from the one the title describes, and a more
tractable one.

## Why that shape is suspicious

`MAX_ACOUSTIC_COSINE_FOR_DISTINCT_SINGLE_OBS` (0.15) requires a window to be
markedly further from a **one-observation** cluster than from an authority-grade
one before it may originate beside it. LUM-0267 tightened it from 0.30 for a
good reason — a lone noisy vector was minting phantom participants — and its own
doc records the tension it was accepting:

> keeps the LUM-0193 case (a person who only ever says short things, whose turns
> really do cluster away from everyone)

The case here is the one that tension was always going to produce. Truth 3
arrives while truth 2's cluster holds a single observation, so it must clear
0.15 rather than 0.30 to stand apart — on a degraded leg, where every cosine
compresses upward, that is close to unreachable. Two brief voices therefore have
a far harder time separating from each other than either has from the
well-established dominant one, which is exactly the pattern in the table.

**Stated as a hypothesis, not a finding.** The cosine between truth 2's fledgling
centroid and truth 3's first window has not been read yet; that is the next
measurement, and it either confirms this or kills it like the previous two.

## Reproduced in the LIVE path

The limitation recorded below has been closed. `speaker-harness.sh dominant-live`
drives the real `LiveTranscriptBuffer` and embedding worker — the same test the
`live` and `conference` legs use — on the host-led fixture with five enrolled
readers. Deterministic across runs:

```
distinct transcript owners=4  local hypotheses=4  durable speakers=4  truth=5
live row truth: rows=35 correct=21 (60.0%) wrong=4 (11.4%) unnamed=10 (28.6%)
                distinct-readers-covered=4/5
```

**A participant is lost in the shipping pipeline, not only in the clustering
model.** The leg fails on the existing `durable_speakers >= truth` assertion —
"a missing person is never tolerated" — which no fixture had previously been
able to trip, because none had this shape.

### What the wrong rows have in common

```
  median row length: correct=5000ms wrong=1200ms unnamed=1100ms
  wrong rows took: previous speaker=2 next=2 unrelated=0
  wrong rows by writer:   {"local_first_window": 4}
  correct rows by writer: {"acoustic_relabel_heal": 1, "local_first_window": 20}
```

Three facts, and they agree with each other:

- **Wrong rows are short.** 1 200 ms against 5 000 ms for the rows that land
  correctly — right at the 1 200 ms embedding floor, where a window must be
  padded from a neighbour to be embedded at all.
- **They take an adjacent speaker, never an unrelated one.** Two took the
  previous speaker and two the next; none took somebody from elsewhere in the
  call. That is the signature of borrowed padding, not of a confused centroid.
- **All four come from `local_first_window`**, the commit-time writer, which
  decides while the embedder is still behind the words.

The unnamed rows are the same length (1 100 ms), which is the same story ending
in refusal instead of error.

## What the reproduction does and does not exercise

Stated plainly, because it bounds every claim above.

`speaker-harness.sh dominant-conference` runs the **DER benchmark**, whose
clustering is `der_eval::cluster_as_shipped` — a model of production's
origination gate, not production itself. Two consequences:

- **It is a model, and the model has a known gap.** Its fold path uses the plain
  match threshold regardless of how many observations the target cluster holds,
  while production takes `threshold.max(MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH)`
  — 0.60 rather than 0.40 — for a cluster carrying one embedding. Modelling that
  bar was tried here and **the merge survives it**, so it does not explain this
  result; but the divergence is real and worth closing on its own.
- **It does not exercise the live path.** `conference` and `live` drive
  `LiveTranscriptBuffer` and the embedding worker; this leg does not. So the
  merge is demonstrated in the clustering model, and whether production's live
  path merges the same two speakers is **not yet shown**.

The honest next step is therefore a live-replay leg on the `dominant` fixture,
the way `conference` already wraps the balanced one. Until that exists, this
ticket demonstrates a defect in the clustering model that production is built
on, not a reproduced production failure.

## Located: the acoustic timeline never covers the short turns

The live leg's own refusal accounting says where the rows go, and it is not a
threshold:

```
unowned split: 8 row(s) the timeline never covered, 2 covered but refused by the bars
refusal reason: 0 ambiguous (two clusters), 10 thin/absent coverage,
                0 swept-across, 0 the range rule alone calls unique
audio=120.800s finals=35 embedded=32
```

**Eight of the ten unnamed rows were never covered by the local acoustic
timeline at all.** Only two reached a bar and were refused by it. Nothing was
ambiguous between two clusters; nothing was swept across. Three finals were
never embedded.

### It is the shape that does it

The same accounting on the balanced fixture, which differs only in how the
airtime is distributed:

| | balanced (`live`) | host-led (`dominant-live`) |
| --- | ---: | ---: |
| rows | 30 | 35 |
| finals → embedded | 30 → 29 | 35 → **32** |
| **timeline never covered** | 4 | **8** |
| covered but refused by the bars | 3 | 2 |
| unnamed | 7 (23.3%) | 10 (28.6%) |
| wrong | 1 (3.3%) | **4 (11.4%)** |
| distinct readers covered | 4/4 | **4/5** |

The host-led shape **doubles** the rows the timeline never covers and
**quadruples** the wrong ones. The refusals are not the engine being cautious
about a hard decision — for most of these rows there was never any acoustic
evidence to be cautious with.

### The timeline's own gaps

Printing the local timeline's spans and the intervals between them, on the same
failing run:

```
  timeline has 33 span(s)
  GAP 35999..37282  (1283ms with no span)
  GAP 55763..64000  (8237ms with no span)
  GAP 70143..76000  (5857ms with no span)
  GAP 78970..80000  (1030ms with no span)
  GAP 89164..90716  (1552ms with no span)
  GAP 91240..92607  (1367ms with no span)
```

**Two holes of 8.2 s and 5.9 s**, and they land exactly on the rows the
coverage check reports as uncovered — which sit at 56.2-64.0 s and 71.0-76.2 s.
About fourteen seconds of a hundred-and-twenty second call has no local acoustic
evidence whatsoever.

And it is not only sub-floor turns that fall in them. Rows of **1600 ms, 1400 ms
and 1300 ms** — comfortably above the 1200 ms embedding floor — report
`overlap=0ms`, because they sit inside a hole their neighbours opened.

So the engine is not deciding badly in those regions. It is deciding with
nothing, and the commit-time writer's only remaining move is the adjacent
speaker — which is exactly what the wrong rows do.

### Two symptoms, two mechanisms

The per-row trace separates them. `LUMEN_LIVE_REPLAY_TRACE_WRONG=1` on the
failing run:

```
row 64300..65800 (1500ms) truth=B got=A reason=local_first_window spans=[64000..67999 A +1500ms]
row 69500..70700 (1200ms) truth=B got=A reason=local_first_window spans=[68000..70143 A +643ms]
row 78400..79000  (600ms) truth=E got=D reason=local_first_window spans=[76000..78970 D +570ms]
row 90800..91900 (1100ms) truth=B got=A reason=local_first_window spans=[90716..91240 B +440ms]
```

**The wrong rows are not uncovered. They are covered by a span that is too
coarse.** Those spans run 2.1 s, 2.9 s and 4.0 s against turns of 0.6-1.5 s, and
they begin at 64000, 68000 and 76000 — exactly the acoustic cadence boundaries,
with `cadence=4000ms`. They are whole job windows.

So within one four-second acoustic job containing a hand-off, segmentation
emitted a **single** turn, the job decided one cluster for it, and the entire
window was recorded as that speaker. A short contribution sharing a window with
a long one is therefore filed under the long one — which is precisely "one
speaker's transcription falls into another speaker".

### Corrected: the commit-time writer did not name them, and the writer is unresolved

The cheap next step named above was taken — instrument the writer to report what
it saw *at decision time* rather than trusting the end-of-run snapshot — and it
overturns the attribution.

For all four wrong rows, `local_first_window_candidate` was called **exactly
once**, and saw nothing:

```
DECIDE row 64300..65800 (1500ms) evidence=None sole_local=None live_spans=[]
DECIDE row 69500..70700 (1200ms) evidence=None sole_local=None live_spans=[]
DECIDE row 78400..79000  (600ms) evidence=None sole_local=None live_spans=[]
DECIDE row 90800..91900 (1100ms) evidence=None sole_local=None live_spans=[]
```

It returned `None` every time. So it did not name them — yet all four carry
`speaker_update_reason = local_first_window`.

**`LOCAL_FIRST_WINDOW` is stamped by two different writers.** The commit path
(`live_transcript_buffer.rs:6517`, reached only when
`local_first_window_candidate` returns `Some`) and the **bounded boundary
planner** (`:4325`, which stamps `LOCAL_FIRST_WINDOW` for a row that had no
speaker and `LOCAL_FIRST_RELABEL` for one that did).

The probe rules out the commit path for these four rows. It does **not**
establish the planner.

A counter experiment was tried — one atomic per writer, bumped where each gives
a row its first name, mirroring the `relabel_writer_counts_for_test` pair the
repository already keeps for the same reason. It reported the planner at
**zero** and the commit path at fifteen, which contradicts the probe rather than
explaining it. That instrumentation was reverted rather than committed, because
its placement could not be vouched for: `:4325` *creates* the planner's delta
while `:4458` *applies* it, and whether every applied delta passes the point
that was counted was not established.

**So the writer that named these four rows is unresolved**, and the probe that
seemed to settle it has a flaw worth recording.

The DECIDE lines were matched to rows by their **final** `start_ms`. Rows are
extended after commit — `append_segment` moves `start_ms`/`end_ms` as a turn
grows — so the call that actually decided a row may have carried different
bounds and been missed by that match. "Called once, returned `None`" is
therefore not conclusive: it may be the wrong call.

Two further facts that were established, and that bound the next attempt:

- **Only two sites stamp `LOCAL_FIRST_WINDOW`** — `:4325` and `:6517`. The other
  three occurrences the grep finds are doc comments.
- **`:4325`'s delta is applied by `commit_soniox_boundary_plan`.** That is
  vendor-specific, and this leg replays a synthetic source, so the planner
  plausibly never runs here at all — which would explain a zero count without
  implying anything about production.

The next attempt should key the probe on the row **id**, not its bounds, and
confirm whether `commit_soniox_boundary_plan` executes on this leg before
drawing anything from its counters.

This also resolves the row that resisted both mechanisms: its only overlapping
span said B because *by the end* that is what the timeline held, but the writer
that named it never consulted the timeline at all.

And it means the earlier "coarse span" reading of the other three is **not
established**. Those spans are what the end-of-run timeline holds over those
rows; they are not what any writer used to decide. That conclusion is withdrawn.

### The attribution on those rows is unaccounted for

Both remaining questions from the previous revision were answered, and together
they produce a contradiction worth stating rather than resolving badly.

**The boundary planner never runs on this leg.** A probe inside
`commit_soniox_boundary_plan` counted **zero** invocations. It is vendor-specific
and this leg replays a synthetic source, so `:4325` cannot have named anything
here.

**The commit path did not name them either.** Probing at the call site — keyed on
the deciding call rather than on bounds that move afterwards — produced 15 `NAME`
lines for the whole run, every one of them the dominant speaker on a long row:

```
NAME row 0..7000     (7000ms) -> <dominant> spans=[371..1991 +1620ms, 2000..3991 +1991ms]
NAME row 66100..69100 (3000ms) -> <dominant> spans=[64000..67999 +1899ms]
NAME row 92200..98200 (6000ms) -> <dominant> spans=[92607..95999 +3392ms]
...
```

None of the four wrong rows appears. So `local_first_window_candidate` never
returned `Some` for them, at any bounds.

**Yet all four carry `speaker_update_reason = local_first_window`**, and only two
sites in the file set that reason. Both are excluded by direct measurement.

So there is a third path — an inheritance rather than a decision. Two candidates
worth checking first, neither verified:

- **Turn membership.** A row may take its owner from another row in the same
  turn. The vendor evidence for the reported session shows
  `stable_turn_membership` and `vendor_epoch_bridge` among its assignment
  reasons, so a membership-carried owner is a real mechanism in this codebase.
  Note that the wrong row `64300..65800` sits inside the span `64000..67999`
  that named a *different* row, `66100..69100`.
- **Row merge.** `append_segment` folds rows and takes the newest repair's owner
  and stamp, which would carry a reason its own decision never produced.

Either would mean the reason field records **which rule last wrote a name**, not
**which row that rule was reasoning about** — and every writer-attribution
conclusion in this ticket, including the ones already withdrawn, rests on
assuming otherwise.

### The reason field cannot be trusted for attribution — quantified

The search was completed. In production code, exactly two sites set
`speaker_update_reason = local_first_window`, and the third candidate —
`assign_segment_speaker`, which takes the reason as a free string — has one
non-test caller, which passes `"local_first"`, not this. Every other occurrence
in the crate is inside a `#[cfg(test)]` module.

Both production sites were then measured on the failing run:

- **The Soniox boundary planner never runs.** `commit_soniox_boundary_plan`
  reported **zero** invocations, and its whole chain
  (`assemble_soniox_boundary_plan` → `plan_boundary_row_deltas` → commit) is
  vendor-specific.
- **The commit path fired 15 times.** Probed at its own call site, it named 15
  rows, every one the dominant speaker on a long row.

**But 24 rows carry that reason** — 20 correct plus the 4 wrong. Nine rows have
a stamp that no observed naming event produced, and there is no cross-row copy
to explain it: the one place that clones `speaker_update_reason` copies from an
in-flight row to the **stored row of the same id**.

That gap is unresolved, and it is the practical result of this whole line of
enquiry. **`speaker_update_reason` does not reliably identify which rule named a
row.** Every writer-attribution conclusion in this ticket rested on it, which is
why four of them had to be withdrawn.

Turn membership is ruled out as the explanation for the four wrong rows
specifically: their `turn_key`s are buffer-generated and **distinct from each
other**, so none of them shares a turn with a row that was named.

### What a next attempt should do first

Not tune anything. Establish where those nine stamps come from, because until
that is known no measurement built on this field means what it appears to mean —
including `wrong rows by writer`, which is the first thing anyone reads.

### A harness defect this exposes

`wrong rows by writer: {"local_first_window": 4}` cannot distinguish the two
writers, so it cannot answer the question above at all. The repository already knows this shape
of problem — the harness prints `relabel writers: rolling local window=N bounded
boundary planner=M (both stamp local_first_relabel, so only these counters can
tell them apart)`. The same disambiguation is needed for `local_first_window`,
otherwise every future investigation starts by blaming the commit path.

**So the two reported symptoms have two different causes**, and conflating them
is what made this ticket wander:

| symptom | mechanism |
| --- | --- |
| a row carries somebody else's name | a job window spanning a hand-off is labelled with one speaker, so the shorter contribution inherits the longer one's identity |
| a row carries no name at all | a refused turn writes no span, consecutive refusals merge into multi-second holes, and rows in a hole have no evidence |

Both are upstream of every threshold this ticket eliminated. Neither is a
similarity bar being wrong.

### Why the holes form: the timeline records decisions, not speech

`embedding_worker.rs` pushes a span only inside `if let Some(cluster_id) =
sub_cluster` — a turn contributes to `local_timeline` **only when the engine
managed to decide a cluster for it**. A refused turn writes nothing.

That makes a refusal compound, and this is the heart of the defect:

1. A short turn is refused — correctly, on the measured evidence.
2. Because it is refused, **no span is written**.
3. Several such turns in a row therefore merge into one multi-second hole.
4. Every transcript row overlapping that hole now has **no acoustic evidence**,
   including rows that were long enough to have been decided on their own —
   1600 ms, 1400 ms and 1300 ms rows all report `overlap=0ms` here.
5. The commit-time writer, having nothing, falls back to the adjacent speaker.

So one justified refusal removes evidence from its neighbours, and in a
host-led call — where the quiet participants speak in short bursts, back to
back — the refusals land consecutively and the holes grow to 8.2 s and 5.9 s.

That is why every threshold examined in this ticket looked correct in
isolation. Each refusal *was* correct. What is wrong is that a refusal is
recorded as **silence** rather than as *"somebody spoke here and I could not say
who"* — and silence is indistinguishable from nobody having spoken at all.

**The shape of a fix, stated but not attempted:** a refused turn should still
leave a span carrying "speech present, speaker unknown", so a later pass and the
coverage checks can tell an unnamed region from an empty one. That is additive —
it changes what is recorded, not which decisions are taken — which is the kind
of change this subsystem's history suggests is survivable. It needs its own
measurement against `dominant-live` before anyone believes it.

### Why this changes the direction

Every hypothesis eliminated below concerned a *decision*: which bar a cosine
must clear, whether a bar should be normalised, whether a fold was too
permissive. This is upstream of all of them. A turn with no local span produces
no decision at all, and no amount of threshold work reaches it.

The next measurement is which turns fail to get a span and why — whether
`pyannote` emits no speech region over a short turn wedged between long ones, or
whether the embedding worker declines the window. `finals=35 embedded=32` says
three finals never reached the embedder, which is the thread to pull.

**This is a different subsystem from anything else in this ticket**, and it is
the first mechanism found that is consistent with all three measured facts: the
wrong rows are short, they take an adjacent speaker, and they come from the
commit-time writer deciding without evidence.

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

## Delivered: names the timeline does not support are withdrawn

The trade below was reasoned about and then **measured**, and the measurement was
kinder than the arithmetic suggested.

`LiveTranscriptBuffer::withdraw_unsupported_names` runs last in the meeting-save
sequence, after every other repair has had its chance to supply the missing
evidence. It clears a row's speaker when **no span for that cluster overlaps the
row at all**. Deliberately narrow: a thin overlap is left alone, because thin
coverage is what the commit-time bar already weighs, and re-judging it here would
duplicate that decision with less context. An empty timeline withdraws nothing —
before the embedder has produced anything, every name is unsupported by this
rule's own definition, and acting on that would be a catastrophe rather than a
repair.

| leg | wrong | unnamed | readers covered | |
| --- | --- | --- | --- | --- |
| `dominant-live` | **11.4% → 8.6%** | 28.6% → 31.4% | 4/5 | now **under** its 10% ceiling |
| `live` | 3.3% | 23.3% | 4/4 | **unchanged**, PASS |
| `live-paced` | 10.0% | 3.3% | 4/4 | **unchanged**, PASS |
| `single-turn` | 6.5% | 9.7% | 5/5 | **unchanged**, PASS |
| `conference` | 0.0% | 40.0% | 4/4 | **unchanged**, PASS |

The feared regression did not occur. `live-paced` sits on a 4% unnamed ceiling
with a single row of headroom, and it is **untouched** — because on the balanced
fixtures every named row genuinely has a span behind it. Only the host-led leg
had names with nothing under them, which is precisely the condition this ticket
is about.

Not wired into the mid-session heartbeat, on purpose. There the embedder is
behind the words, so a name can lack support simply because its span has not
arrived; withdrawing then would un-name rows that are about to be earned.

**What this does not fix.** `distinct-readers-covered` stays at 4/5 — the fifth
participant's speech is in the timeline holes, and recovering it is the evidence
limit recorded above, not something this pass can reach. The leg still fails on
criterion 1, correctly.

## After the fix: the remaining wrong rows are supported by a wrong span

Three wrong rows survive the withdrawal pass, and they survive it **correctly** —
each is genuinely supported:

| row | truth | span covering it | coverage of the row |
| --- | --- | --- | ---: |
| 64300..65800 (1500 ms) | B | 64000..67999 labelled **A** | 100% |
| 69500..70700 (1200 ms) | B | 68000..70143 labelled **A** | 54% |
| 78400..79000 (600 ms) | E | 76000..78970 labelled **D** | 95% |

The withdrawal pass asks "does a span for this owner cover this row", and the
answer is yes. The defect has moved down a level: **the span itself is wrong.**

That snapshot is authoritative for this question, unlike the earlier reading it
replaces — the withdrawal pass runs against exactly this timeline, so what it saw
is what is printed.

### It is a segmentation-granularity limit

Look at the first span: `64000..67999`, four seconds, exactly one acoustic job
window at the 4 000 ms cadence. It covers row `64300..65800`, which is truly B,
**and** row `66100..69100`, which was correctly named A. One span, two speakers,
one label.

So within that job, segmentation emitted no boundary at the hand-off, the job
decided a single cluster for the whole window, and every row inside inherited it.
A short contribution sharing a window with a longer one is filed under the longer
one.

### Why this is not another threshold

No attribution rule can recover from it. The row-level evidence *agrees* with the
wrong answer, strongly — 100%, 95%, 54% coverage. Anything that overrode a span
with that much support would be overriding good evidence in the general case to
fix a bad span in this one.

The repair has to happen where the span is made: either segmentation splits the
window at the hand-off, or a span is not allowed to carry one label across a
region where the transcript rows underneath it disagree. Both are upstream of
every bar this ticket has examined.

**A full-window span is not by itself evidence of a defect** — a genuine
four-second monologue produces one too. Distinguishing them is the actual
problem, and it is not solved here.

## The acoustic cadence is a real lever, and a global change is the wrong move

The one remaining lever that is not a threshold: the acoustic job window itself,
`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`, 4 000 ms. If a hand-off buried inside a
window is what mislabels the rows underneath it, a shorter window should help.

It does — on this shape:

| cadence | correct | wrong | unnamed | readers covered |
| ---: | ---: | ---: | ---: | --- |
| 4 000 ms (today) | 21 (60.0%) | 3 | **11 (31.4%)** | 4/5 |
| 2 000 ms | **28 (80.0%)** | 3 | **4 (11.4%)** | 4/5 |
| 1 000 ms | 28 (80.0%) | 3 | 4 (11.4%) | 4/5 |

Seven rows move from unnamed to correct, and the gain saturates at 2 000 ms.
**That corrects part of the conclusion above**: those seven were not an evidence
limit. The evidence was there and the window was too coarse to isolate it.

### But the same change loses participants elsewhere

| leg | at 4 000 ms | at 2 000 ms |
| --- | --- | --- |
| `live` | 22 correct, 1 wrong, 7 unnamed, 4/4 | 19 correct, 0 wrong, **11 unnamed**, 4/4 |
| `live-paced` | 26 / 3 / 1, 4/4 | 25 / 3 / 2, 4/4 |
| `single-turn` | 26 / 2 / 3, **5/5** | 19 / 1 / 11, **4/5** |
| `conference` | 18 / 0 / 12, **4/4** | 16 / 2 / 12, **3/4** |

`single-turn` and `conference` each **lose a participant entirely**, and `live`
breaches its own unnamed ceiling. A shorter window gives every embedding less
audio, so a brief participant becomes harder to establish, not easier. The
cadence trades context for resolution, and the two shapes want opposite sides of
that trade.

**So 4 000 ms is not a bad default — it is tuned for the balanced case.** Making
it smaller globally would fix the host-led call by breaking meetings that work
today. That is the same shape of mistake as every threshold change this ticket
rejected, arriving one level up.

### What this suggests instead — and why it is not small

An adaptive window: shorter where the transcript shows rapid alternation, longer
where one voice holds the floor. That is the right shape, and it is **not** a
contained change.

The cadence is read once, at worker start:

```rust
let cadence_ms = live_buffer.local_context_advance_ms();
// ...
let mut clock = LocalContextClock::new(cadence_ms);
```

and the code immediately above it guards the grid on purpose — *"Set the guard
before the worker thread starts so a concurrently arriving vendor final cannot
phase-shift the cadence frontier."* The local context clock tiles a **fixed
grid**, and several invariants depend on that phase. Varying the advance
mid-session is precisely the phase shift that guard exists to prevent.

So adaptive cadence means reworking how contexts are tiled, not passing a
different number.

### And the granularity limit is not ours to tune

Spans are already emitted **per segmentation sub-turn**, not per window —
`pending_spans.push((acoustic_start_ms + a / 16, acoustic_start_ms + b / 16, …))`
carries each sub-turn's own range. The 4 000 ms span in the wrong-row trace is a
full window because **segmentation returned exactly one turn for it**: pyannote
found no boundary at the hand-off.

A shorter cadence helps by handing pyannote smaller windows, not by changing how
this code cuts them. The boundary decision belongs to the segmentation model.

### Where that leaves the ticket

Every lever has now been measured and named:

| lever | outcome |
| --- | --- |
| match / distinctness / corroboration thresholds | measured dead — the failing sightings are at 0.09-0.24, not near any bar |
| adjacency widening | rejected — 6 of 7 candidates sit in the band measured at 81% over six field recordings |
| vendor diarization prior | measured dead — 0 of 16 unnamed rows have a vendor label |
| withdrawing unsupported names | **shipped** — wrong 11.4% → 8.6%, no regression |
| shorter cadence, globally | rejected — loses a participant on two other legs |
| adaptive cadence | right shape, conflicts with the fixed-grid invariant; a rework, not a constant |
| finer segmentation | not ours — pyannote emits the boundary, or does not |

`HARNESS_CADENCE_MS` and `DL_CADENCE_MS` now expose the cadence on every
live-replay leg, defaulting to 4 000 ms so nothing changes, so that work can be
measured the moment somebody starts it.

## The lost participant is not recoverable by tuning — measured

The remaining failure after the fix above is `distinct-readers-covered = 4/5`.
The obvious next lever is the corroboration bar: a distinct sighting only
originates a participant if an earlier unmatched sighting resembles it, cosine
in `[MIN_ACOUSTIC_COSINE_FOR_MATCH, MAX_ACOUSTIC_COSINE_FOR_CORROBORATION)` —
0.40 to 0.90. If the fifth participant's sightings were landing just under 0.40,
a small adjustment would recover them.

They are not close. Every distinct sighting on the failing fixture, with its
best cosine against the sightings already waiting:

| sighting | nearest pending | verdict |
| --- | ---: | --- |
| turn 1 | 0.876 | corroborates |
| turn 17 | **0.243** | no partner |
| turn 18 | **0.184** | no partner |
| turn 19 | **0.095** | no partner |
| turn 20 | 0.578 | corroborates |
| turn 24 | **0.131** | no partner |
| turn 26 | 0.412 | corroborates |
| turn 27 | 0.410 | corroborates |

The ones that corroborate sit at 0.41 to 0.88. The ones that fail sit at **0.09
to 0.24** — not near the bar, and not near each other. Two sightings of one
voice do not produce cosines like that; these embeddings carry almost no shared
speaker signal.

Lowering the floor to admit 0.24 would not reunite a participant with themselves.
It would pair whatever happened to be waiting, which is how a fixture mints a
phantom — the defect LUM-0267 tightened `MAX_ACOUSTIC_COSINE_FOR_DISTINCT_SINGLE_OBS`
from 0.30 to 0.15 to stop.

**So the fifth participant is unrecoverable with the current embedder**, and
criterion 1 of this ticket is not reachable by any threshold. That is the same
evidence limit recorded above, now measured at the corroboration step
specifically rather than inferred from turn lengths.

## The achievable outcome is a trade, and it is the owner's call

Criterion 1 below asks for 5 clusters from 5 participants. On the evidence
gathered here that may not be reachable with the current embedder, and it is
worth saying so before someone spends a week on it.

The fifth participant's speech sits inside the timeline holes. Recovering them
means embedding and clustering turns the engine refused, and those refusals are
the measured ones: below 600 ms a padded window is at least half borrowed, and
`no_score_threshold_can_separate_a_half_borrowed_window` shows the true and
wrong score distributions overlap almost completely there. That is an evidence
limit, not a threshold choice.

What *is* reachable is the other half. The four wrong rows are named from
adjacent evidence in regions with no local span. A change that makes the writer
**refuse** rather than borrow would move them out of `wrong` and into `unnamed`:

| metric | today | after such a change | gate |
| --- | ---: | ---: | ---: |
| wrong | 11.4% | ~0% | ceiling 10% |
| unnamed | 28.6% | ~40% | ceiling 40% |
| readers covered | 4/5 | 4/5 | wants 5 |

That is the refusal-versus-error trade this repository has measured repeatedly,
arriving here in its sharpest form: it trades the owner's first reported symptom
("one speaker's transcription falls into other speaker") against their second
("cannot assign a name"). It also lands `unnamed` exactly on its ceiling, with
no headroom.

**Which of those two symptoms matters more is not a decision this ticket should
take on the owner's behalf.** Both were reported; only one can improve without
new evidence. Recorded here so the choice is explicit rather than smuggled in
as a threshold change.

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
