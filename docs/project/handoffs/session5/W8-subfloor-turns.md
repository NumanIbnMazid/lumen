
---

# W8 — sub-floor turns (LUM-0103): the floor is NOT the cause, and the obvious fix is 84–100% wrong (session 5)

Agent: `speaker-identity-engineer`. Owner DB read **only** through the existing
read-only `.backup` copy in the session scratchpad; mtime/size re-verified
unchanged (§9). No git state-changing command was run. No product code path was
modified — every change is `#[cfg(test)]`.

**Assignment.** W2 concluded the residual "Unknown speaker" population is
engine-side and named a mechanism: sub-1.2 s backchannels that
`segmentation.rs::push_turn` discards below `MIN_TURN_SAMPLES`. That was a
hypothesis to test.

## HEADLINE — four results, in order of how much they change the plan

1. **The acoustic timeline is now observable offline.** New instrumentation
   (§1) makes the measurement the handoff called impossible. This is the
   durable deliverable.
2. **The `MIN_TURN_SAMPLES` floor is NOT the dominant cause.** It accounts for
   **15–27%** of the owner's no-`speaker_id` lines, not the majority (§3).
3. **The dominant cause is degenerate vendor timestamps.** **70/97 and 74/94**
   of the owner's NULL rows are **≤250 ms** finals whose audio at the persisted
   timestamp is **silent at ≈−65 dBFS** — below the embedder's own RMS gate
   (§4). No acoustic change can attribute them.
4. **The fix that "works" is 84–100% wrong.** Widening the acoustic query
   around those degenerate finals removes **19 and 34** "Unknown speaker" lines
   (26% / 39%) — and AMI truth says it names the **wrong person 84–100% of the
   time** (§6). It would have shipped on a line count and silently corrupted a
   third of the transcript. **Categorically rejected.**

Net: **nothing is shipped to the product path, deliberately.** §7 states what
is worth building and what is not, each with the number that decided it.

## 1. NEW INSTRUMENTATION — the measurement the handoff called impossible

`core-hardening-handoff.md` records that sub-row acoustic decisions are "not
observable offline"; W2 §7 lists the missing measurement explicitly. Both are
now unblocked.

`apps/desktop/src-tauri/src/speaker_engine/subfloor_probe.rs` (new,
`#![cfg(test)]`, `#[ignore]`d) replays a 16 kHz mono WAV through the **exact
production seam**:

- the same non-overlapping local-context schedule the live worker uses
  (`embedding_worker::local_context_start_ms(end, cad) = end - cad`, i.e.
  contiguous `[k·4s, (k+1)·4s)` windows at the shipping 4 000 ms cadence);
- the same `PyannoteSegmenter` projection;
- the same `SpeakerEmbedder::embed_turn_16k`.

It dumps **every** run pyannote produces — single-speaker (kept vs
floor-discarded), overlap (`popcount ≥ 2`) and silence (`mask == 0`) — plus,
for every discarded run, an embedding of that run **padded with real adjacent
audio to the floor**. Supporting change: `segmentation.rs` gains
`mask_runs_unfiltered()` (`#[cfg(test)]`), the same frame walk as
`speaker_turns` with the single-speaker and floor filters removed. Verified
behaviour-preserving: single-speaker run counts are byte-identical before and
after the refactor (817/564/253 and 496/268/228 on both dumps).

RTF ≈ 0.05 on CPU — a 37-minute meeting dumps in ~2 min. Cheap enough to be a
standing gate.

```text
LUMEN_W8_WAV=<16k mono wav> LUMEN_W8_OUT=<dump.json> \
  cargo test -p lumen speaker_engine::subfloor_probe -- --ignored --nocapture
```

## 2. THE HARNESS IS FAITHFUL — validated twice before anything is concluded

**(a) The decrypted recording shares a clock with the persisted transcript.**
Offsets swept −3 000 … +3 000 ms at 250 ms, maximising kept-run coverage of
rows that DO carry a `speaker_id`. Best offset **0 ms** on both meetings;
coverage at 0 is **90.9%** (`a6ee2513`, over 1 713.0 s of attributed row time)
and **89.8%** (`0e2e0bee`, over 686.3 s). A clock offset would have invalidated
everything below. It is aligned.

**(b) The offline replay reproduces the production cluster-size distribution.**
Greedy online clustering at the compiled 0.45 floor vs what the owner's DB
actually holds:

| meeting | offline top-4 cluster seconds (0.45) | persisted per-speaker attributed seconds |
|---|---|---|
| `a6ee2513` | 881.7 / 727.6 / 102.0 / 79.4 | **786.1 / 691.9 / 104.6 / 71.0** (A1, A3, A27, A44 — all `voice_library`) |
| `0e2e0bee` | 432.6 / 313.3 / 6.9 / 4.7 | **403.9 / 250.8 / 6.7 / 1.9** (A8, A7 `voice_library`; A15 `unknown`; A4 `voice_library`) |

Do **not** read `0e2e0bee` as an over-merge (four people collapsed into two):
the *persisted* record has the same shape — two participants hold 655 s of
686 s and the other two hold 6.7 s and 1.9 s. Replay agrees with production, so
this is the meeting, not a clustering failure.

**(c) Control on the tier-2 scorer.** Applying the same cluster→truth mapping
to AMI turns ≥2 s over their own span scores **87.5 – 93.8%** correct. The
scorer works; where it reports 0% below, that is the rule failing, not the
harness.

## 3. HOW MUCH THE FLOOR DISCARDS, AND WHAT IT COSTS

Full length, shipping 4 000 ms cadence, CPU execution provider, tier 1:

| meeting | contexts | pyannote single-speaker runs | kept (≥1.2 s) | **discarded (<1.2 s)** | kept speech | **discarded speech** | % of found speech discarded |
|---|---:|---:|---:|---:|---:|---:|---:|
| `a6ee2513` AI Demo (2215.24 s) | 554 | 817 | 564 | **253 (31.0%)** | 1 860.30 s | **118.39 s** | **5.98%** |
| `0e2e0bee` Sentrana (1189.96 s) | 298 | 496 | 268 | **228 (46.0%)** | 795.07 s | **103.98 s** | **11.57%** |

Quote both numbers — they say opposite things. A large minority of runs is
thrown away, but only 6% / 12% of the speech *time*. That is a backchannel
population, consistent with W2's hypothesis, and it **independently corroborates
the ticket's turn-structure finding**: the meeting the owner complained about
more (`0e2e0bee`, 46.1% unknown lines) discards 2× the fraction of speech.

Sub-floor durations — **40% are under 300 ms**, where any padded window is
≥75% not-the-speaker:

| meeting | <300 ms | 300–600 | 600–900 | 900–1200 |
|---|---:|---:|---:|---:|
| `a6ee2513` | 101 | 66 | 43 | 43 |
| `0e2e0bee` | 86 | 69 | 46 | 27 |

AMI, same harness, for cross-corpus context: ES2002a 263 sub-floor / 128.4 s
(15.38% of found speech), ES2004a 183 / 87.7 s (12.76%), TS3004a 246 / 116.2 s
(14.34%). The owner's meetings are not unusual.

## 4. STEP 2 — WHAT ACTUALLY CAUSES EACH UNATTRIBUTED LINE

Every `[start,end]` in both recordings now has a cause. The four causes
partition the audio exactly (e.g. `a6ee2513`: 1860.3 + 118.4 + 69.1 + 167.1 =
2214.9 s of 2215.24 s).

**Cause of each no-`speaker_id` rendered line, by plurality of covered time:**

| cause | `a6ee2513` (53 NULL lines) | `0e2e0bee` (64 NULL lines) |
|---|---:|---:|
| a **kept** run existed — the engine had an acoustic owner and the row still persisted NULL | **21 (40%)** | 16 (25%) |
| **sub-floor** discard (W2's hypothesis) | 8 (15%) | 17 (27%) |
| **overlap** (pyannote popcount ≥ 2) | 9 (17%) | 4 (6%) |
| **silence** (pyannote mask 0) | 15 (28%) | **27 (42%)** |

Same picture by *time share* of NULL-line span: kept 46.0% / 51.4%, sub-floor
19.5% / 24.4%, overlap 18.0% / 6.2%, silence 16.5% / 17.9%. And by NULL-row
time: kept-covered **60.1% / 65.1%**, sub-floor-only **15.1% / 21.0%**, neither
24.8% / 13.9%. **All three conventions agree that the floor is a minority
cause.**

### 4a. The "silence" bucket is degenerate vendor timestamps — measured, not inferred

Read the actual PCM under those line spans:

| meeting | cause bucket | n | RMS p10 / p50 / p90 | **below the embedder's 0.0018 RMS gate** | line ms p10 / p50 / p90 |
|---|---|---:|---|---:|---|
| `a6ee2513` | kept | 21 | 0.0436 / 0.1041 / 0.1414 | 0 | 60 / 1740 / 3480 |
| `a6ee2513` | sub-floor | 8 | 0.0016 / 0.0907 / 0.1134 | 1 | 60 / 540 / 2700 |
| `a6ee2513` | overlap | 9 | 0.0214 / 0.0866 / 0.1152 | 0 | 60 / 900 / 1980 |
| `a6ee2513` | **silence** | 15 | **0.0005 / 0.0006 / 0.0609** | **11 / 15** | 60 / **60** / 1140 |
| `0e2e0bee` | **silence** | 27 | **0.0004 / 0.0005 / 0.0654** | **22 / 27** | 60 / **60** / 900 |

Median span **60 ms**, median RMS **≈0.0005 (−66 dBFS)**, text 3–13 characters.
**At the timestamp these rows carry, the recording is silent.** The words are
real; the timestamps are degenerate. This confirms and quantifies the
"degenerate ≤60 ms Soniox stamp" observation W2 recorded in passing.

Sized across all NULL rows, not just the silence bucket:

| meeting | NULL rows | **≤250 ms ("degenerate")** | share |
|---|---:|---:|---:|
| `a6ee2513` | 97 | **70** | **72%** |
| `0e2e0bee` | 94 | **74** | **79%** |

and of the rendered "Unknown speaker" lines, **37 / 73** and **57 / 88** are
made **entirely** of ≤250 ms rows.

**This is the dominant population and it is not a speaker-engine defect.**

## 5. STEP 1 — THE MEASUREMENT W2 §7 ASKED FOR: are provisional fragments the same voice as a named speaker? **Mostly NO.**

Reference distributions first, from the same data, so the numbers have scale:

| meeting | same-voice cosine (consecutive kept turns the engine put in one cluster) p10/p50/p90 | different-voice cosine (consecutive kept turns in two different top-4 clusters) p10/p50/p90 |
|---|---|---|
| `a6ee2513` | 0.522 / 0.659 / 0.772 (n=423) | 0.024 / 0.194 / 0.356 (n=26) |
| `0e2e0bee` | 0.535 / 0.676 / 0.774 (n=161) | 0.031 / 0.157 / 0.297 (n=44) |

The modes barely touch (same-voice p10 ≈ 0.52, different-voice p90 ≈ 0.30–0.36)
and **the 0.45 compiled floor sits in the valley** — an independent
re-validation of the shipped threshold.

Fragment clusters (everything outside the top 4), centroid-to-centroid against
the four dominant centroids, at 0.45:

| meeting | fragments | their speech | best fragment→dominant cosine, sorted |
|---|---:|---:|---|
| `a6ee2513` | 20 | 69.7 s | 0.679, 0.552, 0.490, 0.447, 0.434, 0.425, 0.410, 0.402, 0.355, 0.349, 0.314, 0.301, 0.298, 0.290, 0.237, 0.231, 0.220, 0.207, 0.171, 0.104 |
| `0e2e0bee` | 19 | 37.6 s | 0.491, 0.434, 0.433, 0.425, 0.425, 0.424, 0.421, 0.415, 0.389, 0.380, 0.376, 0.326, 0.279, 0.229, 0.198, 0.159, 0.118, 0.110, 0.063 |

**Only 2/20 and 0/19 clear the same-voice p10 (≈0.52); only 2/20 and 1/19 clear
even the 0.45 floor.** Median fragment 0.35 / 0.42 — the unsure band.

**Consequence: the "merge fragments into their true owner" fix W2 §7 named as
"the only change that both drops the count and increases truth" is NOT
available on this data at any threshold the project would accept.** Making it
fire needs ~0.35, *below* the different-voice p90 — it would merge different
people. This does not prove fragments are different *people*; it proves their
centroids are not confidently the same voice, which for a precision-first
product is the operative fact.

### Incidental lead, flagged not asserted

At the **managed 0.55** threshold the offline replay splits `a6ee2513` into
top-4 clusters of 818.7 / 480.9 / 247.5 / 81.6 s with **two of the four at
cosine 0.796** — far above the same-voice p50 of 0.659. At 0.45 the four
dominant centroids are mutually ≤0.339. `0e2e0bee` shows the same shape (0.605,
0.519 at 0.55). So 0.55 may be splitting a real speaker on the owner's audio
where 0.45 does not. **This is a simplified greedy replica without the
production consolidation/heal gates that would likely re-merge them**, so it is
a lead for a controlled A/B, not a claim about shipped behaviour.

## 6. STEP 3 — THREE CANDIDATE FIXES, ALL MEASURED. Tier 2 = AMI truth.

Tier-2 method: cluster kept-run embeddings at 0.45, map each cluster to the
truth speaker it shares most time with, then ask whether each candidate names
the true speaker. **Baseline sanity: attribution of kept runs themselves is
99.5% / 100% / 98.7% correct** on ES2002a / ES2004a / TS3004a — the acoustic
engine's own turn attribution is near-perfect, which is why the ticket's 69–85%
*row*-level figure is a row-granularity problem, not a clustering problem.

Both truth conventions reported side by side (method rule 3):
**maxOverlap** = the truth speaker holding most time in the span (what a user
sees; penalises correctly picking the quieter of two simultaneous talkers);
**exclusive** = a single truth speaker holding ≥50% with no other speaker
present at all (strict, overlap-free only).

### (a) Pad the sub-floor run to the floor with real adjacent audio, embed, attach

| fixture | gate | attached | abstained | correct (maxOverlap) | correct (exclusive) |
|---|---:|---:|---:|---:|---:|
| ES2002a | 0.45 | 151 | 48 | 86.8% (131/20) | 88.5% (85/11) |
| ES2002a | 0.55 | 108 | 98 | 88.9% (96/12) | 92.5% (62/5) |
| ES2002a | **0.60** | 77 | 131 | **94.8% (73/4)** | **98.1% (52/1)** |
| ES2004a | **0.60** | 65 | 106 | **89.2% (58/7)** | **97.2% (35/1)** |
| TS3004a | **0.60** | 38 | 77 | **86.8% (33/5)** | **95.5% (21/1)** |

0.60 is the honest gate: a padded turn arrives as a *new* observation and faces
`MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH`. **This candidate is sound —
87–95% correct, better than the product's current 69–85% row attribution.**

Contamination — the specific risk the brief asked about — is **not** dominant.
On the owner's audio the padded window overlaps its nearest kept run in
159/253 and 126/228 cases, but median overlap is only **10.6% / 4.9%** of the
window and median cosine to that neighbour is **0.394 / 0.331**, *below* the
same-voice p10 of ≈0.52. A padded sub-floor embedding is not a copy of the
neighbour's voice. (On the harder AMI audio the RMS/frame gates rejected
49/263, 11/183 and **131/246** padded windows outright — the existing gates
already refuse the worst pads.)

**But the tier-1 payoff is tiny.** Simulated end to end through the real render
path on the owner's meetings — recovered spans attach only to non-provisional
identities, both coverage conventions:

| meeting | before | 0.45/majority | 0.45/any | 0.55/any | **0.60/any** | 0.65/any |
|---|---:|---:|---:|---:|---:|---:|
| `a6ee2513` | 73 | 70 (−3) | 66 (−7) | 69 (−4) | **72 (−1)** | 72 (−1) |
| `0e2e0bee` | 88 | 81 (−7) | 79 (−9) | 85 (−3) | **86 (−2)** | 87 (−1) |

At the honest 0.60 gate this removes **1 and 2 lines of 73 and 88** — the same
order as the neighbour back-fill W2 already rejected (3 and 0). Even at the
loosest setting it is −7 / −9.

**Second-order risk that argues against shipping it anyway:** a padded turn
that does *not* clear the gate goes to `assign_turn_acoustically`, which
**creates a new cluster**. Feeding 253 + 228 extra sub-floor turns in would
manufacture up to a few hundred new provisional hypotheses per meeting — which
is LUM-0103's own over-detection defect, and TS3004a already proved provisional
churn leaks to the user as `Voice A`…`Voice BC`. Any implementation **must**
be attribution-only: evidence that may join an existing identity and may never
originate one. That is a new engine capability, not a threshold tweak.

### (b) Attribute without embedding — same cluster owns the kept run before AND after

| fixture | max gap | attached | abstained | correct (maxOverlap) | correct (exclusive) |
|---|---:|---:|---:|---:|---:|
| ES2002a | 750 ms | 21 | 242 | **100% (21/0)** | 100% (9/0) |
| ES2002a | 1500 ms | 31 | 232 | 100% (31/0) | 100% (14/0) |
| ES2002a | unbounded | 96 | 146 | 84.4% (81/15) | 85.7% (54/9) |
| ES2004a | 750 ms | 19 | 164 | **100% (19/0)** | 100% (12/0) |
| ES2004a | unbounded | 97 | 84 | 88.7% (86/11) | 86.9% (53/8) |
| TS3004a | 750 ms | 11 | 233 | **63.6% (7/4)** | 60.0% (3/2) |
| TS3004a | unbounded | 110 | 122 | **57.3% (63/47)** | 62.3% (43/26) |

Tight bracketing is accurate on two fixtures and only 63.6% on the third;
unbounded bracketing collapses to 57–89%. On the owner's meetings the strict
predicate fires on **2 and 1 rows**. Not worth building, and the unbounded
variant is unsafe — as W2 predicted.

### (c) Widen the acoustic query around a degenerate final — **CATEGORICALLY REJECTED**

This is the one that looks like a win. On the owner's meetings, giving every
≤250 ms unattributed final the dominant acoustic owner of a ±W window:

| meeting | before | ±500 ms | ±1000 ms | ±1500 ms | ±2500 ms |
|---|---:|---:|---:|---:|---:|
| `a6ee2513` | 73 | 60 (−13) | **54 (−19)** | 51 (−22) | 49 (−24) |
| `0e2e0bee` | 88 | 64 (−24) | **54 (−34)** | 50 (−38) | 42 (−46) |

**A 26% / 39% reduction — by far the biggest lever found.** Now the same rule
against AMI truth, applied to short truth turns (the population a degenerate
stamp represents):

| fixture | turns ≤250 ms, ±1000 ms | turns ≤600 ms, ±1000 ms | turns ≤1200 ms, ±1000 ms | **control: turns ≥2 s, own span** |
|---|---:|---:|---:|---:|
| ES2002a | **0% (0/13)** | 7.1% (4/52) | 8.1% (6/68) | 93.8% (76/5) |
| ES2004a | **0% (0/9)** | 7.8% (6/71) | 5.5% (6/104) | 92.0% (80/7) |
| TS3004a | **0% (0/9)** | 7.8% (4/47) | 12.3% (10/71) | 87.5% (77/11) |

Every window (500 / 1000 / 1500 / 2500 ms) and every duration cut-off gives
**0 – 16% correct**. The control proves the scorer is sound. The mechanism is
the one W2 argued from first principles and did not measure: **a short
utterance is a backchannel, and a backchannel is produced by a listener, not by
the person holding the floor** — so "the speaker dominating the surrounding
window" is exactly the wrong answer, near-deterministically.

**This would have removed 19 and 34 "Unknown speaker" lines and put the wrong
person's name on ~9 of every 10 of them**, propagating into the recap and the
assistant. It is the single most important negative result in this document.
Any future proposal of the form "infer the speaker of a short row from its
neighbours" is refuted by this table.

## 7. VERDICT

**The owner's complaint is not, in the main, a `MIN_TURN_SAMPLES` problem.**
Composition of his 53 and 64 no-`speaker_id` lines, with the owner of each:

| cause | share | who owns it | status |
|---|---|---|---|
| degenerate ≤250 ms vendor stamps in silent audio | **72% / 79% of NULL rows**; 37/73 and 57/88 unknown lines are entirely such rows | vendor parsing / persistence (`transcription/**`, `live_transcript_buffer.rs`) — **not this agent's files** | **new; see §8** |
| engine had a kept acoustic owner, row still NULL | 40% / 25% of NULL lines; 60% / 65% of NULL row time | **LUM-0146** (already split out; the ticket's own 33/36-row measurement agrees) | in flight elsewhere |
| sub-floor discard (this task) | 15% / 27% of NULL lines | LUM-0103 / `speaker_engine` | **measured; fix not worth its risk (§6a)** |
| overlap (popcount ≥ 2) | 17% / 6% | LUM-0068 | SepFormer oracle already measured and rejected (too slow) |

**Nothing shipped to the product path, deliberately.** The best available
sub-floor fix is sound at tier 2 (87–95%) and worth **1–2 lines of 73 and 88**
at tier 1 while requiring a new attribution-only embedding capability to avoid
re-opening the over-detection defect. That trade is not worth taking now; it
would be worth revisiting only if the degenerate-timestamp population is fixed
first, because that is what makes the residual visible.

**"Unknown speaker" is the CORRECT rendering for the largest bucket.** For a
60 ms stamp over silence there is no honest way to name the speaker; §6c proves
every heuristic that tries is ~90% wrong. The right product move for that
population is presentational — which is exactly what W2 shipped (the voice-tag
marker) — plus fixing the timestamps upstream.

## 8. PROPOSED CHANGE OUTSIDE MY FILE OWNERSHIP (not made — flagged as required)

The degenerate-stamp population is the largest and is owned by other agents.
The *safe* remedy is timestamp repair, **not** attribution:

- **Where:** the vendor final path — `transcription/soniox.rs` (and peers) where
  a final's `[start_ms, end_ms]` is derived, and/or
  `live_transcript_buffer.rs::push_final_segment_with_lexical_evidence`.
- **What:** a final whose span is ≤ ~250 ms while carrying ≥1 word is not a
  physically plausible utterance. LUM-0130 already persists per-word timings;
  use them to widen the row's span to its own words' extent instead of
  accepting the degenerate stamp, and only then run acoustic attribution.
- **What NOT to do:** do not infer the speaker from neighbouring rows or from a
  widened *acoustic* query. §6c measures that at 0–16% correct.
- **Gate:** re-run `subfloor_probe` + the analysis in this document; the
  degenerate-row counts (70/97, 74/94) and the silence-bucket RMS (median
  ≈0.0005) are the before-numbers.

## 9. GATES AND EVIDENCE (read from `test result:` lines, never exit codes)

- `cargo check --all-targets` (apps/desktop/src-tauri) — clean. **No new
  dead-code warnings**; the four that exist are in `soniox.rs`, `db/mod.rs` and
  `session_chat_ai.rs`, all other agents' in-flight files, and all present
  before this task.
- `cargo test -p lumen speaker_engine` → **`test result: ok. 144 passed; 0 failed; 10 ignored; 0 measured; 759 filtered out`**
- `cargo test -p lumen` (whole crate) → **`test result: ok. 900 passed; 0 failed; 13 ignored; 0 measured; 0 filtered out`**
- `cargo fmt --check` on the three touched files — clean.
- **WER: unchanged by construction, and this is provable rather than measured.**
  The complete diff is: a new `#![cfg(test)]` module, one `#[cfg(test)]` method
  on `PyannoteSegmenter`, and one `#[cfg(test)] mod subfloor_probe;` line. No
  product code path is reachable from any of it, so no native replay can differ.
  `git diff --stat` on `speaker_engine/`: `mod.rs +3`, `segmentation.rs +51`,
  plus the untracked probe file. (`der_eval.rs` also shows modified — that is a
  pre-existing change from before this task, not mine.)
- Owner DB never opened read-write; `~/.lumen/lumen.db` mtime **1785256387**,
  size **66 162 688** — identical before and after (see the run log at the end
  of this section).
- Owner audio: used from the session scratchpad only, never copied into the
  repo, never committed.

### Artifacts (scratchpad, not committed)

`w8/{a6ee2513,0e2e0bee}-dump2.json` (per-run acoustic timeline + embeddings),
`w8/ami-{ES2002a,ES2004a,TS3004a}-dump.json`, `w8/report.json`, `w8/sim.json`,
`w8/ami-score-T0.45.json`, `w8/widen-score.json`, and the harness scripts
`analyze.mjs`, `align.mjs`, `sim.mjs`, `score-ami.mjs`, `score-widen.mjs`.

## 10. WHAT I COULD **NOT** MEASURE — stated plainly

- **Correctness of any candidate on the owner's own audio.** His meetings have
  no speaker truth. Every correctness number here is tier 2 (AMI); every
  owner-audio number is *confidence* or *line count*, never correctness. The
  two are combined only by explicitly compounding them (§6a), never conflated.
- **Whether the fragment clusters in §5 are different people or the same person
  embedded badly.** Their centroids are not confidently the same voice; that is
  all the cosine can say. Settling it needs per-speaker truth on the owner's
  meetings, which does not exist.
- **Whether the padded-turn fix behaves as simulated in a live run.** §6a is a
  static replay of a static timeline; it cannot model cascade heals (a recovered
  turn promoting a 1-obs cluster to authority-grade) in either direction. Since
  the conclusion is "do not build it", this is not on the critical path — but it
  would have to be a native replay if anyone revisits it.
- **The exact split of the "silence" bucket between a wrong timestamp and a
  vendor hallucination.** The audio is silent at the persisted timestamp; that
  is measured. Whether the word was spoken elsewhere or never spoken needs
  word-level alignment against the recording, which I did not do.
- **Whether the 0.55-splits-a-speaker lead in §5 survives the production
  consolidation gates.** Needs a controlled native A/B, not this replica.
