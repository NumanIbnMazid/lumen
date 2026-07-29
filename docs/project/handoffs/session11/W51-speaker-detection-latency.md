# W51 — Speaker detection latency: defined, instrumented, measured

**Status: MEASURED.** Owner-named headline gap, never measured before this session.
Evidence tier achieved: **native replay through the real production seam on the
owner's two real meetings**, plus an **independent tier-1 cross-check from his
persisted real-meeting database**. The two methods agree to within ~30 ms on the
compute term without being calibrated against each other.

Isolation: every build and every `cargo` run happened in the APFS clone at
`<scratchpad>/clone`. The owner's `~/.lumen` was read only. Baseline at start —
`lumen.db` mode 0600, size 66985984, mtime Jul 29 18:45:43; `~/.lumen/tmp` = 128
files — re-verified at the end (see §9).

---

## 1. THE HEADLINE

On the owner's own meetings, **speaker detection latency is p50 3.23 s, p90 4.55 s,
p99 5.18 s, max 12.29 s (n=191 turns)**.

**94.7% of that is one thing: the fixed 4 s acoustic cadence grid.** Compute is
2.9%. Queue backlog is exactly 0.0% — the worker never falls behind, not once in
850 contexts. The 1.2 s embedding floor is the *second* term, not the first: it
sets the floor of the distribution and pushes onsets landing in the last 1.2 s of
a grid cell into the next cell.

It is fixable, and the fix is not "make inference faster" — inference is already
30–40x faster than it needs to be.

---

## 2. DEFINING THE METRIC (and why this convention)

The owner's words are "speaker detection latency". Three different clocks can
answer to that name and they differ by more than an order of magnitude on his own
data, so all three are defined and two are measured.

Let a turn by person P begin at stream time `T`.

| | definition | who it belongs to |
|---|---|---|
| **D2 — acoustic decision latency** *(primary)* | `T` → the moment the local acoustic engine first has a speaker cluster covering that turn (i.e. the local speaker timeline is written and the row-repair pass runs) | **the speaker engine.** This is the term Lumen controls. |
| **D1 — label-on-screen latency** | `T` → the moment a speaker label for that turn is actually rendered | `max(D2, transcript-commit latency)` + render. Bounded below by the vendor's text — you cannot label a row that has not appeared. |
| **D3 — distinguishing-name latency** | `T` → the row stops reading `Identifying…` and shows `Speaker N` or a real name | D2 + cluster promotion out of `provisional` into the backend speaker projection |

**I report D2 as the metric.** Justification:

1. **It is the only one that is a property of speaker detection.** D1 is dominated
   by transcription lag, which is a different defect with its own ticket
   (LUM-0090). Measuring D1 and calling it "speaker latency" would have credited
   the speaker engine with a 77 s delay it did not cause — see §5, where D1's p50
   on one meeting is 77.5 s, of which 76.5 s is the vendor's text.
2. **It is decomposable per hop**, which is what makes it actionable.
3. It is distinct from attribution *accuracy*: a turn can be labelled fast and
   wrong. Accuracy is not measured here and no accuracy claim is made.

Sub-conventions, stated because each is arbitrary and this project has been burned
by reporting one convention and asserting robustness:

- **Turn onset** — measured against **two independent references, reported side by
  side** (§4). Neither is privileged.
- **What counts as "a label"** — a **cluster id written to the local speaker
  timeline**, i.e. `record_local_speaker_segment` succeeded. Deliberately *not*
  the printed human name: naming depends on voice-library enrollment, which is a
  separate feature with a separate latency (D3). Choosing the printed name would
  make an un-enrolled speaker's latency infinite and hide the engine's behaviour.
- **A later correction does NOT reset the clock.** The clock stops at the first
  cluster assignment. Re-attribution (`acoustic_relabel_heal`, cluster merges)
  is a correctness event, not a latency event. Counting it would let a wrong-then-
  corrected label score *worse* than a label that was never corrected at all,
  which inverts the incentive. Corrections are reported separately (§5).
- **Overlap** — a turn counts as detected when an embedded run *overlaps* it
  (`a < turn_end && b > turn_start`). Strict containment was rejected: pyannote
  boundaries and vendor row boundaries do not coincide, so containment would
  score boundary disagreement as latency.

---

## 3. THE PIPELINE, READ FROM SOURCE

Live speaker labelling runs in **local-first** mode. Every hop from air to label:

| hop | code | behaviour |
|---|---|---|
| A. capture → tap | `turn_audio.rs::TurnAudioTap` | fed when audio drains to the STT uplink; tap clock == vendor segment clock |
| B. context scheduler | `embedding_worker.rs::spawn_local_context_scheduler` | polls every **50 ms** (`LOCAL_CONTEXT_SCHEDULER_POLL`), fires on a fixed **non-overlapping 4 s grid** (`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`) |
| C. enqueue | `live_transcript_buffer.rs::enqueue_local_context_at` | bounded queue `JOB_QUEUE_CAP = 64`, `try_send`, drops **silently** when full |
| D. worker dequeue | `embedding_worker.rs::worker_loop` | single thread, strict FIFO; in local-first mode jobs are deliberately **never** coalesced |
| E. extract + resample | `tap.extract_range_ms(end−cadence, end)` → `audio::resample_to_16k` | window is exactly one cadence period wide |
| F. segmentation | `segmentation.rs::speaker_turns` | runs **< MIN_TURN_SAMPLES (19_200 = 1.2 s) are discarded, not padded** |
| G. embedding | `embedder.rs::embed_turn_16k` | `MIN_EMBED_SAMPLES` 1.2 s + RMS ≥ −55 dBFS gate |
| H. attribution | `record_local_speaker_segment` → `attribute_segments_to_local_speakers_in_range` | re-points overlapping rows |
| I. UI | `emit_speaker_updated` / `emit_speaker_heal` | see §6 — one of these two is **suppressed entirely while live** |

**The structural consequence, derived before measuring anything:** the acoustic
window is `[context_end − 4 s, context_end]` on a **non-overlapping grid**. A
speaker is only embedded from a cell in which their contiguous single-speaker run
is ≥ 1.2 s. So if a turn begins in the **last 1.2 s of a cell, that cell yields
nothing for them** and they wait for the next one. For a uniformly distributed
onset this predicts latency in [1.2 s, 5.2 s] with expectation ≈ 3.2 s.

**Measured p50 was 3.23 s and max 5.18 s on one meeting** — the first-principles
prediction and the measurement agree. That is the strongest evidence that the grid,
not compute, is the mechanism.

---

## 4. INSTRUMENTATION

New file, `#[cfg(test)]` only, no production-path change:
`apps/desktop/src-tauri/src/speaker_engine/latency_probe.rs` (in the clone;
see §10 for the copy-back decision).

Two `#[ignore]`d tests:

- **`grid`** — replays the live 4 s cadence grid over a real recording through the
  **exact production seam**: native-rate i16 slice → real `audio::resample_to_16k`
  → real `PyannoteSegmenter::speaker_turns` → real `SpeakerEmbedder::embed_turn_16k`,
  with the same `start_ms + sample/16` arithmetic `embedding_worker` uses. Emits
  per-context wall time for **each hop separately** plus every kept run in absolute
  meeting ms.
- **`oracle`** — one pass of the existing `mask_runs_unfiltered` over the whole
  file for the onset reference.

Two properties worth stating explicitly, because the last latency number in this
project turned out to be an artifact of its instrument:

- **There is no log gate and no sampling floor.** Every context is emitted,
  including the ones that produce nothing.

  Why that matters here, stated precisely rather than by analogy to the earlier
  "median 5.0 s, n=6" gate artifact: the two shipped gates that could report
  anything about this path both fire only at **2000 ms** —
  `ARRIVAL_LAG_WARN_MS` (`live_transcript_buffer.rs:35`) and the caption-lag
  warning at `embedding_worker.rs:673`. **The speaker engine's own contribution
  (H2+H3 = 144 ms p50, 344 ms max) is entirely below both**, so no shipped log
  line would ever surface it. And the term that actually dominates — the 3.06 s
  of H1 grid wait — is *nothing running at all*, so no instrument anywhere could
  have reported it. That is why this metric had never been measured.

  (Those same 2 s gates *do* fire on the Demo Review meeting, but for the
  transcription lag of §5.5, not for speaker detection. Do not read a
  `[live-final]` line as a speaker-latency observation.)
- The single-threaded FIFO worker is **reconstructed exactly** —
  `ready(k) = max(context_end + poll, ready(k−1)) + compute(k)` — so queue backlog
  is derived from measured compute rather than assumed absent.

Models are loaded via `embedding_model_path()` / `segmentation_model_path()`,
never `ensure_*_available()`, so the harness cannot write into `~/.lumen/models`.

**Build fidelity.** `cargo test --release` **does not compile** in this crate —
`transcription/reconnect_injector.rs:180` calls a `#[cfg(debug_assertions)]`-gated
function. Pre-existing, not introduced here. All timings below are therefore
**debug**, which is also what the owner actually runs (`tauri dev`), so it is the
faithful comparison to his real meetings. A release build would only be faster,
which strengthens rather than weakens the conclusion. The machine was under
concurrent agent load (load avg ~9 on 15 cores) — again, only inflates compute.

Reference conventions for turn onset, **both reported, neither privileged**:

- **R1 — the owner's persisted transcript.** A turn = a maximal run of consecutive
  rows sharing a `speaker_id`; onset = that run's `start_ms`. Real user data. Carries
  the vendor's alignment error.
- **R2 — uncensored pyannote onsets.** From `mask_runs_unfiltered` over the whole
  file at 16.875 ms resolution, no grid, no 1.2 s floor. The same model's own view
  of when a voice starts. **Caveat that is load-bearing:** pyannote's local speaker
  indices are stable only *within* a 10 s window, so a run continuing across a
  boundary reads as a new onset. R2 is therefore an **upper bound on onset count**,
  and a **window-boundary-suppressed variant is reported alongside the raw one.**

---

## 5. RESULTS

### 5.1 Per-context compute — uncensored, every context

| meeting | resample p50 | pyannote p50 | embed p50 | **TOTAL p50** | p90 | p99 | max |
|---|---:|---:|---:|---:|---:|---:|---:|
| Sentrana (1190 s, 297 ctx) | 0.7 | 24.6 | 71.1 | **93.1** | 158.2 | 255.8 | 297.1 |
| Demo Review (2215 s, 553 ctx) | 0.7 | 21.1 | 74.9 | **96.4** | 112.6 | 253.8 | 298.5 |

All values ms. **Contexts whose compute exceeds the 4000 ms cadence: 0 / 850.**
The worker has ~40x headroom. pyannote RTF measured at **0.0022**.

### 5.2 Detection latency (D2) — the answer

Pooled over both of the owner's meetings, scheduler poll charged at its worst case
(50 ms):

| reference | n | p50 | p90 | p99 | max | min |
|---|---:|---:|---:|---:|---:|---:|
| **R1 transcript-turn onsets** | 191 | **3230.6** | **4554.2** | **5184.2** | **12293.7** | 181.0 |
| **R2 pyannote acoustic onsets** | 174 | 2941.0 | 4541.7 | 5518.9 | 5810.4 | 235.0 |

Per meeting (R1 / R2-non-boundary):

| meeting | n | p50 | p90 | p99 | max | turns never covered |
|---|---:|---:|---:|---:|---:|---|
| Sentrana R1 | 95 | 3151.8 | 4497.4 | 5176.9 | 5179.6 | 11/106 |
| Sentrana R2 | 84 | 3296.6 | 4778.9 | 5575.6 | 5810.4 | 48/132 |
| Demo Review R1 | 96 | 3477.4 | 4736.0 | 5579.6 | 12293.7 | 6/102 |
| Demo Review R2 | 90 | 2737.4 | 4478.1 | 4975.4 | 5207.4 | 47/137 |

The two references agree on p50 within ~300 ms and on p90 within ~13 ms. **The
single R1 max of 12.29 s is one turn** whose speaker had no ≥1.2 s single-speaker
run for three consecutive grid cells; every other observation is ≤ 5.9 s.

### 5.3 Per-hop decomposition — this is the actionable part

Same 191 turns, additive, sums to the measured total:

| hop | p50 | p90 | p99 | max | **share of p50** |
|---|---:|---:|---:|---:|---:|
| **H1 cadence-grid wait** | **3060.0** | 4400.0 | 5028.0 | 12140.0 | **94.7%** |
| H2 scheduler poll granularity | 50.0 | 50.0 | 50.0 | 50.0 | 1.5% |
| H3 worker compute | 93.7 | 133.9 | 220.1 | 293.6 | 2.9% |
| **H4 queue backlog** | **0.0** | **0.0** | **0.0** | **0.0** | **0.0%** |

Sum of p50 hops 3203.7 ms vs measured p50 3230.6 ms.

### 5.4 Independent tier-1 cross-check from the owner's real database

This was **not** calibrated against the replay and uses a completely different
observable: `speaker.created_at` (wall clock) minus `meeting.started_at`, for the
owner's two real meetings.

**`(created_at − started_at) mod 4000` for the clusters created on-grid:**
76, 87, 87, 90, 98, 103, 107, 109, 112, 118, 119, 119, 127, 127, 135, 138, 139,
142, 151, 154, 160, 172 ms.

Every one of these is a multiple of the 4 s cadence **plus 76–172 ms**. That is:

1. **direct proof from the owner's real meetings that the 4 s grid governs when
   speaker identity lands**, and
2. an independent measurement of end-to-end per-context work — extract, resample,
   pyannote, embed, cluster, DB insert — of **76–172 ms**, against the replay's
   p50 93–96 ms / p90 113–158 ms. Two unrelated methods, same answer.

The clusters that are *not* on-grid (offsets 650, 1607, 1926, 1969, 1983, 2498,
2551, 2628, 2852, 2886, 3129, 3533, 3917, 3932 ms) are the **LUM-0163 off-grid
vendor-final contexts** that HEAD still enqueues on top of the grid — visible in
his real data, and already fixed in the uncommitted working tree.

**First-appearance latency for the named (voice-library) speakers**, computed as
`created_at_offset − min(start_ms of rows ultimately attributed to that cluster)`:

| meeting | speaker | latency |
|---|---|---:|
| Demo Review | Everett | 3986 ms |
| Demo Review | Ariful | 3267 ms |
| Demo Review | Numan | 3759 ms |
| Demo Review | **Zawad** | **150 586 ms** |
| Sentrana | Numan (1-row cluster) | 2999 ms |
| Sentrana | Imran | 2489 ms |
| Sentrana | Abheek | 2827 ms |

Six of seven sit in the 2.5–4.0 s band the replay predicts. **Zawad at 150.6 s is
a real and severe outlier** and is *not* a latency-mechanism result — it is a
backfill: the cluster did not exist while he spoke, and 150 s of his speech was
re-attributed to him afterwards. **Caveat, stated because it limits the metric:**
this quantity is contaminated by later re-attribution in both directions — two
clusters score *negative* (−866 620 ms, −5 588 ms) because rows they originally
owned were moved away. Treat the named-speaker column as indicative, not as the
distribution; §5.2 is the distribution.

### 5.5 D1 — why "label on screen" is a different, much larger number

Per-row, from `transcript_segment.speaker_updated_at − started_at − start_ms`
(real user data; `created_at` verified to be the **live commit clock**, not the
bulk write at stop — 995 distinct values spanning 7.9 s → 2230 s):

| meeting | D1 p50 | D1 p90 | D1 p99 | of which row **text** commit p50 |
|---|---:|---:|---:|---:|
| Demo Review | 77 472 | 148 643 | 297 135 | **76 507** |
| Sentrana | 4 339 | 6 928 | 813 586 | 2 188 |

The Demo Review meeting's p50 **76.5 s text commit** independently reproduces the
handoff's recorded LUM-0090 figure (median 74.6 s, peak 167.2 s) on the same
meeting, from a different observable. **On that meeting the speaker engine
contributes ~1 s to a 77 s user-visible delay.** Anyone quoting D1 as "speaker
detection latency" would be measuring the transcription defect.

Extra wait the label adds *beyond* the row's own commit:

| meeting | label ready **at** commit | p50 | p90 | p99 (excl. stop-time heals) |
|---|---:|---:|---:|---:|
| Demo Review | 866/938 = **92.3%** | 0 | 0 | 5 674 ms |
| Sentrana | 229/401 = **57.1%** | 0 | 2 406 ms | 6 210 ms |

Correction traffic (does **not** count against latency, per §2): only
`acoustic_relabel_heal` 23/1002 and 2/459 rows; `finalize_adjacent` 11 and 10.

---

## 6. WHAT I DID **NOT** MEASURE — do not assume these

1. **The UI render hop (I in §3) is unmeasured.** No screen sampling was done. But
   one property was read from source and matters: `useTranscript.ts:535` **drops
   `speaker-updated` entirely while live** (`if (store.activeRefcount > 0) return`).
   Only `speaker-heal` (emitted solely when `reassigned > 0`) forces a live
   refresh. Rows born with a label carry it in their own `transcript-segment`
   event, so the common path needs no extra hop — but a first-ever label for an
   already-rendered row that did *not* trigger a heal has no measured render path.
2. **D3 (`Identifying…` → `Speaker N`/name) is not measured.** It needs the
   provisional→durable promotion rule, which I did not instrument.
3. **Attribution accuracy.** 11/106 and 6/102 R1 turns were never covered by any
   embedded run, and 47–52 of the R2 onsets were never covered. Those are
   *coverage* failures, not latency, and they are excluded from the latency n
   rather than counted as infinite. Do not read them as an accuracy figure.
4. **Release-build timing** — blocked by the pre-existing compile error in §4.
5. **Anything at a cadence other than 4 s.** The harness takes
   `LUMEN_W51_CADENCE_MS` but only 4000 was run.
6. **Multi-speaker overlap onsets.** Runs with popcount ≥ 2 are excluded by
   `speaker_turns` by construction.

---

## 7. WHAT DOMINATES, AND IS IT FIXABLE

**Dominant term: the fixed, non-overlapping 4 s acoustic cadence grid — 94.7% of
p50.** Not compute (2.9%), not the queue (0.0%), and not — as the prior was —
primarily the 1.2 s embedding floor.

The 1.2 s floor's role is real but **secondary and structural**: it sets the
distribution's lower bound (min observed 181 ms is a turn already in progress when
a cell closed) and it is what makes an onset in the final 1.2 s of a cell wait a
whole extra cell. **The prior that the floor is the answer is not supported. Do
not lower `MIN_EMBED_SAMPLES` on the strength of this report** — that is an
accuracy lever with a recorded regression, and it is not where the time goes.

**It is fixable, and cheaply, because the budget is enormous:** the worker spends
~96 ms per 4 s of audio. That is **~2.4% duty cycle, ~40x headroom.** Concretely,
in rough order of value per unit of risk (none of these are implemented or
measured — this report is measurement only, per the brief):

1. **Overlap the grid** (e.g. 4 s window advancing every 1 s). Directly attacks H1.
   At 4x the context rate the duty cycle is still only ~10%. Expected p50 → ~1 s.
2. **Emit at the moment the floor is satisfied** rather than at the cell boundary —
   a turn that has already accumulated 1.2 s does not need to wait for cell close.
3. **Land LUM-0163's sibling insight in reverse:** the off-grid vendor-final
   contexts that LUM-0163 removes were, accidentally, *reducing* latency for the
   turns they covered (the 14 off-grid clusters in §5.4). Removing them without
   adding overlap will make D2 slightly *worse*. **This is a regression risk in
   already-written, uncommitted code and it should be measured with this harness
   before it lands.**
4. Do **not** spend effort on inference speed, threading, or queue depth. All three
   are measured at zero cost here.

---

## 8. REPRODUCE

```
LUMEN_W51_WAV=<meeting.wav> LUMEN_W51_OUT=<grid.jsonl> \
  cargo test --bin lumen speaker_engine::latency_probe::grid -- --ignored --nocapture
LUMEN_W51_WAV=<meeting.wav> LUMEN_W51_ORACLE_OUT=<oracle.jsonl> \
  cargo test --bin lumen speaker_engine::latency_probe::oracle -- --ignored --nocapture
python3 <scratchpad>/w51/analyze.py <meeting-id-prefix> <wav-basename>
```

Gate lines (read from `test result:`, never an exit code) — all four runs:
`test result: ok. 1 passed; 0 failed; 0 ignored`.

---

## 9. ISOLATION VERIFICATION

- All builds/runs in the clone. **No file under `apps/desktop/src-tauri/src/` in
  the owner's working tree was written**, so his `tauri dev` watcher (PID 62306)
  was never triggered by me.
- `~/.lumen` read-only throughout: recordings decrypted with a scratchpad-local
  script that **refuses to write inside `~/.lumen`**; DB copied out before any
  query; models opened via path accessors, never `ensure_*` (which can write).
- No git state-changing command was run. `git archive` / `git diff` / `git show`
  only.
- No server started; no port bound.
- Baseline re-verified at the end — see the final section appended below.

---

## 10. COPY-BACK PROPOSAL (not done — owner decision requested)

One file is worth keeping:
`apps/desktop/src-tauri/src/speaker_engine/latency_probe.rs` (+ two lines
registering it in `speaker_engine/mod.rs`). It is `#[cfg(test)]`-only and both
tests are `#[ignore]`d, so it cannot affect a product build or CI timing.

**It has NOT been copied into the owner's tree**, because writing under
`src-tauri/src/` rebuilds and relaunches his live app (LUM-0179, five prior
collisions). Requesting explicit approval and a moment when his watcher is
stopped.
