# LUM-0192 — Short turns never get a speaker

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-08-09
**Issue:** #253
**Landed:**
**Related:** LUM-0091 (a new speaker's first seconds go to the previous speaker), LUM-0119
(speaker-diarization regression harness), LUM-0161 (short rows attributed by a rule measured at
0.20% correct), LUM-0163 (off-grid context duplication), LUM-0191 (live caption reflow)

## Problem

In a real meeting a large share of turns are short: "yeah", "agreed", a one-line question, a
correction. Those turns are the ones that show **Unknown speaker**, and they keep showing it for
the whole meeting. Longer turns are named, so the transcript ends up half-attributed. Naming also
arrives late — several seconds after the person started talking.

There are three separate causes, and the first one is measured.

**1. Segmentation drops short turns before anything can identify them.**

`apps/desktop/src-tauri/src/speaker_engine/segmentation.rs` runs pyannote over
**non-overlapping** 10 s windows (`win_start += WINDOW_SAMPLES`) and then discards any
single-speaker run shorter than `MIN_TURN_SAMPLES` (1.2 s). A turn that straddles a window edge is
cut into two pieces, and each piece can fall under the floor and be dropped entirely.

Measured on a meeting-shaped labelled fixture (`scripts/der-meeting-turn-benchmark.sh`: 30 turns
across four checksum-pinned LibriSpeech readers, a third of them under two seconds, short pauses
between turns, exact ground truth), current `main` behaviour leaves **21.76% of all reference
speech attributed to nobody** and embeds only 27 of the turns present.

On the narrower two-speaker alternation fixture
(`scripts/der-shortturn-benchmark.sh`, two checksum-pinned LibriSpeech readers, exact ground
truth), the same defect is visible as turn loss:

| turn length | reference turns | turns the pipeline recovered | pipeline B³-F1 | zero-collar DER |
| --- | --- | --- | --- | --- |
| 1.5 s | 10 | 4 | 0.769 | 60.40% |
| 2.0 s | 10 | 3 | 0.800 | 51.57% |
| 3.0 s | 10 | 10 | 1.000 | 34.80% |
| 5.0 s | 15 | 15 | 1.000 | 40.43% |

Clustering itself is not the problem: given ideal segments the same fixture scores B³-F1 1.000.
At 2 s turns the pipeline recovers **3 of 10** real turns. Everything it loses is speech that can
never be attributed, because no embedding is ever produced for it.

**2. A cluster needs 5–8 seconds of speech before it is allowed to have a name.**

`apps/desktop/src-tauri/src/live_transcript_buffer.rs` marks a local acoustic cluster
`provisional` unless it clears one of:

- `MIN_CONFIRMED_LOCAL_SPEECH_MS` (5 s) **and** `MIN_CONFIRMED_LOCAL_FINALS` (3 finals), or
- two independently substantial finals, or
- `MIN_SUSTAINED_LOCAL_SPEECH_MS` (8 s) of contiguous speech.

`buildSpeakerNameMap` in `apps/desktop/src/hooks/useSpeakers.ts` maps every provisional cluster to
the shared `Unknown speaker` label. So a person who only ever speaks in short bursts is never
promoted and never named — not late, but never.

The gate exists for a good reason (LUM-0128/0129: a provisional acoustic cluster is not proof of a
new person, and numbering it invents a participant). The defect is that the same gate is applied to
two different questions: *may this evidence create a new person?* and *may this evidence be
attributed to a person who already exists?* Only the first needs to be strict.

**3. Time-to-first-name is bounded below by the context cadence.**

Local acoustic contexts are scheduled on an audio clock at `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`
(4 s). No acoustic evidence exists for a speaker's first words until the first context covering
them completes, so the first ~4 s of any new speaker is unattributed by construction, and the live
partial resolves through `local_speaker_at` to `None`.

## Goals

- Short turns (down to about 1 s of speech) are attributed to the right existing person.
- Attribution of a returning, already-known speaker is visible within roughly one turn, not after
  5–8 s.
- The "Unknown speaker" rate on a labelled multi-speaker fixture drops substantially, and is
  measured rather than asserted.
- No new phantom participants: creating a *new* durable person keeps a strict evidence bar.
- Normal-turn accuracy does not regress: the existing LibriSpeech and AMI harness bounds still
  pass.

## Non-goals

- Replacing the embedding or segmentation model.
- Voice-library enrollment and cross-meeting recognition changes.
- Live caption layout and reflow — that is LUM-0191.
- Overlapped-speech separation.

## Scope

In scope:

- `apps/desktop/src-tauri/src/speaker_engine/segmentation.rs`
- `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs`
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs`
- `apps/desktop/src/hooks/useSpeakers.ts` and `apps/desktop/src/lib/speakerDisplay.ts` only where
  the promotion split above requires it
- `scripts/der-shortturn-benchmark.sh` as the measurement of record

Out of scope: vendor adapters, cloud routing, the recap and Assistant paths.

## Implementation plan

1. **Recover short turns in segmentation.** Stop discarding a short single-speaker run outright:
   embed it from a window padded out to the floor while the turn keeps only the speech pyannote
   found. (A shorter sliding-window hop was also considered and **not** implemented — tracing the
   two-second fixture showed pyannote *merges* those turns rather than cutting them at window
   edges, so a smaller hop would have cost inference time for nothing.)
2. **Separate the two questions.** Keep the strict evidence bar for *creating* a durable person.
   Allow a short turn whose embedding matches an already-confirmed cluster above the existing
   acoustic match threshold to be attributed to that person immediately, without needing its own
   promotion.
3. **Shorten time-to-first-evidence.** Schedule an earlier first context for a newly detected
   voice so the first turn is not held hostage to the 4 s grid, while keeping the steady-state
   cadence and the LUM-0163 non-overlapping-grid guarantee intact.
4. **Re-measure after each step.** `der-shortturn-benchmark.sh` at 1.5 s / 2 s / 3 s, plus
   `speaker-harness.sh` both legs, after every change. A step that improves short turns but
   regresses either harness leg is reverted, not tuned around.

## Data model / migrations

None expected. If promotion state needs to be persisted differently, it is added here before
implementation.

## Acceptance criteria

1. On a meeting-shaped labelled fixture, the share of reference speech the pipeline attributes
   to nobody — the "Unknown speaker" rate — is at most **15%**, against the measured 21.76%
   baseline. Measured by `scripts/der-meeting-turn-benchmark.sh` as `miss%`, scoring the spans
   the product attributes rather than the windows it embeds.
2. `scripts/speaker-harness.sh` passes both legs within the existing bounds
   (`NSPK_DER_MAX` 0.20 / `NSPK_B3F1_MIN` 0.93; `AMI_DER_MAX` 0.38 / `AMI_B3F1_MIN` 0.90), and
   neither leg's DER regresses against its recorded baseline.
3. Wrong-speaker attribution (`conf%`) on the meeting fixture does not grow by more than 2
   points against the 1.08% baseline. Recovering a turn is only worth it if the recovered
   attribution is usually right.
4. A short turn from an already-confirmed speaker is attributed to that speaker in the live
   replay harness, with a regression test that fails before the change.
5. The live replay harness's visible-unidentified rate is recorded here, before and after, using
   `LUMEN_LIVE_REPLAY_MAX_VISIBLE_UNKNOWN_RATE` as the gate.
6. No new durable speaker is created from evidence that would not have created one before.

> **Criterion 1 was rewritten twice on 2026-07-31, and both reasons matter.** It originally demanded
> that `der-shortturn-benchmark.sh 2.0 10` recover 8 of its 10 turns. Tracing that fixture showed
> the pipeline is not dropping those turns — pyannote is *merging* them, emitting a single
> "one speaker" run across 5.55 s of speaker A and 4.00 s of speaker B. That is a limit of the
> segmentation model on constant two-second alternation of two similar read-speech voices with no
> pauses, not something the surrounding pipeline can repair. Measuring against a target the
> evidence says is unreachable would have meant either tuning to a synthetic shape the product
> never sees, or quietly declaring failure. The meeting-shaped fixture replaced it because it is
> both representative and directly readable as the thing the owner reports.
>
> It was then re-based a second time, after independent review found that the first version of
> that fixture drifted (see the note below) and that the harness scored padded windows rather
> than attributed spans. The 39.50% baseline it originally quoted was an artifact of both faults;
> 21.76% is the corrected figure, and the target moved with it.

## Verification

- `scripts/der-shortturn-benchmark.sh 1.5 10`, `2.0 10`, `3.0 10`
- `scripts/speaker-harness.sh` (both legs)
- `cargo test` speaker-engine suites in `apps/desktop/src-tauri`
- `pnpm verify` before publication

## Risks / edge cases

- Padding a short run pulls in neighbouring audio, which can blend two voices. The padding must
  refuse when the neighbouring frames are not silence or the same local speaker, and the AMI leg
  is the guard against that going wrong on natural meetings.
- A shorter segmentation hop costs more inference per second of audio. Measure the added cost on
  the live path before shipping it; the live path must stay real-time on the slowest supported
  machine.
- Relaxing attribution for existing speakers must not become a back door to relaxing creation of
  new ones — criterion 6 exists to catch that.

## Notes / updates

- 2026-07-31 — Opened with the measured baseline table above. Capabilities selected: the
  repository's own DER harnesses supplied the evidence; no skill or delegated agent was needed for
  the audit. Independent review is delegated to a separate reviewer context at the publication
  boundary, per `.plumbline/core/70-verification.md`.

- 2026-07-31 — **Short-turn recovery implemented, then corrected after independent review.**

  A single-speaker run shorter than the 1.2 s embedding floor is no longer thrown away. It is
  embedded from a window grown out to the floor, while the turn still owns only the speech
  pyannote actually found. The window grows into frames pyannote marked as silence or as the same
  speaker and stops at anyone else's voice. When there is no clean audio to borrow — a run against
  a 10 s window edge, or an interjection with another voice on both sides, which is the case this
  exists for — it pads symmetrically anyway rather than refusing, because a dropped turn is a
  guaranteed "Unknown speaker" row while a padded one gets a vote that is usually right.

  What makes that safe is a second rule, not the padding itself: **a padded turn may recognise an
  existing voice but may never originate a new one**
  (`SpeakerEngine::attribute_turn_to_known_voice`). The asymmetry is the point — a wrong match
  mislabels one row, a wrong new cluster invents a participant who was never in the meeting and
  then attracts more rows. Without this rule the live replay grew a fifth acoustic hypothesis and
  left two rows unattributed; with it, the replay is back to four hypotheses and zero unknown rows
  while keeping the whole coverage gain.

  Files: `apps/desktop/src-tauri/src/speaker_engine/segmentation.rs` (`SpeakerTurn`,
  `speaker_turn_spans`, `embedding_window`), `speaker_engine/mod.rs`
  (`attribute_turn_to_known_voice`), `live_transcript_buffer.rs` (passthrough), and
  `speaker_engine/embedding_worker.rs` (embeds the window, records the true span, routes padded
  turns to match-only attribution, and ranks the dominant sub-turn by owned speech).

  **Measured, every number from a command run in this working tree.** Meeting-shaped fixture,
  scoring the spans the product actually attributes:

  | metric | before (`e44b59f`) | after |
  | --- | --- | --- |
  | turns embedded | 27 | 38 |
  | **miss% — the "Unknown speaker" rate** | **21.76%** | **11.71%** |
  | conf% — wrong speaker | 1.08% | 1.08% |
  | false-alarm% | 1.79% | 2.08% |
  | zero-collar DER | 24.63% | **14.87%** |
  | pipeline B³-F1 | 1.000 | 1.000 |

  Live local-first replay of the same fixture through the production worker:

  | | before (`e44b59f`) | after |
  | --- | --- | --- |
  | rows showing "Unknown speaker" | 0/30 | 0/30 |
  | durable speakers vs truth | 4 vs 4 | 4 vs 4 |
  | local acoustic hypotheses | 4 | 4 |
  | turns embedded | 28 | 28 |

  **What this means in the app.** Half the speech that the engine previously could not attribute
  at all now has an owner, wrong-speaker attribution did not move, and no phantom participant
  appears. On this fixture the visible unknown-row count was already zero before the change — the
  four speakers each talk enough for the rolling 4 s contexts to cover them — so the replay
  measures "did not regress" rather than "improved". The coverage gain is what will show on a
  meeting where somebody only ever speaks briefly.

  **Two corrections to earlier evidence in this ticket, both found by independent review.** The
  first version of this fixture asked ffmpeg for audio past the end of an 8 s excerpt; ffmpeg
  returned short files while the truth JSON recorded the full nominal length, so the reference
  drifted up to 7.1 s and 101.2 s of audio was scored against 108.3 s of "truth". And the offline
  harness scored the padded embedding window rather than the span the product attributes, which
  credited coverage the product never claims and marked padded interjections correct when the
  product would show them under the neighbour's name. Both are fixed — the script now takes every
  turn's length from the file it wrote and refuses to score if the built audio and the truth
  disagree, and `evaluate_pipeline_der_with_spans` embeds the window while scoring the span. Every
  number above is from after those fixes. The numbers first recorded here (39.50% → 21.47% miss,
  conf% rising 3.4 points) were measured through both faults and are withdrawn.

  Release gates, re-measured with the corrected scoring — `scripts/speaker-harness.sh` **PASS**
  on both legs:

  | leg | metric | recorded baseline | now |
  | --- | --- | --- | --- |
  | LibriSpeech 20-speaker | DER | 15.95% | **14.37%** |
  | | pipeline B³-F1 (bound 0.93) | 0.980 | 0.967 |
  | AMI ES2004a 720–840 s | DER | 32.78% | **27.65%** |
  | | pipeline B³-F1 (bound 0.90) | 0.934 | 0.905 |

  Two-speaker alternation legs, same scoring on both sides (`HEAD` has no padding, so its embed
  window and its span are identical and the comparison is like-for-like):

  | turn length | turns before → after | B³-F1 before → after | DER before → after |
  | --- | --- | --- | --- |
  | 1.5 s | 4 → 5 | 0.769 → 0.810 | 60.40% → 53.22% |
  | 2.0 s | 3 → 3 | 0.800 → 0.800 | 51.57% → 51.57% |
  | 3.0 s | 10 → 13 | 1.000 → 1.000 | 34.80% → 25.17% |
  | 5.0 s | 15 → 25 | 1.000 → 1.000 | 40.43% → 21.19% |

  **The one number to keep watching.** AMI pipeline B³-F1 is 0.905 against a 0.90 floor — a 0.005
  margin. Its DER improved by 5 points, so the leg is healthier overall, but that margin is thin
  enough that a small change could break the gate. If it moves the wrong way the answer is to
  require a higher cosine before a padded turn may claim a span, not to lower the bound.

  - 2026-07-31 — **Validated end to end against real vendors, live.**

    `apps/desktop/src-tauri/src/transcription/live_vendor_session.rs` starts the production
    streamer through the same `TranscriptionHandle` the app uses, against the real vendor endpoint,
    feeding 45 s of the labelled four-reader fixture into a real `AudioRingBuffer` at true realtime
    pace, with the real acoustic tap, the real `LiveTranscriptBuffer`, the real embedding worker and
    the real local-context scheduler behind it. What comes out is the transcript the product would
    have shown.

    | vendor | rows | unattributed rows | speakers found |
    | --- | --- | --- | --- |
    | Speechmatics | 61 | **0** | **4 / 4** |
    | Soniox | 15 | **0** | **4 / 4** |
    | ElevenLabs | 4 | **0** | 3 / 4 |

    Zero unattributed rows on every vendor, and the correct speaker count on the two that commit
    rows at a normal rate. ElevenLabs commits on detected pauses and produced only four rows for
    45 s of near-continuous speech, so one participant never got a row to be attributed — a
    consequence of commit granularity on this fixture, not of attribution.

    **A caution worth recording.** The first run of this harness reported
    `unattributed=15, durable_speakers=0/4`, which reads as a catastrophic product failure. It was
    the harness: production also calls `spawn_embedding_worker` and `spawn_local_context_scheduler`
    when a recording starts, and the harness did neither, so the acoustic engine never ran. Checking
    the production wiring before believing the number is what separated a harness bug from a
    release blocker.

  **Still open.** Criteria 4, 5 and 6 are partly addressed: the replay demonstrates no new durable
  speaker and a zero unknown-row rate, but there is no dedicated regression test yet for a short
  turn from an already-confirmed speaker, and no fixture where a participant speaks only briefly —
  which is the case the whole change is for.

## 2026-08-09 — autonomous repair-forward resume

This ticket is being resumed together with LUM-0191 and LUM-0193 because the current evidence says
their remaining failures meet at row ownership: the engine or vendor may have evidence for a short
interjection, but the caption path currently chooses a neighbour without consulting that evidence.

The completion target is observable and cross-vendor: a short participant whose words are present
in ASR gets a separate, correctly owned row when speaker evidence supports it; a truly unresolved
fragment stays explicitly unresolved instead of silently taking another person's identity; a
continuous speaker does not shatter into repeated headers; no phantom participant is promoted; and
the result is verified on fresh Soniox, Speechmatics and ElevenLabs captures plus the registered
brief-speaker and AMI fixtures. The prior experimental tree is not accepted: it left interjection
row recall at 0/2, 0/2 and 0/1 and raised worst Unknown-speaker dwell from 1.68 s to 100.08 s.

Scope and privacy assumptions match LUM-0191's 2026-08-09 brief. Private meeting stores remain
read-only diagnostics; scored audio comes from the registered public fixture catalogue and each
native replay uses a fresh disposable data root.

Capabilities selected before implementation: `agentic-engineering`, `ai-regression-testing`,
read-only exploration, a separate planner, scoped implementers, independent correctness and
security/privacy review, and an independent verifier. `agent-eval` was inspected and rejected as
irrelevant to product speech quality.

## 2026-08-13 — a change-point splitter for merged runs: measured, rejected, reverted

**Verdict: it trades. It did not land, and the product code was reverted.** The measurements are
kept here so nobody re-treads the same ground, and because the approach is close enough to right
that the next attempt should start from these numbers rather than from scratch.

### What was tried

The 2.0 s alternation failure is merged turns, not dropped ones: pyannote returns a run it calls
single-speaker that in fact holds two people, and every layer above segmentation then has one
audio span, one embedding and one identity to work with. Nothing above the engine can undo that.

The experiment inserted a change-point splitter between `turns_from_masks` and the `Ok(turns)`
return in `speaker_engine/segmentation.rs`, so it applied to the live worker, the vendor boundary
job and all three benchmark scripts identically. It slid 1.2 s probes across each run at a 0.6 s
hop, scored each candidate boundary as the cosine distance between the 1.2 s ending there and the
1.2 s starting there, took the strongest candidates, then re-confirmed them against the whole
pieces. Two fitted constants: minimum distance 0.60, minimum cuts 2 (a lone cut was refused).

### It does exactly what it claims on the target case

`scripts/der-shortturn-benchmark.sh 2.0 10`, at the shipped clustering threshold 0.40. "Before" is
the same binary with the splitter disabled, re-measured here rather than quoted.

| | turns → embedded | B³-F1 | DER% | miss% | FA% | conf% | purity | clusters |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| before | 3 → 3 | 0.714 | 52.24 | 8.03 | 0.00 | 44.21 | 0.667 | 1 |
| after | 9 → 9 | 0.822 | 25.90 | 8.03 | 0.00 | 17.87 | 0.889 | 2 |

Wrong-speaker time — one participant's words rendered under another participant's name, which is
the reported defect — falls from 44.21% to 17.87%. Miss stays at 8.03% and false alarm at 0.00%,
so nothing was dropped and no speech was invented. The 9.55 s run that had held two voices across
four true speaker changes came apart into five pieces, each dominated by one voice. A second
merged run, holding roughly two seconds of each speaker, was left whole because it yielded only
one candidate cut and the minimum-cuts rule refused it.

The other three alternation rows did not move at all: 1.5 s stayed 5 turns / 0.810 / 53.22%,
3.0 s stayed 13 turns / 1.000 / 25.17%, 5.0 s stayed 36 turns / 1.000 / 20.35%.

### The release gate is untouched — not "within tolerance", identical

`scripts/speaker-harness.sh` **PASS** on both legs, and every figure is the same before and after,
because zero cuts survived on either leg.

| leg | turns before → after | best B³-F1 before → after | best DER% before → after | bound | verdict |
| --- | --- | --- | --- | --- | --- |
| LibriSpeech 20-speaker | 41 → 41 | 0.967 → 0.967 @ 0.50 | 14.37 → 14.37 @ 0.50 | B³-F1 ≥ 0.93, DER ≤ 0.20 | PASS |
| AMI ES2004a 720–840 s | 35 → 35 | 0.905 → 0.905 @ 0.40 | 27.65 → 27.65 @ 0.40 | B³-F1 ≥ 0.90, DER ≤ 0.38 | PASS |

The thin 0.005 AMI margin was not spent. That is the one genuinely good result here.

### And this is why it does not land: it over-splits a single speaker

`scripts/der-meeting-turn-benchmark.sh`, profile `balanced` — 30 turns, four speakers, 108.3 s,
ten turns under two seconds. At the shipped threshold 0.40:

| | turns | clusters | B³-F1 | purity | DER% | miss% | FA% | conf% |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| before | 38 | 4 | 1.000 | 1.000 | 14.87 | 11.71 | 2.08 | 1.08 |
| after | 41 | **5** | **0.978** | 1.000 | **15.07** | 11.71 | 2.08 | **1.29** |

Profile `brief-speaker` is identical before and after: 32 turns, B³-F1 1.000, DER 18.10%.

The per-turn trace names the fault precisely. One run in the balanced fixture spans about six and
a half seconds and genuinely holds two people — the second speaker's contribution inside it is
0.80 s. The splitter cut that run into four pieces. The third piece is the short contribution,
isolated to within 0.2 s of truth, which is the behaviour the whole change is for. The first two
pieces are 1.2 s each and both lie **entirely inside the other speaker's own continuous speech**.
Those two spurious cuts are what produced the fifth cluster in a four-person call.

The cost is not theoretical and it is not only B-cubed: wrong-speaker time went **up**, 1.08% to
1.29%. On this fixture the splitter's extra cuts did not buy correct attribution, they spent it.
A phantom fifth participant in a four-person call is the *other* failure this ticket family is
chartered against, and it is the second thing the reader has reported. Fixing the merge by
introducing a split is not a fix; it is a swap.

### Everything else that was measured

| suite | before | after |
| --- | --- | --- |
| Rust, `cargo test --bin lumen -- --test-threads=1` | 1286 passed, 0 failed, 39 ignored | 1299 passed, 0 failed, 39 ignored |
| Desktop, `pnpm exec vitest run` | 18 failed, 1577 passed, 13 skipped (1608) | 18 failed, 1577 passed, 13 skipped (1608) |
| Rendered-row gate, `src/lib/meetingRowTruth.test.ts` | 9 failed, 21 passed, 4 skipped (34) | 9 failed, 21 passed, 4 skipped (34) |

The rendered-row gate is worth a sentence of its own, because it is the natural place to look for
over-splitting and it cannot see this one. It replays committed vendor captures through the
TypeScript row-building path and never runs the Rust segmenter, so it returns byte-identical
results with and without the splitter — the same rendered row counts (15, 39 and 19 across the
three vendors), the same impure-row counts (5, 0 and 3) and the same nine pre-existing failures.
It was already red before this experiment and is red in exactly the same way after. Any future
segmentation change needs an over-split gate that actually runs the segmenter; the meeting-turn
benchmark's cluster count is currently the only thing that caught this.

### Notes for whoever picks this up next

- **The idea is sound; the discriminator is not.** The splitter finds real handovers. What it
  cannot do is tell a real handover from one speaker's own phonetic variation over 1.2 s of audio.
  The minimum-cuts rule was a proxy for that discrimination and it is fitted to two observations.
- **Permissive settings are tempting and unshippable.** Allowing lone cuts fixes the 2.0 s row
  completely (B³-F1 1.000, DER 16.90%) and costs the LibriSpeech gate leg 0.050 B³-F1, which is a
  fail. Lowering the distance threshold to 0.50 also fails that leg. Both edges are measured.
- **A global before/after mean cannot see this defect.** The merged runs are alternation, so the
  mean of everything before a candidate boundary and the mean of everything after it are the same
  mixture of the same two voices, and the distance is near zero at every candidate.
- **`scripts/der-real-benchmark.sh` and `scripts/diarization-benchmark.sh` were never run** on this
  experiment. The shortturn script's own header requires both before any segmentation change is
  believed. They are still owed by any successor attempt.
- **Real-time cost was never measured.** The per-run bound was derived and unit-asserted at most
  30 extra embedder calls per run, zero for a run under 2.4 s, but no throughput run was done.
- The 5.0 s alternation row measures 36 turns / DER 20.35% on this tree, against the 25 turns /
  21.19% recorded above under the 2026-07-31 entry. The other three rows match that entry exactly.
  Nobody has explained the difference, so treat the 5.0 s row as an unreliable regression anchor
  until someone does.

## 2026-08-13 — the over-split gate: a machine now fails on a phantom participant

**What was missing.** Nothing in this repository asserted that the pipeline reports no more people
than are in the room. The rejected splitter above cost a fifth participant in a four-person call,
and finding that cost took a hand-read per-turn trace: DER moved 0.20 points, B³-F1 0.022, and no
bound was watching either. A regression that split every sentence reached a reader earlier this
week for the same reason — it shipped on an argument with nothing measuring it.

**What was built.** `apps/desktop/src-tauri/src/speaker_engine/der_eval.rs`:

- Every pipeline sweep now prints one watched line at the shipped clustering threshold:
  `=> OVER-SPLIT WATCH: clusters N vs truth roster M => spurious K`, with a trailing marker when
  `N > M`. This is a report, printed on every run, in every harness, including the release gate.
- `oversplit_gate_verdict` turns that number into a failure when `N > M`, and names both counts and
  the difference in the message. It is opt-in via `LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1`, because it is
  only honest where the reference lists every voice in the audio. Requested-but-unscoreable is a
  loud failure, matching the DER gate's rule, not a quiet pass.
- Fewer clusters than people is deliberately **not** asserted. That is the opposite failure, DER's
  confusion term already punishes it, and it is what the rest of this ticket is trying to fix; a
  gate that pushed against it would pressure the next change toward cutting more.

**Where it is wired.** `scripts/der-meeting-turn-benchmark.sh` and `scripts/der-shortturn-benchmark.sh`
set the assertion — both build their audio turn by turn from a fixed set of checksum-pinned
readers, so their roster is complete by construction. `scripts/speaker-harness.sh` is untouched:
its bounds are owner-set, and its AMI leg scores a window of a natural meeting whose truth cannot
promise to name everyone audible in it. It gains the watched line and nothing else.

**Green on the current tree** (the splitter is reverted, so no over-split exists today):

| run | turns → embedded | clusters @0.40 | truth roster | spurious | verdict |
| --- | --- | --- | --- | --- | --- |
| meeting-turn, `balanced` | 38 → 38 | 4 | 4 | 0 | gate PASS |
| meeting-turn, `brief-speaker` | 32 → 32 | 4 | 4 | 0 | gate PASS |
| shortturn 1.5 s × 10 | 5 → 5 | 1 | 2 | 0 | gate PASS |
| shortturn 2.0 s × 10 | 3 → 3 | 1 | 2 | 0 | gate PASS |
| shortturn 3.0 s × 10 | 13 → 13 | 2 | 2 | 0 | gate PASS |
| shortturn 5.0 s × 10 | 25 → 25 | 2 | 2 | 0 | gate PASS |
| harness leg `nspk` (watch only) | 41 → 41 | 18 | 20 | 0 | leg PASS, unchanged |

DER and B³-F1 on those runs are unchanged from the entries above: meeting `balanced` 14.87% /
1.000, `brief-speaker` 18.10% / 1.000, shortturn 1.5 s 53.22% / 0.810, 2.0 s 52.24% / 0.714, 3.0 s
25.17% / 1.000, 5.0 s 21.19% / 1.000. The LibriSpeech harness leg is 14.37% / 0.967 at its
sweep-best and PASSes its recorded bounds exactly as before.

**The red proof, stated for what it is.** The rejected splitter's code is gone, so it cannot be
re-run against this gate. The failure was demonstrated two other ways instead:

1. *Unit level, through the real clustering.* A fixture of embeddings shaped like the trace
   described — two speakers, plus one piece carved out of one speaker's own speech that does not
   resemble them closely enough to rejoin — is clustered by the production `cluster()` at the
   shipped threshold and yields three clusters for two people. The gate returns an error naming
   both counts. The paired case, where the carved-out piece does rejoin its speaker, yields two
   clusters and passes. Four tests in `gate_tests` cover this, the 5-versus-4 shape measured on the
   balanced fixture, the disabled path, and the no-scores path.
2. *Script level, through the wiring.* The benchmark command was re-run on the built meeting audio
   against a deliberately understated roster. The pipeline reported 4 clusters, the gate printed
   `OVER-SPLIT GATE FAILED: the pipeline reported 4 speakers at the shipped threshold 0.40 but the
   fixture contains 1 — 3 spurious participant(s)`, that line survived the script's `grep` on
   stdout, and the command exited 101, which fails the script under `set -euo pipefail`. This
   proves the env var, the message routing and the exit code, not the splitter.

What neither proof shows is that the gate would have caught *that specific splitter* on *that
fixture*. The claim it does support is exact: on the balanced fixture the splitter produced 5
clusters against a roster of 4, and this gate fails on 5-against-4.

**One measurement that does not match the entry above.** The 5.0 s alternation row reads 25 turns /
DER 21.19% here, matching the 2026-07-31 entry rather than the 36 turns / 20.35% recorded on the
splitter tree. That narrows the open question — the 36-turn reading came from a tree carrying the
splitter — but it does not close it, since that row was recorded as a splitter-disabled "before".

## 2026-08-13 — the splitter rebuilt under "a cut may never originate a speaker": prediction falsified

**Verdict: the refinement does not work, on either half of the prediction it was built to test.**
The over-split it was supposed to prevent is unchanged, down to the last digit, and the 2.0 s win it
was supposed to preserve is gone. Nothing here is proposed for merge. The code is left in the
working tree, uncommitted, so the traces below can be re-read; `scripts/der-meeting-turn-benchmark.sh
PROFILE=balanced` **fails** on that tree, by design of the over-split gate.

### What was built

The splitter of the entry above, rebuilt from its record: 1.2 s probes on a 0.6 s grid, candidate
boundaries scored by cosine distance between the probe ending there and the probe starting there,
non-maximum suppression at one probe width, the same fitted `SPLIT_MIN_DISTANCE = 0.60` and
`SPLIT_MIN_CUTS = 2`, then a confirm pass that re-embeds whole pieces and drops the weakest boundary
under threshold one at a time. It hangs off one choke point in
`speaker_engine/segmentation.rs::speaker_turn_spans_with_origin_judged`, so the live worker, the
vendor boundary job and every benchmark run the same code.

Then the new constraint, in two parts.

1. **A cut piece may never originate.** `SpeakerTurn` gained `from_cut`, and `may_originate()` is
   now the single predicate the embedding worker uses to pick a door — it was `is_padded()` before.
   A piece therefore reaches `attribute_turn_to_known_voice` and never `assign_turn_acoustically`,
   exactly as a padded window does. The `attribute_turn_with_cannot_link` back door is closed to a
   piece as well: a piece inherits its parent run's origin, so the cannot-link verdict it would
   present is evidence about the *parent*, not about the piece.
2. **A cut with no support is undone.** If neither the piece before a boundary nor the piece after
   it is recognisable as a voice that already exists, the boundary is removed — weakest first, one
   at a time, because merging two pieces can make a fragment recognisable that was not. If fewer
   than `SPLIT_MIN_CUTS` survive, the run is restored as the exact `SegmentedTurn` the segmenter
   emitted, not a reconstruction of its bounds.

"A voice that already exists" is answered by the caller through a new `KnownVoices` trait, plus the
whole runs earlier in the same audio that the splitter keeps for itself. On the live path the
caller's answer is the engine's own clusters, through a new read-only
`SpeakerEngine::recognises_known_voice` — read-only because `attribute_turn_to_known_voice` files a
pending sighting when it refuses, and a speculative probe must not spend that. In the DER harness
there is no engine at segmentation time, so the caller answers a truthful no and the roster is the
earlier whole runs alone. A piece produced by a cut never enters either roster.

### The ordering choice, stated because it decided the result

The roster is **causal**: when a run is being judged, the voices that exist are the ones established
before it. That is the faithful analogue of the live path, where the engine holds what the meeting
has heard so far. It has an obvious consequence — the first run of a recording has nothing to join —
and that consequence was measured rather than argued. It costs the whole 2.0 s win. See below.

### Half one of the prediction: the over-split is completely unchanged

`scripts/der-meeting-turn-benchmark.sh PROFILE=balanced`, shipped threshold 0.40.

| | turns | clusters | B³-F1 | purity | DER% | miss% | FA% | conf% |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| baseline (no splitter) | 38 | 4 | 1.000 | 1.000 | 14.87 | 11.71 | 2.08 | 1.08 |
| rejected splitter (recorded above) | 41 | **5** | 0.978 | 1.000 | 15.07 | 11.71 | 2.08 | 1.29 |
| this splitter + the constraint | 41 | **5** | 0.978 | 1.000 | 15.07 | 11.71 | 2.08 | 1.29 |

Every figure matches the rejected splitter. The over-split gate fails and the script exits 101.

The trace says exactly why the constraint never fired. One run, three surviving boundaries, and the
four pieces judged against the roster:

```
run 80.000..86.379s  cuts=[81.2, 82.4, 83.6]  known=[true, false, true, true]  doomed=None
```

`doomed=None` means no boundary had an unrecognisable piece on *both* sides, so nothing was undone.
Three of the four pieces clear the 0.40 match bar against a voice that already exists — which is
what the prediction said would happen — and that recognition is what keeps the cuts alive rather
than what folds them back in.

**The mechanism the prediction missed.** The constraint acts where identity is *attributed*. This
fixture never attributes: it embeds every turn and runs agglomerative clustering over the lot at
each threshold, with no `attribute_turn_to_known_voice` anywhere in the path. So marking a piece
"may not originate" is invisible to it, and the undo rule is the only lever the constraint has —
and the undo rule is disarmed by the very recognition the prediction relied on. Recognition and
clustering are not the same question about the same vectors: a fragment can sit within 0.40 of its
parent voice's centroid and still be closer to the other fragment than either is to the parent, at
which point linkage joins the two fragments first and the pair never reaches the parent. **"May join
an existing voice" does not imply "will be clustered with it."**

That distinction cuts both ways, and the honest reading is not that the constraint is worthless. On
the **live** path there is no clustering step — the worker asks the engine, and a piece that
recognises voice X is bound to X. A fifth participant genuinely cannot appear there. But nothing in
this repository measures that path on this fixture, so the claim is unverified, and the free
benchmark that found the defect cannot see the fix by construction.

### Half two of the prediction: the 2.0 s win is gone

`scripts/der-shortturn-benchmark.sh 2.0 10`, shipped threshold 0.40.

| | turns → embedded | clusters | B³-F1 | purity | DER% | miss% | FA% | conf% |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| baseline (no splitter) | 3 → 3 | 1 | 0.714 | 0.667 | 52.24 | 8.03 | 0.00 | 44.21 |
| rejected splitter (recorded above) | 9 → 9 | **2** | 0.822 | 0.889 | **25.90** | 8.03 | 0.00 | **17.87** |
| this splitter + the constraint | 5 → 5 | 1 | 0.810 | 0.800 | 52.24 | 8.03 | 0.00 | 44.21 |

Wrong-speaker time does not move at all. The trace shows the whole win being dismantled:

```
run 0.388..9.939s  cuts=[2.19, 3.99, 6.39, 8.19]  known=[false,false,false,false,false]  doomed=Some(3)
run 0.388..9.939s  cuts=[2.19, 3.99, 6.39]        known=[false,false,false,false]        doomed=Some(2)
run 0.388..9.939s  cuts=[2.19, 3.99]              known=[false,false,false]              doomed=Some(0)
run 15.231..19.939s cuts=[16.43, 18.23]           known=[true,true,true]                 doomed=None
```

The first run is the 9.55 s merged run that carried the entire win — four boundaries, five pieces,
the same five the rejected splitter produced. It is **the first run of the file**, so the roster is
empty, every piece is unrecognisable, and the boundaries are removed one by one until fewer than two
remain and the run is restored whole. The two extra turns in the row come from a later merged run
whose pieces do have voices to join. They buy 0.096 of B³-F1 and nothing else.

So the ordering problem is not a footnote — on this fixture it *is* the result. The evidence the
constraint demands arrives only after the audio it is needed for.

### Everything else measured, all on this tree

| run | turns | clusters @0.40 | B³-F1 @0.40 | DER% @0.40 | verdict |
| --- | --- | --- | --- | --- | --- |
| shortturn 1.5 | 5 | 1 | 0.810 | 53.22 | unchanged from baseline, gate PASS |
| shortturn 2.0 | 5 | 1 | 0.810 | 52.24 | turns +2, DER unchanged, gate PASS |
| shortturn 3.0 | 13 | 2 | 1.000 | 25.17 | unchanged from baseline, gate PASS |
| shortturn 5.0 | 25 | 2 | 1.000 | 21.19 | unchanged from baseline, gate PASS |
| meeting-turn brief-speaker | 32 | 4 | 1.000 | 18.10 | unchanged from baseline, gate PASS |
| meeting-turn balanced | 41 | 5 | 0.978 | 15.07 | **gate FAILS, exit 101** |
| speaker-harness nspk (release gate) | 41 | — | 0.967 @0.50 | 14.37 @0.50 | PASS, identical to baseline |

The release gate's LibriSpeech leg is untouched for the same reason it was last time: no cut
survives there.

| suite | result |
| --- | --- |
| `cargo test --bin lumen -- --test-threads=1` | 1297 passed, 0 failed, 39 ignored |
| `cargo fmt -- --check` | clean |
| `cargo clippy --bin lumen --tests` | 13 warnings, unchanged, none in the changed files |
| `node scripts/check-repository-privacy.mjs` | OK — no prohibited repository artifacts found |

**Embedder cost, measured not asserted in prose.** A run under 2.4 s costs zero — it cannot hold two
probes. The ceiling per run is 30 probe embeddings plus at most one piece embedding per confirm /
known-voice iteration, with one cache shared by both passes; the roster costs at most 24 whole-run
embeddings once per call, lazily, so audio that yields no candidate pays nothing for it. A 24 s
alternating run — the worst shape available — measures **39 embedder calls**, unit-asserted.

### What the next attempt should take from this

- **The rule as specified is the wrong rule for this defect, and the trace says which stronger rule
  would have fired.** On the balanced run one of the four pieces is unrecognisable
  (`known=[true, false, true, true]`). "Every piece must join an existing voice" would have removed
  the two boundaries touching it; "neither piece" removed nothing. That is a one-line change and it
  was deliberately not made here, because it is a different rule from the one this run existed to
  test and changing it after seeing the number is fitting to the fixture.
- **A causal roster cannot help the beginning of a recording, and the beginning is where the target
  case lives.** Any successor either accepts that the first run is never cut, or finds evidence that
  does not depend on having heard the speaker before.
- **The free benchmarks cannot see an attribution-level fix.** They cluster; they do not attribute.
  A constraint enforced through `attribute_turn_to_known_voice` needs a gate that runs the worker,
  the way `headless_short_turn_speaker_gets_own_identity` does — the cluster-count gate added
  earlier today is necessary and not sufficient for this class of change.
- **`scripts/der-real-benchmark.sh` and `scripts/diarization-benchmark.sh` were not run**, and are
  still owed by any segmentation change believed to work. This one does not.
