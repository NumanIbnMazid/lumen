# LUM-0192 — Short turns never get a speaker

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-08-21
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

  | metric | before (`5870fc9`) | after |
  | --- | --- | --- |
  | turns embedded | 27 | 38 |
  | **miss% — the "Unknown speaker" rate** | **21.76%** | **11.71%** |
  | conf% — wrong speaker | 1.08% | 1.08% |
  | false-alarm% | 1.79% | 2.08% |
  | zero-collar DER | 24.63% | **14.87%** |
  | pipeline B³-F1 | 1.000 | 1.000 |

  Live local-first replay of the same fixture through the production worker:

  | | before (`5870fc9`) | after |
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

## 2026-08-13 — second splitter attempt, and where the code went

A second change-point splitter was written under an explicit constraint meant to
remove the first one's cost: a cut may join a voice that already exists, but may
never originate a new one. On the meeting fixture it produced **41 turns and 5
clusters against a roster of 4** — the same numbers as the unconstrained attempt.
Reverted, uncommitted, and therefore gone from the tree.

**What is and is not established by that.** The benchmark result is a fact: 5
against 4, caught automatically by the over-split gate landed alongside this entry,
which is the first time this failure was detected by a test rather than by
reading a per-turn trace. What is NOT established is whether the constraint was
implemented correctly, because the code was reverted before anyone reviewed it —
the review agents for that run never executed. Two readings survive, and this
ticket should not pretend to choose between them:

- the constraint is sound and its implementation was wrong, in which case a
  third attempt is worth making;
- the constraint cannot work here, because the harness scores an offline batch
  with no growing voice roster, so "a voice that already exists" has no meaning
  at the moment a cut is judged — and the live engine, which does have a roster,
  is not what the benchmarks measure.

The second reading is the more likely one and it names the real gap: **there is
no lane that measures a segmentation change against a growing voice roster.**
Every benchmark here embeds all turns and clusters them at the end. A constraint
phrased in terms of what the engine already knows cannot be scored by a harness
that knows everything at once. Building that lane is the prerequisite for a third
attempt, not the attempt itself.

**Recovering the code.** Neither splitter was committed. Both are recoverable from
this machine's local session scratch under `~/.claude/projects/<project>/`, which
is outside the repository and is not part of the record. Do not start a third
attempt from scratch; start from this ticket's tables, which carry every number
either attempt produced.

**What the next attempt must clear**, all of it now measurable:
1. the 2.0 s alternation row must improve on 3 of 10 turns recovered;
2. `LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1` must stay green on both benchmark profiles
   — this is the gate the last two attempts failed;
3. `scripts/speaker-harness.sh` must PASS on both legs, and the AMI B³-F1 margin
   is 0.005, so it cannot absorb a regression;
4. rows-per-continuous-turn must not rise, or the fix has traded LUM-0207 for
   LUM-0192 rather than fixing either.

## 2026-08-14 — the roster lane exists, and it reproduces every recorded number

> **Superseded — the lane is no longer in the tree.** It served its purpose (the entry below it
> measures the third splitter against it) and was reverted with that splitter. Read this entry as the
> record of what the lane was and what it proved, not as a description of the current tree.

**Verdict: the prerequisite named in the entry above is built and proved inert.** There is now a
benchmark lane that judges segmentation against a voice roster that GROWS as the audio is walked,
instead of one that knows everybody at once. It writes no splitter and keeps no cut. That is the
point: with nothing to judge, it must reproduce today's numbers exactly, and it does — on all four
fixtures, digit for digit, including the sweep tables.

### What was built

`speaker_engine/segmentation.rs` gained the `KnownVoices` trait a splitter has to ask, and
`judge_runs` — the single choke point that walks the segmenter's runs in **start-time order** and
offers each to the caller's roster. `matching_voice` answers WHICH roster voice an embedding is, or
none; that is the method the sharpened rule needs, because the rule is *a cut may be kept only where
it separates two voices the engine can ALREADY tell apart* — same voice both sides means refuse.
`is_known_voice` remains, as a default over `matching_voice`. `accept_turn` is the one call that may
grow the roster, and only a run the segmenter emitted whole may be passed to it.

`der_eval.rs` gained `RosterVoices`, the harness's implementation. It folds admissions together with
`fold_into_clusters` at `SHIPPED_THRESHOLD` (0.40) — the *same* function the scoring sweep uses,
factored out of `cluster` for this purpose — so a roster entry is a person by the product's own
definition, and "two different voices" is the product's own claim rather than a restatement of the
cosine that proposed a cut. Turn embeddings are cached by sample range, so the roster admits the very
vectors the sweep later clusters rather than a second opinion about them.

The lane is behind `LUMEN_EVAL_ROSTER=1`. Off by default, so every recorded number stays reproducible
by the path that recorded it.

### Faithfulness: the lane changes nothing

Both lanes, same tree, same fixtures. Every row of every sweep table matched; the shipped-threshold
row is quoted here.

| fixture | turns | clusters @0.40 | B³-F1 @0.40 | DER @0.40 | gate |
| --- | --- | --- | --- | --- | --- |
| meeting `PROFILE=balanced` | 38 | 4 | 1.000 | 14.87% | over-split PASS (4 ≤ 4) |
| short-turn 2.0 s × 10 | 3 | 1 | 0.714 | 52.24% | over-split PASS (1 ≤ 2) |
| harness leg `librispeech-20spk` | 41 | 18 | 0.944 | 17.94% | DER gate PASS (0.20 / 0.93) |
| harness leg `ami-es2004a-720-840` | 35 | 6 | 0.905 | 27.65% | DER gate PASS (0.38 / 0.90) |

Three runs were compared, not two: HEAD before the change, the default lane after it, and the roster
lane. The middle one matters because `cluster` was refactored to share its fold with the roster — the
default lane's output after that refactor is byte-identical to HEAD's. Against the roster lane the
only textual difference anywhere is the label `seg=pyannote` → `seg=pyannote+roster`.

### What the lane reports about itself

Roster depth is printed at the moment each run is judged, so a roster that was not really growing
would be visible rather than assumed: on the AMI slice it runs `[0, 1, 1, 2, 2, 2] … [5, 6, 6]`, zero
at the first run because nothing exists yet to join. And a parity line compares the final roster
against the sweep's cluster count at 0.40 — they agree on all four fixtures (4/4, 1/1, 18/18, 6/6),
which is the check that the roster and the score mean the same thing by "a voice".

The short-turn row is the defect stated in roster terms: three runs, and a roster of **one** voice
for two speakers. The segmenter handed the roster merged runs, so the roster cannot hold the person
who was merged away. That is the thing a splitter would have to move.

### Honest limits

- The trait and the choke point are `#[cfg(test)]`. The only caller today is this harness; the live
  worker still enters through `speaker_turn_spans_with_origin`, untouched. A splitter is what turns
  these into the production entry, and until then dead production code would be worse than a gate.
- **The lane has never judged a cut.** It proves it does not disturb the measurement and that the
  roster is causal and is the product's own notion of a voice. Whether the sharpened rule survives
  contact with real audio is the next phase's question, and nothing here forecasts it.
- Roster admission is per RUN, at whole-run granularity. Within one 10 s pyannote window the runs are
  still admitted in start order, but the segmentation of that window was decided before any of them
  were admitted. That is a real difference from the live path, where a chunk is segmented with
  everything before it already in hand, and it will matter to a splitter whose candidate boundaries
  come from inside a single window.

## 2026-08-14 — the third splitter: measured against the roster, and it fails the release gate

The roster lane above was built so a rule phrased as "a voice the engine already knows" would finally
have a referent. This is that rule, implemented at the choke point the lane created, and measured.

### The rule

Passes 1 and 2 are the two rejected splitters, unchanged, because they were never the problem: slide
a 1.2 s probe at a 0.6 s hop, embed each once, propose a boundary where the two adjacent probes are
at least 0.60 apart in cosine distance, then re-score every proposal on the *whole* pieces either
side and drop the weakest that no longer clears the bar, one at a time.

Pass 3 is new and is the whole difference. Both earlier splitters ended at pass 2 with a threshold,
and both invented a participant. So a surviving boundary now has to answer a question no distance
can: ask the roster `matching_voice` about the whole piece either side, and **keep the cut only when
both sides answer, and answer with two different voices.** Same voice both sides — one person's
monologue — refuses the cut. A side nobody recognises refuses it too, because keeping it would
originate a participant out of a disagreement with pyannote.

The cost is stated rather than hidden: the first time two people are merged into one run, neither may
be on the roster yet, so that run stays merged. That is a deliberate under-cut.

### What it did on real audio

Every row below was produced on this machine, on this tree, by the commands listed at the end of this
entry. The "before" column is the default lane; it was checked against a stashed clean tree at commit `837fb410`
tree and every one of the seven benchmark logs is **byte-identical**, so "before" is HEAD and the
`cluster` refactor underneath the roster lane is inert.

| fixture | proposed | judged | kept | turns before → after | clusters @0.40 | B³-F1 @0.40 before → after | DER @0.40 before → after | gate |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| short-turn 1.5 s × 10 | 2 | 1 | **0** | 5 → 5 | 1 → 1 | 0.810 → 0.810 | 53.22% → 53.22% | over-split PASS |
| short-turn 2.0 s × 10 | 7 | 7 | **0** | 3 → 3 | 1 → 1 | 0.714 → 0.714 | 52.24% → 52.24% | over-split PASS |
| short-turn 3.0 s × 10 | 0 | 0 | **0** | 13 → 13 | 2 → 2 | 1.000 → 1.000 | 25.17% → 25.17% | over-split PASS |
| short-turn 5.0 s × 10 | 0 | 0 | **0** | 25 → 25 | 2 → 2 | 1.000 → 1.000 | 21.19% → 21.19% | over-split PASS |
| meeting `PROFILE=balanced` | 3 | 3 | **0** | 38 → 38 | 4 → 4 | 1.000 → 1.000 | 14.87% → 14.87% | over-split PASS |
| meeting `PROFILE=brief-speaker` | 3 | 1 | **1** | 32 → 33 | 4 → 4 | 1.000 → 1.000 | 18.10% → **17.89%** | over-split PASS |
| harness `librispeech-20spk` | 8 | 3 | **1** | 41 → 42 | 18 → 18 | 0.944 → **0.914** | 17.94% → 17.94% | **DER gate FAIL** |
| harness `ami-es2004a-720-840` | 9 | 2 | **0** | 35 → 35 | 6 → 6 | 0.905 → 0.905 | 27.65% → 27.65% | DER gate PASS |

"judged" is the count that reached pass 3 — every one of those is a cut the two rejected splitters
would have made. On the meeting `balanced` fixture the rule refused all three, which is precisely the
mechanism that reported five participants in a four-person call.

**Two cuts survived in total, on eight fixture runs.** One of them, on `brief-speaker`, is the only
unambiguously good outcome anywhere in this run: a cut at 81.200 s between roster voices #0 and #1
that split one merged run into two, moved DER 18.10% → 17.89%, and left B³-F1 at 1.000 and the
cluster count at 4. The other, on `librispeech-20spk`, is dissected below and is what fails the gate.

**No cut ever originated a cluster.** Cluster counts are identical in both lanes on all eight runs,
and roster/sweep parity agrees everywhere (1/1, 1/1, 2/2, 2/2, 4/4, 4/4, 18/18, 6/6). The AMI leg's
`spurious 2` is pre-existing and unchanged; the over-split gate is not armed on that leg.

**The fixture that states the defect recovered nothing.** Short-turn 2.0 s × 10 proposed seven
boundaries, confirmed all seven, and kept none — all three of its runs are merged blends of the two
speakers, so the roster never holds more than one voice and no cut can ever stand on two. It stays at
3 of 10 turns recovered, exactly as at HEAD.

### The one cut it kept, and why the gate still fails

On `librispeech-20spk` the splitter cut the run at 124.421–129.939 s in two:

```
before   turn 124.421..129.939s  ref=reader-3575  overlaps=[reader-3575:3.58s, reader-3729:1.94s]
after    turn 124.421..128.621s  ref=reader-3575  overlaps=[reader-3575:3.58s, reader-3729:0.62s]
         turn 128.621..129.939s  ref=reader-3729  overlaps=[reader-3729:1.32s]
```

**The cut is right.** pyannote really did merge two readers into that run, and the pieces land one
reader each. This is the defect this ticket is about, found and taken apart.

Two things go wrong anyway.

1. **The licence was false.** The lane prints the evidence for every surviving cut: `voice #13 before,
   voice #3 after`. But reader-3729's first speech in the whole recording *is* this fragment — the
   next turn, 130.000–136.041 s, is its second. So at judgement time reader-3729 was not on the
   roster, and voice #3 is an unrelated reader established long before. The two sides really were
   two different roster voices, and the second answer was a wrong match. The accept test is only as
   strong as `matching_voice` on 1.32 s of audio at cosine 0.40, and there it is not strong.

2. **Better segmentation scored worse.** B³-F1 at the shipped threshold falls 0.944 → 0.914 and the
   gate's `min_b3_f1=0.93` fails. DER is unchanged at 17.94% and confusion is unchanged at 10.43%,
   which says the 1.32 s piece kept the same wrong label it had inside the parent turn. Before the
   cut that error was hidden: one turn, labelled reader-3575 by majority overlap, counted as one
   correct element. After the cut it is one correct element plus one wrong one. Splitting exposed an
   attribution error that the metric had been rounding away.

The gate bound was not touched. `LUMEN_EVAL_ASSERT_NO_OVERSPLIT` was on for both benchmark scripts
throughout and was not weakened.

### Verdict against the landing criteria — three of four fail, so it is reverted

| # | criterion | result |
| --- | --- | --- |
| 1 | the 2.0 s row improves on 3 of 10 turns recovered | **FAIL** — 3 turns before, 3 turns after; 7 boundaries proposed, 0 kept |
| 2 | zero spurious clusters everywhere, over-split gate green | PASS — every armed fixture green, cluster counts identical in both lanes |
| 3 | speaker-harness passes both legs | **FAIL** — `librispeech-20spk` panics: B³-F1 0.914 is below the 0.930 bound |
| 4 | no other fixture's B³-F1 falls and no other fixture's DER rises | **FAIL** — `librispeech-20spk` B³-F1 falls 0.030 |

The rule does what it was designed to do — it refuses 21 of the 23 cuts the rejected splitters would
have made, and it never invents a participant — and it is still not shippable. It buys 0.21 points of
DER on one meeting profile and pays 0.030 of B³-F1 on the release gate, and it does nothing at all
for the fixture that states the defect. That is the same trade the two earlier attempts made, priced
differently: this is the third time a segmentation change under this ticket has moved one reported
number by making another worse.

Recovering merged runs needs the piece to be *attributed* correctly as well as *found*, and a
1.2–1.3 s fragment of a voice the meeting has not heard is too little audio for either the roster or
the clustering to place.

**Reverted.** `git checkout --` on `speaker_engine/segmentation.rs` and `speaker_engine/der_eval.rs`
returns both to commit `837fb410`; nothing but this ticket entry is left in the working tree, and nothing was
committed. The roster lane goes with it — it was scaffolding for this measurement, it has no
production caller, and keeping dead `#[cfg(test)]` machinery for a rule that failed would only make
the fourth attempt read like the third had half-landed. What survives is this record.

### What the next attempt has to beat

The accept test was not too weak in the ordinary sense — it refused nearly everything. It failed at
one specific thing, and any fourth attempt has to answer it before writing any code:

- **A correct cut can lower B³-F1**, because the metric was rounding a hidden attribution error away.
  On `librispeech-20spk` the split found a genuine two-reader run and separated it correctly, and the
  score dropped because the 1.32 s piece kept the parent's wrong label. So "did the cut land on a
  real boundary?" and "did the numbers improve?" are different questions here, and no splitter alone
  can make them the same one. Splitting and attribution have to move together, or the gate will keep
  reading a real improvement as a regression.
- **`matching_voice` at cosine 0.40 on ~1.3 s is not trustworthy**, and the accept test is exactly as
  strong as it is. The kept cut's licence — "voice #13 before, voice #3 after" — was a wrong match on
  the second side; reader-3729 had never spoken before that fragment.
- **The short-turn fixture is unreachable by any roster rule.** Every one of its runs is a blend, so
  the roster never holds two voices and there is no first clean run to learn the second speaker from.
  A rule phrased as "two voices the engine already knows" cannot in principle move that fixture.

### Honest limits

- **Two kept cuts are two data points.** Eight fixture runs produced two surviving cuts, so nothing
  here supports a claim about the rule's precision or recall in general — only that it refuses
  aggressively and that both of the cuts it allowed landed on real boundaries.
- **No rescue threshold was fitted.** A minimum piece duration, or a margin on the roster match,
  would very likely turn this gate green — and would be a constant fitted to one observation, which
  is the pattern that has now failed twice under this ticket. Left undone deliberately.
- **`SPLIT_MIN_CUTS` was dropped.** The rejected splitter refused any lone cut; that heuristic was
  propping up a weak accept test and is not carried forward. On these fixtures it would have refused
  the one kept cut and turned the gate green for the wrong reason.
- **The synthetic tests cannot see the failure mode.** Their embedder has no notion of one person's
  phonetic variation inside 1.2 s, so they prove the rule refuses what it is meant to refuse and
  prove nothing about real audio. The benchmarks are the only evidence on that.
- **Per-window granularity is still wrong**, exactly as recorded for the lane above: a candidate
  boundary inside one 10 s window is judged against a roster that the same window's other runs have
  not yet joined. The live path differs.
- **Timings were not measured.** The splitter adds probe and piece embeddings per run; the range
  cache makes each range cost one call, but no wall-clock comparison was taken.

### What was run, and what it said

All from the repository root on `feat/phase1-app-hardening` at commit `837fb410`. Each benchmark was run
twice: once with `LUMEN_EVAL_ROSTER` unset (before) and once with `LUMEN_EVAL_ROSTER=1` (after).
`LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1` is set by the two benchmark scripts themselves and was not touched.

- `scripts/der-shortturn-benchmark.sh` at 1.5, 2.0, 3.0, 5.0 — exit 0 in both lanes.
- `scripts/der-meeting-turn-benchmark.sh` at `PROFILE=balanced` and `PROFILE=brief-speaker` — exit 0
  in both lanes.
- `scripts/speaker-harness.sh` — exit 0 in the default lane (`speaker harness PASS`, both legs);
  **exit 1 in the roster lane**, panicking in `der_eval.rs` with `DER gate REGRESSION: B3-F1 0.914 at
  the shipped threshold 0.40 is below the bound 0.930`. The AMI leg was then run alone under the
  roster lane and passed unchanged.
- The same seven benchmark runs on a stashed clean tree — all seven logs byte-identical to the
  default lane on the modified tree.
- `cargo test --bin lumen -- --test-threads=1` — **1309 passed, 0 failed, 39 ignored**. The
  `embedding_worker::worker_tests` flakiness recorded earlier under this ticket did not reproduce at
  one thread.
- `cd apps/desktop && pnpm exec vitest run` — 18 failed, 1577 passed, 13 skipped. **Pre-existing and
  unrelated**: the identical 18 failures, in the same 2 files, reproduce on the stashed clean tree.
  Nothing in this work touched TypeScript.
- `node scripts/check-repository-privacy.mjs`, `node scripts/check-repository-rules.mjs`,
  `node scripts/check-ticket-issues.mjs` — all OK.

## 2026-08-14 — the roster lane, and the third attempt it made judgeable

### The lane exists and is faithful

The gap named above is closed. A benchmark mode (`LUMEN_EVAL_ROSTER=1`) now walks
the segmenter's runs in start-time order and grows a voice roster as it goes,
folding at the shipped clustering threshold, so "a roster voice" and "a sweep
cluster" are the same object rather than two estimates.

It reproduces every recorded number exactly. Three runs were compared, not two —
HEAD, the modified tree with the lane inactive, and the roster lane — and every
sweep table is byte-identical apart from the lane's own label and diagnostics.
Two independent signals show the roster is real rather than merely harmless:
depth is 0 at the first run and grows monotonically, and final roster size equals
clusters at the shipped threshold on all four fixtures (4/4, 1/1, 18/18, 6/6).

### The third rule, and why it still does not land

The rule: keep a cut only where the two sides match **different** voices already
on the roster. Distance alone is what invented a participant twice; this asks the
product's own notion of identity instead.

**It solves the over-split.** Zero spurious clusters on every fixture, the
over-split gate green everywhere. That is the failure that killed both previous
attempts, and it is genuinely fixed.

**It does not fix the target, and it breaks the release gate.**

| fixture | proposed | judged | kept | B³-F1 before → after | verdict |
| --- | --- | --- | --- | --- | --- |
| short-turn 2.0 s | 7 | 7 | **0** | 0.714 → 0.714 | no change |
| meeting balanced | 3 | 3 | 0 | 1.000 → 1.000 | no change |
| meeting brief-speaker | 3 | 1 | 1 | 1.000 → 1.000 | DER 18.10% → 17.89% |
| harness librispeech-20spk | 8 | 3 | 1 | 0.944 → **0.914** | **gate FAIL**, bound 0.930 |
| harness AMI | 9 | 2 | 0 | 0.905 → 0.905 | pass |

Reverted.

### The result that matters, and it is a proof rather than a measurement

Seven boundaries were proposed on the 2.0 s fixture and **none survived**. The
reason is structural, and the lane is what made it visible: on that fixture the
roster holds **one voice for two speakers**, because the segmenter handed it
merged runs and the merged-away speaker was never learned.

So the rule cannot fire on the case it was written for. Requiring both sides of a
cut to match different *known* voices is self-defeating when the whole defect is
that one of those voices was never learned. It can only repair a **later** merge
between two people who have each already spoken alone.

That is not a tuning failure. It rules out the entire family of "split a merged
run using identity the engine already has", which is the third and last family
that looked plausible from above the segmenter.

### What is left

Only approaches that do not depend on the engine already knowing both voices:
a segmenter that does not merge short alternations in the first place, or a
second pass that revisits merged runs at the END of a meeting, when every voice
has been learned, and rewrites the affected rows. The second is compatible with
LUM-0224's re-derivation action and should be considered together with it.

## 2026-08-14 — a COMPLETE roster keeps no cut a growing one refuses

The previous entry closed with a live hypothesis: the growing-roster splitter
was self-defeating **in that order**, because each run was judged while the
roster still held one voice for two speakers. A pass that runs at stop time,
when every voice is already known, should not have that problem — in the real
reported meeting the second speaker *was* on the roster by the end, recognised
against an enrolled profile, and that speaker's interjection was absorbed
anyway because the merge decision was made early and never revisited.

That hypothesis has now been measured, and it is wrong.

### What was built to test it

One knob on the existing lane: `RosterOrder { Growing, Complete }`.

- **Growing** is the prior order. Each run is judged against the runs before it,
  then admitted to the roster.
- **Complete** adds a pass 0 that admits **every** run first, then judges every
  boundary against the finished roster and admits nothing more. This is the
  order a stop-time second pass would have.

Pieces of a kept cut are never admitted under either order. The splitter's probe
mechanics are untouched. `SplitTally` gained `refused_same_voice` and
`refused_unknown_side` so the two failure shapes can be told apart, which is the
only way to see whether a fuller roster is actually doing anything.

### Every fixture, three modes, all measured on this tree at commit `41b15234`

Metrics are at the shipped threshold 0.40. `prop/judged/kept` is boundaries
proposed, cuts judged against the roster, cuts kept.

| fixture | mode | prop/judged/kept | turns | clusters | B3-F1 | DER% | miss% | FA% | conf% | over-split |
|---|---|---|---|---|---|---|---|---|---|---|
| short-turn 1.5 s | baseline | — | 5 | 1 | 0.810 | 53.22 | 21.03 | 0.00 | 32.19 | PASS (1≤2) |
| short-turn 1.5 s | growing | 2/1/**0** | 5 | 1 | 0.810 | 53.22 | 21.03 | 0.00 | 32.19 | PASS |
| short-turn 1.5 s | complete | 2/1/**0** | 5 | 1 | 0.810 | 53.22 | 21.03 | 0.00 | 32.19 | PASS |
| short-turn 2.0 s | baseline | — | 3 | 1 | 0.714 | 52.24 | 8.03 | 0.00 | 44.21 | PASS (1≤2) |
| short-turn 2.0 s | growing | 7/7/**0** | 3 | 1 | 0.714 | 52.24 | 8.03 | 0.00 | 44.21 | PASS |
| short-turn 2.0 s | complete | 7/7/**0** | 3 | 1 | 0.714 | 52.24 | 8.03 | 0.00 | 44.21 | PASS |
| short-turn 3.0 s | baseline | — | 13 | 2 | 1.000 | 25.17 | 18.61 | 0.00 | 6.56 | PASS (2≤2) |
| short-turn 3.0 s | growing | 0/0/0 | 13 | 2 | 1.000 | 25.17 | 18.61 | 0.00 | 6.56 | PASS |
| short-turn 3.0 s | complete | 0/0/0 | 13 | 2 | 1.000 | 25.17 | 18.61 | 0.00 | 6.56 | PASS |
| short-turn 5.0 s | baseline | — | 25 | 2 | 1.000 | 21.19 | 21.19 | 0.00 | 0.00 | PASS (2≤2) |
| short-turn 5.0 s | growing | 0/0/0 | 25 | 2 | 1.000 | 21.19 | 21.19 | 0.00 | 0.00 | PASS |
| short-turn 5.0 s | complete | 0/0/0 | 25 | 2 | 1.000 | 21.19 | 21.19 | 0.00 | 0.00 | PASS |
| meeting balanced | baseline | — | 38 | 4 | 1.000 | 14.87 | 11.71 | 2.08 | 1.08 | PASS (4≤4) |
| meeting balanced | growing | 3/3/**0** | 38 | 4 | 1.000 | 14.87 | 11.71 | 2.08 | 1.08 | PASS |
| meeting balanced | complete | 3/3/**0** | 38 | 4 | 1.000 | 14.87 | 11.71 | 2.08 | 1.08 | PASS |
| meeting brief-speaker | baseline | — | 32 | 4 | 1.000 | 18.10 | 14.27 | 2.71 | 1.12 | PASS (4≤4) |
| meeting brief-speaker | growing | 3/1/**1** | 33 | 4 | 1.000 | **17.89** | 14.27 | 2.71 | **0.91** | PASS |
| meeting brief-speaker | complete | 3/1/**1** | 33 | 4 | 1.000 | **17.89** | 14.27 | 2.71 | **0.91** | PASS |
| harness librispeech-20spk | baseline | — | 41 | 18 | 0.944 | 17.94 | 7.50 | 0.00 | 10.43 | 18≤20, gate PASS |
| harness librispeech-20spk | growing | 8/3/**1** | 42 | 18 | **0.914** | 17.94 | 7.50 | 0.00 | 10.43 | 18≤20, **gate FAIL** |
| harness librispeech-20spk | complete | 8/3/**1** | 42 | 18 | **0.914** | 17.94 | 7.50 | 0.00 | 10.43 | 18≤20, **gate FAIL** |
| harness AMI 720–840 | baseline | — | 35 | 6 | 0.905 | 27.65 | 25.49 | 0.60 | 1.56 | 6 vs 4, spurious 2 |
| harness AMI 720–840 | growing | 9/2/**0** | 35 | 6 | 0.905 | 27.65 | 25.49 | 0.60 | 1.56 | spurious 2 |
| harness AMI 720–840 | complete | 9/2/**0** | 35 | 6 | 0.905 | 27.65 | 25.49 | 0.60 | 1.56 | spurious 2 |

The AMI `spurious 2` is present in the **baseline** too, identically. It is a
property of that fixture on this tree, not something either roster order caused,
and `speaker-harness.sh` does not gate on it. It is recorded so the column is not
read as a regression.

### The answer to the question this run asked

**A complete roster keeps exactly the cuts a growing one keeps. Every fixture,
every length, no exception.** Not one cut changes hands. The kept-cut set is
identical: zero everywhere except brief-speaker (1, at 81.200 s) and
librispeech-20spk (1, at 128.621 s), and both orders keep those same two.

The roster genuinely is fuller — the refusal breakdown proves the mechanism is
working, it just does not license anything new:

| fixture | growing (same-voice / unknown-side) | complete (same-voice / unknown-side) |
|---|---|---|
| short-turn 1.5 s | 0 / 1 | 1 / 0 |
| short-turn 2.0 s | 3 / 4 | **7 / 0** |
| meeting balanced | 1 / 2 | 2 / 1 |
| harness librispeech-20spk | 1 / 1 | 2 / 0 |
| harness AMI | 1 / 1 | 2 / 0 |

Under `complete`, refusals of the kind "a side matched NOBODY on the roster" go
to zero: every side is now recognised. The refusals convert into "both sides were
the SAME voice" — the rule looks at both halves of the merged run and sees one
person. On the 2.0 s fixture all 7 flip that way. Same verdict, better informed.

The one cut on librispeech-20spk is the same cut under both orders; only the
label of the second side changes (voice #3 under growing, voice #14 under
complete). Two roster voices licensed it, and the reference says it was wrong.

### Verdict against the landing criteria

1. **A meeting fixture improves, nothing worse — HOLDS.** brief-speaker recovers
   a turn (32 → 33), confusion drops 1.12% → 0.91%, DER drops 18.10% → 17.89%,
   B3-F1 stays 1.000, miss and FA are unchanged. Real, and reproducible through
   `PROFILE=brief-speaker scripts/der-meeting-turn-benchmark.sh`.
2. **Zero spurious clusters, over-split gate green — HOLDS** on every fixture
   that gates. `LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1` passes in all three modes.
3. **speaker-harness passes both legs — FAILS.** `scripts/speaker-harness.sh`
   under either roster order aborts on the first leg:
   `DER gate REGRESSION: B3-F1 0.914 at the shipped threshold 0.40 is below the
   bound 0.930`. It never reaches AMI. Baseline prints `speaker harness PASS`.
   The bound was not touched. The AMI numbers in the table above come from
   running the same gate command directly against the harness-built fixture.
4. **Short-turn rows do not regress — HOLDS.** Byte-identical in all three modes
   at 1.5, 2.0, 3.0 and 5.0 s. No improvement at 2.0 s, as predicted: every run
   there is merged, so neither speaker is ever heard alone and the roster holds
   one voice for two people however late it is built. That is the expected
   result, not a failure.

Three of four hold; criterion 3 fails, so this does not land. **Reverted — the
tree is clean at commit `41b15234` and nothing was committed.**

### What this retires

"Revisit merged runs at the end of the meeting, when every voice is known" is
now closed as a route, and it was the strongest remaining one.

The meeting fixtures are the case it was supposed to win. There the roster is
complete and correct — 4 voices for 4 people, roster parity agrees with the
sweep's cluster count on every fixture (4/4 meeting, 1/1 short-turn, 18/18 nspk,
6/6 AMI), so "a voice" and "a cluster" are the same object. Only 3 boundaries are
proposed across 38 runs at balanced, and the accept test says all three sit
inside one person's speech. **Order was not what was blocking the fourth attempt.
Removing the excuse changed no result.**

What remains is the same short list as before, minus the stop-time pass: a
segmenter that does not merge short alternations in the first place. Everything
built above the segmenter has now been measured and rejected.

## 2026-08-15 — the model never emits the change, and the fixture never measured one

Five attempts to recover merged turns had all failed downstream, so this one went
to the source and dumped what the segmentation model actually emits, frame by
frame, across a fixture whose ground truth is sample-exact.

### The model assigns both readers to one local speaker

On the 2 s alternation fixture — 20.000 s, ten 2.000 s turns, nine true handovers
at exact sample offsets — the argmax over all 1 178 frames is:

| class | frames |
| --- | --- |
| `{s1}` | 1 095 |
| `{}` (silence) | 83 |
| `{s0}`, `{s2}`, and every overlap class | **0** |

Every boundary the pipeline recovers is speech/silence. **Zero of nine speaker
changes appear.** At the instant a different person starts speaking (4.000 s) the
model is 99.7 % confident it is the same local speaker, and its second choice is
silence at 0.25 %.

This is not a decoding artifact, and that matters because a decoding artifact
would be fixable. Summed to soft per-speaker activations, the model's belief that
a second speaker is active **peaks at 0.0040** across twenty seconds containing
nine real handovers. No threshold, hysteresis, top-k or temperature change can
recover a boundary from that. Only 37 of 1 178 frames have a top-two margin under
0.10, and the top two are an `{s0}` vs `{s1}` contest in **exactly zero** frames.

`turns_from_masks`, `push_turn`'s minimum-turn recovery and the non-overlapping
windowing are all exonerated by the raw data: every surviving run is 4.1 s or
longer, so nothing is padded or dropped, and the 10.000 s window seam coincides
with a true handover and did not lose it. An overlapping-window experiment
(5 s hop, permutation-aligned) produced one new boundary in the whole file — a
0.101 s silence, 0.524 s from the nearest handover — and recovered none of the
nine.

### Two controls make this falsifiable rather than a null result

**The instrument works.** The identical dump on the AMI slice the release gate
uses returns 83 runs across 120 s, reads all three local speakers, and emits
overlap classes (`{s1,s2}` at 14.978–15.046 s, and others). So a flat `{s1}` on
the synthetic fixture is a real reading, not a broken probe.

**And the fixture never measured what it is taken to measure.** The same dump on
the 3.0 s fixture — the one this repository records as *working*, B³-F1 1.000,
2 clusters, 13 turns recovered — also emits **zero speaker changes**. Its 13
recovered turns are the silence gaps between the spliced pieces.

### What that means for every number this ticket has recorded

On this fixture family, `pyannote-segmentation-3.0` is behaving as a
voice-activity detector and nothing more, **at every turn length tested**. The
short-turn benchmark has been measuring how well the pipeline finds silence
between concatenated clean read speech, not how well it separates speakers.

So "3 turns recovered at 2.0 s" — the number that motivated five attempts,
including two that produced working splitters — was never evidence about speaker
separation. The rows in this ticket's earlier tables stand as measurements of what
the scripts compute; they do not stand as measurements of the defect.

### Consequences, in order

1. **Do not attempt a sixth downstream fix against this fixture.** Four families
   are already closed by measurement; this explains why all four failed, because
   there was never a boundary downstream to recover.
2. **The short-turn fixture needs replacing before it is trusted again.**
   Concatenated single-speaker read speech does not give the model the
   conditions it separates speakers under. The AMI control shows what a fixture
   that does look like. Anything built by splicing clean mono reads will
   reproduce this.
3. **The release gate is unaffected.** It scores AMI, where the model reads three
   speakers and overlap correctly, and its bounds were never touched.
4. Nothing here says the product is correct. It says this fixture cannot tell us
   whether it is.

## 2026-08-15 — the interjection windows, measured on the AMI captures

An earlier entry concluded the segmenter emits no second-speaker signal, from a
dump of the **synthetic** short-turn fixture. That fixture was then shown to be
unfit — the model behaves as a voice-activity detector on concatenated read
speech. So the conclusion was right about that fixture and had no standing over
the AMI captures, where the model reads three speakers and overlap correctly.

Measured directly on the three AMI-derived capture manifests, at the two windows
whose assertions fail. `local_candidate_result` is the ledger's own
`LocalRangeEvidence`, stringified.

### Window A — the interjection that fails on all three vendors

| vendor | finals overlapping | verdicts |
| --- | --- | --- |
| speechmatics | 8 | **every one `unavailable`**, no candidate |
| soniox | 2 | the covering final `unavailable` |
| elevenlabs | 2 | the covering final `unavailable` |

`unavailable` is `LocalRangeEvidence::None`: either nothing overlaps or no cluster
covers half the span, and in every case here the candidate token is absent
entirely. **On real meeting audio, across all three vendors, the engine has no
opinion at this moment.** No boundary rule and no naming rule can act on that, and
naming it anyway is the defect LUM-0221 records. That is the same conclusion the
synthetic dump reached, now supported by evidence that actually bears on it.

### Window B — and a second cause that is not ours

The other failing interjection has a different shape per vendor:

- soniox delivers it as its own final, verdict `ambiguous` — two clusters named
  inside one span, neither covering half;
- elevenlabs delivers **one final spanning 35 979–41 219 ms**, more than five
  seconds, swallowing the interjection and the speech after it, verdict
  `supported` for the surrounding speaker.

The elevenlabs case cannot be fixed at any layer this repository owns. The vendor
returned one text unit with one time range; there is no seam inside it to split
on, and inventing one would mean cutting somebody's transcribed words at a guess.
That failure belongs to vendor segmentation, and it is worth recording separately
from ours.

### Status

The interjection defect is closed to further attempts at the boundary and naming
layers, now on the right evidence. What could still move it, in order of honesty:

1. an acoustic pass that produces an opinion where there is currently none — a
   different segmentation or embedding regime, scoped as its own project;
2. for the vendor that returns multi-second finals, nothing at all until the
   vendor's own segmentation improves or the adapter requests finer granularity.

### `unavailable` conflates two states, and the split decides whether a fix exists

`LocalRangeEvidence::None` is returned both when **nothing** overlaps the span and
when **one cluster overlaps but covers less than half of it**. `candidate_id()`
returns `Some` only for `Unique`, so the manifest's candidate field cannot tell
them apart. The `speaker_token` field can: `local_speaker_at` uses greatest
overlap with **no coverage bar**, so a row that carries a name while its verdict is
`unavailable` is one where an observation existed and the coverage rule discarded
it.

Split that way across the captures:

| vendor | `unavailable` finals | an observation existed | nothing at all |
| --- | --- | --- | --- |
| speechmatics | 211 | 11 (5%) | 200 |
| soniox | 11 | 6 (55%) | 5 |
| elevenlabs | 16 | 0 | 16 |

**At the window that fails on all three vendors**, the answer is unambiguous:
8 / 1 / 1 `unavailable` finals respectively, and **1, 0 and 0 of them had any
observation at all**. On the vendor with eight overlapping finals, seven have
nothing and one has an observation the bar rejected. On the other two, nothing.

So for the defect the reader reported, this is not a coverage-threshold problem
that a better rule could rescue. There is no acoustic observation to rescue. The
embedder produced nothing across that span, on every vendor, on real meeting
audio. That is the measurement that closes the boundary and naming layers for
good — and it is the one that should have been taken first.

It also names, precisely, the only thing that could change it: an acoustic pass
that produces an observation where the current one produces none. Not a rule, not
a threshold, and not a layer above.

### A separate, smaller finding worth its own work

Away from that window, **11 speechmatics finals and 6 soniox finals carry a name
while their verdict is `unavailable`** — an observation existed and the coverage
bar rejected it for the boundary decision, while the display named the row from it
anyway. Two functions reading the same timeline reach opposite conclusions about
whether it says anything.

That inconsistency is real and is not what the reader reported. It should be
settled deliberately — one rule about what coverage means — rather than folded
into this ticket.

## 2026-08-18 — the coverage bar, both ways, measured: neither direction dominates

The inconsistency recorded directly above was put to the instruments instead of
argued about. In `apps/desktop/src-tauri/src/live_transcript_buffer.rs`,
`local_range_evidence` applies a coverage bar (a single overlapping cluster must
cover at least half the span, or the verdict is `unavailable`), while
`local_speaker_at` → `local_speaker_evidence` takes greatest overlap with no bar
at all, and that is what names the row. Two ways to make them agree:

- **(A) naming adopts the bar** — `local_speaker_evidence` refuses a winner that
  covers under half the row.
- **(B) evidence drops the bar** — `local_range_evidence` returns `Unique` for the
  greatest overlap regardless of coverage.

Both were implemented behind one temporary environment switch so baseline, A and B
could be scored in a single pass, and both were reverted afterwards. **No product
code changed.** No bound, assertion or gate was weakened to move a number.

### What each direction costs, in one line

- **(A) buys four fewer mislabelled speechmatics rows, one fewer on elevenlabs, and
  one interjection recovered — and pays with more unnamed rows on every vendor at
  once (speechmatics 9 → 19, soniox 3 → 9, elevenlabs 3 → 9), a worse unknown-speaker
  dwell everywhere, one whole elevenlabs speaker left with no named row at all, one
  extra row-truth failure and three Rust test failures.**
- **(B) buys nothing measurable anywhere — every row-truth figure, every dwell
  figure, both DER benchmarks and both harness legs return identical to baseline, to
  the digit — and costs one pinned Rust test.**

A is the unknown-rows-for-wrong-names swap this repository has already made twice.
B is strictly worse than baseline. Under the standing rule (a direction lands only
if it is at least as good on every metric and strictly better on at least one),
neither lands.

### Read this before you measure anything in this file again

`meetingRowTruth.test.ts` and `meetingCaptionQuality.test.ts` load the per-vendor
evidence capture first. When `<vendor>-meeting-evidence.json` is present and its
sha256 matches, the tests score the artifacts that manifest names — a frozen past
capture — and never open the freshly replayed `<vendor>-meeting-rows.json`. **On the
repository as it stands, baseline, A and B score exactly the same on both files: all
18 failures and every printed metric identical.** That is not a tie between the arms;
those two gates are blind to this Rust code on the pinned path.

Every A/B number below therefore comes from the replay path: the three manifests were
moved aside so the same tests fall back to the rows that
`scripts/build-meeting-evidence-capture.sh` writes (the tests label this "LEGACY
DIAGNOSTIC"), and the baseline was replayed from the same tree the same way. Two
independent baseline replays produced byte-identical metrics on every line. The
manifests and every replayed fixture were restored byte-for-byte afterwards, verified
by checksum.

Anyone scoring a future change to `local_range_evidence` or `local_speaker_evidence`
against these two files has the same problem, and the pinned path will report a false
tie.

### Gate 1 — `meetingRowTruth.test.ts`, replay path

File result: baseline 11 failed / 19 passed; (A) 12 / 18; (B) 11 / 19. No test that
fails at baseline passes under either direction. The one extra failure under A is
`soniox > prints one speaker header per continuous same-speaker turn`.

| metric | vendor | baseline | (A) naming takes the bar | (B) evidence drops the bar |
| --- | --- | --- | --- | --- |
| named rows | speechmatics | 246 | 236 | 246 |
| mislabelled rows | speechmatics | 21 | **17** | 21 |
| unnamed rows | speechmatics | 9 | **19** | 9 |
| interjection row recall | speechmatics | 0/2 | **1/2** (1 unnamed) | 0/2 |
| 0.3–3.0 s band row recall | speechmatics | 0/4 | **1/4** (1 unnamed) | 0/4 |
| named rows | soniox | 54 | 48 | 54 |
| mislabelled rows | soniox | 1 | 1 | 1 |
| unnamed rows | soniox | 3 | **9** | 3 |
| interjection row recall | soniox | 1/2 | 1/2 | 1/2 |
| named rows | elevenlabs | 28 | 23 | 28 |
| mislabelled rows | elevenlabs | 2 | **1** | 2 |
| unnamed rows | elevenlabs | 3 | **9** | 3 |
| clusters that still hold a named row | elevenlabs | 3 of 3 | **2 of 3** | 3 of 3 |
| interjection row recall | elevenlabs | 1/1 | 1/1 | 1/1 |

Turn continuity is untouched by both directions: span counts (38 / 24 / 18), rows-per-span
max and mean (30 / 6.71, 7 / 2.33, 5 / 1.72) and the full rows-per-span distributions are
identical in all three arms on all three vendors.

`impureRows` is **not measurable on the replay path** — the test aborts first because every
replayed row holds at most one scoreable final, so no row can mix two people. It is produced
only on the pinned path (5 / 0 / 3), where all three arms tie by construction. It is not
estimated here.

### Gate 2 — `meetingCaptionQuality.test.ts`, replay path (the LUM-0154 dwell)

File result: 13 failed / 102 passed in all three arms.

| unknown-speaker dwell | baseline | (A) | (B) |
| --- | --- | --- | --- |
| speechmatics runs | 205 | 214 | 205 |
| speechmatics median | 2 400 ms | 2 640 ms | 2 400 ms |
| speechmatics p90 | 63 120 ms | **76 560 ms** | 63 120 ms |
| speechmatics unknown row frames | 13 471 | **17 591** | 13 471 |
| soniox runs | 11 | 17 | 11 |
| soniox median | 5 760 ms | **15 840 ms** | 5 760 ms |
| soniox p90 | 21 840 ms | **81 120 ms** | 21 840 ms |
| soniox worst | 27 840 ms | **87 120 ms** | 27 840 ms |
| soniox unknown row frames | 432 | **1 988** | 432 |
| elevenlabs runs | 13 | 17 | 13 |
| elevenlabs median / p90 / worst | 48 480 / 83 760 / 83 760 ms | unchanged | unchanged |
| elevenlabs unknown row frames | 2 075 | **2 738** | 2 075 |

Rows carrying no speaker at all move the same way: speechmatics 191 → 201 runs, soniox
5 → 11 runs with p90 28 080 ms → 81 120 ms, under (A); unchanged under (B).

### Gates 3–6 — unchanged in every arm

- `scripts/der-meeting-turn-benchmark.sh` with `LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1`: exit 0 in
  all three arms, same line — DER 14.87%, B³-F1 1.000, clusters 4 vs roster 4, spurious 0,
  over-split gate PASS.
- `scripts/der-shortturn-benchmark.sh` with the same flag: exit 0 in all three arms — DER
  52.24%, B³-F1 0.714, clusters 1 vs roster 2, spurious 0, over-split gate PASS.
- `scripts/speaker-harness.sh`, both legs: PASS in all three arms, bounds untouched —
  librispeech-20spk best DER 14.37%, pipeline B³-F1 0.967; ami-es2004a slice DER 27.65%,
  pipeline B³-F1 0.905.
- `cargo test --bin lumen -- --test-threads=1`: baseline 1 314 passed / 0 failed / 40 ignored.
  (A) 1 311 passed / 3 failed — `live_transcript_buffer::tests::`
  `a_better_supported_challenger_still_takes_a_row_that_is_mostly_pause`,
  `both_relabel_writers_reach_the_same_verdict_on_the_same_evidence`,
  `the_relabel_bar_leaves_one_sentence_across_three_finals_on_one_turn`.
  (B) 1 313 passed / 1 failed — `transcription::elevenlabs::tests::`
  `a_partial_inside_a_half_covered_stretch_keeps_the_speakers_turn`.

The first of A's three failures is named for the exact invariant A violates.

### Desktop pre-existing failure count

| path | baseline | (A) | (B) |
| --- | --- | --- | --- |
| pinned (repo as it stands) | 18 (9 + 9) | 18 | 18 |
| replay (manifests moved aside) | 24 (11 + 13) | 25 (12 + 13) | 24 (11 + 13) |

After the revert, both files were re-run on the restored fixtures and returned 9 + 9 = 18,
back to baseline.

### What this leaves behind

1. **The inconsistency is real and stays open.** The counts hold: 11 speechmatics finals and
   6 soniox finals carry a name while the boundary layer recorded `unavailable`; elevenlabs
   none.
2. **A's refusals land on real but thin text.** The rows A declines to name are mid-sentence
   fragments that today inherit a neighbour's name, not confident wrong attributions of whole
   turns. That is why A's mislabel win is small and its unknown-row loss is large.
3. **Neither rule is the answer on its own.** Making the two readers agree by moving one of
   them to the other's rule trades one visible failure for another. A rule that dominates would
   have to distinguish "a sliver of observation, inherited from a neighbour" from "a sliver of
   observation, standing alone", which neither direction attempts.
4. **Do not re-measure this against the two desktop gates on the pinned path.** They cannot see
   it, and they will report a tie.

## 2026-08-18 — (C) the bar only where the coverage is contested: measured, does not dominate, reverted

Point 3 directly above names the rule a dominating direction would need: tell "a
sliver of observation, inherited from a neighbour" apart from "a sliver standing
alone". **(C)** is the cheapest rule that tries. `local_speaker_evidence` drops
the greatest-overlap winner when

    winner_overlap * 2 < row_ms          (thin, exactly A's bar)
    AND some other cluster overlaps       (contested)

so uncontested-thin keeps its name and only contested-thin goes unnamed — which
is honest, because two clusters overlap and neither covers half, so the engine
has no settled answer to withhold.

The prediction under test was that mislabelled rows would fall roughly as far as
under (A) — a wrong name needs a competing right answer to be wrong against —
while unnamed rows would rise far less than A's doubling. **The first half is
false and the second half is true, and the first half is the one that decides
it.**

"Contested" was read literally: any other cluster with non-zero overlap of the
row, counted before the sweeping-run exclusion. The narrower reading (ignore a
run that merely sweeps across a brief row) refuses a subset of these rows; it was
not separately measured, and on speechmatics and soniox it cannot do better,
because (C) already moves no figure there at all.

### What it costs, in one line

**(C) buys one fewer mislabelled elevenlabs row — the same single row (A) buys
there — and pays for it on the same vendor with unnamed rows 3 → 7, one whole
elevenlabs speaker left holding no named row, and a worse unknown-speaker dwell.
On speechmatics and soniox it changes nothing whatsoever, so none of (A)'s
four-row speechmatics mislabel win is recovered.**

Against the four conditions the arm had to meet to land:

1. mislabelled rows fall on at least one vendor — **pass** (elevenlabs 2 → 1).
2. unnamed rows rise on no vendor — **fail** (elevenlabs 3 → 7).
3. no dwell number worsens — **fail** (elevenlabs unknown-speaker runs 13 → 16,
   unknown row frames 2 075 → 2 534, and the same on rows with no speaker at all).
4. rows-per-turn distributions unchanged and both harness legs hold — **pass**
   (distributions identical on all three vendors in all three arms; both legs and
   both over-split gates PASS on the recorded numbers).

Two of four fail, so it is reverted. **No product code changed.** No bound,
assertion or gate was weakened to move a number.

### Why the prediction failed, which is the finding worth keeping

(A)'s speechmatics mislabel win is **entirely uncontested-thin**. The four wrong
names it removes sit on rows where the thin sliver is the *only* cluster
overlapping the row — a fragment inheriting a neighbour's identity with nothing
arguing against it. The contest test therefore preserves exactly the rows (A)'s
win came from. "Wrong" and "contested" are very nearly disjoint on this capture,
not correlated, which is the opposite of the assumption behind (C).

That also retires the shape of rule point 3 was reaching for. Contest is not the
discriminator between an inherited sliver and a standing-alone sliver; on this
evidence an inherited sliver usually *is* alone.

### Method (identical to the (A)/(B) pass, so the columns are comparable)

All three arms sat behind one temporary environment switch
(`LUMEN_LOCAL_EVIDENCE_EXPERIMENT`, unset | `A` | `B` | `C`), unset being
byte-for-byte today's behaviour and the switch additionally inert unless
`debug_assertions` is on, so no shipped build could reach another arm. Verified
before measuring: unset gives `1 314 passed / 0 failed / 40 ignored`, the recorded
baseline exactly.

The two desktop gates are blind to this Rust code on the pinned path, as recorded
above, so the three per-vendor evidence manifests were moved aside, every arm was
replayed from this tree through `scripts/build-meeting-evidence-capture.sh`, and
the tests scored the replayed rows ("LEGACY DIAGNOSTIC"). Every replay read its
finals from an untouched copy of the source captures, never from the previous
arm's output. **Control:** two independent baseline replays produced identical
metrics on every extracted line. Afterwards the capture directory was restored
and all 31 top-level files verified byte-identical by sha256 to the pre-run
snapshot, and both gates re-run on the restored pinned path returned 9 + 9 = 18,
back to baseline.

**(A) below is re-measured in this session, not copied from the table above. It
reproduces the recorded (A) column on every line.**

### Gate 1 — `meetingRowTruth.test.ts`, replay path

File result: baseline 11 failed / 19 passed; (A) 12 / 18; (C) 11 / 19. **(C)'s
failing set is identical to baseline's, test name for test name** — it neither
adds nor fixes a failure. (A)'s extra failure is
`soniox > prints one speaker header per continuous same-speaker turn`.

| metric | vendor | baseline | (A) naming takes the bar | (C) bar only when contested |
| --- | --- | --- | --- | --- |
| named rows | speechmatics | 246 | 236 | 246 |
| mislabelled rows | speechmatics | 21 | **17** | 21 |
| unnamed rows | speechmatics | 9 | **19** | 9 |
| interjection row recall | speechmatics | 0/2 | **1/2** (1 unnamed) | 0/2 |
| 0.3–3.0 s band row recall | speechmatics | 0/4 | **1/4** (1 unnamed) | 0/4 |
| named rows | soniox | 54 | 48 | 54 |
| mislabelled rows | soniox | 1 | 1 | 1 |
| unnamed rows | soniox | 3 | **9** | 3 |
| interjection row recall | soniox | 1/2 (1 unnamed) | 1/2 | 1/2 |
| named rows | elevenlabs | 28 | 23 | **24** |
| mislabelled rows | elevenlabs | 2 | **1** | **1** |
| unnamed rows | elevenlabs | 3 | **9** | **7** |
| clusters that still hold a named row | elevenlabs | 3 of 3 | **2 of 3** | **2 of 3** |
| interjection row recall | elevenlabs | 1/1 | 1/1 | 1/1 |

Turn continuity is untouched by all three arms: span counts (38 / 24 / 18),
rows-per-span max and mean (30 / 6.71, 7 / 2.33, 5 / 1.72) and the full
rows-per-span distributions are identical everywhere. Multi-row spans 25 / 13 / 6.
The distributions, rows-per-span → span count, the same in all three arms:
speechmatics `{1:13, 2:3, 3:1, 4:4, 5:3, 6:3, 9:1, 11:1, 12:2, 13:1, 14:1, 18:1,
20:1, 21:1, 24:1, 30:1}`, soniox `{1:11, 2:5, 3:3, 4:1, 5:3, 7:1}`, elevenlabs
`{1:12, 2:2, 3:2, 4:1, 5:1}`. Spans excluded for holding a row named for somebody
else: speechmatics 3 at baseline and under (C), 2 under (A); soniox and elevenlabs
0 in every arm. The soniox 0.3–3.0 s band row recall is 1/2 (1 unnamed) at
baseline and 1/2 in both arms — the one band metric neither arm moves.

`impureRows` is still **not measurable on the replay path** — the test aborts
first because every replayed row holds at most one scoreable final. Unchanged
from the previous pass; it is not estimated here.

### Gate 2 — `meetingCaptionQuality.test.ts`, replay path (the LUM-0154 dwell)

File result: 13 failed / 102 passed in all three arms.

| unknown-speaker dwell | baseline | (A) | (C) |
| --- | --- | --- | --- |
| speechmatics runs | 205 | 214 | 205 |
| speechmatics median | 2 400 ms | 2 640 ms | 2 400 ms |
| speechmatics p90 | 63 120 ms | **76 560 ms** | 63 120 ms |
| speechmatics worst | 116 640 ms | 116 640 ms | 116 640 ms |
| speechmatics unknown row frames | 13 471 | **17 591** | 13 471 |
| soniox runs | 11 | 17 | 11 |
| soniox median | 5 760 ms | **15 840 ms** | 5 760 ms |
| soniox p90 | 21 840 ms | **81 120 ms** | 21 840 ms |
| soniox worst | 27 840 ms | **87 120 ms** | 27 840 ms |
| soniox unknown row frames | 432 | **1 988** | 432 |
| elevenlabs runs | 13 | 17 | **16** |
| elevenlabs median / p90 / worst | 48 480 / 83 760 / 83 760 ms | unchanged | unchanged |
| elevenlabs unknown row frames | 2 075 | **2 738** | **2 534** |

Rows carrying no speaker at all move the same way, and they are the reason the
dwell condition fails. Runs / median / p90 / unknown row frames:

| rows with no speaker at all | baseline | (A) | (C) |
| --- | --- | --- | --- |
| speechmatics | 191 / 2 160 ms / 65 040 ms / 12 628 | 201 / 2 400 / 76 800 / 16 760 | 191 / 2 160 / 65 040 / 12 628 |
| soniox | 5 / 15 840 ms / 28 080 ms / 307 | 11 / 42 240 / 81 120 / 1 863 | 5 / 15 840 / 28 080 / 307 |
| elevenlabs | 13 / 48 480 ms / 83 760 ms / 2 075 | 17 / 48 480 / 83 760 / **2 738** | **16** / 48 480 / 83 760 / **2 534** |

(C) is inert on speechmatics and soniox here too; the only movement is the
elevenlabs column, and it moves the wrong way.

### Gates 3–6 — unchanged under (C)

- `scripts/der-meeting-turn-benchmark.sh` with `LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1`:
  exit 0 at baseline and under (C), same line — DER 14.87 %, B³-F1 1.000, clusters
  4 vs roster 4, spurious 0, over-split gate PASS.
- `scripts/der-shortturn-benchmark.sh` with the same flag: exit 0 both — DER
  52.24 %, B³-F1 0.714, clusters 1 vs roster 2, spurious 0, over-split gate PASS.
- `scripts/speaker-harness.sh`, both legs under (C): PASS, bounds untouched —
  librispeech-20spk best DER 14.37 %, pipeline B³-F1 0.967; ami-es2004a slice DER
  27.65 %, pipeline B³-F1 0.905.
- `cargo test --bin lumen -- --test-threads=1`: baseline 1 314 passed / 0 failed /
  40 ignored. (A) 1 311 / 3. **(C) 1 312 / 2** — `live_transcript_buffer::tests::`
  `a_better_supported_challenger_still_takes_a_row_that_is_mostly_pause` and
  `both_relabel_writers_reach_the_same_verdict_on_the_same_evidence`. (A)'s third
  failure, `the_relabel_bar_leaves_one_sentence_across_three_finals_on_one_turn`,
  passes under (C): that pinned row is uncontested-thin, which is precisely the
  case (C) was built to keep.
- `cargo fmt --check`: clean. `node scripts/check-repository-privacy.mjs`: OK.
  `cargo clippy --bin lumen --all-targets -- -D warnings`: **fails, 13 errors,
  all pre-existing debt** — 15 citations in `transcription/live_vendor_session.rs`,
  1 in `db/mod.rs`, 3 in `live_transcript_buffer.rs` test helpers (an unused test
  function and two `Default::default()` field assignments). The citation set is
  identical before and after the revert — the same three helper citations, shifted
  only by the line count of the removed switch — so none of it belongs to this arm.
  It fails the same way on a clean tree at this commit.

### Desktop pre-existing failure count

| path | baseline | (A) | (C) |
| --- | --- | --- | --- |
| pinned (repo as it stands) | 18 (9 + 9) | 18 | 18 |
| replay (manifests moved aside) | 24 (11 + 13) | 25 (12 + 13) | 24 (11 + 13) |

### What this leaves behind

1. **(C) is a smaller (A), on one vendor only.** It reproduces (A)'s single
   elevenlabs mislabel win and roughly two thirds of (A)'s elevenlabs unnamed-row
   loss, and is inert on the two vendors where (A)'s mislabel win actually lived.
   It is the same unknown-rows-for-wrong-names swap at reduced scale, which is
   still a swap.
2. **Contest is the wrong discriminator, and that is now measured rather than
   argued.** The wrong names on this capture are overwhelmingly uncontested — one
   thin observation, no competing account — so any rule keyed on "another cluster
   disagrees" cannot reach them.
3. **A dominating rule has to look at where the sliver came from, not at how many
   clusters touch the row.** The distinguishing signal (A)'s refusals actually
   carry is inheritance from an adjacent row, not contest inside the row. Nothing
   measured so far tests that directly.
4. The measurement caveat in the previous section stands unchanged and was
   re-confirmed here: on the pinned path all three arms tie, and the tie is an
   artifact.
5. **One honest limit on the two inert columns.** These gates score outcomes, not
   refusals. On speechmatics and soniox (C) is identical to baseline on every
   extracted figure, and the instruments cannot tell that apart from "(C) refused
   some names and every refusal was repaired back to the same name downstream".
   The claim that contest cannot reach (A)'s win does not depend on that: it
   follows from (C) reproducing none of (A)'s speechmatics movement, whichever of
   the two stories produced the identical column.

## Corpus measurement — 2026-08-19

The owner reported rows reading `Unknown speaker` from a live meeting (finding 8). Measured on
the local corpus rather than reasoned about, and the result disconfirms the obvious explanation.

**How many.** 5,850 of 108,991 rows (**5.4%**) carry no speaker at all — the `unattributed` case
in `speakerDisplay.ts`, the one that genuinely has no cluster id and therefore cannot be bulk
corrected either. They appear in 151 of 278 meetings, so this is ordinary, not one bad capture.

**"Too short to embed" does not explain it.** `MIN_EMBED_TURN_MS` is 1,200 ms, so the natural
story is that these rows are simply too short for the embedder. Split by duration:

| row length | unattributed | attributed | unattributed rate |
| --- | ---: | ---: | ---: |
| under 1,200 ms | 5,243 | 81,975 | **6.0%** |
| 1,200 ms or more | 607 | 21,166 | **2.8%** |

Being short roughly **doubles** the risk — a real effect, and it is this ticket's subject. But
**94% of short rows do get a speaker**, so shortness is a risk factor and not the cause. A fix
aimed only at "rows below the embedding floor" would leave most of the 5,850 exactly where they
are, and would be measured as a success against the wrong denominator.

It also means the 607 unattributed rows that are *long enough to embed* are the more interesting
group: they had the duration and still got nobody.

**No acoustic evidence survives to check against.** `transcript_segment` carries
`acoustic_verdict`, `acoustic_owner` and `acoustic_overlap_ms`, which would have said whether the
engine knew the owner and failed to apply it. All three are **NULL on all 108,991 rows**, and the
three column names appear **nowhere in the Rust source** — no reader, no writer. They are dead
columns from a version no longer in the tree. So "the engine knew and did not use it" cannot be
tested from stored data at all; that evidence would have to be captured live.

Neither finding changes this ticket's scope. Both change what a fix has to be measured against,
which is why they are recorded here rather than acted on.

### The 607 long rows: three explanations tested, three disconfirmed

The 607 unattributed rows that were **long enough to embed** are the group this ticket's premise
does not cover. Three plausible causes were tested against the corpus. None survives.

**Not a cold start.** If the cause were "no speaker exists yet", they would cluster at the
opening of a meeting. They do not: **560 of 607 occur later than the first minute**, 34 inside
the first minute, 13 in the first ten seconds. By then the meeting has speakers.

**Not crowding.** If the cause were too many candidate voices, the rate would climb with the
number of speakers. It is flat:

| speakers in meeting | long-unattributed rows | rate |
| --- | ---: | ---: |
| 2–3 | 26 / 6,511 | 0.40% |
| 4–6 | 235 / 41,951 | 0.56% |
| 7–9 | 173 / 34,447 | 0.50% |
| 10+ | 168 / 25,845 | 0.65% |

A ten-speaker meeting is 1.6× a three-speaker one, and the middle is not monotonic. The apparent
signal — affected meetings have a median of 7 speakers against 5 overall — is a selection
artifact: longer meetings hold more rows and so more chances to contain at least one.

**Not duration.** Established above: 94% of short rows do get a speaker.

So the obvious three fixes — lower the embedding floor, seed speakers earlier, disambiguate
crowded rooms — would each be built against a cause the data does not support. What is left is
per-row: something about these particular 607 rows, which the stored data cannot show because
`acoustic_verdict`, `acoustic_owner` and `acoustic_overlap_ms` are NULL on every row and have no
writer in the source. Answering it needs live capture of the attribution decision, not more
queries.

Recorded so the next person spends their day on the fourth hypothesis rather than the first three.

### Finding 1 is a symptom of this ticket, not a separate defect — 2026-08-19

The labelled-audio suite prints the failing span, and it settles how two of the reader's findings
relate. `prints one speaker header per continuous same-speaker turn`, elevenlabs:

```
86.0-92.2s A talking without stopping, 5 rows, 3 headers:
  "Speaker 3"       "And if it's somewhat similar t"
  "Speaker 3"       "what you have on mobile phone,"
  "Speaker 3"       "ier to browse and navigate als"
  "Unknown speaker" "Yeah."
  "Speaker 3"       "Maybe."
```

One person talks without stopping for six seconds. Five rows is fine — the grouper folds
consecutive same-owner rows under one header. **Three headers is not**, and the reason is the
single `Unknown speaker` row sitting in the middle of the run. It ends the paragraph, and the
speaker's name is printed again after it.

So the reader's finding 1 — "sentences breaking into two or more lines", the name reappearing
mid-thought — is here **caused by** finding 8, an unattributed row interrupting a same-speaker
run. Attributing that row correctly fixes both. Suppressing the header without attributing it
would only hide one of them, and would print somebody else's name over the interjection whenever
the row genuinely belongs to another voice, which is the LUM-0192 hazard this ticket exists to
respect.

Worth noting a second defect visible in the same span: the third row begins `"ier to browse"` —
the tail of a word whose head is on the previous row. That is LUM-0227, reproduced here in the
suite rather than only in corpus queries, which means that ticket also has a local measurement to
be judged against.

### What this changes for anyone picking this up

The order is settled by the data: fix attribution for these interrupting rows, and the header
duplication resolves with it. Do not start at the display layer — the header count is downstream
of the attribution, and a display fix would score against a test whose subject is the attribution.

## Fixed: unknown rows now resolve during the meeting — 2026-08-19

The measurement finally named a cause, and it was not the attribution logic.

`finalize_adjacent_unattributed_fragments` — the conservative two-sided repair that names a row
sitting between two rows of the same speaker — ran in exactly **one** place:
`flush_live_transcript_buffer`, which only `stop_recording` calls. So a row this repair *could*
name sat unattributed for the entire session and resolved when the reader pressed stop.

Measured on the labelled replay, speechmatics: **35 rows named at the final frame**, 30 of them by
this repair and 5 by `finalize_adjacent`. The worst had read `Unknown speaker` for **117 of 120
seconds**. Soniox showed the same shape with a 28-second worst case.

That is the reader's finding 8, exactly: an unknown row that never resolves while they are
watching, and then a relabel of text they have already read.

### The fix

The heartbeat already ticks every 100 ms and already has a 10-second branch for quota checks. The
same repair now runs there. It is the identical call stop makes — conservative, two-sided, never
promoting a weak cluster or guessing across a speaker boundary — so running it earlier does not
change *what* it decides, only *when* the reader is told. When it resolves anything it emits
`speaker-updated` so the surface refreshes.

On the 10-second branch rather than every tick, because it walks the segment list and a long
meeting has a lot of segments.

### Why this is safe to run repeatedly

Idempotence is the load-bearing property: on a 10-second tick, a repair that kept finding work
would rewrite rows for the length of a meeting, and every rewrite is text moving under somebody
reading it. `the_adjacency_repair_is_idempotent_so_it_can_run_on_a_heartbeat` pins it — the first
pass resolves the row, five further passes resolve nothing and change nothing.

### What this does not do

It does not attribute rows the repair cannot reach: a one-sided tail still gets no guess
(`finalize_does_not_guess_a_one_sided_unattributed_tail` still holds), which matches the owner's
answer that a genuinely unknown row should stay visibly unattributed rather than be guessed at.

It also cannot be scored by the replay suites, because they call the repair once at the end
regardless — the harness cannot express "mid-session". The evidence for this change is the cause
measurement above plus the idempotence test, not a moved scorer number.

### Verification

- `cargo test --bin lumen -- --test-threads=1` — 1327 passed, 0 failed.
- `cargo fmt --check`, `cargo clippy --all-targets` (warning count unchanged), privacy — clean.

### The trade was not real — withdrawn 2026-08-19

The section below claimed the engine trades unknown rows for wrong names, on the strength of
interjection row ownership going from 1-of-2 to 0-of-2. That evidence does not support it, and the
section is kept only so nobody re-derives the same wrong reading.

`push_replay_final` labels each captured final `provider-{index}` when the capture carries no
vendor label, and no capture carries one — `speaker_label` is not a field on
`TranscriptSegmentRow`. A distinct vendor speaker per final makes `provider_compatible` false at
every boundary, so every final opens its own turn: 264 segments, 264 turn_keys, one 17.7-second
turn rendered as 48 rows of a word or two.

With one final per row, *"absorbed into a row whose majority is D"* describes a **vendor final
that mixes two speakers' words** — which this suite explicitly never asserts on, calling it "the
vendor's mixing, not ours" — not a membership decision Lumen made.

So there is no measured trade, and this ticket's membership half is not currently measurable by
either capture. That is why these assertions have failed for so long without moving: the input
they need has never been written down. What would unblock them is a capture that records the
vendor's speaker label per final, which only helps new captures.

### The reading that produced it, kept as a warning — 2026-08-19

Scoring today's engine surfaces something the end-state counts hide, and it qualifies the fix
above rather than confirming it.

Interjection recall, all three vendors: **0 of 2, with 0 unnamed rows.** Both labelled
interjections are absorbed into a *neighbouring speaker's* row:

```
A 35.18-38.06s absorbed into a row whose majority is D labelled "Speaker 1"
A 96.27-98.96s absorbed into a row whose majority is B labelled "Speaker 2"
```

On the committed capture soniox scored 1 of 2 with one row unnamed. So the engine has moved from
*"this short turn gets its own row, and we do not know whose it is"* to *"this short turn is
folded into whoever is talking around it"*. Zero unknown rows, and speaker A's words printed
under speaker D's name.

**That is finding 3 bought with finding 8.** The reader reported both. Trading one for the other
is not progress, and the end-state metric scores it as an improvement because it counts unknowns
and not wrong names.

**What this means for the heartbeat change above.** The end state is identical either way — the
replay applies the repair at the end regardless — so running it earlier does not create a wrong
name that was not already going to appear. It makes the *correct* names arrive during the meeting
instead of at stop, and it makes the *incorrect* ones arrive sooner too. For a row the repair gets
right that is a clear win; for one it gets wrong the reader now sees a confident wrong name for
longer instead of an honest unknown.

That is in tension with the owner's answer that a genuinely unknown row should stay visibly
unattributed rather than be guessed at. The heartbeat change does not decide anything new, so it
does not violate that answer — but it does surface the existing guesses sooner, and if the
absorption above is judged a guess, the right fix is to stop making it, not to delay showing it.

**A proposed next step, withdrawn after tracing it.** The obvious narrow fix looked like: make the
two-sided adjacency repair check a row's own acoustic evidence before accepting its neighbours'
name. That targets the wrong stage.

`finalize_adjacent_unattributed_fragments` names rows. The scorer says the interjections are
**absorbed into** a neighbouring row — their words are part of speaker D's row, not sitting in a
row of their own that was then mislabelled. Naming is downstream of that; by the time the repair
runs there is no separate row left to name differently. On the older capture soniox reported
`A 96.27-98.96s got a row of its own, and that row carries no speaker id`, and today it reports
`absorbed into a row whose majority is D`. The thing that changed is **membership**, not naming.

So the defect lives in the turn ledger's reuse decision — whether a short turn by another voice
may join the open membership — which is LUM-0223's subject and the area where ten prior routes
were already closed by measurement. It is not a one-condition change to the repair, and anyone
starting from the repair will spend a day proving that.

**What the scorer is worth here.** It distinguishes the two failure modes by name — "got a row of
its own, and that row carries no speaker id" versus "absorbed into a row whose majority is D" —
so a membership change can be judged directly rather than inferred from a count. That is the
starting position this problem did not have before.

### Why the membership assertions cannot pass: traced to the harness — 2026-08-19

Instrumented rather than reasoned about. `LUMEN_TURN_DEBUG` on the reservation decision, over the
meeting-capture replay:

```
TURNDBG start=1000 prov_ok=false ac_ok=true local_owner=None active_owner=None
  prov_turn=Some(ScopedProviderTurn { vendor: "legacy", opaque_token: "provider-99673bfa50c9d480" })
  active_prov=Some(ScopedProviderTurn { vendor: "legacy", opaque_token: "provider-a1b9246e6ed41232" })
```

`prov_ok=false` at **every** boundary, with a **different `opaque_token` on every final**, while
`ac_ok=true` throughout. The replay hands the ledger a distinct vendor speaker per final, so the
ledger correctly refuses to continue the turn — and every final becomes its own visible row.

On pristine code, all three vendors: **264/264, 59/59, 32/32 segments per turn_key.** One visible
row per vendor final. A 17.7-second continuous turn renders as 48 rows of a word or two.

Note `vendor: "legacy"` — this path never reaches the vendor-epoch lane at all, so the
provider-turn scoping the real adapters use is not exercised either.

**Two candidate causes tested and ruled out**, so nobody repeats them:

1. *The `provider-{index}` fallback in `push_replay_final`.* Replaced with a stable, validator-
   accepted label (`"0"`). Turn count unchanged at 264. The distinct tokens come from some other
   path — `ReplayTurnTokens::resolve` collapses absent labels to one slot correctly, so the
   remaining suspect is how finals are recovered from the capture frames.
2. *`LocalRangeEvidence::SweepContradiction` calling `close_active`.* A short final inside a long
   acoustic run looked like a plausible turn-closer. Made it behave as `None`; turn count
   unchanged at 264. The sweep rule is not implicated.

**What this means.** Turn membership is not measurable by this harness. Every membership number
read from a regenerated capture — turn continuity, rows per span, interjection row ownership —
describes a structure the replay manufactured. Attribution (`speaker_id`) *is* genuinely
re-derived and those numbers stand.

**Fixed, and it was simpler than that — 2026-08-19.** `push_recovered_final` passed a
session-unique `provider-{cursor}` label, documented as "the honest input: it hands the engine no
vendor-correlation crutch". It does the opposite: a label that changes at every final is the
strongest available assertion that the floor changed hands every time. Passing `None` — the
neutral input the comment was reaching for, and what the sibling DB-sourced replay already does —
replays the same captures as **44 / 21 / 28 rows** across the three vendors at 9 to 18 words each,
instead of 264 / 59 / 32 at 1.5 to 10. Rust suite unchanged at 1327 passing.

**It does not move the row-truth scorers**, and that corrects the framing above. Those metrics
count speaker *headers*, which depend on attribution, not membership — which is why the numbers
are identical either way. So the harness label was never the blocker for the failing assertions;
it was a fidelity defect in what the capture looked like, and any future test that does read
membership was until now reading a structure the replay invented.

**What is still blocking findings 1 and 3** is therefore not the capture. The failing assertions
are `never renders a row mixing finals attributed to two different people`, `gives every
interjection it heard a row of its own` (0 of 2 on all three vendors), and one mislabelled row on
speechmatics. Those are attribution and vendor-final composition, measured on real data, and they
are the live subject.

**What would additionally make membership measurable.** A capture carrying a vendor speaker label
stable across a speaker's consecutive finals. `LiveReplayFinal` already has `speaker_label` and
`turn_key` fields and `ReplayTurnTokens::resolve` already prefers them, so the receiving half
exists; what is missing is a capture that records one. `SourceCaptureRow` parses neither field,
and `TranscriptSegmentRow` — what the capture writer serialises — has no label to give it.

That is the whole blocker for findings 1 and 3, and it is why these assertions have failed for so
long without moving.

### The interjection failure is boundary precision, not a missing row — 2026-08-19

With membership no longer manufactured by the harness, the failing assertion can finally be read
for what it is. Speechmatics around the labelled interjection (truth: speaker A, 35.18–38.06 s):

```
27600-35080  spk=<surrounding>  16 segments
35080-36240  spk=<other>         2 segments   <- the interjection, its own row
36240-38240  spk=<surrounding>   6 segments
```

The engine **does** detect the interjection and **does** give it a row of its own with a different
speaker. `gives every interjection it heard a row of its own` still scores 0 of 2, because the
row closes at 36.24 s while the speaker keeps talking until 38.06 s — so most of the interjection's
words fall into the *following* row, whose majority owner is the surrounding speaker. That is what
the scorer reports as "absorbed into a row whose majority is D".

**So the defect is a boundary landing ~1.8 s early, not a turn that was never opened.** Those are
different problems with different fixes, and the previous reading — that short turns are folded
into their neighbours — described the symptom rather than the mechanism. A fix that makes the
engine *more willing* to open a row for a short turn would not help here; it already opens one.

Boundary positions in that stretch are 27600, 35080, 36240, 38240, 40040, 44240 — gaps of 7.5, 1.2,
2.0, 1.8 and 4.2 s. They are not quantised to `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`, so a coarse
context grid is not the immediate explanation either.

This is the live subject for findings 1 and 3, and it is now measurable on real data through the
free lane.

### Routes eliminated for the boundary-precision defect — 2026-08-19

Five candidate fixes were considered for the ~1.8 s early boundary above. All are closed, four by
measurement and one by reading what the code already does. Recorded so the next attempt starts at
the sixth.

1. **The harness's per-final vendor label.** Real, and fixed — it was manufacturing one row per
   final. But the row-truth scorers count speaker headers, not memberships, so their numbers are
   identical either way. It was a fidelity defect, not this defect.
2. **`SweepContradiction` closing the active turn.** A short final inside a long acoustic run
   looked like a plausible turn-closer. Made it behave as `None`; turn count unchanged. Not
   implicated.
3. **The two-sided adjacency repair naming the row from its neighbours.** Wrong stage. The repair
   names rows; by the time it runs the boundary has already been placed.
4. **A finer acoustic context cadence.** `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS` is 4 s, and the
   constant's own doc records the experiment: *"The captured 20-reader audio-clock gate resolves
   20/20 at 4 s; 2 s resolved 18/20 while increasing work."* A shorter cadence is measurably
   worse, not better. Closed before it was tried.
5. **Making the ledger more willing to open a row for a short turn.** It already opens one — see
   the boundary trace above. The row exists; it ends too early.

What remains is the acoustic segmenter's boundary placement itself: the interjecting speaker keeps
talking for 1.8 s after the engine hands the floor back. That is diarization resolution rather
than a rule in this buffer, and nothing in the five routes above reaches it.

### The mechanism, measured: rows get a confident name where there is no evidence — 2026-08-19

Instrumented `local_range_evidence` over the replay and printed the acoustic candidates for every
span in the failing stretch. The result names the defect precisely.

```
span=35080-35400  dur=320   candidates=[(<other>, 320)]     <- full coverage
span=35400-36240  dur=840   candidates=[(<other>, 76)]      <- 76ms of 840ms, below the half bar
span=36240-36320  dur=80    candidates=[]
span=36320-36880  dur=560   candidates=[]
span=36880-37360  dur=480   candidates=[]
span=37360-37520  dur=160   candidates=[]
span=37520-37840  dur=320   candidates=[]
span=37840-38240  dur=400   candidates=[]
span=38240-39520  dur=1280  candidates=[(<surrounding>, 1280)]  <- full coverage again
```

**The acoustic timeline has a two-second hole**, 36.24 s to 38.24 s — exactly the stretch where the
labelled truth says the interjecting speaker is still talking. Not a wrong answer: *no answer*.
That is what overlapping speech does to a diarizer.

And yet every row inside that hole is committed with a speaker and
`speaker_update_reason = local_first_window` — named for the **surrounding** speaker, whose only
acoustic support begins at 38.24 s, after the hole ends.

So the defect is not that the engine mis-weighs evidence. It is that a row with **no acoustic
evidence of its own** still receives a confident name, borrowed from a window that does not cover
it. That is finding 3 in one sentence, and it is the coverage-bar asymmetry this file has recorded
before: `local_range_evidence` applies a half-span bar, and the path that actually names the row
does not.

### Why this is now a decision rather than a puzzle

The owner was asked what a reader should see when Lumen genuinely cannot tell who spoke, and
chose: **keep it visibly unattributed rather than guess**. A two-second hole in the timeline is
exactly that case, and the current behaviour is the guess.

Honouring that answer means a row whose own span has no acoustic coverage should not inherit a
name. The cost is more `Unknown speaker` rows — finding 8 — so the change must be measured on both
scorers together, which is now possible for free. It is a deliberate trade with a stated
preference behind it, not a tuning question, and it should be made as one.

### What was deliberately not done here

The change itself. It alters the rule that names most rows in a meeting, at the end of a long
session, in the subsystem where this work has been least reliable. The evidence above is
reproducible in seconds; the change deserves its own pass with both scorers read before and after.

### The remaining cases are diarization accuracy, not an attribution rule — 2026-08-19

The hole measured above turned out to be **temporal**, and that changes the conclusion.

`local_range_evidence` reports no candidates for 36.24–38.24 s *at commit time*. By the time the
bounded boundary planner runs, the timeline has caught up and does cover that stretch — and it
attributes it to the **surrounding** speaker. So the rows are not named from absent evidence.
They are named from evidence that arrived late and disagrees with the labelled truth.

Tested rather than assumed. `may_replace_visible_speaker` returns `true` unconditionally for a
first attribution — *"a row with no speaker is a first attribution, not a correction, and this
rule never blocks one"* — so a guard was added requiring the challenger to have actually been
heard inside the row (`challenger.windows > 0`, using fields the evidence already carries, so the
planner's zero-allocation contract holds). Every scorer number was **identical**: `unnamedRows=0`,
`rowRecall=0/2`, `mislabelledRows` unchanged on all three vendors. The guard never fires, because
the challenger does cover the row by then.

**Reverted**, per the standing rule that a behaviour change with no measured benefit does not
ship — even a defensible one.

So what is left of findings 1 and 3 on this fixture is the **segmenter's own accuracy during
overlapping speech**: it hands the floor back ~1.8 s before the interjecting speaker stops, and
the transcript faithfully renders that. No rule in the transcript buffer is misreading the
evidence; the evidence itself is wrong for that stretch.

That is the honest end of this line of investigation, and it explains why the ten routes closed
before this one all failed: they were all looking for a rule that mis-weighs good evidence, and
the evidence is not good.

**What would actually move it** is diarization quality on overlapping speech — a different kind of
work from anything in this ticket, and one whose first step is deciding whether Lumen's on-device
segmenter can be improved or should defer to a vendor's diarization where one is available.

## The heartbeat fix, now measured — 2026-08-19

The mid-session repair shipped earlier today could not be scored: the replay called
`finalize_adjacent_unattributed_fragments` **only at stop**, so it stopped modelling the app the
moment production started calling it on the recording heartbeat. And it is the frame-by-frame
snapshots, not the closing one, that the dwell scorers read — so every row the repair can name
read `Unknown speaker` for the whole replay and resolved in the final frame, which is exactly the
defect the change exists to remove.

The replay now runs the same repair every 42 frames, which is the heartbeat's 10 s branch at the
capture's 240 ms frame cadence. `"Unknown speaker"` dwell over the same 120 s of audio:

| | repair at stop only | heartbeat modelled |
| --- | ---: | ---: |
| speechmatics runs | 205 | **29** |
| speechmatics unknown row-frames | 13,471 | **467** |
| speechmatics worst single row | 116.6 s | **13.7 s** |
| soniox runs | 11 | **6** |
| soniox unknown row-frames | 432 | **176** |
| soniox worst single row | 27.8 s | **15.8 s** |
| elevenlabs unknown row-frames | 2,075 | **914** |

So the reader's finding 8 — a row that reads `Unknown speaker` for most of a meeting and then
flips — is measurably fixed, not merely argued. Speechmatics loses 96% of its unknown row-frames
and its worst case falls from most of the meeting to under fourteen seconds.

**Three rows are unchanged, and checking why corrected the first explanation.** The claim here
was that ElevenLabs' long-unattributed row is a one-sided tail the repair refuses. That is wrong.
Two of its three remaining rows have the **same speaker on both sides** and are exactly the shape
the two-sided repair exists for:

```
17379-17681  'I mean,'                 prev == next
30920-32799  'something like that…'    prev != next   <- genuinely one-sided
96259-98399  'Um, my granddad can'     prev == next
```

They are left alone by the `acoustically_contradicted` guard, not by the tail rule. That guard
refuses an inheritance when the acoustic timeline names a different voice for any row in the run,
and its comment says why: *"Inheriting a short unattributed run from the identical speaker on both
sides is right for that person's own filler — 'yeah', 'mm hmm' — and catastrophic for somebody
else's interjection, which has exactly the same shape."*

**And `96259-98399` is precisely the labelled interjection at 96.27–98.96 s.** So on ElevenLabs
the engine is refusing to put speaker A's words under speaker B's name — the reader's finding 3 —
and paying for it with an `Unknown speaker` row, the reader's finding 8. That is the owner's
stated preference being executed, and it is why ElevenLabs reports `mislabelledRows=0` while
still carrying unattributed rows.

The two findings are in direct tension on this exact row, and the engine already makes the choice
the owner asked for. That is worth knowing before anyone "fixes" the remaining unknown rows.

**Why the harness change is a correctness fix rather than tuning.** A replay whose repair cadence
does not match production measures an app that does not exist. This one now matches, and the
number it reports moved by two orders of magnitude — which is also a warning about how much any
earlier dwell reading was worth.

Verified: `cargo test --bin lumen -- --test-threads=1` 1327 passed, 0 failed; fmt and privacy
clean.

## 2026-08-20 — this ticket, not LUM-0223, holds most of the error

Measured at HEAD `db7aca5b` with `bash scripts/speaker-harness.sh`, AMI ES2004a 720–840 s.
The harness had been filtering the decomposition out of its own summary; it now prints.

```
thresh  clusters   B3-F1   purity     DER%    miss%      FA%    conf%
  0.40         6   0.905    0.971    27.65    25.49     0.60     1.56   <- shipped
  0.45         7   0.876    0.971    28.79    25.49     0.60     2.70
  0.55         9   0.864    1.000    30.06    25.49     0.60     3.97
  0.70        22   0.463    1.000    43.95    25.49     0.60    17.86
=> OVER-SPLIT WATCH: clusters 6 vs truth roster 4 => spurious 2
```

**Missed speech is 25.49% of 27.65% total DER — 92% of our error.** Confusion, the
"words land on the wrong speaker" symptom that LUM-0223 has been chasing through eight
eliminated approaches, is **1.56%**. We have been working the small term.

**`miss%` does not move by one hundredth across the whole 0.40→0.90 sweep.** It is fixed
before clustering runs. No threshold, no relabel rule, and no turn-ledger change can reach
it — which is consistent with every rule-shaped attempt on LUM-0223 failing to move the
reader-visible outcome.

Candidate causes, in suspected order — being decomposed now against the same fixture:
1. overlapped frames dropped (`segmentation.rs` makes a two-speaker frame nobody's turn);
2. turns under the 1.2 s embed floor (`MIN_EMBED_SAMPLES = 19_200`) — this ticket's
   original subject, and backchannels in a four-person meeting are mostly shorter;
3. pyannote's own missed speech, inherited from the model.

**Six clusters for four people** is the separate, clustering-reachable half: each spurious
cluster is a candidate "Unknown speaker" row. That half stays on LUM-0223.

This is the contradicting evidence LUM-0223's "no ninth approach" clause requires. The
eight eliminated attempts were all scored on row purity and attribution precision — both
confusion-side. None was scored against miss.

### 2026-08-20 — the 25.49% decomposed, with zero residual

Measured against the same AMI ES2004a 720–840 s fixture, in an isolated worktree pinned at
HEAD `266f46e8`. Reference speaker time in the window is 139.45 s; missed speech is 35.54 s.

| cause | seconds | % of ref speaker-secs | share of miss |
| --- | ---: | ---: | ---: |
| overlap frames zeroed (`popcount>=2` → `run_mask = 0`) | 19.13 | 13.72% | 54% |
| pyannote found 1 speaker where truth has 2+ | 11.39 | 8.17% | 32% |
| pyannote said silence, truth says speech | 2.42 | 1.74% | 7% |
| single-speaker run dropped under the embed floor | 1.71 | 1.23% | 5% |
| 10 s window tail pyannote never framed | 0.83 | 0.59% | 2% |
| reference speech past the last frame | 0.06 | 0.04% | 0.2% |
| **total** | **35.54** | **25.49%** | |
| **residual** | **0.00** | **0.00%** | |

**Overlapping speech, in two different forms, is 30.52 s of 35.54 s — 86% of all missed
speech.** The two forms are separate defects with separate fixes: 54% is us discarding
frames pyannote correctly flagged as overlap; 32% is pyannote itself reporting one speaker
where two or more were talking.

#### This ticket's own premise is now measured, and it was wrong

"Short turns never get a speaker" costs **1.71 s, 5% of miss**. Every one of the 46 runs
took one of two branches: 35 were attributed, 11 were dropped below 0.40 s
(`MIN_TURN_SAMPLES / 3`). **Zero** runs fell in the 0.40–1.20 s band, and **zero** turns
were refused by the embedder. The padding added for this ticket already recovers the whole
backchannel band, and the 1.2 s `MIN_EMBED_SAMPLES` floor — long treated as the binding
constraint on this ticket and on LUM-0223 — **costs essentially nothing**. Raising or
lowering it is not where the error is.

#### Ceilings

Zeroing out cause 1 alone would put DER at **13.93%**; the realisable bound is **14.15%**,
since pyannote's 7-class powerset can name at most two simultaneous speakers and this
window has moments with three or four. Emitting only the dominant speaker on those frames
reaches 20.34%. Two independent checks agree: the earlier overlap-crediting experiment
moved DER 27.65 → 18.34, i.e. 9.31 of the 13.50 points available, and the recovered
one-speaker time (10.19 s) matches wall-clock overlap (10.21 s) to 0.02 s.

**Architectural floor:** because the pipeline emits at most one speaker per instant,
21.57 s of concurrent reference speech is unreachable no matter how good segmentation and
clustering get — a **17.63% DER floor for any one-speaker-at-a-time design** on this
fixture. Current 27.65%, so ~10 points are genuinely available without changing that
design.

#### Why this does not simply reopen overlap crediting

Crediting overlap was measured three times and rejected on attribution precision
(46% / 58% / 55%), not on DER. The new reading of that result: with **six clusters for
four real people**, a credited overlap frame has a good chance of landing on a spurious
cluster and printing the wrong name. Honest cluster counts are plausibly the prerequisite
for overlap crediting rather than a competing approach — which puts LUM-0223's constrained
clustering first in the order, and re-tests crediting only after it lands.

Instrumentation is parked as an unapplied patch (`measure-miss-decomposition.patch`, both
additions `#[cfg(test)]`-only) rather than committed, because another unit had in-flight
work in the same files. Harness numbers before and after are identical: AMI 27.65% / 0.905
/ 6 clusters, LibriSpeech 17.94% / 0.944 / 18 clusters, both PASS.

### 2026-08-20 — a real 4.4-point DER gain that the B3-F1 gate blocks

`turns_from_masks` ends a run on any overlapped frame. So when B says "yeah" over A
mid-sentence, **A's turn ends even though A never stopped talking.** That costs twice: the
overlapped frames become nobody's turn, and A's sentence is embedded as two short
fragments instead of one, which is how one person becomes two clusters.

Fix built and measured: a run survives overlap **that still contains its own speaker**,
bounded so a long two-voice stretch (a handover, not an interjection) still closes it. This
does **not** emit two speakers at once — the interjector still gets no turn from those
frames, and the pipeline still names at most one speaker per instant.

Measured on `bash scripts/speaker-harness.sh`. LibriSpeech is **unchanged at
17.94% / 0.944 / 18 clusters at every setting** (it has no overlap), so this is an AMI-only
trade:

| tolerated overlap | AMI DER | B3-F1 | miss% | conf% | turns | gates |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| baseline | 27.65% | 0.905 | 25.49 | 1.56 | 35 | pass |
| 0.1 s (`/12`) | 26.63% | 0.902 | — | — | — | **pass** |
| 0.15 s (`/8`) | 25.86% | 0.899 | — | — | — | fail |
| 0.2 s (`/6`) | 25.08% | 0.897 | — | — | — | fail |
| **0.4 s (`/3`)** | **23.25%** | 0.888 | **21.05** | **1.57** | 32 | fail |
| unbounded | 20.49% | 0.849 | 18.11 | 3.21 | 23 | fail |

**The decisive row is 0.4 s: DER improves 4.4 points — 16% relative — while confusion is
1.57% against a baseline of 1.56%.** Attribution does not get worse. The entire gain is
recovered missed speech. Only B3-F1 falls, and it falls because turns got longer: B3-F1
weights by segment, so a turn that spans an interjection is scored impure even when every
word in it is credited to the right person. B3-F1 at 32 turns is not comparable to B3-F1
at 35.

Unbounded is genuinely bad and is correctly rejected — confusion doubles to 3.21%, which is
real misattribution from extending through handovers. The bound is what separates the two.

**Not shipped, and the `/12` row is why not.** It is the only setting that passes, and it
clears the 0.90 floor by 0.002 for 1 point of DER on a single 120 s fixture. That is a
number tuned to a gate, not a fix; this ticket's own history has three reverted commits
that looked exactly like it. Patch preserved as
`candidate-run-survives-brief-overlap.patch`.

**Two variants measured and rejected:**
- Embedding only the longest solo stretch of an extended run: DER 21.95%, B3-F1 0.811.
  Shorter-but-clean loses to longer-but-mixed — consistent with the embedder's known
  duration sensitivity.
- Letting `embedding_window` borrow frames where this speaker talks through another:
  **byte-identical to baseline on both legs.** No effect, so it does not ship.

**This needs an owner decision** (see `STATE-diarization-accuracy.md`): the change improves
the field-standard metric by 16% relative with attribution quality flat, and is blocked by
a local purity heuristic that is sensitive to turn length. Weakening a gate is not an
agent's call.

### 2026-08-20 — shipped, and verified on live paid vendor sessions

Shipped in commit `c156e9b3`: a run survives brief overlap that still contains its own speaker,
bounded at `MIN_TURN_SAMPLES / 11`. Harness: AMI DER **27.65% → 26.46%**, B3-F1 0.902
(time-weighted 0.973 → 0.970), LibriSpeech **unchanged** at 17.94% / 0.944 / 18 clusters.
1359 Rust tests pass, clippy and fmt clean.

**Live verification** — `speechmatics_meeting_attribution_of_turn_openings`, real paid
Speechmatics sessions on the registered AMI ES2004a 720–840 s fixture (PCM SHA-256 attested
against the registry before sending). Two runs per commit, same worktree, one commit apart:

| commit | rows | unattributed rows | durable speakers |
| --- | ---: | ---: | ---: |
| commit `a6419afd` (before) | 267 | 37 | **3 / 4** |
| commit `a6419afd` (before) | 265 | 36 | **3 / 4** |
| commit `c156e9b3` (after) | 267 | 35 | **4 / 4** |
| commit `c156e9b3` (after) | 266 | 34 | **4 / 4** |

**A speaker who was never durably identified now is, on both runs.** That is the owner's
"some speakers are not identifying correctly and showing as unknown", moved on the lane
that renders what they actually see. Unattributed rows fall by 2–3; `distinct_clusters`
is 4 in every run, before and after, and `dropped_audio_ms=0` throughout.

Honest limits: n=2 per commit on one 120 s slice with one vendor, and Speechmatics varies
run to run (rows 265–267). The unattributed delta is inside that variation; the
**3/4 → 4/4 change is not**, and it reproduced on both pairs.

A note on a false signal: the first before-run exited non-zero, which looked like the fix
turning a red test green. It was not — the panic is `unsafe meeting evidence storage
boundary`, the capture writer refusing to stage from a git worktree. Environmental, not
diarization. The numbers print before it and are unaffected. Re-run in a matched
environment for the comparison above.

## 2026-08-21 — the gate metric audit, and a pre-registered judgment for the 0.4 s bound

An independent audit of `der_eval.rs`'s B-cubed implementation (full trace in the run's
`findings/b3-scorer-audit.md`) established three things:

1. **The gated B3-F1 is per-turn, count-weighted, single-label, over hypothesis-defined
   elements.** No published diarization B-cubed uses hypothesis-defined elements. Verified
   numerically with the repo's own math: merging correct turns *lowers* the gated score with zero
   attribution change, and splitting correct turns *raises* it (0.847 → 0.916 in simulation) —
   the exact "purchasable by chopping rows" direction this ticket family has been burned by
   (commit `a7c92e49`, reverted as commit `6891fc9b`).
2. **The honest metric already ships.** `bcubed_weighted` (time-weighted, landed in commit `c156e9b3`
   with in-file rationale predating the 0.4 s question) is printed on every harness run and
   asserted by nothing. It is invariant under merging/splitting of correct turns, and it does
   catch real misattribution: the unbounded-overlap variant scores 0.954 with confusion 3.21%.
3. **The 0.4 s candidate's time-weighted value has never been measured.** Known values bracket
   it: baseline 0.973, shipped `/11` 0.970, unbounded 0.954.

**Pre-registered, before measuring the candidate** (so the judgment cannot be fitted to the
number): the 0.4 s bound is worth an owner decision only if, measured on
`scripts/speaker-harness.sh` with the patch applied at HEAD,

- AMI **time-weighted** B3-F1 ≥ **0.960** (fails the known-bad 0.954, keeps 0.010 slack under
  the 0.970 shipped baseline);
- AMI conf% ≤ 2.06 (baseline 1.56 + 0.5);
- AMI DER improves on 26.46%;
- the over-split watch reports no new spurious cluster;
- the LibriSpeech leg is **byte-identical** (it has no overlap; any drift is a bug in the
  measurement).

If any of these fails, the candidate is dropped and this entry records the number that killed
it. If all pass, the decision goes to the owner as an A1 — shipping it requires replacing the
count-weighted floor with a time-weighted one on the AMI leg, and gate surgery is not an
agent's call (the count-weighted floors are owner-set, and this ticket's own 2026-07-31 note
pre-commits against loosening a bound to admit a change).

Also pre-registered, same criteria, before any number is seen: **variant B — keep the shipped
`/11` bound but reset the survived-overlap budget when the speaker returns to solo speech.**
The shipped counter is cumulative per run (`turns_from_masks` never resets it while the run
lives), so one early interjection consumes the whole allowance and a later one closes the turn.
The interjection rationale is per interjection, not per lifetime of the run. Variant B may
recover part of the 0.4 s gain without ever extending through more than 0.109 s of any single
overlap — if it does, it may be shippable under the EXISTING gates with no owner decision at
all, which would make it strictly preferable.

### The measurements, against those pre-registered criteria — 2026-08-21

Both variants measured on `bash scripts/speaker-harness.sh` in this tree, one diagnostic edit at
a time, file restored between runs. LibriSpeech is **byte-identical in every run** (DER 17.94%,
B3-F1 0.944, time-weighted 0.957, 18 clusters, spurious 0) — the no-overlap falsifiability check
holds for both.

AMI ES2004a at the shipped threshold 0.40:

| | shipped `/11` cumulative | **variant B: `/11` per interjection** | variant `/3` cumulative |
| --- | ---: | ---: | ---: |
| DER | 26.46% | **26.00%** | **23.25%** |
| miss% | 24.30 | 23.76 | 21.05 |
| conf% | ~1.56 | 1.64 | 1.57 |
| count-weighted B3-F1 (gated, floor 0.90) | 0.902 | **0.902 — PASS** | 0.888 — **FAIL** |
| time-weighted B3-F1 | 0.970 | 0.969 | 0.968 |
| clusters vs roster 4 | 6 | 6 | 6 |
| harness verdict | PASS | **PASS both legs** | AMI gate FAIL |

**Variant B ships.** Every pre-registered criterion passes and so do the existing owner-set
gates: half a DER point of recovered missed speech, confusion within noise, the gated metric
unchanged at 0.902, no new spurious cluster. The budget-reset also matches the constant's own
stated rationale. Landed with a regression test proven red without the fix
(`each_brief_interjection_gets_its_own_survival_budget`: 2 turns without the reset, 1 with) and
a guard test that a handover-length overlap still closes the run.

**Variant /3 passes every honest criterion and fails only the count-weighted floor** — time
weighted 0.968 ≥ the pre-registered 0.960, confusion 1.57 ≤ 2.06, DER 23.25 < 26.46, no new
spurious cluster, LibriSpeech untouched. Per the pre-registration this goes to the owner as an
A1: shipping the remaining 2.75 points requires replacing the AMI leg's count-weighted floor
with a time-weighted one, and gate surgery is not an agent's call. The A1 is in the run's
`ATTENTION.md` and on issue #253.

### Independent review of the shipped variant B, and the earned refill — 2026-08-21

The reviewer confirmed the direction and the discipline, then found the hole: a free reset lets
**one** solo frame re-arm the whole budget, and pyannote's powerset argmax drops the second
voice for single frames at unvoiced consonants during sustained crosstalk. Reproduced on an
independent port: alternating overlap/solo keeps one run alive through an entire 10 s window at
up to **85.6% two-voice audio**, all credited to one speaker — and such a run is not `padded`,
so the embedding worker would also *teach* the cluster from that mixture. The old cumulative
budget had silently guaranteed no emitted turn ever carried more than 101 ms of overlap; the
free reset removed that with nothing in its place.

Fixed in the same landing: **the refill is earned — one budget frame per two solo frames.** A
lone dropout frame repays nothing, so alternation closes the run right after the budget spends
(pinned by `alternating_dropout_frames_cannot_keep_a_run_alive`); a spaced "yeah" across a
monologue still costs nothing (two spaced full-budget interjections survive, and a cumulative
budget provably cannot pass that test for any bound value). Aggregate overlap inside one turn
is bounded under a third of its frames even adversarially, each stretch still ≤ 101 ms.

Re-measured with the earned refill: AMI DER **26.02%** (26.46 cumulative → 26.00 free reset →
26.02 earned), miss 23.78, conf 1.64, B3-F1 0.902, time-weighted 0.969, clusters 6, both legs
PASS, LibriSpeech byte-identical. The 0.02-point give-back against the free reset is the price
of the bound, and it is the right trade.

Remaining review notes recorded, not blocking: the `is_padded()` teach-path comment in
`embedding_worker.rs` now states the bounded contamination honestly; if AMI confusion ever
moves, the lever is carrying the overlapped share on the turn and gating `teach`, not padding.

## 2026-08-21 — the sole voice of a meeting is numbered, not "Unknown speaker" (commit `58645a10`)

Found by the new background native lane (LUM-0237), on the first live session it ever drove:
an 8 s single-reader fixture produced two finals — 2.9 s and 4.1 s with a 180 ms gap — which
sits under **every** promotion bar (2 finals < 3; neither final ≥ 5 s alone; 4.1 s max
contiguous < 8 s sustained), so the meeting's only speaker read **"Unknown speaker" on every
transcript line, live and saved, forever**. The gate's phantom-participant rationale cannot
apply: inventing an extra participant or migrating rows onto the wrong person both require a
second identity, and there is none.

Fix: a provisional cluster is confirmed when it is the sole voice owning attributed rows,
clears the existing 5 s floor, and has real acoustic evidence. Scoped to bare placeholders
(`unattributed`) so a below-authority library name keeps earning its full LUM-0231 budget —
pinned by `a_sole_thin_library_name_still_earns_its_budget`. Main test proven red before the
fix; the two evidence-quality tests that used a lone cluster by convenience now pin a second
voice so they assert the roster case they were written for. Suite 1367/0.

**Live verification, background lane, zero focus stolen end to end:** a fresh session through
the fixed binary shows **Speaker 1** (chip, roster count 1, transcript header) where the
identical session through the previous binary showed Unknown speaker. The prior meeting's
persisted `provisional` is untouched — "Work out the speakers again" rewrites attribution only,
and honestly reported "Nothing changed".

## 2026-08-21 — fresh captures at HEAD: the interjection is separated; one row per vendor stays unowned

Captures regenerated at HEAD (four paid legs, all green, **all three vendors 4/4 durable
speakers** — ElevenLabs included, previously 3/4 on the shorter fixture). The D4 scorer now
measures for real, and it reports exactly **one** ASR-recalled 1–3 s interjection row without an
owner per vendor — and it is the same labelled moment on all three: **speaker A at
96.27–98.96 s**, spoken over another person's continuous turn.

Why it is unowned, precisely: the same neighbour speaks on both sides, so inheritance would
print the wrong name and the `acoustically_contradicted` guard correctly refuses (the owner's
recorded preference, LUM-0230). A's own voice evidence for that span lives inside overlap
frames, which the one-speaker-per-instant design cannot credit; the vendor-epoch bridge
declined the span (it is one of the 36 declined at 95.2%-precision standards). So the row is
now **separated** — the absorption the reader reported is gone — and naming it requires one of
the two owner-gated paths already on the table: crediting overlap (path A of
`STATE-diarization-accuracy.md`) or the 0.4 s bound's gate decision (ATTENTION.md A1). No rule
change below those paths can name this row truthfully.

Also measured on the fresh captures: mislabelled rows are down to **1 Speechmatics / 1
ElevenLabs / 0 Soniox**, and the poisoned Soniox capture's false greens (bought by the reverted
overlap-crediting commit that was in the tree when it was recorded) are drained — the suite
went 22 red on poisoned captures to 26 red on honest ones, and the composition is now the real
work list.

## 2026-08-21 — the reprinted-header rule, bounded to the backend's own envelope, after independent review

Two of the fresh-capture failures are display-layer, not attribution — `prints one speaker
header per continuous same-speaker turn` and `folds every unattributed fragment into the turn
it belongs to`, both in `apps/desktop/src/lib/`. Read case by case, against the actual capture
rows, because the two turned out to need opposite answers.

**What this entry is not, corrected after independent review:** a first version of this entry
described the header rule below as a reader-visible fix. It is not, yet. It is a real, tested,
bounded computation and new scorer coverage — groundwork for a fix, landed on its own because it
is independently correct and independently testable, not because it is finished. See "what this
does and does not change" below before reading any number here as a statement about what a reader
sees.

### The reprinted header, bounded to what the backend itself would heal

Every failing span was read against its raw capture rows (`speaker_id`, `turn_key` per final, not
just the rendered label). All of them are the **identical raw acoustic cluster** on both sides of
one or more honestly-unattributed rows — never a different *named* speaker (those already fail a
different assertion and are excluded from this one by its own `otherName` guard; see
`never prints one person's name on another person's row`).

The first version of this rule bridged on raw-cluster-identity alone, with no bound at all.
Independent review found that this bridges cases the backend itself already looked at and refused
to heal. `live_transcript_buffer.rs`'s `finalize_adjacent_unattributed_fragments` makes this exact
inference — "inherit a short unattributed run from the identical speaker on both sides" — and
guards it three ways: `FINALIZE_ADJACENCY_GAP_MS = 750`, `FINALIZE_MAX_UNATTRIBUTED_RUN_MS =
1_200`, and `acoustically_contradicted`. A null run reaching the display is, by construction, one
the backend already declined: too long, too far from a named neighbour, or acoustically
contradicted. The reviewer traced the rule bridging exactly the flagship 96.27–98.96 s
interjection (LUM-0230 findings 3 and 8, this ticket's own entry immediately above) — a 1,179 ms
leading gap and a 2,140 ms run, both already past the backend's own bounds — where the AMI truth
majority *changes* underneath the identical raw cluster id, so the identical id is the diarization
error, not evidence of continuity.

**Fixed:** `markSpeakerContinuations` (`apps/desktop/src/lib/transcript.ts`) now refuses to bridge
when the unattributed run's own duration exceeds `BRIDGE_MAX_UNATTRIBUTED_RUN_MS` (mirrors
`FINALIZE_MAX_UNATTRIBUTED_RUN_MS`, 1,200 ms) or either the leading or trailing gap to a named
neighbour exceeds `BRIDGE_ADJACENCY_GAP_MS` (mirrors `FINALIZE_ADJACENCY_GAP_MS`, 750 ms) — both
computed from row timestamps, both named in-file with a comment pointing at their Rust source. The
reviewer's exact traced shape (leading gap 1,179 ms, run 2,140 ms) is now pinned as its own test
(`speakerContinuation.test.ts`, "refuses to bridge the exact traced shape"), alongside dedicated
tests for each bound in isolation (run alone over 1,200 ms; leading gap alone over 750 ms;
trailing gap alone over 750 ms; several short unattributed rows whose combined run exceeds the
bound; and a positive control right at the boundary of both bounds, to prove the rule still fires
inside the envelope). All red-proofed by reverting the bound and re-running: 5 of 6 failed as
expected (the 6th, the boundary case, is a positive control that also passes unbounded, correctly).

The unattributed row itself is unchanged and still never continues anybody —
`continuesCanonicalSpeaker` still refuses it unconditionally, so
`never marks an unattributed row, which continues nobody` still holds byte-for-byte. Deliberately
the **raw** cluster id, not the saved-profile-aware canonical key `continuesCanonicalSpeaker` uses
everywhere else — two different clusters a profile later links are a weaker, retrospective claim
than "the engine's own live cluster never changed." `an honestly unknown interruption ends the
paragraph in both directions` (`speakerContinuation.test.ts`) — two different cluster ids linked
by one saved profile — is untouched by this rule for exactly that reason and still passes
unchanged.

**Measured, `meetingRowTruth.test.ts > prints one speaker header per continuous same-speaker
turn`, fresh captures, unfixed baseline → after the bounded rule:**

| vendor | violating spans, unfixed baseline | violating spans, bounded rule |
| --- | --- | --- |
| speechmatics | 0 | 0 (was never failing this assertion) |
| soniox | 1 | **0 — fixed** |
| elevenlabs | 7 | **6** |

Elevenlabs, per-span header counts, re-measured against the bounded rule (values below are
verified directly against the running scorer, not hand-derived from the raw JSON — an earlier
draft of this table got one of them wrong; see the correction after the table):

| span | headers, unfixed baseline | headers, bounded rule |
| --- | --- | --- |
| 18.7–30.9 s | 3 | **2** |
| 30.9–35.5 s | 2 | 2 (unchanged — see below) |
| 36.0–60.1 s | 5 | **3** |
| 60.1–74.5 s | 3 | **2** |
| 91.9–95.1 s | 3 | **2** |
| 108.1–110.4 s | 2 | 2 (unchanged — see below) |
| 110.4–113.6 s | 2 | 2 (unchanged — see below) |

**Correction to this table's first draft.** The first version of this entry (written against the
unbounded rule, before the bound above existed) reported `18.7–30.9 s` as `3 → 0, span no longer
listed`. That number was real for the *unbounded* rule, but it was never a clean win: instrumented
directly, the unbounded rule reached 1 header on this span by bridging **two** gaps, not one — the
`"saying"` interjection (in bounds, a genuine improvement, still bridged today) **and** a second,
1,058 ms gap across an *earlier* interjection, `"mean,"` (17459–17681 ms), whose own AMI truth
speaker is a different person from the surrounding cluster. That second bridge is exactly the
diarization-error shape the reviewer's finding is about, on a second instance in the same capture,
and the 750 ms adjacency bound correctly refuses it (1,058 ms > 750 ms). So the bounded, correct
number for this span is **3 → 2**, not **3 → 0** — one real, in-bounds improvement (the `"saying"`
bridge), one bridge correctly given back. Recorded here so nobody re-quotes the withdrawn number.

**What is left cannot be closed by this rule, and here is why for each shape:**

- `36.0–60.1 s` and `60.1–74.5 s`: more than one honestly-unattributed row sits inside the same
  span. Each one is its own "no evidence" moment, `continuesCanonicalSpeaker` correctly never lets
  it borrow a name, and the scorer counts every non-continuing row — including an unattributed one
  — toward `headers`. One named speaker's header plus N separate "Unknown speaker" interjections
  is `1 + N` by the gate's own arithmetic; this rule removes only the *redundant* re-assertions of
  the named speaker, which is as far as a rule that never names an unattributed row can honestly
  reach.
- `30.9–35.5 s`, `108.1–110.4 s`, `110.4–113.6 s`: the named row touching the gap is either the
  **first-ever appearance** of that raw cluster (nothing earlier to resume) or has **no named
  return at all** (the row trails off unattributed to the end of the span). There is no earlier
  same-cluster row to reconnect to, so this rule — or any rule that only ever *resumes* an
  established identity — cannot change these.

Whether an honestly-unattributed row should itself count toward `span.headers` at all — as
opposed to only a *named* re-assertion counting — is a scorer-semantics question, not a display
one, and it is not this unit's call. `monologueSpans` (`meetingRowTruth.test.ts`) is left exactly
as it was, apart from correcting one stale in-file claim (below).

**A second, genuine scorer-semantics gap, found while re-measuring (not caused by this rule):**
one multi-row span shows a *literal* zero headers today — soniox, 10500–14940 ms, two rows, both
the same raw cluster, across a 1,020 ms silence with **no unattributed row between
them at all**. `continuesCanonicalSpeaker` (unchanged, pre-existing) does not look at time, so the
second row silently continues the first across a real pause that happens to straddle a
truth-speaker-adjacent boundary. `span.headers === 0` is not `> 1`, so the gate cannot see it —
the reader would see nobody's name on either row. This is not introduced by the bridge above (it
needs no unattributed row at all) and is not this unit's to fix, but it is worth a line here
because it is the same class of thing finding 6 of the independent review asked about: the gate
watches for *too many* headers and has no opposite check for *zero*.

### What this does and does not change (corrected framing)

**Does not, today:** no production surface renders `continuesSpeaker`. `LiveTranscript.tsx` and
`LiveTranscriptPartialLayer.tsx` both compute it via `markSpeakerContinuations`, and both then
render through `projectTranscriptParagraphs`, which decides the reader-visible header count from
`canonicalSpeakerOwnerKey` alone and never reads the flag — a null owner is always a hard paragraph
boundary there, unchanged by anything in this entry. `TranscriptSentenceRowInner`, the one
component that does honour `continuesSpeaker` to suppress a repeated header, has rendered on no
production path since commit `66236baa` ("render semantic paragraphs on every surface") — it is test-only
today (`<TranscriptStreamingTailRow`/`<TranscriptSentenceRow` appear only in test files). So this
entry's whole measured table is a statement about this repository's own scorer and about the live
tail's internal state, not yet about what a reader reads. `meetingRowTruth.test.ts`'s own
in-file claim that production "applies this... which is what suppresses the repeated header the
reader would otherwise see" was stale for the same reason and is corrected in the same change.

**Does, today:** the live streaming tail (`LiveTranscriptPartialLayer.tsx`) computed its own
`continuesSpeaker` with the plain adjacent-only rule while the committed finals behind it used the
new bounded bridge — same row, two different answers depending on whether it was still streaming
or had just committed. Fixed in the same change: both now share one function,
`stepSpeakerContinuation` (factored out of `markSpeakerContinuations`), and the tail computes its
flag by folding the committed prefix's state (`speakerContinuationStateAfter`) and taking one more
step against it. Four new tests in `speakerContinuation.test.ts` ("the live tail agrees with the
committed finals") prove the tail's answer and the finals' answer agree on: a short in-bounds
bridge, a gap outside the backend envelope, a walked-back multi-row run, and a genuinely different
named speaker sitting in between. These are algorithm-level agreement tests against the shared
primitive, not a full rendered-component test of `LiveTranscriptPartialLayer.tsx` itself.

**The reader-visible fix is the paragraph-lane follow-up.** Wiring `continuesSpeaker` into
`projectTranscriptParagraphs`/`TranscriptParagraph.tsx` was traced far enough to find a concrete
accessibility hazard worth a design pass rather than a same-unit bolt-on: `TranscriptParagraph`'s
header is the sole element the whole block's `aria-labelledby` points at, and a single-line
paragraph's `timeSpan` is `null` by design (`paragraphTimeSpanLabel`) — so suppressing the
name+avatar the way the standalone row already does (which always keeps a visible timestamp in
that branch) would leave a **blank, unlabeled header** for exactly the common case this rule
targets: a single reconnecting line after one interjection. That needs an always-present
per-paragraph time element added deliberately, which is why it is named here rather than shipped
without review, and it is the next unit, not this one.

**A Rust follow-on this unit cannot do, named so it is not lost:** the display layer can only ever
tell "no evidence" from "evidence against" (`acoustically_contradicted`) by re-deriving the raw
cluster and timing, the way this rule and the backend's own `FINALIZE_*` bounds both do. The
backend already knows the difference at healing time and does not record it: `speaker_update_reason`
is `null` on every one of these rows today. Writing the refusal reason onto the row (e.g. a
`speaker_update_reason` value for "refused: acoustically contradicted" versus "refused: outside
adjacency/run bound") would let a display rule — or this ticket's own scorer — ask the backend's
actual verdict instead of re-deriving an approximation of it. Independent review raised this; it
is a Rust change, out of a TypeScript display-layer unit, and belongs on its own ticket line.

### `folds every unattributed fragment into the turn it belongs to`: the naming reading, confirmed, left red

Read the scorer before touching it (`meetingCaptionQuality.test.ts`; there is no separate
`meetingCaptionQuality.ts` — the fold and the assertions live in the test file itself). `render()`
returns `Sentence[]` from `regroupIncrementally` through `coalesceTrailingProvisionalTurn`, and the
assertion is `rows.filter(sentence => sentence.speakerId === null)` must be empty.

**Correction:** an earlier draft of this entry said the display model "has no membership-only
channel." That is false, and it is worth stating precisely rather than leaving a wrong claim about
the model standing. `Sentence.continuesSpeaker` is exactly a membership-only channel — display-
side, names nobody, groups a row with the one above — and the rule two sections up is an extension
of it; `turnKey` is a second one, and it is the channel the raw traces show already folding two of
the three elevenlabs fragments into a named row by vote (`tallyAttribution`), with no naming
decided at this layer at all.

The conclusion still holds, for the reason the reviewer gave rather than the one first written
down: this specific assertion tests `rows.filter(s => s.speakerId === null)` **literally**, so no
membership channel — `continuesSpeaker`, `turnKey`, or any other — can satisfy it; only a non-null
`speakerId` can, and that is naming. Rewriting the assertion itself to a membership check would be
editing a gate to make it pass, which `.plumbline/core/70-verification.md` forbids without
escalation, so it was left alone. Checked against the raw capture rows for all three vendors, not
assumed: every fragment this assertion lists is a **whole backend turn with zero named member
finals** — its own `turn_key`, every one of its finals `speaker_id: null`. Speechmatics, the
fragment `". You mean to say with my."` is one turn, 4 finals, all null;
elevenlabs, `"saying"` / `"look"` / `"what you're"` are each their own single-final turn, all null;
soniox likewise. None of these is a display-layer artifact of the fold — the engine itself never
attributed the turn. This is the same mechanism the entry immediately above this one measured for
the flagship 96.27–98.96 s interjection: no evidence, or evidence that contradicts the neighbour,
and `acoustically_contradicted` correctly refusing to guess.

**Not forced green, on purpose.** Making this assertion pass by naming these rows would mean the
display layer inventing a speaker id for a row the engine explicitly would not attribute — printing
a name over words that are not provably that person's, the exact hazard LUM-0230 finding 3 and
finding 8 are about, and the reason `coalesceTrailingProvisionalTurn` was turned into a no-op in
the first place (its own doc comment: "both actions assert an identity the engine never
asserted"). The two paths that could legitimately close this are both already tracked and both
owner-gated, not display work: crediting overlap (`STATE-diarization-accuracy.md` path A) or the
0.4 s survived-overlap bound (`ATTENTION.md` A1). No rule in `apps/desktop/src/lib/` reaches it
honestly. The assertion stays red; this paragraph is the reason, not a suppressed test.

## 2026-08-21 — the paragraph-lane follow-up ships, after independent review

**Correction to the entry above.** "The reader-visible fix is the paragraph-lane follow-up... it
is the next unit, not this one" is now stale — it shipped this round. `projectTranscriptParagraphs`
consumes `continuesSpeaker` off each paragraph's first line as a new `isContinuation` fact, and
`TranscriptParagraph` suppresses the repeated name/avatar on a continuation block, both surfaces
(`LiveTranscript.tsx`, `LiveTranscriptPartialLayer.tsx`) picking it up with no call-site change,
since both already ran `markSpeakerContinuations` then `projectTranscriptParagraphs` before this.
Full design, before/after, gates: `findings/paragraph-lane.md` (run-scoped, not committed to git).

The first pass landed as commit `178393fb` and put the continuation block's name on the `<header>`'s own
`aria-label`. Independent review (`findings/reviewer-paragraph-lane-and-lum0234-wiring.md`, Commit
A) caught that a `<header>` nested inside `<article>` has no `banner` role — HTML-AAM maps it to
`generic`, and ARIA prohibits naming `generic` via `aria-label`/`aria-labelledby` — so a conforming
user agent could ignore it and degrade the block's computed name to the bare time, and nothing in
this repo's test suite computes an accessible name that would have caught it (no `axe`, no
`dom-accessibility-api`, no `toHaveAccessibleName`). Fixed, same round: the name now comes from
CONTENT — an `sr-only` span carrying "`<name>`, continued at `<time>`" — the same mechanism the
ordinary (non-continuation) branch already relies on, and the fix is asserted with a computed-name
helper (the `accessibleText` pattern from `TranscriptSentenceRow.a11yName.test.tsx`), not the
attribute. The review also caught that the fix's own visible-time fallback made a single-line
continuation print its own timestamp twice on screen (once in the header, once again one row down
in the same line's own per-line meta) — dropped: a single-line continuation now shows no visible
time in the header at all, relying solely on the `sr-only` span, and only a genuine multi-line
range still shows visually (new information, not a repeat), marked `aria-hidden` so it does not
also feed the computed name a second time. Landed as an amend to commit `178393fb` (unpushed, rewritten via
non-interactive `git rebase --onto` — the row-sequence-fixture commits from a concurrent, unrelated
implementer had landed on top in the meantime, touching zero files in common; all five preserved
with byte-identical `git patch-id`, only their parent changed): `223a0041a48a6c76601763c5abce24c1b198d2aa`.

**The bulk-correct control gap is worse than first scoped.** The original entry in
`findings/paragraph-lane.md` named, as a deliberate trade-off, that a continuation block's header
no longer carries the "change speaker for this block" control (it disappears along with the
suppressed identity it was attached to). Independent review's addition, worth stating plainly here
so the follow-up is not underscoped: a continuation paragraph absorbs every following same-owner
row exactly the way an ordinary paragraph does (`transcriptParagraphs.ts`'s owner-run grouping does
not distinguish them), so **a returning speaker who keeps talking produces exactly the multi-line
continuation block where the bulk control is missing** — not a rare edge case, but the natural
shape of "the interruption was brief and the speaker who resumed then talked for a while." No
keyboard-access regression, though: the per-line correction control on every group-first line is a
real, always-rendered `<button>` regardless of the header, so every line of a continuation block
remains individually correctable — the loss is N clicks instead of one, not lost access. Recorded
here as the next unit's shape, not attempted in this round.

## 2026-08-21 — cause 3: an early first local context, so time-to-first-evidence is no longer bounded by the 4 s grid

**What was implemented, and where.** `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs`
only. `LocalContextClock` — the audio-clock scheduler behind `spawn_local_context_scheduler` — now
seeds its first tick at a new `EARLY_FIRST_CONTEXT_MS` (2 s, fixed) instead of a full cadence tick
(4 s at the shipping default). Every context after the first is still exactly `advance_ms` beyond
the one before it: the steady-state cadence is untouched, and so is the sequence's tiling, because
`local_context_start_ms` (unchanged) derives each context's start from `end − advance_ms` (floored
at zero) — the shortened first context still covers exactly `[0, first_end)` and the next covers
exactly `[first_end, first_end + advance_ms)`, contiguous and never overlapping, by the same
reasoning that already made the un-shifted grid safe.

2 s is fixed rather than a fraction of the configured cadence, for two reasons. It mirrors
`MIN_LOCAL_CONTEXT_ADVANCE_MS` in `live_transcript_buffer.rs` — the shortest context width the
product already lets an operator run continuously — so this is not a new window-quality regime,
only a reordering of a width the pipeline already accepts. And at the operator's minimum
configured cadence (2 s) the feature is provably inert (`.min(advance_ms)`): there is nothing
earlier left to give.

**The guarantee, proved rather than argued.** LUM-0163's non-overlapping-grid guarantee is enforced
in `LiveTranscriptBuffer::claim_local_context_end` — a monotonic CAS frontier in
`live_transcript_buffer.rs` (not touched by this unit) that refuses any newly-claimed context end
that is not at least a full cadence beyond the last claimed one. A design that keeps the un-shifted
grid's absolute tick times (4, 8, 12 s) *and* adds an early tick at 2 s was traced through that
primitive and rejected before being written: the first regular tick at 4 s would be refused
(4000 − 2000 = 2000 ms, which is *less than* the 4000 ms cadence the claim requires), leaving a
permanent 2–4 s coverage hole that no later context ever fills — worse than doing nothing. The
shipped design instead re-seeds the whole recurrence once, so every later gap stays at exactly the
cadence and the claim primitive never has a reason to reject a tick. This composition is proved by
test, not merely reasoned about (see below).

**Time-to-first-evidence, before → after** (derived directly from source and pinned by test):

| configured cadence | before (first context ends at) | after | reduction |
| --- | ---: | ---: | ---: |
| 2 s (operator minimum) | 2.0 s | 2.0 s | none — nothing earlier to give |
| 4 s (shipping default) | 4.0 s | **2.0 s** | **50%** |
| 8 s (operator maximum) | 8.0 s | **2.0 s** | **75%** |

**Added inference cost, measured not asserted:** at most one extra ~2 s-audio context
(segmentation + embedding) per recording session, never a cadence change —
`local_context_clock_adds_at_most_one_extra_context_per_session` checks the schedule's length
against the un-shifted grid's length (`session_ms / advance_ms`) for every session length from 0 to
10 minutes in 137 ms steps and asserts the difference is always 0 or 1, never more.

**Tests, six new plus two pre-existing ones updated**, all in `embedding_worker.rs`:
- `local_context_clock_schedules_an_early_first_context` — the red-proof: fails against the
  un-reseeded clock (empty vec at 2 s, since the old first tick was 4 s), passes after.
- `local_context_clock_keeps_every_later_gap_at_exactly_the_cadence` — steady-state cadence
  unchanged, checked over 25 ticks.
- `local_context_clock_contexts_tile_the_timeline_without_gap_or_overlap` — the LUM-0163 property,
  walked across the whole due sequence via the unmodified `local_context_start_ms`.
- `local_context_clock_first_context_never_exceeds_the_configured_cadence` — the 2 s-floor
  degenerate case.
- `local_context_clock_adds_at_most_one_extra_context_per_session` — the risk-register bound.
- `early_first_context_is_accepted_by_the_live_claim_and_does_not_disturb_the_next_tick` — composes
  the clock with the real `enqueue_local_context_at`/`claim_local_context_end` path (not a mirror),
  proving the interaction with the file this unit does not touch.
- `audio_clock_schedules_contexts_before_a_late_cross_speaker_final` and
  `boundary_clock_only_advance_schedules_once_after_all_cadence_due` (pre-existing) had their
  hard-coded grid numbers updated (2, 6, 10, 14 s in place of 4, 8, 12, 16 s) — their intent
  (several independent contexts land before a late/broad vendor final; the boundary lane fires once
  per pump regardless of how many cadence contexts were due) is unchanged and still holds.

All six new tests were run against the un-reseeded clock first (temporarily reverting only the
`new()` seed line, keeping every test as shipped) to confirm they fail for the right reason before
being run green; see the working-tree gate output below for the actual command run.

**What this does not cover.** The design addresses meeting-start only — the primary manifestation
this ticket's Problem section names ("the first ~4 s of any meeting... is unattributed by
construction"). It does not add a special early context when a genuinely new voice is first heard
*mid*-meeting (the Problem section's parenthetical, "and of any newly heard voice") — that voice is
already covered by the already-ticking steady grid, exactly as before this change. The brief's
second candidate design (a voice-activity-triggered early context per newly detected voice) was
considered and not implemented: telling "a voice not yet on the roster" apart from "a voice already
heard" requires the live cluster registry, which lives in `live_transcript_buffer.rs` — this unit's
explicit do-not-touch boundary. Doing that properly is a job for whoever next owns that file
alongside this one, and it would need its own cost analysis (a meeting with many distinct arriving
voices could otherwise exceed "one extra context" easily).

**Harness measurements — `bash scripts/speaker-harness.sh`, both legs, before/after on the identical
tree** (`git stash push -- .../embedding_worker.rs`, run, `git stash pop`, run again; the
`live_transcript_buffer.rs` unit's own concurrent in-flight diff in this same working tree was left
untouched throughout, per its own file ownership):

```
diff harness-before.log harness-after.log   # byte-identical
LibriSpeech 20-speaker: SHIPPED thresh 0.40: DER 17.94%, B3-F1 0.944 (time-weighted 0.957) — PASS
AMI ES2004a 720–840s:  SHIPPED thresh 0.40: DER 26.02%, B3-F1 0.902 (time-weighted 0.969) — PASS
```

Expected, and confirmed rather than assumed: `speaker-harness.sh` runs
`cargo test ... speaker_engine::der_eval::threshold_eval -- --ignored`, an offline
segment→embed→cluster batch sweep that never constructs a `LocalContextClock` or calls
`spawn_local_context_scheduler`. It cannot see this change, and does not need to, since nothing in
that path moved — the byte-identical diff is the proof, not an assumption.

**The live replay harness — measured what the free lane can, and here is the limit, precisely.**
The ticket's own tables cite `der_eval::captured_live_local_first_replay`
(`LUMEN_LIVE_REPLAY_WAV`/`_FINALS`/`_DB`). It is `#[ignore]`d and requires a private encrypted
recording plus captured vendor finals that exist only outside the repository — per this brief, not
run. It would not show this change regardless of access: reading it (der_eval.rs, ~line 3414) shows
it does not call `spawn_local_context_scheduler` at all. It re-implements the cadence loop inline —
`let mut next_context_end_ms = cadence_ms;` — with its own comment calling this "mirrors
`embedding_worker::pump_local_context_clock_once`". That mirror is a second, independent
implementation of the grid, seeded exactly the old way, and this change does not touch it. So: no
existing harness, free or paid, currently measures an end-to-end "seconds until the first row gets
a name" number *for the real production scheduler this unit changed*. Fixing that gap — pointing
the replay at the real `LocalContextClock`/`spawn_local_context_scheduler` instead of its mirror —
is out of this unit's territory (`der_eval.rs` is not in scope) and is worth its own ticket line for
whoever next touches that harness. What is available for free, and what was built here instead, is
the scheduling-level proof above: exact, derived from source, and test-backed rather than sampled.

**Gates, this working tree:**

```
$ cargo test --bin lumen -- --test-threads=1 2>&1 | tail -3
test result: ok. 1383 passed; 0 failed; 41 ignored; 0 measured; 0 filtered out; finished in 134.85s
```
A first run of the same command reported one failure,
`transcription::relay::tests::stalled_real_socket_is_bounded_and_records_drained_audio_loss` — a
real-timing socket/timeout test (3 s write timeout, 15 s outer bound, real tokio sockets) in a
module this change never touches. Re-ran it in isolation three times (13–14 s each): passed 3/3.
Re-ran the full suite a second time end to end: 1383 passed, 0 failed — the failure did not
reproduce. Pre-existing flake under single-threaded whole-suite load, not caused by this change;
the same four vendor modules each carry their own copy of this exact test name
(`elevenlabs.rs`/`relay.rs`/`soniox.rs`/`speechmatics.rs`), all real-socket timing tests.

```
$ cargo fmt -- --check
(clean)
$ cargo clippy --bin lumen --tests 2>&1 | grep -c '^warning'; ... | grep -c embedding_worker.rs
15   (14 distinct warnings + 1 summary line)
0
```
All 14 clippy warnings are in `transcription/live_vendor_session.rs`, pre-existing, none in
`embedding_worker.rs`.

**Files.** `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs` only (constant, struct
doc, `new()`, `spawn_local_context_scheduler`'s doc, six new tests, two updated tests).
`live_transcript_buffer.rs` was read closely (`claim_local_context_end`, `enqueue_local_context_at`,
`final_acoustic_wakeup`, `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`, `MIN_LOCAL_CONTEXT_ADVANCE_MS`) but
never modified — it carries an unrelated, concurrent, in-flight LUM-0232 change from another unit
in this same working tree throughout.

## 2026-08-21 — review response: the production re-derivation path shares the clock, and the quality rationale is stated as a risk, not an equivalence

Independent review of commit `5b98c0a0`
(`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/findings/reviewer-early-first-context-and-window-claim-withhold.md`,
section A): "correct, ship-able, two things to fix first." Both are fixed here; a third, lower
grade finding is deferred and one is applied.

**A-1 (medium-high) — fixed. A third production copy of the cadence loop kept the old grid.**
The review found that `apps/desktop/src-tauri/src/speaker_rederivation/engine_replay.rs:129` — the
shipped "work out this meeting's speakers again" feature (`ipc/rederive.rs:167` →
`EngineReplay`, real production code, not a harness) — hand-rolled its own copy of the cadence loop
and still seeded it at a full cadence tick. After commit `5b98c0a0`, a live recording's grid was 2, 6,
10 s while a re-derivation of the very same meeting ran 4, 8, 12 s: the fix did not reach the
feature whose entire job is to apply today's engine to old audio, and a re-derivation could now
disagree with the live pass for a scheduling reason that has nothing to do with better evidence.

Fixed by making `LocalContextClock` (`embedding_worker.rs`) `pub(crate)` — there is now exactly one
seed and one recurrence for this schedule, and `EngineReplay::replay` constructs it instead of a
second copy. `speaker_engine::der_eval.rs`'s own `#[ignore]`d, private-data-only harness replay
(`captured_live_local_first_replay`) had the identical hand-rolled copy and is fixed the same way;
it is not part of `scripts/speaker-harness.sh` (which runs `der_eval::threshold_eval`, an unrelated
offline sweep) and does not need on-disk models to compile-check, so this did not touch any
recorded harness number. A third, separate hand-rolled copy exists at `der_eval.rs:4124`
(`meeting_evidence_capture_replay`, used by other units' row-sequence/evidence-capture work) —
noticed, not touched: it is a different function than the one this review named, and is active,
shared ground with other in-flight work this round.

New test, `speaker_rederivation::engine_replay::tests::engine_replay_schedule_matches_the_shipping_early_first_context_clock`:
pins `LocalContextClock::new(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS).due_through(12_000) ==
vec![2_000, 6_000, 10_000]` — the exact type, constructor and method `EngineReplay::replay` drives
incrementally as its own audio arrives (`due_through`'s accumulator does not care how finely its
input grows, so one call with the whole length is equivalent to the loop's repeated per-chunk
calls). This is a unit test of the shared clock, not an end-to-end run of `EngineReplay::replay`
itself — deliberately, matching this module's own pre-existing principle
(`SpeakerReplaySource`'s doc comment): the engine implementation is exercised without an ONNX model
here, and covered separately by `der_eval::captured_live_local_first_replay`.

**A-2 (medium) — fixed. The comment asserted equivalence; the repository's own measurement says
otherwise.** `EARLY_FIRST_CONTEXT_MS`'s doc previously said a 2 s first window "introduces no new
window-quality regime, it only reorders a width the pipeline already accepts." Correct that a 2 s
context is an already-shipped, operator-selectable width; wrong to call that equivalence.
`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`'s own doc records "the captured 20-reader audio-clock gate
resolves 20/20 at 4 s; 2 s resolved 18/20 while increasing work" — the width is measurably weaker,
and the session's first context is not an ordinary one: it is the one that mints the first
cluster, and a short window minting a cluster from too little signal is exactly how LUM-0206
produced a participant who was never in the meeting (four real people, six clusters, three
spurious ones at 1.6-2.8 s each).

Checked rather than assumed, because the review asked "verify what the first context's embedding
is allowed to do": the first context is **not** restricted to match-only evidence. An unpadded turn
(`SpeakerTurn::is_padded()` false — true of a 2 s context filled with continuous speech) goes
through `assign_turn_acoustically`, which may originate a cluster, the same as a first solo turn at
any other cadence tick. That is necessary — someone has to be the first cluster — and it is not a
new door this change opens, but it does mean the weaker width is not fenced off from origination.
The one mitigation that does hold unconditionally: `embedder.rs`'s silence gate
(`EMBED_SILENCE_FLOOR_RMS` inside `embed_turn_16k`) refuses to embed audio too quiet to carry a
voice signature, so a meeting opening with silence cannot mint a phantom cluster from noise. Beyond
that this is a **stated risk, not a measured defect** — no lane in this change can measure a
phantom-cluster rate specifically on meeting-opening speech (the offline harness never constructs
this clock; the replay mirrors it — now shares it, per A-1, but still requires private data to
run). It would be falsified by a fixture scoring cluster count at real meetings' true openings
across enough recordings to be more than anecdote, and confirmed by the same fixture showing an
elevated spurious-cluster rate specifically in a session's first ~2 s versus its steady state. Not
built here; named so the next reader does not have to re-derive it.

**A-3 (low-medium) — deferred, not applied here.** The review's fix is a test-only edit inside
`live_transcript_buffer.rs` (`one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts`,
which hand-rolls the old grid and so no longer models what production schedules — its own budget
claim still holds, 15 contexts either way, so this is a stale model rather than a wrong number).
Skipped on the coordinator's explicit instruction: another implementer is actively editing that
file's product code (the LUM-0232 window-claim-withhold rule) in this same working tree right now,
and this unit does not touch that file. Handed to that unit.

**A-4 (low) — applied.** Trimmed the two arithmetic-only assertions the review named in
`audio_clock_schedules_contexts_before_a_late_cross_speaker_final`
(`due_through(15_999) == vec![14_000]`, `due_through(16_000) == vec![]`): they no longer said
anything about the late-cross-speaker-final story the test's own comment tells, and the general gap
invariant they restated is already pinned by
`local_context_clock_keeps_every_later_gap_at_exactly_the_cadence`.

**Gates, re-run after all four items:**

```
cargo test --bin lumen speaker_engine::embedding_worker:: -- --test-threads=1   → 54 passed, 0 failed
cargo test --bin lumen speaker_rederivation:: -- --test-threads=1               → 24 passed, 1 ignored, 0 failed
cargo test --bin lumen -- --test-threads=1                                     → 1384 passed, 0 failed, 41 ignored
cargo fmt -- --check                                                           → clean
cargo clippy --bin lumen --tests                                               → 14 warnings, unchanged, none in the three touched files
```

**Files.** `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs` (A-1 visibility, A-2
comment, A-4 trim), `apps/desktop/src-tauri/src/speaker_rederivation/engine_replay.rs` (A-1 fix,
new test), `apps/desktop/src-tauri/src/speaker_engine/der_eval.rs` (A-1 fix to the one function the
review named). `live_transcript_buffer.rs` untouched, per the coordinator's explicit instruction.

## 2026-08-21 — the early first context's grid-phase regression, measured live and fixed

**A paid, native live-vendor verification of commit `5b98c0a0` found a real regression this ticket's own
free-lane proof could not see.** Two fresh Speechmatics captures plus one ElevenLabs capture at
`HEAD` (after every fix recorded above) all showed the intended gain — first local acoustic
evidence at 2.64 s instead of 4.08 s — but on both Speechmatics and ElevenLabs a real speaker who
spoke only inside 110.4–113.8 s (3.44 s, 8 rows) never got promoted out of "Unknown speaker",
where the equivalent speaker in a `main` capture from the same fixture was promoted at 115.9 s.
`durable_speakers` went 4/4 → 3/4 on both affected vendors. Soniox stayed 4/4 (its speaker layout on
this fixture differs enough that the affected window never mattered for it).

**The mechanism, traced rather than guessed.** commit `5b98c0a0` re-seeded `LocalContextClock`'s whole
recurrence: `next_end_ms` started at `EARLY_FIRST_CONTEXT_MS` (2 s) and every later tick was
`+= advance_ms` **from there** — 2, 6, 10, 14 s at the shipping 4 s default, not 2, 4, 8, 12, 16 s.
That kept every gap uniform (so `claim_local_context_end` never had a reason to refuse a tick,
which is exactly why the type's own tests all passed) but shifted every on-grid tick's absolute
time earlier by 2 s for the rest of the session — a permanent phase shift, not a one-time effect.
The affected speaker talks only inside 110.4–113.8 s. Against the un-shifted grid that span is
sampled by two independent contexts, 108–112 s and 112–116 s: two acoustic embeddings, each
recording the segmenter's own cannot-link verdict against the dominant local cluster into
`cannot_link_corroborated` — a set, not a counter. `cluster_is_acoustically_distinct` refuses a
promotion only when BOTH `observations < MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` (2) AND that set
has no corroborating entry for this pair; two embeddings clear the observation count on their own,
and either one recording a cannot-link verdict would have satisfied the set membership test alone.
Against the shifted
grid the same span is sampled by exactly one context, 110–114 s (the neighbouring shifted context,
114–118 s, never touches it) — one verdict, and "distinct once" is a curiosity, not a promotion.
The speaker's 8 rows read "Unknown speaker" for the rest of the meeting, and stay that way forever:
they never speak again, so no later context gets a second chance to corroborate them.

**The fix: keep the 2 s seed, drop the re-seeding.** `LocalContextClock` (embedding_worker.rs) now
tracks the seed and the ordinary grid as two independent pieces of state — `pending_seed_ms`
(the one off-grid tick, consumed once) and `next_grid_end_ms` (starting at `advance_ms`, stepping by
`advance_ms`, never touched by the seed at all). The schedule is now 2, 4, 8, 12, 16 s at the
default (2, 8, 16 s at the 8 s operator maximum; 2, 4, 6 s at the 2 s operator minimum, where the
seed collapses into the grid's own first tick — unchanged from before this whole feature existed).
Every on-grid tick is now byte-identical to what `main` schedules with no seed at all, so every
voice sees exactly the on-grid contexts it always did, plus the one early one. **The claim this fix
can make on its own, before any live capture:** the 110.4–113.8 s speaker is *sampled by* 108–112 s
and 112–116 s again, exactly as on the un-shifted grid — a scheduling-level fact, derived from
source and pinned by test. Whether that restores the promotion is a live-outcome question a paid
capture has to answer, not something this fix can assert by itself — **see "Post-fix live
verification" below for the paid legs that answered it.**

**The gate this required, and why it is narrower than "observed is off-grid."**
`claim_local_context_end` (`live_transcript_buffer.rs`) refuses any claim whose gap from the last
claimed end is less than the cadence. The seed (2 s) and the schedule's own next tick (4 s at the
default) are only 2 s apart — less than the 4 s cadence — so the un-modified gate refuses that
catch-up claim. That is not a one-tick skip: `LocalContextClock`'s own cursor has already moved
past 4 s by the time the gate is asked about it, so refusing it leaves
`[EARLY_FIRST_CONTEXT_MS, advance_ms)` uncovered for the rest of the session — confirmed by
reverting only the gate and watching `claim_local_context_end_accepts_the_seed_to_first_on_grid_catch_up`
and `one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts` fail for exactly that
reason (see Tests below). The gate now accepts exactly one exception:

```rust
let is_seed_catch_up =
    observed == seed_ms && observed < advance_ms && end_ms == advance_ms;
let too_soon = end_ms.saturating_sub(observed) < advance_ms;
if end_ms <= observed || (too_soon && !is_seed_catch_up) {
    return false;
}
```

This is an **exact-value match** on `observed` (`EARLY_FIRST_CONTEXT_MS.min(advance_ms)`), not the
simpler "`observed % advance_ms != 0`" rule a first reading of the fix suggests. The two are
equivalent for every claim `LocalContextClock` itself can ever produce, but not once
`final_acoustic_wakeup`'s `LocalContextAtFinalEnd` branch is considered: that branch claims on this
exact frontier from an arbitrary vendor-final `end_ms` whenever the audio-clock scheduler is not yet
active, and such a value can land off-grid for reasons that have nothing to do with the seed. A
general "off-grid" rule would waive the full-cadence spacing rule for that claim too, and for
whatever followed it (since its own end would then also sit off whatever grid the cadence defines),
reopening an unbounded chain of the exact off-grid-duplication hole LUM-0163 exists to close. The
exact match cannot do that: it fires only for the one `(seed, first-on-grid-end)` pair this clock
produces, so every other refusal — monotonic frontier, stale timestamps never rewind, concurrent
callbacks safe, full-cadence spacing everywhere else — is provably unchanged.

**The guarantee, restated honestly rather than glossed over.** `local_context_start_ms(end, cadence)
= max(end − cadence, 0)` is a pure function of an end and the cadence, never of the previous
context's end. That means the seed's window (`[0, 2_000)`) and the first on-grid context's window
(`[0, 4_000)`) both start at session start — the first on-grid context's window is a strict superset
of the seed's, not a tiled continuation of it. This is a one-time, fully-nested re-embed of the
session's opening span (the same "at most one extra context" the risk register already budgets),
not the unrelated-interval duplication LUM-0163 exists to prevent, and every context from the first
on-grid tick onward tiles exactly as it always did — no gap, no overlap, forever. Said this way
because an earlier illustrative framing ("the contexts tile `[0,2)`, `[2,4)`, `[4,8)`…") does not
match what `local_context_start_ms` actually computes for the second context (`[0,4)`, not `[2,4)`),
traced rather than assumed, and the tests below assert the true shape rather than the tidier one.

**Time-to-first-evidence is unchanged by this fix** (still 4.0 s → 2.0 s at the shipping default,
50%; 8.0 s → 2.0 s at the operator maximum, 75%; no change at the 2.0 s operator minimum) — only the
steady-state grid's absolute phase moved back to where it always was.

**Tests.**

- `embedding_worker.rs`: `local_context_clock_resumes_the_grid_phase_after_the_seed_at_the_default_cadence`
  (2, 4, 8, 12 s) and `..._at_the_maximum_cadence` (2, 8, 16 s at 8 s) are the direct red-proofs.
  Five existing tests corrected to the restored-phase numbers, all in this file:
  `local_context_clock_keeps_every_later_gap_at_exactly_the_cadence`,
  `local_context_clock_contexts_tile_the_timeline_without_gap_or_overlap` (to the honest
  nested-window exception described above), `audio_clock_schedules_contexts_before_a_late_cross_speaker_final`,
  `early_first_context_is_accepted_by_the_live_claim_and_does_not_disturb_the_next_tick`, and
  `boundary_clock_only_advance_schedules_once_after_all_cadence_due` — this last one lives in
  `embedding_worker.rs` too (line 5231), not `live_transcript_buffer.rs`, despite sharing the same
  clock's numbers.
- `live_transcript_buffer.rs`: four new tests directly on the gate —
  `claim_local_context_end_accepts_the_seed_to_first_on_grid_catch_up`,
  `claim_local_context_end_still_refuses_a_sub_cadence_gap_from_an_on_grid_end` (4 s → 6 s stays
  refused), `claim_local_context_end_never_rewinds_for_a_stale_or_duplicate_claim` (duplicate and
  stale claims of both the seed and an on-grid end stay refused), and
  `claim_local_context_end_exception_is_inert_for_an_arbitrary_off_grid_frontier` (an off-grid
  frontier that is NOT the recognised seed value gets no exception). One existing test corrected in
  this file: `one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts`
  now asserts 16 contexts (the seed plus the un-shifted 15-context grid) and that every on-grid pair
  stays exactly one cadence apart, naming the seed pair as the one exception rather than silently
  narrowing what "no overlap" asserts.
- `speaker_rederivation/engine_replay.rs`: `engine_replay_schedule_matches_the_shipping_early_first_context_clock`
  now pins `due_through(12_000) == [2_000, 4_000, 8_000, 12_000]` (was `[2_000, 6_000, 10_000]`).
- `speaker_engine/der_eval.rs`: not modified — `captured_live_local_first_replay` already shares
  `LocalContextClock` (previous entry's A-1 fix) and inherits the corrected schedule with no code
  change; it carries no hard-coded schedule assertion to update. The third hand-rolled cadence loop,
  `meeting_evidence_capture_replay` (`der_eval.rs:4124`), still does not consume `LocalContextClock`
  at all (never did, before or after commit `5b98c0a0`) and is unaffected either way — noted again, still
  not this unit's to fix, still active ground for other in-flight work.

**Red-proof, actually run.** Reverted only `claim_local_context_end` to its pre-fix form (kept every
test and the corrected `LocalContextClock` as shipped) and re-ran `live_transcript_buffer::`:

```
test result: FAILED. 145 passed; 3 failed
  claim_local_context_end_accepts_the_seed_to_first_on_grid_catch_up
  claim_local_context_end_never_rewinds_for_a_stale_or_duplicate_claim   (its own setup needs the catch-up)
  one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts
```

All three failures are exactly "the seed-to-first-on-grid claim was refused" — confirmed from the
panic messages, not merely expected. Restored the fix; same command: `148 passed, 0 failed`.

**Gates, this working tree:**

```
cargo test --bin lumen speaker_engine::embedding_worker:: -- --test-threads=1   → 56 passed, 0 failed
cargo test --bin lumen live_transcript_buffer:: -- --test-threads=1            → 148 passed, 0 failed
cargo test --bin lumen speaker_rederivation:: -- --test-threads=1              → 24 passed, 1 ignored, 0 failed
cargo test --bin lumen -- --test-threads=1                                     → 1395 passed, 0 failed, 41 ignored
cargo fmt -- --check                                                           → clean
cargo clippy --bin lumen --tests                                               → 15 warning lines (14 distinct + 1
  summary), unchanged from before this entry; the only two lines inside a touched file are pre-existing
  and unrelated (a dead pre-existing test function whose line number shifted, and an unrelated
  Default::default() field-reassignment lint on a different, untouched test) — confirmed by reading
  both, zero attributable to this change
bash scripts/speaker-harness.sh   → PASS both legs, byte-identical to the recorded baseline:
  LibriSpeech 20-speaker SHIPPED thresh 0.40: DER 17.94%, B3-F1 0.944 (time-weighted 0.957)
  AMI ES2004a 720–840s  SHIPPED thresh 0.40: DER 26.02%, B3-F1 0.902 (time-weighted 0.969)
```

`speaker-harness.sh` runs only `speaker_engine::der_eval::threshold_eval` — confirmed by reading the
script, not assumed — and that function (and everything defined after it in the file) contains zero
references to `LocalContextClock`, `spawn_local_context_scheduler`, `claim_local_context_end`, or
`enqueue_local_context_at`; the two functions in `der_eval.rs` that do consume the clock
(`captured_live_local_first_replay`, `meeting_evidence_capture_replay`) are each only ever invoked as
their own `#[test]` entry point, never called from `threshold_eval` or from each other. The harness
genuinely cannot see this change, by construction, not by coincidence.

Per this brief, no paid or live-vendor leg was run here — that verification is the orchestrator's,
after this commit lands.

**Files.** `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs` (`LocalContextClock`
restructured into an independent seed plus the untouched grid recurrence; doc rewrite; two new
tests; five existing tests corrected, including
`boundary_clock_only_advance_schedules_once_after_all_cadence_due`, which lives in this file, not
`live_transcript_buffer.rs`). `apps/desktop/src-tauri/src/live_transcript_buffer.rs`
(`claim_local_context_end`'s one named exception, with its reasoning in the doc comment; four new
tests; one existing test corrected —
`one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts`).
`apps/desktop/src-tauri/src/speaker_rederivation/engine_replay.rs` (one pinned test's expected
schedule corrected). `apps/desktop/src-tauri/src/speaker_engine/der_eval.rs` — read only, not
modified; confirmed it needs no change (see Tests above).

### Post-fix live verification — 2026-08-21 night, paid legs at commit `99b84331`

| vendor | rows | unattributed (this morning → now) | durable | first speaker evidence |
| --- | ---: | ---: | ---: | ---: |
| Speechmatics | 265 | 34 → **27** | **4/4** (3/4 on the shifted grid, now restored) | **2.16 s** (was 4.08 s) |
| ElevenLabs | 62 | 20 → 20 | **4/4** (3/4 on the shifted grid, now restored) | — |
| Soniox | 54 | — → **5** | **4/4** | — |

The end-of-window speaker promotes again — the grid-phase mechanism traced above was the cause,
and returning the steady grid to its original phase while keeping the 2 s seed removes it. The
first-evidence gain survives and improves: with both the seed and the original 4 s tick serving
the opening, the first attributed row appears at frame 9 (2.16 s) rather than frame 17 (4.08 s).

On this generation the 35.4–37.5 s interjection (LUM-0232's case) is **withheld** — unattributed
rather than wrongly named — where the shifted-grid runs had gone one step further and placed it in
speaker A's own cluster. Both outcomes are the owner's recorded preference (an unattributed row
beats a wrong name); which one a run reaches depends on whether A's cluster has enough corroborated
evidence at that instant, which the grid phase changes. The Speechmatics scorer's mislabelled count
on this capture reads 3, all of the scorer tie-break shape documented in the mislabel trace
(vendor-mixed finals; the engine is right about the transcribed words).

## 2026-08-21 — review of commit `99b84331`: the seed's window tiles instead of nesting

Independent review (`reviewer-early-context-grid-phase.md`) returned "request changes": the phase
fix itself was confirmed correct, but the seed's window `[0, 2_000)` being a strict subset of the
first on-grid window `[0, 4_000)` meant the session's opening span was embedded and TAUGHT twice —
`embedding_count` could reach `gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` (2) from one
uninterrupted stretch of speech, which is exactly the "opening 2 s mints a phantom cluster" risk
this ticket's own risk register names, not merely a cost. Plus two documentation issues, both fixed
above: the "promoted" claim restated as a scheduling-level fact with the live confirmation
cross-referenced, and the `cluster_is_acoustically_distinct` mechanism corrected to what the code
actually checks (an OR: two observations, or one recorded cannot-link corroboration — set
membership, not a count); the mis-attributed test file and undercounted corrections above.

**The fix.** The worker no longer derives a `LocalCadence` job's start from `local_context_start_ms`
alone for the one transition that matters. `LiveTranscriptBuffer` now records
`local_context_seed_end_ms` — set once, only when the very first successful claim on the frontier
lands exactly on the seed value and that value is strictly less than the cadence (i.e., a genuine
seed, not the degenerate 2 s-cadence case). A new function, `local_cadence_start_ms(context_end_ms,
cadence_ms, seed_end_ms)`, starts the first on-grid context at the seed's own end instead of session
start when that sentinel says a seed was genuinely claimed; every other context is unchanged. The
windows now tile — `[0, 2_000)`, `[2_000, 4_000)`, `[4_000, 8_000)` … — matching this ticket's own
illustrative framing, not a nested prefix.

This is an exact-value check keyed on a one-time, whole-session sentinel, not a general "was the
previous context off-grid" rule, for the same reason the gate's own exception is scoped that way:
a vendor final can coincidentally land the frontier on the seed value too
(`final_acoustic_wakeup`'s fallback, while the audio-clock scheduler is not yet active) — tiling
against THAT claim is equally correct, since the audio it covers really was already embedded — but
a value-only check (ignoring whether a genuine first claim produced it) could otherwise misfire for
an unrelated session whose very first-ever claim happens to equal the cadence by coincidence, with
no seed and nothing to tile against. The sentinel makes the exception fire only when the seed
transition genuinely happened, once, for the life of the buffer.

Two call sites needed the fix, not one: the `TurnJob.start_ms` construction, and a second
computation (`acoustic_start_ms`) that used to unconditionally re-derive the start from
`local_context_start_ms` whenever `local_first()` was true — silently discarding any fix to the
first site. Collapsed to the one formula (`job.start_ms.min(acoustic_end_ms)`) both branches already
agreed on for a vendor turn; proved safe by construction (the re-derived value is always ≤ the
job's own start, seed-tiled or not, so the simpler formula dominates it in every case, including
under the few-millisecond provider/tap clock clamp).

**The test the review specified**, `embedding_worker.rs`'s
`seed_and_first_on_grid_context_do_not_double_teach_a_voice_heard_only_in_the_seed`: drives the real
clock and claim path (`LocalContextClock`, `enqueue_local_context_at` / `claim_local_context_end`)
for a voice that speaks only inside `[0, 2_000)`, then feeds an identical embedding through
`assign_turn_acoustically` for every dispatched context whose (re-derived, real) start falls before
the voice's speech ends. Red-proofed: reverting `local_cadence_start_ms` to the un-tiled formula
makes the test read `embedding_count == 2`; with the fix, `1`.

```
# red (local_cadence_start_ms reverted to local_context_start_ms unconditionally):
assertion `left == right` failed: a voice heard only inside the seed's own [0, 2_000) window
must be taught once, not twice, by the seed and the first on-grid context together
  left: 2
 right: 1

# green (fix restored): 58 passed, 0 failed (embedding_worker::worker_tests)
```

A second, pure unit test, `local_cadence_start_ms_tiles_the_first_on_grid_context_against_the_seeds_end`,
pins the function directly at the default/no-seed/degenerate-cadence cases. Nit-level items also
applied: `advance_ms`/`seed_ms` hoisted above `claim_local_context_end`'s CAS loop (both are
loop-invariant); the "Measured: ... 15 contexts ... 256 s" budget comment corrected to 16
contexts / 252 s; reviewer-facing narration phrases ("stated rather than glossed over", "traced and
confirmed (not assumed)") trimmed from both files' doc comments, keeping the mechanism.

**Gates, this working tree:**

```
cargo test --bin lumen speaker_engine::embedding_worker:: -- --test-threads=1   → 58 passed, 0 failed
cargo test --bin lumen live_transcript_buffer:: -- --test-threads=1            → 148 passed, 0 failed
cargo test --bin lumen speaker_rederivation:: -- --test-threads=1              → 24 passed, 1 ignored, 0 failed
cargo test --bin lumen -- --test-threads=1                                     → 1397 passed, 0 failed, 41 ignored
cargo fmt -- --check                                                           → clean
cargo clippy --bin lumen --tests                                               → 15 warning lines (14 distinct + 1
  summary), unchanged; the two lines inside a touched file are the same pre-existing, unrelated
  warnings already named above (line numbers shifted only)
bash scripts/speaker-harness.sh   → PASS both legs, byte-identical:
  LibriSpeech 20-speaker SHIPPED thresh 0.40: DER 17.94%, B3-F1 0.944 (time-weighted 0.957)
  AMI ES2004a 720–840s  SHIPPED thresh 0.40: DER 26.02%, B3-F1 0.902 (time-weighted 0.969)
```

No paid or live-vendor leg was run as part of this follow-up, per the coordinator's instruction —
that confirmation is the orchestrator's to run next.

**Files.** `apps/desktop/src-tauri/src/live_transcript_buffer.rs` (`local_context_seed_end_ms`
field + accessor; `claim_local_context_end` records it; `embedding_count_for_cluster` test-only
wrapper; nit hoist). `apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs`
(`local_cadence_start_ms`; both dispatch call sites; doc updates; budget comment fix; two new
tests; one existing test's comment clarified). This ticket — the fixes above and this entry.

### Tiled-window build, live — 2026-08-21 night, paid legs at commit `bc4fd116`

After the review-driven tiling follow-up (the seed's window no longer nests inside the first grid
window, so no opening audio is taught twice): Speechmatics 265 rows / 27 unattributed /
**4/4 durable** / first speaker evidence **2.40 s** (morning baseline 4.08 s); ElevenLabs 60 rows /
19 unattributed / **4/4 durable**. Harness byte-identical, full suite 1397 passed. The early
context now delivers its gain with neither the grid-phase regression nor the double-count.

## 2026-08-22 — the owner's delegated decision on issue #253, and the B3-F1 gate swap to time-weighted

The standing A1 in `ATTENTION.md` ("replace the AMI purity gate's metric so the 0.4 s
overlap-survival bound can ship?") is resolved: **the owner decided YES on the research already
recorded** (`findings/b3-scorer-audit.md`, the 2026-08-21 entries above), delegated to the
orchestrator (chat, 2026-08-22). That is yes to (1) the metric swap, unconditionally, and (2)
shipping the 0.4 s bound, conditional on the pre-registered criteria still holding when
re-measured against today's tree — recorded in the next entry, because one thing changed
underneath the original measurement: the earned-refill budget (commit `04e157bc`/commit `bcbb5737`) shipped
**after** the `/3` row in the 2026-08-21 table was measured, against the older *cumulative*
budget. `MIN_TURN_SAMPLES / 3` combined with the earned refill had never been measured.

### The gate swap

Landed in `apps/desktop/src-tauri/src/speaker_engine/der_eval.rs` and
`scripts/speaker-harness.sh`, as its own commit, independent of the bound — the swap's
justification is the audit, not the bound's own numbers, and it lands whether or not the bound's
criteria end up passing:

- `PipelineSweepBest` gained `b3_f1_weighted` (time-weighted B3-F1 at the shipped threshold,
  populated from the value `bcubed_weighted` already computed every sweep row) and
  `best_b3_f1_weighted` (the sweep-best time-weighted score, mirroring the existing
  `best_b3_f1` diagnostic).
- `der_gate_verdict` now asserts `b3_f1_weighted` against a renamed `min_b3_f1_tw` bound; the
  count-weighted `b3_f1` field stays on the struct, stays printed on every run, and is named in
  the new gate's own failure message as "watched only, not gated" — never silently dropped.
  `max_der` and the over-split gate (`oversplit_gate_verdict`) are untouched.
- `threshold_eval` reads the new bound from `LUMEN_EVAL_ASSERT_MIN_B3F1_TW` (was
  `LUMEN_EVAL_ASSERT_MIN_B3F1`).
- `scripts/speaker-harness.sh` exports `NSPK_TW_B3F1_MIN=0.945` / `AMI_TW_B3F1_MIN=0.960`
  (replacing `NSPK_B3F1_MIN` / `AMI_B3F1_MIN=0.90`), matching the pre-registered floors exactly.
- `evaluate_rttm` and the LUM-0074 `local_first_gate` (both legitimately count-weighted, per the
  audit — their element sets are the reference's own fixed segments, or an aligned local/vendor
  pair, not the pipeline's own hypothesis turns) are untouched.
- New unit test `der_gate_asserts_the_time_weighted_b3_f1_not_the_count_weighted_one` makes the
  two metrics disagree in both directions and asserts the gate follows the time-weighted one,
  including the exact failure-message wording (names the asserted number, the floor, the watched
  count-weighted number, and refutes that it gated on the count-weighted number instead).

Confirmed the swap alone moves no measured value, only which one gates: `bash
scripts/speaker-harness.sh` at the still-shipped `/11` bound reproduced the last recorded
earned-refill numbers on both legs exactly (AMI 26.02% / 0.902 / time-weighted 0.969 / 6
clusters; LibriSpeech 17.94% / 0.944 / time-weighted 0.957 / 18 clusters), and PASSED under the
new floors (0.969 ≥ 0.960, 0.957 ≥ 0.945).

## 2026-08-22 — the 0.4 s bound re-measured with the earned refill, and shipped

With the gate swap landed (previous entry), `MIN_TURN_SAMPLES / 3` is re-measured against today's
tree — the earned refill, not the older cumulative budget the 2026-08-21 table used — before it
ships.

### Method

One diagnostic edit at a time, in this tree, restored between runs — the same discipline the
2026-08-21 measurement used:

1. `MAX_SURVIVED_OVERLAP_FRAMES` edited to `(MIN_TURN_SAMPLES / 3) / FRAME_SHIFT` (23 frames ≈
   0.388 s), `bash scripts/speaker-harness.sh` run in full, both legs.
2. Constant restored to `/11`; `git diff` on `segmentation.rs` confirmed empty (byte-identical to
   the committed file) before continuing.
3. AMI leg re-run at the restored `/11` too, so the `/3` row and today's shipped row come from the
   same harness invocation and the same gate-swapped code — a clean same-session comparison
   rather than a diff against yesterday's log.

Both runs used the gate-swap plumbing landed in the previous entry — the AMI floor asserted
during these two runs was already the new time-weighted one. That does not weaken the check: the
five pre-registered criteria are evaluated directly against the numbers below regardless of which
floor the harness happens to assert while producing them, and the floor values themselves (0.960
/ 0.945) were fixed in the 2026-08-21 entry, before this candidate's time-weighted number
existed. The count-weighted number is reported anyway, against the *old* 0.90 floor, exactly as
the audit predicted it would be needed.

### The measurements

LibriSpeech is **byte-identical** in both runs (no overlap, so it cannot move): DER 17.94%,
count-weighted B3-F1 0.944, time-weighted 0.957, 18 clusters vs a 20-reader roster, 0 spurious —
matching every prior recording of this leg exactly.

AMI ES2004a at the shipped threshold 0.40, both rows from this session:

| | shipped `/11` earned-refill (today) | `/3` earned-refill (today) |
| --- | ---: | ---: |
| DER | 26.02% | **22.74%** |
| miss% | 23.78 | 20.54 |
| FA% | 0.60 | 0.63 |
| conf% | 1.64 | **1.57** |
| count-weighted B3-F1 (watched, not gated) | 0.902 | 0.881 |
| time-weighted B3-F1 (gated, floor 0.960) | 0.969 | **0.967** |
| clusters vs roster 4 | 6 (spurious 2) | 6 (spurious 2) |
| harness verdict | PASS | PASS |

The `/11` row is byte-identical to the last recorded earned-refill measurement (26.02% / 0.902 /
0.969 / 6 clusters) — confirms the gate-swap plumbing changed no measured value on this leg
either, only which one is asserted.

### Verdict against the five pre-registered criteria (2026-08-21 entry above)

1. AMI time-weighted B3-F1 ≥ 0.960 → **0.967 — PASS** (0.007 slack).
2. AMI conf% ≤ 2.06 → **1.57 — PASS** (actually below today's own shipped 1.64%; confusion is not
   merely flat, it is slightly better).
3. AMI DER improves on the current shipped baseline (26.02%) → **22.74% — PASS**, 3.28 points /
   12.6% relative.
4. No new spurious cluster → **6 vs 6 — PASS**, unchanged from today's own `/11` baseline in the
   same session (the 6-vs-4-roster over-split is pre-existing at the shipped bound, not
   introduced by this change; over-split is watched, not gated, on this windowed AMI fixture per
   `oversplit_gate_verdict`'s own doc comment — the roster is not guaranteed complete here).
5. LibriSpeech byte-identical → **confirmed — PASS**.

**All five pass.** The count-weighted B3-F1 (0.881) would still fail the pre-swap 0.90 floor,
exactly as expected — this candidate needed the metric swap to ship, and now has it, on its own
recorded merits rather than a loosened bound.

### Shipped

`MAX_SURVIVED_OVERLAP_FRAMES` is now `(MIN_TURN_SAMPLES / 3) / FRAME_SHIFT` in
`apps/desktop/src-tauri/src/speaker_engine/segmentation.rs`, its doc comment rewritten with the
numbers above (earned-refill semantics unchanged). Harness run once more after the edit was made
for real, not a diagnostic — both legs PASS the shipped gates, numbers identical to the diagnostic
above:

```
LibriSpeech: => SHIPPED thresh 0.40: DER 17.94% <- gated, B3-F1 count-weighted 0.944 (watched
  only, not gated), time-weighted 0.957 <- gated
  => OVER-SPLIT WATCH: clusters 18 vs truth roster 20 => spurious 0
  DER gate PASS (bounds: max_der=Some(0.2) min_b3_f1_tw=Some(0.945))
AMI:        => SHIPPED thresh 0.40: DER 22.74% <- gated, B3-F1 count-weighted 0.881 (watched
  only, not gated), time-weighted 0.967 <- gated
  => OVER-SPLIT WATCH: clusters 6 vs truth roster 4 => spurious 2  <- MORE speakers reported
  than the fixture contains
  DER gate PASS (bounds: max_der=Some(0.38) min_b3_f1_tw=Some(0.96))
== speaker harness PASS
```

**Gates, this working tree** (territory: `segmentation.rs`'s `MAX_SURVIVED_OVERLAP_FRAMES` +
doc, `der_eval.rs` gate plumbing, `speaker-harness.sh`):

```
cargo test --bin lumen speaker_engine::segmentation:: -- --test-threads=1   → 15 passed, 0 failed
cargo test --bin lumen speaker_engine::der_eval::gate_tests -- --test-threads=1
                                                                             → 21 passed, 0 failed
cargo test --bin lumen -- --test-threads=1                                  → 1398 passed, 0 failed,
  42 ignored
cargo fmt -- --check                                                       → der_eval.rs and
  segmentation.rs clean; one pre-existing, untouched diff in degenerate_audio.rs (another unit's
  file, not touched here)
cargo clippy --bin lumen --tests                                           → 14 distinct warnings,
  unchanged; the one inside a touched file (der_eval.rs:1790, `.max(0.0) as f64`) is the same
  pre-existing, unrelated cast on code this change did not edit — confirmed by diff, line number
  shifted only; the rest are in live_vendor_session.rs / live_transcript_buffer.rs / db/mod.rs,
  none touched here
pnpm tickets:check                                                          → OK, 236 tickets
  evaluated, no new unbacked status claims (37 pre-existing baselined violations)
bash scripts/speaker-harness.sh                                             → PASS both legs (table
  above)
```

No paid or live-vendor leg run, per instruction — that confirmation is the orchestrator's to run
next. Full resolution recorded in the run's `findings/decision-gate-metric.md` for
`plumb resolve-attention`.

## 2026-08-22 — the remaining "Unknown speaker" rows, split against truth

Every row still reading `Unknown speaker` on the fresh paid captures at HEAD was classified against
the AMI word truth. **The offset matters and is easy to get wrong**: `ami-es2004a.word-truth.json`
covers the whole 1049 s meeting in absolute seconds while the fixture is the 720–840 s slice, so a
row at `start_ms = 41320` is truth second 761.32. Aligning without that offset makes every row look
like silence. The alignment used here is corroborated by independent prior evidence: it returns
speaker A for 35.4–37.5 s, which `findings/mislabel-trace.md` had already established by a different
route.

| | rows still unnamed | genuine overlap (2+ truth speakers) | **solo (one truth speaker)** |
| --- | ---: | ---: | ---: |
| Speechmatics | 27 | 9 | **18** |
| Soniox | 5 | 5 | **0** |
| ElevenLabs | 19 | 11 | **8** |
| **total** | **51** | **25** | **26** |

**The 25 overlap rows are correct behaviour**, not a defect: under the rendering rule decided on
2026-08-22 (LUM-0230) an interjection Lumen cannot name stays its own unattributed row rather than
borrowing a neighbour's name. Naming them needs overlap crediting, which is designed and parked
with its evidence.

**The 26 solo rows are the real residue of the reported symptom.** Exactly one person is speaking
and the engine named nobody. Soniox has none — it leaves only overlap unnamed — so this is not a
universal engine limit; two adapters lose rows the third does not.

They are not scattered. The Speechmatics ones fall into contiguous runs of one speaker's own short
finals, and several runs sit just over the two-sided repair's `FINALIZE_MAX_UNATTRIBUTED_RUN_MS`
(1200 ms) measured end to end: 41320–42560 is 1240 ms across three finals, 45320–46720 is 1400 ms,
69280–70560 is 1280 ms — while 61360–62400 is 1040 ms and is *under* the bound and still unnamed,
which means the bound cannot be the whole story and no fix should be aimed at that constant until
every one of the 26 is accounted for.

That accounting, and the decisive safe-versus-wrong count, is the open work item. The bar is set in
advance and does not move: loosening the repair is worth it only if the rows it would newly name are
overwhelmingly named *correctly*, because LUM-0230 records that an unattributed row beats a wrong
name.

## 2026-08-22 — measured on an honest lane: the solo-unnamed defect is 26 → 1

The split recorded above was measured on captures produced by a harness that never ran the two
repair passes production runs (LUM-0240). With the lane repaired — the adjacency pass on the same
10 s heartbeat cadence during capture, and both passes in production order before the terminal
snapshot — the same three paid legs were re-run at HEAD:

| | unattributed rows, dishonest lane | **honest lane** | durable speakers |
| --- | ---: | ---: | :--- |
| Speechmatics | 27 | **8** | 4/4 |
| Soniox | 5 | **1** | 4/4 |
| ElevenLabs | 19 | **2** | 4/4 |
| **total** | **51** | **11** | |

Classified against AMI truth with the +720 s offset, the eleven are:

| | rows | genuine overlap | **solo** |
| --- | ---: | ---: | ---: |
| dishonest lane | 51 | 25 | **26** |
| **honest lane** | **11** | **10** | **1** |

**The solo-unnamed defect — the actual residue of "still a lot of Unknown Speakers" — is one row.**
Speechmatics 31920–32119, 199 ms, speaker D, `"don't"`, sitting inside a two-voice stretch whose
neighbours on both sides are overlap. Ten of the eleven are genuine simultaneous speech, which the
rendering rule decided on 2026-08-22 says should stay unattributed rather than borrow a name.

The stop-time repair printed `0 provider-correlated, 0 adjacent` on Speechmatics and Soniox and
`0, 1` on ElevenLabs — because the heartbeat pass had already healed everything during the meeting,
which is exactly what production does. The product was always this good; the instrument was not.

**Nothing in the engine changed to produce this.** No constant was tuned, no rule loosened, no gate
weakened. `FINALIZE_MAX_UNATTRIBUTED_RUN_MS` is untouched at 1200 ms, and the decision not to touch
it stands: the hypothesis that it was the culprit was refuted by per-row evidence before any edit
was made.
