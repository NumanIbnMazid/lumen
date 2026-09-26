# LUM-0133 — Words leak across speaker turn boundaries in the saved transcript

**Status:** Ready
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-09-26
**Issue:** #174
**Related:** LUM-0103, LUM-0118, LUM-0124, LUM-0130,
`docs/project/testing/labelled-audio-fixture-registry.md`

## Problem

On the registered three-reader fixture — six strictly sequential turns with no
intended overlap — the saved transcript attributes the first words of a turn to
the previous speaker, and does so inconsistently between the fixture's two
identical repetitions.

Speechmatics, meeting `<isolated-run-id>`:

- turn 2 (`Speaker 2`, 00:08) ends `… Its widening tale. I've got a little idea for`
- turn 3 (`Speaker 3`, 00:20) begins `a play about a man and a woman …`

whereas the second repetition splits correctly at 00:34 / 00:44.

ElevenLabs, meeting `<isolated-run-id>`:

- the 19,819 ms turn begins `idea for a play about a man …`, so `I've got a little`
  stayed with the previous speaker
- the 43,959 ms turn begins `tale. I've got a little idea …`, so the previous
  speaker's final word `tale.` moved forward instead

Because the source has no overlap, this is a boundary-placement defect rather
than acoustic ambiguity. User impact is modest but real: quoted lines are
attributed to the wrong person, "who said what" answers from the Assistant
inherit the error, and the same audio produces different boundaries on repeat,
which undermines trust in speaker correction.

## Goals

- Place a turn boundary at the acoustic speaker change rather than inside the
  provider's final span.
- Make boundary placement deterministic for identical repeated audio.

## Non-goals

- Overlap-aware diarization (LUM-0103 owns overlap).
- Changing durable-speaker promotion rules (LUM-0118).

## User stories

- As a user reading a transcript, I want each line to contain only what that
  person said, so quoting is safe.

## Scope

### In scope

- Measure boundary error against the registered three-reader fixture and the
  20-reader manifest for every implemented live vendor.
- Decide whether the boundary should be driven by the local acoustic window,
  the provider word timings, or both, with a regression that fails on leakage.

### Out of scope

- Any change that lowers the acoustic false-merge floor.

## Root cause (confirmed 2026-07-26)

This is not a vendor-transcript bug and not ElevenLabs-specific. Both leaks come
from the **local acoustic speaker timeline**, which is the sole identity
authority in local-first mode, and from the fact that the two adapters consult it
very differently.

**The timeline has a hard ~1.2 s resolution floor.** Entries are written only by
`LiveTranscriptBuffer::record_local_speaker_segment`
(`live_transcript_buffer.rs:397`), fed by the embedding worker from pyannote
sub-turns. `PyannoteSegmenter::speaker_turns` discards any run shorter than
`MIN_TURN_SAMPLES = 19_200` samples = 1.2 s (`speaker_engine/segmentation.rs:51`,
`push_turn` at 302), and the embedder independently returns `None` below
`MIN_EMBED_SAMPLES = 19_200` (`speaker_engine/embedder.rs:50`). When pyannote
finds no single-speaker run of at least 1.2 s inside a grid-aligned 4,000 ms
context tile (`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`,
`live_transcript_buffer.rs:113`), the worker embeds the **whole tile as one
voice** and records a single 4,000 ms owner span.

`local_speaker_at` / `local_speaker_evidence` (`live_transcript_buffer.rs:422`
and `435`) are exact-millisecond max-overlap arithmetic with no quantization of
their own — but they can only ever return the owner of whichever coarse span
covers the query. A 200 ms word sitting on the wrong side of the true handoff,
inside a tile owned by the outgoing reader, is returned as that reader.

**The two adapters then diverge, which is why the leak sizes differ:**

- **ElevenLabs asks per word.** `split_committed_segment_by_speaker`
  (`transcription/elevenlabs.rs:863`) calls `speaker_at(word.start_ms,
  word.end_ms)` for each word, bound to `buf.local_speaker_at` at the call site
  (`elevenlabs.rs:942`). Its leak is therefore bounded by the sub-tile distance
  between the true handoff and the nearest coarse span edge — small, and in
  either direction, exactly as observed (`tale.` forward, `I've got a little`
  backward).
- **Speechmatics never asks per word at all.** `word_speaker_span`
  (`transcription/speechmatics.rs:1949`) reads only the **vendor** label.
  `contiguous_speaker_text_spans` (`speechmatics.rs:1778`) starts a new span only
  when that vendor label changes or a ≥750 ms pause occurs
  (`SPEECHMATICS_BOUNDARY_PAUSE_MS`, line 1760). Whatever spans survive get one
  whole-span identity lookup in `push_final_segment_with_lexical_evidence`
  (`live_transcript_buffer.rs:715`). So when Speechmatics' streaming diarization
  lags and keeps one label across the handoff, `split_spans.len() == 1` and the
  entire final — outgoing tail plus the incoming reader's first six words — is
  assigned wholesale to one owner. That is the 00:08/00:20 observation.

**The non-determinism across identical repeats** comes from the context grid
being driven by the audio clock rather than by vendor finals: whether the tile
covering a handoff has already been embedded when a commit arrives varies run to
run, and `local_speaker_evidence`'s tie-break (`live_transcript_buffer.rs:446`,
`overlap >= *amount`) deliberately prefers the newest observation.

## Attempted fix — implemented, measured, and REVERTED (2026-07-26)

The obvious fix was tried and is a **regression**. Recording it so nobody spends
the effort again without solving the two problems below first.

The change sub-split a single-vendor-label Speechmatics final by local acoustic
owner per word — the symmetric equivalent of the ElevenLabs path — behind a
bounded guard (accept only 2–4 resulting spans, every span carrying at least one
word). It passed three new focused unit tests and the full Rust suite, then was
replayed natively on the registered three-reader fixture:

| Measure | Before | After the "fix" |
| --- | ---: | ---: |
| Terminal WER / CER | 0.0253 / 0.0114 | **0.0823 / 0.0712** |
| Persisted words | 158 | **148** |
| Durable speakers | 4 | **5** |

The original six-word leak was **not** removed, and the first repetition was
additionally shredded into `a play about a man and a` / `woman Plot` /
`A secret for the moment.` with `and another woman, and. But perhaps I better
keep the plot` lost outright.

Two mechanisms, both of which any future attempt must solve:

1. **Silent word loss.** The span builder only appends to `spans.last_mut()`. A
   leading word whose acoustic lookup returns `None` has no span to append to and
   vanishes from the transcript entirely. The vendor pass never hit this because
   a label-less final falls through to emitting the whole `metadata.transcript`.
2. **The timeline is not precise enough to cut on.** With a ~1.2 s resolution
   floor, a mid-utterance lookup is not trustworthy evidence of a turn change, so
   splitting on it fragments real single-speaker turns and manufactures extra
   speaker clusters.

Conclusion: the leak cannot be fixed at the adapter split layer while the
acoustic timeline stays this coarse. The real work is either raising timeline
resolution near detected handoffs, or fusing vendor word timings with acoustic
evidence rather than choosing one authority — and either way it needs the
model-free harness below to gate it, because a single native replay is
non-deterministic and this attempt looked green on unit tests alone.

## Implementation plan

The remaining candidate direction, **not applied**:

- `apps/desktop/src-tauri/src/transcription/speechmatics.rs` — when the
  vendor-label split yields a single span, additionally sub-split it by local
  acoustic owner per word, mirroring the ElevenLabs path. The code already
  states this intent in the comment above `contiguous_speaker_text_spans`
  ("Speechmatics can send a completed handoff in a *single* AddTranscript …
  assigning the whole message to its dominant label puts valid words on the
  wrong line"); today that intent is only honoured when the **vendor** changes
  its label. The cleanest shape is to parameterize the existing span builder by
  a key function so the vendor-label and acoustic-owner passes share one loop,
  keeping `contiguous_speaker_text_spans` as a thin wrapper so the existing
  Speechmatics tests are untouched.
- This bounds the Speechmatics leak to the acoustic resolution floor, making the
  two adapters symmetric. It does **not** remove the floor itself; that would
  need a change to `MIN_TURN_SAMPLES` / the tile cadence and must be evaluated
  against DER and false-merge safety, not just leakage.

Deliberately deferred: this touches a mature adapter with 50 focused tests, and
the ticket's own risk list warns that tightening boundaries can raise the
unattributed-fragment rate. It needs the measurement harness below first.

## Data model / migrations

None expected.

## Acceptance criteria

- [ ] Boundary word-leakage is measured per vendor on the registered fixtures
      and reported as a number, not an impression.
- [ ] Identical repeated audio produces identical boundaries.
- [ ] No regression in durable speaker count, false-merge safety, or WER.

## Verification

- [ ] Deterministic replay regression covering a provider final that spans a
      speaker change.
- [ ] Native replays of the three-reader fixture on all three live vendors.

## Risks / edge cases

- Tightening boundaries could increase unattributed fragments; the fix must be
  evaluated on unknown-row rate as well as leakage.
- Vendors segment finals differently, so a single fixed rule may not suit all
  three.

## Notes / updates

- 2026-07-26 — Observed during the LUM-0130 rebuilt-bundle native acceptance
  matrix. Filed as a separate, lower-severity defect so it does not block the
  schema-v3 acceptance record.
- 2026-07-26 — Root cause confirmed by code inspection and recorded above: a
  ~1.2 s acoustic timeline resolution floor, plus a Speechmatics path that never
  performs a per-word local lookup. No code change applied yet — the fix is
  specified but is deliberately gated on the measurement harness, because
  tightening boundaries can raise the unattributed-fragment rate and this
  touches a 50-test mature adapter.
- 2026-07-26 — The specified adapter-layer fix was implemented, unit-tested
  green, replayed natively, measured as a regression (WER 0.0253 → 0.0823, ten
  words lost, an extra speaker cluster), and **reverted**. Details in the
  "Attempted fix" section above; a warning comment sits next to
  `smooth_speechmatics_boundary_blips` in `speechmatics.rs` so the next reader
  finds it in the code, not only here. Full Rust suite is back to 793 passed.
- 2026-07-26 — Sequencing note for whoever picks this up: build the model-free
  measurement first. A regression that feeds synthetic finals plus a synthetic
  acoustic timeline and asserts per-word ownership turns "words leaked" into a
  number, and can sweep the handoff phase across the 4,000 ms tile. Re-recording
  the native fixture cannot gate this — the captured-replay test is `#[ignore]`
  and model-dependent, and the defect is non-deterministic across identical
  audio.

### Mechanism found — row granularity caps attainable attribution

The open question was why transcription and attribution rankings invert. Answer:
a transcript row receives exactly one speaker, so any row spanning a real speaker
change is **structurally unattributable**, and vendors differ enormously in how
often that happens.

| Meeting / vendor | Avg row | Rows spanning 2+ real speakers | Speech time in those rows | Attribution |
| --- | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 1.09 s | 20% | 50% | 82.4% |
| ES2002a / speechmatics | 0.55 s | 17% | 19% | 71.2% |
| ES2002a / elevenlabs | 3.48 s | **52%** | **73%** | 69.1% |
| ES2004a / soniox | 0.84 s | 19% | 51% | 84.9% |
| ES2004a / speechmatics | 0.54 s | 22% | 25% | 72.9% |
| ES2004a / elevenlabs | 2.87 s | **48%** | **64%** | 75.0% |

**More than half of every ElevenLabs row contains two or more people**, covering
64–73% of its speech time. That is not a clustering failure and no amount of
better embedding or fragment merging can repair it: the row is the wrong unit.

This reframes three tickets at once:

- **LUM-0133** (turn-boundary word leakage) is not an occasional boundary slip.
  On ElevenLabs it affects roughly half of all rows. The earlier attempt to fix it
  by sub-splitting Speechmatics finals was aimed at the smaller instance of the
  problem, and its regression is less surprising in this light.
- **LUM-0103** cannot reach good attribution on ElevenLabs-class segmentation by
  improving clustering, which is what the ~88% oracle ceiling was already hinting
  at. Row-level attribution has a hard limit set by the vendor's segmentation.
- **LUM-0130's schema-v3 lexical evidence is the enabler for the real fix.** Every
  final now persists bounded per-word timings, so attribution can be resolved
  **below** the row — assigning each word to the acoustic owner at its own
  timestamp and splitting the row where ownership changes. That capability was
  built for reliability calibration; it turns out to also be the prerequisite for
  fixing attribution properly.

Caveat: Soniox spends ~50% of its speech time in multi-speaker rows yet still
attributes best, so row-spanning is clearly not the only factor — it bounds
accuracy without fully determining it. Do not treat this as a complete model.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. **High priority.** This is the precise, numeric version of the redesign's own acknowledged "can't fix a line with two people in it" limit (ElevenLabs: 48-52% of rows hold 2+ real speakers); already names the fix shape and its prerequisite. The natural next ticket after the pending redesign lands, not something it resolves itself
