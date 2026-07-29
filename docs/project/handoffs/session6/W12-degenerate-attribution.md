
---

# W12 — degenerate-row attribution path + the audible-NULL partition (session 6)

Agent: `speaker-identity-engineer`. **COMPLETE.**
Owner DB never opened (not even read-only). Owner audio read from the session
scratchpad only, never copied into the repo. No git state-changing command run.

## Assignment

1. Refute or confirm the orchestrator's W10-CORRECTION: 83/144 (58%) of the
   degenerate ≤250 ms NULL rows sit over **audible** audio at their own
   timestamp, not silence.
2. Answer the question the session-5 W10 agent died asking: **the attribution
   path for degenerate rows** — how does a ≤250 ms row (always below
   `MIN_TURN_SAMPLES`) ever get a `speaker_id`?
3. Partition the audible-NULL rows by cause; score any candidate against AMI
   word-level truth (rows repaired / rows attributed / **fraction CORRECT**).

## HEADLINE

1. The correction is **CONFIRMED** — but it needs a chance baseline it did not
   carry, and the two meetings must never be averaged (§1d).
2. A degenerate row gets its speaker by **interval lookup against a kept
   acoustic run (`overlap > 0`)** — never by embedding. Proved in the code and
   in the owner's persisted `speaker_update_reason` (§2a/§2b).
3. Of 73 audible degenerate NULL rows: **19 are LUM-0146 write-loss (already
   fixed in tree)**, 5 are replay noise, **49 have no acoustic owner at all**
   (§2d/§2g). **No fix is justified.** The permitted "lookup" candidate is
   already shipped.
4. **NEW, AND WORSE THAN THE BRIEF ANTICIPATED: that shipped lookup IS the rule
   W8 §6c categorically rejected.** It attributes 234 degenerate rows — 69–78%
   canonical backchannels, **161 of them to a NAMED identity** — by a rule AMI
   word truth scores at **0% (≤250 ms) / 18.6% (≤600 ms) / 20.7% (≤1200 ms)**
   against a **91.1% control** (§3b/§3c). This needs a ticket.

## 1. STEP 1 — the correction is **CONFIRMED IN DIRECTION, OVERSTATED IN FORCE**

Re-measured independently (own instruments in `<scratch>/w12/`, not a re-run of
`rms2.mjs`), from the owner's decrypted audio + his persisted rows. Tier 1.

### 1a. Clock alignment — confirmed by a different criterion

W8 established best offset 0 ms by maximising *kept-run coverage of attributed
rows*. I re-derived it from **acoustic energy alone**: build a 10 ms frame
log-energy track, build an occupancy mask from the >1000 ms rows only
(degenerate rows excluded so they cannot bias it), and maximise the
inside-vs-outside energy separation in sd units over −3000…+3000 ms.

| meeting | best offset | separation at peak | within 2% of peak | separation at ±500 ms |
|---|---:|---:|---|---:|
| `a6ee2513` | **+20 ms** | 0.590 sd | −40 … +80 ms | 0.378 / 0.405 |
| `0e2e0bee` | **−40 ms** | 1.081 sd | −120 … +160 ms | 0.900 / 0.888 |

Sharply peaked, and the peak is at 0 ms within one 60 ms decoder frame. **The
clock is aligned; W8 §2a stands.** Independent corroboration: metadata
`sent_audio_ms` = 2 215 220 / 1 189 920 vs WAV 2 215 240 / 1 189 960 ms — 20 and
40 ms.

### 1b. The 16 kHz conversion introduces **no** bias

Every statistic below was computed twice, once on `w8/*-16k.wav` and once on the
**48 kHz source**. Identical to 4 decimal places on every convention. The
conversion is not a confound.

### 1c. RMS by convention — the number moves, the direction does not

Degenerate = row span ≤250 ms. Gate = the embedder's own `rms < 0.0018`
(`speaker_engine/embedder.rs:167-170`). **Audible = at or above the gate.**

| convention | `a6ee2513` silent/70 | `0e2e0bee` silent/74 | **both audible /144** |
|---|---:|---:|---:|
| own span exactly `[s,e]` (strictest) | 26 (37%) | 45 (61%) | **73 (51%)** |
| `[s, e+60]` — the orchestrator's / `rms2.mjs` | 21 (30%) | 40 (54%) | **83 (58%)** |
| `[s−60, e+60]` | 19 (27%) | 38 (51%) | 87 (60%) |
| centred 200 ms | 18 (26%) | 39 (53%) | 87 (60%) |
| centred 1200 ms (= the embed floor) | 2 (3%) | 2 (3%) | 140 (97%) |

Threshold sweep, own-span convention: silent count is **flat**, 23–37 / 70 and
43–53 / 74 from −60 dBFS to −30 dBFS. Peak-amplitude instead of RMS: 22–31 / 70
and 41–48 / 74. Clock-offset robustness ±120 ms: 23–26 / 70 and 37–46 / 74.
**No convention, threshold, window or offset makes the population majority-silent
on `a6ee2513`, and none makes it majority-audible on `0e2e0bee`.**

### 1d. THE CAVEAT THE CORRECTION DOES NOT CARRY — a null model

"58% are over audible audio" is true and also **less impressive than it sounds**,
because most of a meeting is audible. Sampling 20 000 windows of the same
duration mix uniformly at random from the same recording:

| meeting | random window audible | random window **inside a normal attributed row** | **degenerate NULL rows** | degenerate HAS-speaker rows |
|---|---:|---:|---:|---:|
| `a6ee2513` | 86.6% (p50 RMS 0.0589) | 90.9% (0.0673) | **62.9% (0.0218)** | 82.5% (0.0382) |
| `0e2e0bee` | 74.3% (p50 RMS 0.0470) | 94.8% (0.0794) | **39.2% (0.0007)** | 65.8% (0.0098) |

So relative to chance the degenerate NULL rows are **23 and 35 points enriched
for silence**, and their median energy is 3× and 70× below a random window.
Both statements must be quoted together:

- **"The largest bucket is over silence" is FALSE as stated** — 51–58% of it is
  audible at the embedder's own gate. W8's summary generalised a 15/27-line
  pyannote-silence bucket to a 70/74-row population; that generalisation does
  not hold. **The correction is confirmed.**
- **"These rows sit over ordinary speech" would be equally false.** They are
  strongly enriched for silence and far quieter than both random windows and
  attributed rows. Any product copy or fix premised on "the audio is simply
  there" is premised on about half the population, and on a half whose median
  energy is well below normal speech.
- The two meetings disagree and should never be averaged silently:
  `a6ee2513` **63% audible**, `0e2e0bee` **39% audible**.

Instruments: `<scratch>/w12/{lib.py,s1a_align.py,s1b_rms.py,s1c_null.py}`.

## 2. STEP 2 — THE ATTRIBUTION PATH FOR A DEGENERATE ROW (the question W10 died asking)

### 2a. The path, from the code

A ≤250 ms row is always below `MIN_EMBED_SAMPLES`/`MIN_TURN_SAMPLES` (19 200 =
1.2 s), so **its own span is never embedded**. Everything that can put a speaker
on it is in `live_transcript_buffer.rs`:

1. `push_final_segment_with_lexical_evidence:1020-1036` creates the row with
   `speaker_id: None`.
2. Local-first (`:1052`) calls `local_speaker_at(start_ms, end_ms)` — a **pure
   interval lookup** over `local_timeline`, a `VecDeque<LocalSpeakerSegment>`
   (cap `LOCAL_TIMELINE_CAP = 8_192`, never reached here: 817/496 runs) that the
   embedding worker fills via `record_local_speaker_segment:739` **once per
   embedded — i.e. kept, ≥1.2 s — sub-turn**.
3. `local_speaker_evidence:797-814` takes the overlapping timeline entry with
   the greatest overlap, ties to the newest, and the predicate is only
   **`overlap > 0`**. A 60 ms row needs 1 ms of intersection with a kept run.
   → `speaker_update_reason = "local_first_window"`.
4. `attribute_segments_to_local_speakers_in_range:1198` re-runs the same lookup
   over a completed context window. A NULL row is assigned unconditionally; the
   two-observation hysteresis at `:1266` only guards *re*-assignment.
5. At stop, `finalize_adjacent_unattributed_fragments:1440` retries with the
   **stricter** `unambiguous_local_speaker_at:820` (all overlapping observations
   must agree **and** cover ≥50% of the row) → `"finalize_local_timeline"`, then
   a textual two-sided adjacency inheritance for runs ≤1 200 ms whose both
   neighbours agree → `"finalize_adjacent"`.

### 2b. …and confirmed from the owner's own persisted rows

`speaker_update_reason` is persisted (`db/transcript_document.rs:230`), so the
mechanism that attributed each row is directly observable. Degenerate rows that
DO carry a speaker:

| meeting | `local_first_window` | `finalize_adjacent` | `acoustic_relabel_heal` | from embedding the row itself |
|---|---:|---:|---:|---:|
| `a6ee2513` | 129 | 11 | 3 | **0 — impossible** |
| `0e2e0bee` | 105 | 9 | 0 | **0 — impossible** |

**Answer: a degenerate row gets its speaker exclusively by interval lookup
against a kept acoustic run (`overlap > 0`), or by two-sided textual adjacency
at stop.** Never by embedding. Confirmed in code and in the owner's data.

### 2c. THE SMOKING GUN — rows the engine attributed and the write dropped

| meeting | rows with `speaker_update_reason` set but `speaker_id` **NULL** | of which degenerate | speech lost |
|---|---:|---:|---:|
| `a6ee2513` | **33 / 1002** | 14 | 32.0 s |
| `0e2e0bee` | **36 / 459** | 19 | 24.9 s |

All 69 carry `local_first_window`. The engine had an owner; the persistence
layer wrote NULL. This is **LUM-0146**, and the fix is already in the working
tree — `db/transcript_document.rs:464-484` documents the same 33/1002 and 36/459
numbers and stops the speaker *display budget* from nulling `speaker_id`. **These
meetings were captured by the pre-fix code, so they still show the defect.**

### 2d. THE PARTITION of the degenerate ≤250 ms NULL rows

Cause = what the native replay (`subfloor_probe`, W8's `*-dump2.json`) shows at
the row's own instant, crossed with the persisted `speaker_update_reason`.
Audible = own-span RMS ≥ 0.0018 (the strictest of §1c's conventions).

| cause | `a6ee2513` aud / sil / n | `0e2e0bee` aud / sil / n | audible, both |
|---|---|---|---:|
| **A1** kept run covered **and** engine attributed, id lost at write — **LUM-0146** | 7 / 0 / 7 | 4 / 4 / 8 | **11** |
| **A2** kept run covered, engine never attributed | 4 / 0 / 4 | 1 / 0 / 1 | **5** |
| **A3** engine attributed, but replay shows no kept run (see §2e) | 1 / 6 / 7 | 7 / 4 / 11 | **8** |
| **B1** sub-floor run only (<1.2 s, discarded by `push_turn`) | 14 / 2 / 16 | 12 / 5 / 17 | 26 |
| **B2** overlap run (pyannote popcount ≥ 2) | 16 / 0 / 16 | 4 / 0 / 4 | 20 |
| **B3** pyannote silence | 2 / 17 / 19 | 1 / 32 / 33 | 3 |
| **B4** outside every replay run | 0 / 1 / 1 | — | 0 |
| **total** | **44 / 26 / 70** | **29 / 45 / 74** | **73** |

**Of the audible degenerate NULL rows (73 by the strict convention, 83 by the
orchestrator's `[s,e+60]`):**

- **24 / 73 (33%)** — the engine **already had** an acoustic owner at that
  instant (A1+A2+A3). Of these, **19 are provably a write-loss** (they carry the
  reason), i.e. LUM-0146, *not* an inference problem and *not* a lookup problem.
  Only **5 (A2)** are a genuine lookup/ordering miss.
- **49 / 73 (67%)** — engine-side, no kept run existed: **26 sub-floor**,
  **20 overlap**, 3 silence/none.

The single largest audible cause on `a6ee2513` is **overlap** (16 of 44), which
no lookup can fix; on `0e2e0bee` it is **sub-floor** (12 of 29).

### 2e. What "A3" is, and why it is not a contradiction

18 rows (7 + 11) carry `local_first_window` yet the replay shows no **kept** run
touching them. The production timeline is not the pyannote run list: the
embedding worker records the span it actually embedded, and the shipping
schedule embeds a contiguous local **context** (`end − cadence`, 4 000 ms), so a
recorded timeline entry can be wider than the single-speaker run inside it. 13
of the 18 are in a `B3`-style silence or an overlap pocket **inside** such a
context. So A3 = "production timeline entry wider than the replay's run", not a
replay failure. It matters for one thing only: **A3 rows are also LUM-0146
write-losses** (they carry the reason), so they belong with A1 in the repair
column and are counted there.

### 2f. Share of the on-screen "Unknown speaker" lines

Rendered through the production grouping (`transcript.ts` rules, reproduced
exactly): **73/190 (38.4%)** and **88/191 (46.1%)** — both denominators match the
brief, so the instrument is validated.

| bucket | `a6ee2513` lines touched | `0e2e0bee` lines touched |
|---|---:|---:|
| line contains **no** degenerate NULL row at all | 32 (43.8%) | 35 (39.8%) |
| B3 pyannote silence | 17 (23.3%) | 31 (35.2%) |
| B1 sub-floor | 11 (15.1%) | 14 (15.9%) |
| B2 overlap | 11 (15.1%) | 3 (3.4%) |
| **A1 + A3 (LUM-0146 write-loss)** | **11 (15.1%)** | **16 (18.2%)** |
| A2 (lookup miss) | 3 (4.1%) | 1 (1.1%) |

(Buckets overlap — one line can contain rows of several causes.) Lines made
**entirely** of degenerate NULL rows: 30/73 and 46/88.

**So the whole "engine already had an owner" family can touch at most ~19% of
the Unknown lines in either meeting, and 3/4 of that is a persistence bug
already fixed in tree.**

Instruments: `<scratch>/w12/{s2a_reason.py,s2b_partition.py,s2e_a3.py,s2f_a2.py}`,
`<scratch>/w12/*-partition.json`.

### 2g. Correction to my own §2e (measured, replacing an earlier guess)

I first wrote that A3 was "a wider recorded context". **Wrong** —
`embedding_worker.rs:687-691` records `acoustic_start_ms + a/16 .. + b/16`, i.e.
exactly the pyannote sub-turn, so a timeline entry equals a kept run. Measured
instead:

- **A3** rows sit a median **1 160 ms / 1 890 ms** from the nearest replay kept
  run (max 2.9 s / 3.3 s) and land in replay silence (6+5), sub-floor (0+6) or
  overlap (1+0). So production had a run the replay does not reproduce.
  **Cause, from the code:** the replay assumes the contiguous 4 s audio-clock
  grid, but `live_transcript_buffer.rs:1086` *also* enqueues a job for every
  vendor final ≥1.2 s, and `embedding_worker.rs:585-586` turns that into the
  window `[final.end − 4000, final.end]` — **off-grid and overlapping**.
  Production's segmentation windows are a **superset** of the replay's.
- **A2** (5 rows) is the mirror image: the replay's kept run overlaps the row by
  only **16 / 16 / 19 / 60 / 60 ms**, always at a run boundary. Knife-edge
  window noise, **not** a lookup bug.

**Consequence — this is the important one:** `speaker_update_reason` is a
*direct read-out of the production timeline* and is strictly better evidence
than the replay. Re-stating the partition on that basis:

| | `a6ee2513` | `0e2e0bee` | both | audible |
|---|---:|---:|---:|---:|
| **P1** production HAD an owner, `speaker_id` lost at write (**LUM-0146**, fixed in tree) | 14 | 19 | **33** | **19** |
| **P2** production had **no** owner at any repair opportunity | 56 | 55 | **111** | **54** |

**There is no third bucket. There is no "the engine had a kept run and failed to
look it up" defect** — the shipped lookup is already maximally permissive
(`overlap > 0`). The replay's sub-floor / overlap / silence split of P2 stands as
the *approximate* reason production found nothing, with the caveat that
production's windows are a superset of the replay's, so B1/B2/B3 are upper
bounds.

## 3. STEP 3 — I FOUND NO FIX WORTH SHIPPING. I FOUND SOMETHING WORSE.

### 3a. The allowed candidate ("lookup, not inference") is **already shipped**

The brief's permitted candidate was: *ask whether the engine already had a kept
acoustic owner at that instant.* §2b shows the product **already does exactly
that**, with the loosest possible predicate — `overlap > 0`,
`local_speaker_evidence:797-814`. Every one of the 234 attributed degenerate
rows in the owner's two meetings came through it. **There is no lookup left to
add.** After LUM-0146 the residual is 5 rows of knife-edge replay noise.

### 3b. So I scored the rule that is already there. **0% correct.**

Nobody had ever measured the shipped rule on this class. Exact port of
`local_speaker_evidence` (max overlap, `overlap > 0`, ties→newest) applied to the
production local timeline (= kept runs, clustered at 0.45, mapped to truth by max
shared time — W8's method), queried at **`[onset, onset+60]`**, the faithful
degenerate stamp (W10: the first token gets a real 60 ms frame at the utterance
onset). Truth = **AMI word-level** truth, regenerated from
`scripts/transcription-qa/build-ami-speaker-truth.mjs`. Pooled over ES2002a +
ES2004a + TS3004a:

| population | n | attributed | abstained | **CORRECT** |
|---|---:|---:|---:|---:|
| short turns **≤250 ms** (the degenerate class) | 50 | 9 | 41 | **0.0% (0/9)** |
| short turns ≤600 ms | 277 | 59 | 218 | **18.6% (11/48)** |
| short turns ≤1200 ms | 426 | 82 | 344 | **20.7% (17/65)** |
| — of ≤1200 ms, **interjections** (preceded within 1.5 s by a *different* speaker) | 272 | 56 | 216 | **10.7% (6/50)** |
| — of ≤1200 ms, **isolated** (no neighbour within 1.5 s) | 148 | 25 | 123 | 44.0% (11/14) |
| **CONTROL** turns ≥2000 ms, own span | 324 | 258 | 66 | **91.1% (235/23)** |

Stable across all three word-truth turn-gap conventions (250 / 500 / 1000 ms) —
the numbers above move by ≤0.4 points. Per-fixture at ≤250 ms: 0/5, 0/3, 0/1.

**This is the same 0–16% signature W8 §6c used to categorically reject the
"widen the acoustic query" fix — and it is the live attribution path.** The
mechanism is identical and is confirmed by the interjection/isolated split: a
kept pyannote run is single-speaker by construction, so if a listener
backchannels inside it, pyannote did not separate them and the run's owner is
**the floor holder — the one person who did not say it.**

### 3c. Tier-1 exposure on the owner's meetings

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| degenerate rows attributed by this lookup | **129** | **105** |
| …whose text is a canonical backchannel (`yeah`/`mm-hmm`/`okay`/`yep`/…) | **101 (78%)** | **72 (69%)** |
| …that are complete short utterances (sentence-final punctuation) | 128/129 | 105/105 |
| …assigned the **same** speaker as the preceding ≥1.2 s row (floor-holder copy) | 69 (53.5%) | 36 (34.3%) |
| …with no ≥1.2 s row within 1.5 s | 38 (29.5%) | 58 (55.2%) |
| **…pointing at a NAMED `voice_library` identity** | **95** | **66** |

Top texts: `yeah`×45, `mm-hmm`×20, `okay`×19 / `yep`×26, `okay`×22, `yeah`×11.
**161 rows across two meetings put a real, named person on a backchannel via a
rule AMI word truth scores at 0–19%.** This is tier-1 composition compounded
with tier-2 correctness — stated as compounded, never as a measured owner-side
error rate (his meetings have no speaker truth).

### 3d. The only honest candidate is to attribute LESS — and I am NOT recommending it

Reported in the mandatory order:

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| **(a) rows repaired** | **0** | **0** |
| **(b) rows attributed** | **−129** (attributions withdrawn; 95 named) | **−105** (66 named) |
| **(c) fraction CORRECT of what is withdrawn** | **0% at ≤250 ms (0/9 AMI), 7.5–18.6% at wider cut-offs** | same |
| on-screen "Unknown speaker" lines | 73 → **140 (+67)**, 38.4% → 49.6% | 88 → **144 (+56)**, 46.1% → 52.9% |
| grouped lines | 190 → 282 | 191 → 272 |

Abstaining on degenerate rows removes ~90% wrong names and costs **+67 / +56**
Unknown lines — it makes the owner's original complaint visibly worse while
making the transcript more truthful. That is a **product decision on the
"is a wrong name worse than Unknown" axis**, not an engineering call, and it
touches a shipped path adjacent to the one that regressed WER 0.0253 → 0.0823.
**I am not recommending it be shipped on this evidence.** What I am
recommending is that it be *decided*, with these numbers, and that any decision
be validated by a native replay rather than by this static simulation.

Instruments: `<scratch>/w12/{s3_score_lookup.mjs,s3b_score2.mjs,s3c_owner_exposure.py,s3d_text.py,s3e_abstain_sim.py}`,
`<scratch>/w12/lookup-score.json`, AMI word truth regenerated to
`<scratch>/w12/ami/` (repo fixtures untouched).

## 4. VERDICT

1. **The W10-CORRECTION is CONFIRMED**, with a caveat it did not carry: 51–58%
   of the degenerate NULL rows are audible at the embedder's own gate (so
   "the largest bucket is over silence" is false), **but** they are 23 and 35
   points *enriched for silence* against a random-window baseline and the two
   meetings disagree sharply (63% vs 39% audible). §1.
2. **The attribution path is settled** (§2): interval lookup against a kept
   acoustic run, `overlap > 0`; never embedding the row.
3. **The audible-NULL partition** (§2d/§2g): of 73 audible degenerate NULL rows,
   **19 are LUM-0146 write-loss (already fixed in tree)**, **5 are replay noise,
   not a real lookup miss**, and **49 are engine-side with no acoustic owner at
   all** (26 sub-floor, 20 overlap, 3 silence). The whole "engine already had an
   owner" family touches ≤19% of the on-screen Unknown lines.
4. **No fix is justified by the evidence.** The permitted candidate is already
   shipped; the remaining 49 rows need capabilities already measured and
   rejected (sub-floor padding: 1–2 lines, W8 §6a; overlap separation: LUM-0068,
   too slow); and neighbour inference is refuted.
5. **New, and more serious than anything in the brief: the shipped lookup is
   the refuted rule.** It attributes 234 degenerate rows (69–78% canonical
   backchannels, 161 to *named* identities) by a rule AMI word truth scores at
   **0% (≤250 ms) / 18.6% (≤600 ms) / 20.7% (≤1200 ms)** against a **91.1%**
   control. This should become a ticket.

## 5. WHAT I COULD **NOT** MEASURE — stated plainly

- **Correctness on the owner's own audio.** No speaker truth exists for his
  meetings. Every correctness figure here is AMI; every owner figure is a count
  or a composition. §3c is explicitly a compound of the two.
- **Whether each individual degenerate row is a listener's backchannel or the
  floor holder's own decoder burst.** 69–78% match a backchannel lexicon and
  128/129 + 105/105 are complete short utterances, which is strong but not
  per-row proof. Settling it needs word-level forced alignment of the owner's
  audio, which I did not do.
- **The true sub-cause split of P2.** Production's segmentation windows are a
  superset of the replay's (§2g), so the sub-floor / overlap / silence counts are
  upper bounds on "the engine had nothing".
- **AMI sample size at ≤250 ms is small**: 9 attributed of 50. The ≤600 ms
  (59 attributed) and ≤1200 ms (82) buckets carry the statistical weight; they
  agree, and the ≥2000 ms control (258 attributed, 91.1%) proves the scorer.
- **AMI abstains 82–89% where the owner's engine attributes 58% of degenerate
  rows.** The AMI attributed sample is the "covered by a kept run" case, which is
  the right one, but its base rate is not the owner's.
- **The managed 0.55 vs compiled 0.45 A/B** (W8 §5's lead). Not attempted:
  settling it requires the production consolidation/heal gates in the loop, which
  is a native-replay build, not a script. Approximating them is exactly what made
  it a lead rather than a finding. Left open.
- **Whether abstention (§3d) behaves as simulated in a live run.** §3d is a
  static re-grouping of persisted rows; it cannot model cascade effects on
  cluster promotion or enrolled-voice recognition.

## 6. GATES

No product code path was modified. No file in `apps/` was written. No git
state-changing command was run. The owner's `~/.lumen/lumen.db` was never
opened; all row data came from the pre-existing scratchpad dumps. Owner audio
was read read-only from the scratchpad and never copied into the repo. AMI word
truth was regenerated into the scratchpad; `.qa-fixtures/generated/` was not
touched.

