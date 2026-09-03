# Speaker and transcript verification — 2026-09-03

Evidence for the reported symptoms: transcription sentences broken across
multiple lines, one speaker's words attributed to another, and a speaker named
as someone else.

Read `docs/guides/11-LIVE-DESKTOP-TESTING.md` first. **This record makes no
desktop-lane claim.** The runbook's four evidence lanes are not interchangeable,
and none of them was exercised here — see *Not exercised* below.

---

## Lane: offline speaker-engine gate

`bash scripts/speaker-harness.sh <leg>` — the real segmenter, embedder and
speaker engine over registered labelled fixtures, no vendor and no network
beyond the registered model/corpus endpoints. It proves the engine's clustering
and identification. It does not prove native IPC, macOS capture, vendor quality,
recording UI, or persistence.

- Commit/build: the branch that opened issue #381, ahead of `main` by the
  export re-flow only — no speaker-engine change.
- Date/platform: 2026-09-03, macOS arm64, debug.
- Repetition: one scored pass per leg; the full Rust suite twice (see *Flake*).

### Results

| Leg | Fixture | Gate | Result |
| --- | --- | --- | --- |
| `nspk` | 20 committed CC BY 4.0 LibriSpeech excerpts, exact synthetic truth | DER ≤ 0.20, time-weighted B3-F1 ≥ 0.945, no over-split | **PASS** — shipped-threshold DER 17.94%, B3-F1<sub>tw</sub> 0.957, 15 clusters ≤ 20 truth |
| `meeting` | four pinned readers, long explanations plus one-second interjections | DER ≤ 0.18, B3-F1<sub>tw</sub> ≥ 0.98, no over-split | **PASS** — DER 14.87%, B3-F1<sub>tw</sub> **1.000**, purity 1.000, 4 clusters = 4 truth |
| `ami` | the deterministic 720-840 s window of AMI ES2004a, natural overlapping speech, truth from the official manual words layer | DER ≤ 0.38, B3-F1<sub>tw</sub> ≥ 0.960, no over-split | **PASS** — DER 22.74%, B3-F1<sub>tw</sub> 0.967, 4 clusters = 4 truth |
| `conference` | the meeting fixture rendered as one clean local mic plus a band-limited 8 kbit/s Opus far end, summed as the mixer sums it | degraded-condition gate | **PASS** — 30 rows: 18 correct (60.0%), **0 wrong**, 12 unnamed (40.0%); 4/4 readers covered |
| `single-turn` | a participant who speaks exactly once | single-turn gate | **PASS** — 31 rows: 26 correct (83.9%), 2 wrong (6.5%), 3 unnamed (9.7%); 5/5 readers covered |
| `library` | 20 enrolled readers, second half of each held out, scored below the 1200 ms embedding floor | identification gate | **PASS** — named correctly 138 (98.6%), **named wrong 0 (0.0%)** |
| `live` | the live row-binding path on the meeting fixture, no vendor | live-path gate | **PASS** — 30 rows: 22 correct (73.3%), 1 wrong (3.3%), 7 unnamed; 4/4 readers; all four clusters named from the library at cos 0.92-0.96 against runner-ups 0.17-0.36 |
| `live-paced` | the same path plus the second relabel writer | paced live-path gate | **PASS** — 30 rows: 26 correct (86.7%), 3 wrong (10.0%), 1 unnamed; 4/4 readers |

### What the numbers say about each reported symptom

**"One speaker's transcription falls into another speaker."** Not reproduced on
labelled data. Confusion is zero on the clean four-speaker meeting shape
(B3-F1 1.000, purity 1.000) and zero on the degraded conference shape (0 wrong
of 30 rows). The `single-turn` leg is the only one that misattributes at all,
2 rows of 31.

**"It names one speaker as another."** Above the 1200 ms embedding floor the
identification path named 138 turns and got **none** wrong. Below the floor the
engine refuses rather than guesses.

Below the floor with a neighbour's voice inside the analysis window, the
diagnostic picture is worse and already understood: at 600 ms of speech padded
with 600 ms of a neighbour, nearest-library scoring puts the true speaker top-1
in 38 cases and somebody else top-1 in 42, with the two score distributions
overlapping almost completely (true: cos median 0.496, z median 4.05; wrong:
cos median 0.468, z median 3.52). That is why the shipped guard refuses the
half-borrowed window outright instead of thresholding it —
`no_score_threshold_can_separate_a_half_borrowed_window` pins the finding. With
the guard on, every 600 ms turn is refused and none is misnamed.

**The trade is visible directly.** `live` leaves 7 rows unnamed and gets 1
wrong; `live-paced`, which adds the second relabel writer, leaves 1 unnamed and
gets 3 wrong. Same audio, same truth. Naming more rows costs wrong names, which
is worth knowing before anyone tunes toward "no unknowns".

**Residual accuracy gap.** The largest one is refusal, not error: 40% of rows on
the degraded conference leg stay unnamed, and that leg also yields 6 distinct
transcript owners for 4 truth speakers. Naming more of them is the open work;
nothing measured here names them *wrongly*.

---

## Lane: none — transcript fragmentation

Measured structurally over one session's stored rows through the shipped export
code path (line counts and sentence-break counts only; no content was read into
the record):

| projection | lines | adjacent pairs splitting a sentence |
| --- | ---: | ---: |
| stored rows, as exported before | 73 | 28 (**38%**) |
| readable projection, after #382 | 43 | 1 (**2%**) |

2% is what the in-app display already achieved. The remaining break is a stretch
the recogniser never punctuated, which the rule leaves whole rather than cut
mid-clause. Tracked as LUM-0278 / #381.

---

## Lane: headless native core — real vendors

`cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' … -- --ignored` over
`live_vendor_session` and `live_vendor_conditions`. The real `TranscriptionHandle`,
a real ring, a real acoustic tap and embedding worker, and a real vendor
endpoint. Owner authorised the spend for baseline and condition legs.

It proves the production live pipeline below the Record button. It does not
prove first-row latency, pointer navigation, OS permission prompts, or native
WebView behaviour.

### Natural meeting, 120 s of AMI, four speakers

| vendor | rows | characters | chars/row | unattributed | durable speakers |
| --- | ---: | ---: | ---: | ---: | --- |
| ElevenLabs | 60 | 1931 | 32 | 5 (8.3%) | **4/4** |
| Soniox | 68 | 2082 | 31 | 1 (1.5%) | **4/4** |
| Speechmatics | **266** | 1875 | **7.0** | 15 (5.6%) | **4/4** |

Every vendor keeps all four participants durable on natural overlapping speech.

### Degenerate audio — nine legs, all passed

Clipped audio holds **4/4 durable on all three vendors**. Near-silence yields
zero rows everywhere, which is the correct refusal. Quiet audio drives the
embedder to zero clusters, so rows arrive unattributed rather than misattributed
— degradation, not error.

### Two things the numbers say

**Speechmatics fragments roughly 4.5x harder than the other two**, and it is
consistent rather than a one-off: 7.0 characters per row on the AMI meeting and
6.5 on the reader fixture, against ~31 for Soniox and ~32 for ElevenLabs. A row
that short almost never carries terminal punctuation — 3 of 61 rows did on the
reader fixture. This is what the reported "one sentence broken into multiple
lines" looks like at source, and LUM-0278 is what makes it read as prose.

**Fragmentation and attribution — the identity claimed here was wrong.**
Corrected 2026-09-04; see LUM-0279. This record originally stated that after
LUM-0278 the count of residual mid-sentence breaks equals the count of
mid-sentence owner changes (10=10, 19=19, 0=0). The two matched because they
counted the same events twice: the owner-change tally treated a transition to or
from an **unowned** row as an owner change, and those are holes, not label
changes.

Decomposed by what actually caused the fold to refuse a merge:

| vendor | rows | lines | mid-sentence breaks | caused by a hole | caused by an owner change |
| --- | ---: | ---: | ---: | ---: | ---: |
| ElevenLabs | 60 | 25 | 10 | **9** | 1 |
| Soniox | 68 | 24 | 0 | 0 | 0 |
| Speechmatics | 266 | 50 | 24 | **20** | 4 |

About 90% of residual fragmentation is rows nobody owns. Scored against AMI turn
truth, every genuine owner change is a **real** speaker change (1 of 1, 4 of 4,
0 spurious) — so suppressing them would improve the metric and worsen
attribution.

The lever on the reported fragmentation is therefore naming more rows, not
switching owners less often.

### What 100% would cost — every unnamed row, explained

The reported symptoms reduce to unnamed rows, so the question becomes whether
they can be named. Measured on all three vendors' terminal rows for the 120 s
AMI meeting, scored against the AMI turn truth — all 21 rows nobody owns,
classified by which evidence was missing:

| why the row is unnamed | rows |
| --- | ---: |
| below the 1 200 ms embedding floor only | 7 |
| at a genuine speaker boundary only | 2 |
| **both — short *and* at a boundary** | **12 (57%)** |
| neither, i.e. an oversight | **0** |

**No row is unnamed by oversight.** Every one lacks the evidence to decide.

The 12 in the middle are the frontier. The acoustic path cannot decide, because
the turn is below the floor at which an embedding is trustworthy on its own. The
adjacency path cannot decide either, because the named neighbours on each side
disagree — it is a real speaker boundary, which is precisely where borrowing a
neighbour's identity is wrong.

### Why widening the adjacency rule is not the answer

Bridging a hole whose two named neighbours agree would have named 7 more rows
across the three vendors, and against truth **none** of them wrongly. That looks
like a free win and is not one.

Six of those seven rows are 250 ms - 1 s long. That is the band this repository
already measured over six field recordings, recorded beside
`MAX_WORD_SLIVER_RUN_MS`: a row of that length between neighbours 0.75-2 s apart
really is the same speaker only **81%** of the time, and 74% in the 2-5 s band.
Seven rows from one 120 s slice cannot overturn a measurement over six
recordings; they are a small sample drawn from a distribution already known to
be about a fifth wrong. LUM-0193 records what happens when that rule is widened
anyway: a quiet participant dissolves into whoever they interrupted.

### The honest statement of the ceiling

On these rows, **naming everything and naming nothing wrongly are mutually
exclusive with the evidence available**. The engine currently chooses refusal,
and the choice is measurement-backed: on labelled data it makes 138
identifications with zero wrong names, and its residual failure is silence
rather than error.

Moving that frontier is an evidence problem, not a threshold problem. What would
not move it: any change to the coverage fractions, the cohort z floors, or the
adjacency bands — those are all downstream of evidence that is not there.

### The reported symptom, measured on the NAMED rows

Everything above concerns rows nobody owns. The owner's first symptom was the
opposite one — *"one speaker's transcription falls into other speaker"* — which
is a property of rows that **are** named, and had not been measured.

Scored against AMI turn truth, over each vendor's terminal rows:

| vendor | named rows | rows spanning more than one truth speaker | speech time filed under a non-dominant speaker |
| --- | ---: | ---: | ---: |
| ElevenLabs | 55 | 27 (49%) | 19.5 s of 127.2 s (**15.4%**) |
| Soniox | 67 | 34 (50%) | 19.9 s of 121.3 s (**16.4%**) |
| Speechmatics | 251 | 64 (25%) | 17.4 s of 126.8 s (**13.7%**) |

That is the reported defect, quantified, and it is an order of magnitude larger
than the unnamed-row problem the rest of this record is about.

### It is crosstalk, and it is not an attribution error

Splitting these rows at a speaker boundary was the obvious repair. It does not
apply. Classifying every multi-speaker row by whether its speakers are
sequential or simultaneous:

| vendor | sequential (a boundary exists to split at) | simultaneous (people talking over each other) |
| --- | ---: | ---: |
| ElevenLabs | **0** | 27 |
| Soniox | **0** | 34 |
| Speechmatics | **1** | 63 |

Essentially every one is simultaneous. There is no boundary inside the row to
split at, because the speakers are not taking turns — they are talking at the
same time.

The window itself confirms it: **17.8% of the speech in the scored 120 s has two
or more speakers active at once**, against the 13.7-16.4% measured as misfiled.
Same quantity, arriving from two directions.

So the engine is not picking the wrong speaker. It is picking the dominant one,
which is the only thing a row carrying exactly one owner can do when two people
speak simultaneously. The error is in the shape of the record, not the decision.

### What this means for the number the owner asked about

AMI ES2004a is a natural meeting chosen because it has heavy crosstalk. On the
committed four-reader meeting fixture, where nobody talks over anybody, the same
engine scores **B3-F1 1.000, purity 1.000, four clusters for four truth
speakers**. The defect scales with overlap; it is not a constant tax.

The remaining lever is therefore neither a threshold nor a split: it is
**overlap-aware output** — letting a region of audio carry more than one
speaker, so simultaneous speech is not forced into a single owner. That is a
transcript data-model change, and it is the third and last thing on the list of
what would actually move this number.

### Every unnamed row, individually accounted for

The classification above says which evidence was missing. This says whether the
system was *wrong* to refuse. All 21 unowned rows across the three vendors, by
duration — the quantity that decides whether an embedding can be taken at all,
since below the 1 200 ms floor a window must be padded from a neighbour:

| duration | rows | what the measured guards say |
| --- | ---: | --- |
| < 600 ms | **12** | padding is ≥ 50% borrowed — `no_score_threshold_can_separate_a_half_borrowed_window` proves the true and wrong distributions overlap almost completely here |
| 600 - 900 ms | 6 | 33 - 50% borrowed, past the `MAX_BORROWED_FRACTION_FOR_IDENTITY` refusal threshold |
| 900 - 1 200 ms | 1 | 8 - 25% borrowed, the band the identification leg measured at **0 wrong** |
| ≥ 1 200 ms | 2 | above the floor; no padding needed |

Median unnamed duration: **520 ms**.

The last three rows are the only ones the engine could in principle have
decided, so each was checked against the AMI truth individually. **All three
contain two speakers:**

| row | truth overlap |
| --- | --- |
| 1 500 ms | D 69% / B 31% |
| 1 240 ms | B 66% / A 34% |
| 1 120 ms | D 96% / B 4% |

They are not one person's rows. Naming the first two would file roughly a third
of somebody else's words under the majority speaker's name — the reported defect,
produced deliberately. The third is 96% dominated and is the single arguable
case in the set.

**So no unnamed row is one the system should have named and did not.** Eighteen
are too short to embed cleanly; three are not single-speaker rows at all. The
refusals are correct, individually, on the evidence.

### What those three do point at

A row spanning two speakers is a *segmentation* problem, not an attribution one.
The vendor emitted one row across a speaker boundary and no attribution decision
can be right for it — the honest repair is to split the row at the boundary the
diarizer already found, which needs word-level timings the current row shape
does not carry. That is a different piece of work from anything in LUM-0279, and
it is the second thing after a short-turn embedder that would move this number.

### The vendor-prior lever, measured and closed

Two levers were named. The second — vendor diarization used as a prior where the
local engine abstains — is now measured, and it is dead for these rows.

The pipeline already has that path, and the vendors differ sharply in how much
it fires: over the same meeting Soniox resolves 440 owners from provider labels
against Speechmatics' 20, and Soniox leaves 1 row unnamed against Speechmatics'
15. That asymmetry looked like an underused path.

It is not. Scored on terminal rows, mapping each provider turn token to a truth
speaker learned only from the rows the engine had already named:

| vendor | terminal rows | turn keys carrying a provider token | unnamed rows | unnamed rows a vendor label could name |
| --- | ---: | ---: | ---: | ---: |
| Soniox | 68 | 50 | 1 | **0** |
| Speechmatics | 266 | 47 | 15 | **0** |

**Not one unnamed row has a vendor label available.** The vendor abstained on
exactly the rows the local engine abstained on — which is unsurprising once
stated, because both are looking at the same short, boundary-straddling audio.

So the honest position is stronger than before, and narrower. A row that ends
unnamed is a row where the acoustic engine has no opinion, adjacency has no
opinion, **and the vendor has no opinion**. There is no further evidence source
to consult in the current pipeline.

The one remaining lever is new evidence: a short-turn embedder trustworthy below
1 200 ms. Everything else on the list has now been measured and ruled out.

### A gate that cannot fail on the reported symptom

Every gate in these legs is deliberately one-sided in the direction where
undercounting helps — `durable_speakers <= truth` among them. A run that loses
a participant therefore passes. "Cannot assign a name to a speaker" and "two
people merged into one" are exactly undercounts, so the vendor legs cannot fail
on the symptom that prompted this work. Worth a gate that is two-sided on a
fixture whose truth count is known.

---

## Not exercised

Stated plainly, because a release claim needs the lanes its ticket requires and
none of these ran:

- **Native interactive**, including the background replay variant
  (`LUMEN_TEST_BACKGROUND=1`). Brought up, then blocked before Record.

  What was established: the replay bearer was rejected 401 by the running API,
  whose replay mapping is built at start, so a dedicated second instance was
  started on its own port per the runbook — never through `dev-cloud.sh`, which
  would have rewritten the owner's env files. That instance returns 200 with an
  active plan and quota, which is the runbook's acceptance bar. The desktop then
  launched with the guard line `background replay: activation policy Accessory,
  main window parked without focus`, on a fresh disposable root. Preflight was
  clean: a single-instance proof showed only the debug build running, `lsof`
  showed the process holding only the disposable root's `lumen.db` and never the
  normal one, and that database held zero meetings and zero segments.

  Blocked at input. This lane drives Start/Stop by pid-scoped `AXPress`, which
  needs Accessibility for the automation host, and the host is not AX-trusted.
  The runbook requires that permission be granted beforehand through System
  Settings and never prompted mid-run, and the safety boundary treats an
  unavailable permission as a result rather than something to evade. So the
  fixture was never recorded and nothing is claimed from this lane.
- **Direct protocol probe.** Not run, so nothing here speaks to vendor
  partial/final timing or normalized WER/CER.
- **Browser design QA.**

Consequently nothing here speaks to first-row latency, macOS capture, vendor
transcription quality, recording UI, or persistence.

## Flake

`speaker_engine::embedding_worker::worker_tests::paused_boundary_planner_releases_session_and_exits_after_teardown`
alternates pass and fail across full-suite runs on an unchanged tree, and passes
every time in isolation — a timing dependency under parallel load. It will
redden CI at random. Filed separately; untouched here.
