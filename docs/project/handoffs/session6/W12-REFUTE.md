---

# W12-REFUTE — adversarial verification of `W12-degenerate-attribution.md`

Agent: adversarial verifier. Role: **break the finding**, not help it.
Status: **IN PROGRESS** (append-only log; every attempt recorded, including failures).

Gates honoured: no git state-changing command; owner `~/.lumen/lumen.db` never
opened; no file under `apps/` modified; owner audio read read-only from the
scratchpad, never copied into the repo.

## Attack targets

1. T1 — the 0% figure is n=9. Noise? And is the AMI ≤250 ms population the same
   *kind of object* as a Soniox degenerate row?
2. T2 — the query window `[onset, onset+60]`. Does the degenerate stamp trail
   the audio?
3. T3 — is the ≥2000 ms / own-span control a fair comparator?
4. T4 — owner-side exposure counts (161 named, 69–78% backchannel, 53.5/34.3%
   floor-holder copy) and the "backchannel ⇒ listener" inferential leap.
5. T5 — §2g's self-correction (production windows a superset of the replay's).
6. T6 — §3d abstention simulation arithmetic (+67 / +56 Unknown lines).

## LOG

### 00:00 — setup
Read the target doc in full. Inventoried instruments:
`<scratch>/w12/` (s1a…s3e, `lookup-score.json`, `ami/` regenerated word truth),
`<scratch>/w8/` (`*-rows.json`, `*-dump2.json`, `score-ami.mjs`, `score-widen.mjs`),
`<scratch>/w10/` (`rms2.mjs`, `*-degen.json`).
No verdicts yet.

### Attempt 1 — TARGET 3 (control fairness). Answered by W12's OWN instrument, which it did not report.

`<scratch>/w12/s3_score_lookup.mjs` already scores
`CONTROL turns >=2000ms query=[onset,onset+60]`. W12 printed only the own-span
control (91.1%) in the doc. The 60 ms control, from `<scratch>/w12/lookup-score.json`:

| fixture | ctrl ≥2000 ms, own span | ctrl ≥2000 ms, **[onset,onset+60]** |
|---|---:|---:|
| ES2002a | 93.8% (76/5) | **93.6% (44/3)** |
| ES2004a | 92.0% (80/7) | **70.6% (36/15)** |
| TS3004a | 87.5% (77/11) | **95.1% (39/2)** |
| **pooled** | 91.0% (233/256) | **85.6% (119/139)** |

**The gap is NOT window width.** A ≥2000 ms turn queried at only its first 60 ms
still scores 85.6%. So the 0–20% on short turns is not an artefact of querying a
60 ms window. **TARGET 3 attack FAILS — the control survives**, but the doc
understates its own case by quoting the weaker (own-span) control; the
*correct* control to quote is the 60 ms one at **85.6%**.

Note a minor arithmetic discrepancy: `lookup-score.json` gives the own-span
control as n=322, attributed 256, 233 correct (91.0%); the doc says
324 / 258 / 235 (91.1%). Off by 2 in each. Cosmetic, not load-bearing.

### Attempt 2 — TARGET 2 (does the degenerate stamp trail the audio?). Measured.

Instrument `<scratch>/w12r/t2_lag.py`: 10 ms frame RMS on the owner's 16 kHz
audio; median RMS profile across rows at lag −2000…+2000 ms from `start_ms`.

`a6ee2513` median RMS at lag −300 / 0 / +60 / +200:
- NORMAL rows ≥1200 ms (real span): 0.0440 / **0.0781** / 0.0803 / 0.0693 — clean
  onset at lag 0, peak +120 ms.
- MID rows 400–1200 ms: 0.0150 / **0.0841** / 0.0910 / 0.0732 — same.
- DEGENERATE attributed: 0.0352 / 0.0357 / 0.0286 / 0.0305 — **flat, no onset at all.**

`0e2e0bee` same lags:
- NORMAL ≥1200 ms: 0.0204 / **0.0881** / 0.0962 / 0.0882 — clean onset at 0.
- DEGENERATE attributed: 0.0059 / 0.0053 / 0.0103 / 0.0355 (+400 → 0.0521) —
  **the energy arrives ~200–400 ms AFTER the stamp.**
- DEGENERATE null: 0.0007 flat from −500 to +100, then 0.0172 at +200 and
  **0.1018 at +300** — a sharp onset ~250 ms *after* the stamp.

**The "stamp trails the audio" hypothesis is REFUTED in sign.** For normal rows
the Soniox stamp is onset-anchored (verified). For degenerate rows the stamp
does not trail; on `0e2e0bee` it *leads* the audio. A leading stamp makes
`[onset, onset+60]` land *before* the utterance — which is worse for the product,
not better, and is consistent with W12's mechanism rather than against it.
Per-row (not median) onset-distance test still to run.

Structural corroboration for W10's "first token gets a real 60 ms frame":
row `8f6472ff` `lexical_evidence` = `" U"[28860,28920]`, then `"h,"`, `" let"`,
`" me"`, `"—"` **all collapsed to [28920,28920]**. The first token carries real
timing; the remainder lose it. So `start_ms` IS a genuine Soniox first-token
stamp, not a synthesised one.

### Attempt 3 — TARGET 1 + TARGET 3, banded AMI score (duration vs window width separated)

Instrument `<scratch>/w12r/t1_band.mjs` — same exact port of
`local_speaker_evidence`, same clustering (T=0.45), same truth build, but
**duration BANDS** (not cumulative cut-offs) × **query width** ∈ {60, 150, 300, own}.
Pooled ES2002a+ES2004a+TS3004a, gap 500 ms. Wilson 95% CIs.

| band (ms) | att @60 | %CORRECT @60 | 95% CI | %@150 | %@300 | %@own |
|---|---:|---:|---|---:|---:|---:|
| 0–250 | 9 | **0.0%** | **[0.0, 29.9]** | 0.0 | 0.0 | 0.0 |
| 250–400 | 26 | 11.5% | [4.0, 29.0] | 11.5 | 9.4 | 7.9 |
| 400–600 | 24 | 33.3% | [18.0, 53.3] | 34.6 | 29.0 | 20.5 |
| 600–900 | 12 | 25.0% | [8.9, 53.2] | 28.6 | 26.7 | 13.3 |
| 900–1200 | 11 | 27.3% | [9.7, 56.6] | 25.0 | 23.1 | 15.8 |
| 1200–2000 | 31 | **74.2%** | [56.8, 86.3] | 75.0 | 72.7 | 59.5 |
| 2000–4000 | 46 | 78.3% | [64.4, 87.7] | 78.7 | 79.6 | 78.7 |
| ≥4000 | 93 | **89.2%** | [81.3, 94.1] | 90.4 | 91.1 | 96.1 |

Findings:
1. **Window width is nearly irrelevant** (60 / 150 / 300 columns are within noise
   of each other in every band). TARGET 3's "it's about window width" attack is
   dead. The driver is **turn duration**, with a step at ~1200 ms — exactly
   `MIN_EMBED_SAMPLES` (1.2 s), the threshold above which a turn earns its own
   kept run. Mechanism confirmed.
2. **The 0/9 headline is not defensible as "0%".** Wilson 95% CI **[0.0, 29.9]**.
   The neighbouring bands are 11.5% and 33.3%. 0/9 is *consistent with* the trend,
   it does not establish a distinct 0%.
3. The sub-1200 region is **not monotone**: 0 → 11.5 → 33.3 → 25.0 → 27.3.
   The 400–600 band beats 600–900 and 900–1200. All CIs overlap; the
   non-monotonicity is noise, but so is any claim that ≤250 ms is *worse* than
   250–1200 ms. Pooled <1200 ms @60 ms = **17/82 = 20.7%**, Wilson [13.3, 30.8].
   (Reproduces W12's own ≤1200 ms figure exactly — instruments agree.)

### Attempt 4 — TARGET 1's strongest form: **are the owner's degenerate rows the same object as an AMI ≤250 ms turn?** MEASURED. **They are not.**

Instrument `<scratch>/w12r/t1_burst.py`. For each row, require a **silent lead-in**
(≥200 ms below gate immediately before the stamp) so a burst boundary is visible;
then measure (a) the offset from stamp to first supra-gate frame, (b) the burst
duration to the first 150 ms of sub-gate silence. Gate = max(embedder 0.0018,
3× p10 noise floor). **The same filter is applied to NORMAL ≥1200 ms rows as a
control, so the filter cannot itself manufacture the effect.**

| population | n | measurable | onset offset from stamp (median) | **burst duration (median)** | ≤250 ms bursts |
|---|---:|---:|---:|---:|---:|
| `a6ee2513` NORMAL ≥1200 ms (control) | 749 | 45 | **+10 ms** (p25 −20, p75 +70) | 3550 ms | 0 |
| `a6ee2513` DEGENERATE attributed | 129 | 17 | **+80 ms** (p75 +140, p90 +286) | **670 ms** | **2 / 17** |
| `0e2e0bee` NORMAL ≥1200 ms (control) | 230 | 25 | **+0 ms** (p25 −20, p75 +40) | 3160 ms | 0 |
| `0e2e0bee` DEGENERATE attributed | 105 | 30 | **+115 ms** (p75 +278, p90 +311) | **610 ms** | **1 / 30** |

Two consequences, both material:

**(a) THE 0% TRANSFER IS INVALID.** Only **3 of 47** measurable degenerate
attributed rows have a true acoustic extent ≤250 ms. The median true extent is
**610–670 ms**, i.e. ~10× the stamped span. Duration-band composition of the
measurable degenerate rows (both meetings, bursts ≤1200 ms so the burst is
plausibly the utterance itself): ≤250 ms **3**, 250–400 **13**, 400–600 **5**,
600–1200 **14**. The AMI band that matches this population is **250–1200 ms**,
which the shipped rule scores at **17/73 = 23.3%**, not 0%.

**(b) THE STAMP LEADS THE AUDIO** by ~80–115 ms median (p90 ~+300 ms), while the
same instrument puts normal rows at +0/+10 ms. So the production query window
`[stamp, stamp+60]` usually contains **none of the utterance's own audio** — it
samples the acoustic timeline *before* the text it is labelling. This is the
opposite of TARGET 2's hypothesis and makes W12's AMI emulation
(`[true_onset, true_onset+60]`, guaranteed inside the turn) **too generous**.
Testing that next with a δ-sweep.

Caveat, stated: the measurable subset is 17/129 and 30/105 — rows whose stamp
sits next to silence. That is a biased subset (rows in a pause). The control
rows pass the identical filter and land at +0/+10 ms with 3+ s bursts, so the
filter does not create the offset or the duration; but the *magnitude* of the
610–670 ms median is an estimate on 47 rows, not a census.

### Attempt 5 — TARGET 2 completed: δ-sweep with a leading stamp. Instrument `<scratch>/w12r/t2_delta.mjs`

AMI queried at `[onset+d, onset+d+60]`; `d<0` emulates the measured production
stamp (leads the audio by 80–115 ms median).

| band | d=−300 | d=−200 | **d=−115** | **d=−80** | d=0 | d=+150 |
|---|---:|---:|---:|---:|---:|---:|
| 0–250 ms | 0/20 | 0/19 | **0/20** | 0/19 | 0/9 | 0/9 |
| 250–1200 ms | 9.2% | 10.9% | **13.3%** | **15.6%** | 23.3% | 27.1% |
| ≥1200 ms | 44.6% | 46.8% | 60.3% | 70.7% | **83.5%** | 86.2% |
| ≥2000 ms | 48.6% | 50.0% | 62.9% | 72.1% | **85.6%** | 88.1% |

The 0–250 ms band stays at exactly 0 correct for every shift, and at d=−300 the
denominator rises to 20, tightening the CI to **[0.0, 16.1]**. But the owner's
*long* rows are stamped at +0/+10 ms, so the honest comparison is
short-at-d≈−100 vs long-at-d=0: **13.3% vs 85.6%.**

### Attempt 6 — TARGET 4. Owner-side counts: **every one VERIFIED.** Instrument `<scratch>/w12r/t4_owner.py`

| claim | `a6ee2513` | `0e2e0bee` | verdict |
|---|---:|---:|---|
| degenerate rows attributed by the lookup | 129 | 105 | **exact** |
| pointing at a NAMED `voice_library` identity | 95 | 66 (=161) | **exact** |
| backchannel-lexicon match | 101 (78%) | 72 (69%) | **exact** |
| sentence-final punctuation | 128/129 | 105/105 | **exact** |

**Base-rate attack FAILS, decisively.** Whole-row text in the same lexicon:
- rows ≥1200 ms: **0/749** and **0/230**
- all non-degenerate rows (>250 ms): **1/789** and **0/271**
- all rows: 160/1002 (16.0%) and 132/459 (28.8%) — i.e. essentially *all* the
  lexicon hits in the whole transcript are degenerate rows.

The lexicon is doing real work: it is ~100% specific to the degenerate class.
(First-word-in-lexicon among long rows is 6.8% / 4.8%, so "a floor holder also
opens with yeah" is a small effect.)

### Attempt 7 — TARGET 4's key inferential leap ("backchannel ⇒ listener"): **PARTIALLY REFUTED.**

Floor-holder sandwich test: for each attributed degenerate row, find the nearest
≥1200 ms attributed row before and after (within 1.5 s each side).

| pattern | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| **sandwiched between the SAME long speaker on both sides, and that is who was assigned** (floor-holder's own filler → **rule likely RIGHT**) | **37 (28.7%)** | **23 (21.9%)** |
| sandwiched between the same long speaker but a *different* speaker assigned | 0 | 0 |
| between two DIFFERENT long speakers (turn boundary → likely interjection) | 17 (13.2%) | 5 (4.8%) |
| only one long neighbour within 1.5 s | 59 (45.7%) | 49 (46.7%) |
| isolated, no long row within 1.5 s | 16 (12.4%) | 28 (26.7%) |

Median sandwich gaps 300/360 ms and 660/480 ms.

**So 22–29% of the attributed degenerate rows sit inside one speaker's own
continuing turn and are assigned that speaker.** For those the rule is plausibly
*correct* — a floor holder saying "yeah" / "okay" mid-turn. W12 never separated
this population; its §3d wording "removes ~90% wrong names" is **not supported**.
Not decisive (a listener can backchannel into a 300 ms gap), but it caps the
error rate: **at most ~71–78% of the 234 can be wrong, not ~90%**.

### Attempt 8 — TARGET 5 (§2g self-correction). **Substantively CORRECT, line numbers WRONG.**

W12 cites `live_transcript_buffer.rs:1086`. The real site is **:1151–1171**:

```rust
if local_first && !self.audio_clock_contexts_active.load(Ordering::Relaxed) {
    let _ = self.enqueue_local_context_at(end_ms);
} else if end_ms.saturating_sub(start_ms) >= MIN_EMBED_TURN_MS {
    ... sender.enqueue(TurnJob { label: "", segment_id: row.id, start_ms, end_ms })
}
```
`MIN_EMBED_TURN_MS = 1_200` (`:247`) — W12's "≥1.2 s" is right.
`embedding_worker.rs:584-590` then overrides the start:
`acoustic_start_ms = local_context_start_ms(acoustic_end_ms, advance)` and
`local_context_start_ms(e,c) = e - c` (`:275-277`), advance default 4 000 ms
(`:256`). So the window really is **`[final.end − 4000, final.end]`, off-grid**.
`activate_audio_clock_contexts()` is called at `embedding_worker.rs:445`, so in
production the flag is true and the **else-if branch is the live one**.
`embedding_worker.rs:685-689` records `acoustic_start_ms + a/16 .. + b/16`
(W12 said 687-691; ±2). **§2g's conclusion — production windows are a superset
of the replay's — is verified. The P1/P2 partition stands.**

### Attempt 9 — TARGET 6 (abstention sim). Grouping port is FAITHFUL; delta reproduces.

`s3e_abstain_sim.py::group` vs the real `apps/desktop/src/lib/transcript.ts`
`shouldStartNewTurn` (`:22-32`):
- `!current || speakerId !== current.speakerId` ↔ `cur is None or cur['sid']!=sid` ✓
- `startMs > current.endMs && startMs-current.endMs > LIVE_TURN_PAUSE_MS(1500)` ↔ identical ✓
- `current.text.length >= LIVE_TURN_MAX_CHARS(360) && current.isComplete` ↔ identical ✓
- `SENTENCE_END = /[.!?](?:["'”’])?\s*$/` ↔ `r'[.!?]["\'”’]?\s*$'` ✓
- `isComplete` recomputed from the *appended segment's* text, not the accumulation ✓

"Provisional ⇒ Unknown speaker" is confirmed by
`apps/desktop/src/lib/speakerDisplay.test.ts:60`.
Re-ran `s3e_abstain_sim.py`: 190→282 lines, 73→140 Unknown (**+67**);
191→272 lines, 88→144 Unknown (**+56**). Reproduces exactly.

### Attempt 10 — robustness of the burst-duration refutation (`<scratch>/w12r/t1_burst2.py`)

Gate ×1/×3/×5/×10 the noise floor; lead-in 200/300 ms; tail 150/250 ms. Every
combination:

| meeting | DEG onset offset (median) | DEG burst duration (median) | DEG ≤250 ms share | NORM onset (median) |
|---|---:|---:|---:|---:|
| `a6ee2513` | +80 … +90 ms | 530 … 3900 ms | **5–19%** | +10 … +35 ms |
| `0e2e0bee` | +115 … +150 ms | 505 … 710 ms | **3–21%** | +0 … +20 ms |

Robust in both directions. Honest caveat: the measurable subset requires a
silent lead-in, so it is biased toward rows spoken into a pause, which are
plausibly the *longer* ones.

### Attempt 11 — a second, independent estimator of the same thing (full population, no acoustic filter)

Regress row duration on character count using the owner's **own** non-degenerate
rows (≥400 ms, n=785 / 263), then predict for all 234 degenerate rows.

| model | fitted | median predicted true duration | ≤250 ms share |
|---|---|---:|---:|
| proportional (median ms/char) | 54.9 / 50.6 ms per char | 274 / 253 ms | 5% / 37% |
| OLS with intercept | `42.1·c + 506` / `45.2·c + 357` | **717 / 583 ms** | **0% / 0%** |

The intercept term (+506 / +357 ms) is the fixed articulatory overhead of any
utterance, so the OLS model is the right one to extrapolate to 5-char texts, and
it agrees with the acoustic measurement (610–670 ms). **Three independent
estimators converge: the owner's degenerate rows are 250–1200 ms utterances,
not ≤250 ms ones.**

### Attempt 12 — is the shipped rule really "the rule W8 §6c rejected"? **NO — overstated.**

`session5/W8-subfloor-turns.md` §6(c) rejected: *"giving every ≤250 ms
unattributed final **the dominant acoustic owner of a ±W window**"*, W ∈
{500, 1000, 1500, 2500} ms. The shipped `local_speaker_evidence` queries the
row's **own 60 ms span** and takes the **greatest-overlap** timeline entry.
Different query width (60 ms vs 2000 ms), different selector (max-overlap vs
window-dominant). They **converge** because timeline entries are ≥1.2 s kept
runs, so a 60 ms probe inside one returns that run's owner anyway — but
"the shipped lookup **IS** the rule W8 §6c categorically rejected" is not
accurate. Correct statement: *same failure mechanism, same signature, different
rule.* (W12's §3b body does say "the same signature… the mechanism is
identical", which is defensible; the HEADLINE's "IS the rule" is not.)

Two useful corroborations found in W8 §6c:
- W8's independent ≤250 ms AMI result was **0/13, 0/9, 0/9 = 0/31** at ±1000 ms.
  So "0 correct at ≤250 ms" has been reproduced by two instruments with
  different query conventions (mine adds 0/20 at d=−300). The *statistic* is
  more robust than n=9 suggests — it is the *population transfer* that fails.
- W8's own-span control table is **identical** to W12's per-fixture numbers, and
  sums to 233 correct / 23 wrong = **91.0%**, not "235/23 = 91.1%". Confirms the
  cosmetic transcription slip.

### Attempt 13 — exposure re-stated after the sandwich correction

| | W12 headline | after removing the floor-holder-sandwiched rows |
|---|---:|---:|
| degenerate rows attributed by the lookup | 234 | **174** |
| …pointing at a NAMED identity | 161 | **101** |
| Unknown-line cost of abstaining | +67 / +56 | **+38 / +34** (sandwich-aware variant) |

(Independent re-implementation of `transcript.ts` grouping, written from the TS
source, reproduces W12's baselines and deltas exactly: 190→282 / 73→140 (+67),
191→272 / 88→144 (+56).)

### Attempt 14 — SOMETHING WORSE, found while verifying TARGET 5

`spawn_local_context_scheduler` (`embedding_worker.rs:435-446`) comments:
*"From this point the audio clock **exclusively** owns local contexts."*
`attribute_segments_to_local_speakers_in_range` (`live_transcript_buffer.rs:1313-1315`)
comments: *"Audio-clock contexts at the shipping 4 s cadence are **deliberately
non-overlapping**."*

Neither holds. With `local_first == true` and the scheduler running,
`live_transcript_buffer.rs:1151` takes the **`else if`** branch for every vendor
final ≥ `MIN_EMBED_TURN_MS` (1 200 ms), enqueuing `TurnJob{start_ms, end_ms}`;
`embedding_worker.rs:585-586` then rewrites the start to `end − 4000`, producing
an **off-grid, overlapping** 4 s context in addition to the cadence grid.

Measured on the owner's two meetings:

| meeting | audio | replay/grid contexts | vendor finals ≥1.2 s (= extra off-grid contexts) | extra windows |
|---|---:|---:|---:|---:|
| `a6ee2513` | 2 215 s | 554 | **749** | **+135%** |
| `0e2e0bee` | 1 190 s | 298 | **230** | **+77%** |

Consequences: (i) roughly **2× the embedding work** the design describes;
(ii) the local timeline is ~2× denser and self-overlapping, so **more degenerate
rows clear `overlap > 0`** — this is an *amplifier* of the very defect W12 found;
(iii) with a 60 ms probe fully inside several overlapping entries, ties are
common and `local_speaker_evidence`'s `overlap >= *amount` sends ties to whatever
was recorded **last**, which under async job completion is not a principled
choice. I did **not** establish whether this is intended; I established that two
in-tree comments assert the opposite of what the code does, and the magnitude.
It also **independently confirms** W12 §2g (production windows ⊃ replay windows).

### Hysteresis check (§2a step 4) — VERIFIED
`live_transcript_buffer.rs:1333`:
`if row.speaker_id.is_some() && supporting_windows < 2 && !safe_single_context_repair { continue; }`
— the guard is gated on `speaker_id.is_some()`, so a NULL row is assigned
**unconditionally** on the first `overlap > 0` hit. W12 is right.

---

## VERDICTS

| target | verdict | one-line reason |
|---|---|---|
| **T1a** "0%" as a statistic (n=9) | **WEAKENED** | Wilson 95% CI **[0.0, 29.9]**. But 0-correct at ≤250 ms reproduces in W8 §6c (0/31, different rule) and in my δ-sweep (0/20). The *count* is robust; the **point estimate "0%" is over-precise**, and the banded data show 250–400 ms at 11.5% and 400–600 ms at 33.3%, so ≤250 ms is not established as a distinct floor. |
| **T1b** ≤600 / ≤1200 "carry the weight" | **WEAKENED** | Reproduced exactly (11/59, 17/82). But de-cumulated they are **non-monotone** (0 → 11.5 → 33.3 → 25.0 → 27.3) and the real structure is a **step at ~1200 ms = `MIN_EMBED_SAMPLES`**, not a slope. They support "short turns score badly"; they do **not** support "≤250 ms scores 0%". |
| **T1c** population equivalence | **REFUTED** | Three independent estimators (acoustic burst measurement, robustness sweep, text-length regression calibrated on the owner's own rows) all put the degenerate rows' **true acoustic extent at 250–1200 ms, median ~600–700 ms**, with only **3–21%** at ≤250 ms. The AMI ≤250 ms bucket is **the wrong population**. Matched band scores **13–23%**, not 0%. |
| **T2** query window `[onset, onset+60]` | **SURVIVED** (hypothesis refuted in sign) | The stamp does **not** trail; measured against a same-filter control it **leads** by 80–115 ms (p90 ~+300). The AMI emulation is therefore *too generous*: at the faithful offset the matched band drops from 23.3% to **13.3–15.6%**. |
| **T3** control fairness | **SURVIVED** | W12's own instrument already contains a 60 ms control it never printed: **85.6% pooled**. Banded sweep shows window width (60/150/300) is near-irrelevant; **duration** is the driver. |
| **T4a** owner counts | **SURVIVED — every figure exact** | 129/105 attributed, 95/66 named (161), 101/72 backchannel, 128/129 + 105/105 sentence-final. |
| **T4b** lexicon base rate | **SURVIVED** | Whole-row lexicon match is **0/749 and 0/230** among ≥1200 ms rows and **1/789 / 0/271** among all non-degenerate rows. The lexicon is ~100% specific to the degenerate class. |
| **T4c** "backchannel ⇒ listener" | **WEAKENED** | **28.7% / 21.9%** of the attributed rows sit between the *same* long speaker on both sides with that speaker assigned — floor-holder filler, where the rule is plausibly **right**. Exposure drops **234 → 174** and **161 → 101 named**. W12's "removes ~90% wrong names" is unsupported. |
| **T5** §2g self-correction | **SURVIVED** (line numbers wrong) | Real site is `:1151-1171` not `:1086`; `MIN_EMBED_TURN_MS = 1_200` ✓; `local_context_start_ms(e,c) = e−c` ✓; flag activated at `embedding_worker.rs:445` ✓. Production windows **are** a superset. Quantified: **+135% / +77%** extra off-grid contexts. |
| **T6** abstention simulation | **SURVIVED** | Grouping port is byte-faithful to `transcript.ts:22-32`; an independent re-implementation reproduces 190→282 / 73→140 (+67) and 191→272 / 88→144 (+56) exactly. |
| **extra** "IS the rule W8 §6c rejected" | **REFUTED as stated** | W8 §6c rejected *window-dominant owner over ±500…2500 ms*. Shipped rule is *max-overlap over the row's own 60 ms*. Same failure **mechanism**, different **rule**. |

## THE HEADLINE, IN THE FORM IT SURVIVES

> Lumen's shipped live attribution rule for short rows — `local_speaker_evidence`
> (`live_transcript_buffer.rs:797-814`; greatest-overlap kept run, predicate
> `overlap > 0`, ties to newest) — attributes **234** degenerate ≤250 ms rows
> across the owner's two meetings, **161** of them to a **named** `voice_library`
> identity, and **69–78%** of those rows are canonical backchannels.
> Measured against AMI word-level truth on the duration band those rows actually
> occupy (250–1200 ms true acoustic extent, established by three independent
> estimators), and at the query offset production actually uses (the stamp leads
> the audio by ~100 ms), the rule is **13–23% correct**, against **86–91%** for
> turns ≥2 s. Excluding the **~26%** of rows that sit inside one speaker's own
> continuing turn — where the rule is plausibly right — leaves **~174 rows and
> ~101 named attributions** exposed. The rule shares its failure *mechanism*
> with the candidate W8 §6c categorically rejected, but it is not the same rule.

Dropped from the original: **"0%"**, **"≤250 ms"** as the matched population,
**"91.1%"** (it is 91.0% own-span / 85.6% at the honest 60 ms window), and the
identification with W8 §6c's rejected rule.

## SINGLE WEAKEST LOAD-BEARING SUB-CLAIM (of the corrected finding)

**That AMI's replay kept-run list is a faithful stand-in for production's local
timeline.** Attempt 14 shows production's timeline carries **77–135% more
context windows** than the grid the replay reproduces, and those extra windows
**overlap** — contradicting the in-tree comment that the contexts are
"deliberately non-overlapping". A denser, self-overlapping timeline changes both
the **attribution rate** (more rows clear `overlap > 0`) and the **tie-break**
(`overlap >= *amount` → last-recorded wins). Every correctness number in W12 and
in this refutation is computed on the sparse, non-overlapping replay timeline.
**Neither W12 nor I measured the rule on a production-faithful timeline.** That
is the one measurement that would settle the magnitude, and it needs a native
replay, not a script.

## TICKET RECOMMENDATION: **P1**, plus a separate P2

**P1** — not P0. It is real, the code path is verified, the counts are exact, and
the correctness on the matched band is bad (13–23% vs 86–91%). But: it is not
0%; the exposure is ~174/~101, not 234/161; there is **no measured owner-side
error rate** and none can exist without truth for his audio; nothing is lost or
irreversible; and the only candidate remedy (abstain) costs **+38 to +67 Unknown
lines**, making the owner's original complaint visibly worse. P0 implies
drop-everything; what this needs is a **decision backed by the one missing
measurement** (production-faithful timeline replay).

**P2, separate ticket** — the off-grid context duplication of Attempt 14
(`live_transcript_buffer.rs:1151` else-if vs
`embedding_worker.rs:435-446` / `:1313-1315` comments): ~2× the designed
embedding work, overlapping contexts where the code asserts non-overlapping, and
an unprincipled tie-break under overlap. It is also the confound that makes the
P1 number un-measurable today.

**STATUS: COMPLETE.**

---

## SELF-CORRECTION to Attempt 7 / T4c (my own overreach, caught before shipping)

The sandwich test is **partly circular**. Whenever the stamp falls inside a floor
holder's run, the lookup *must* return the floor holder — so "assigned == the
speaker on both sides" is largely guaranteed by the rule itself, not independent
evidence that the rule is right. What the test genuinely establishes is only the
*context*: one speaker holds the floor across that instant.

Discriminator run to firm it up: does a **real acoustic pause** exist in the
bracket `[prev-long.end, next-long.start]`? (≥150 ms of sub-gate silence.)

| meeting | sandwiched rows | real pause ≥150 ms present | continuous speech throughout |
|---|---:|---:|---:|
| `a6ee2513` | 37 | 15 | 22 |
| `0e2e0bee` | 23 | 14 | 9 |

Both outcomes remain ambiguous:
- **real pause (29)** — the floor holder stopped; the filler may be theirs, or a
  listener's backchannel into the pause. 50/50.
- **continuous speech (31)** — either the floor holder never stopped and the
  "yeah" is a *simultaneous listener* (rule **wrong**), or the row is just a
  Soniox split inside the floor holder's own continuous speech,
  e.g. "…and then, yeah, we should…" (rule **right**). Also 50/50.

**Corrected T4c verdict:** W12's leap ("backchannel ⇒ listener, not the floor
holder") is **NOT ESTABLISHED — by W12, and not by me either.** It is *assumed*
in W12 and it remains *undetermined* after my attempt. What is now measured is
that **60 of the 234 rows (25.6%) sit inside one speaker's own continuing turn**,
a population W12 never separated and where the premise is at best a coin flip.

So the exposure should be stated as a **range, not a subtraction**:
**between ~174 and 234 rows** (and **~101 to 161 named**) carry a name from this
rule that may be wrong; the 60-row remainder is undetermined and needs word-level
forced alignment of the owner's audio to settle — the same thing W12 conceded it
did not do. My earlier "234 → 174 / 161 → 101" wording in Attempt 13 and in the
verdict table is **too confident**; read it as the lower bound of a range.
`s3d`'s "removes ~90% wrong names" remains unsupported in either direction.

This does not change the P1 recommendation. It does move the "single weakest
load-bearing sub-claim" answer to a **tie**: the sparse-timeline stand-in
(Attempt 14) and the backchannel-attribution premise are both load-bearing and
both unmeasured, and — usefully — **a native production-faithful replay with
forced alignment on the owner's audio would settle both at once.**
