# LUM-0244 — Live meetings: speaker over-splitting, unknown short chunks, broken words, slow speaker ID

**Status:** In Review
**Issue:** #307
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-26
**Updated:** 2026-08-27
**Landed:** `e0d6762a` on `fix/lum-0244-live-speaker-transcription` (PR #308)
**Related:** LUM-0192, LUM-0227, LUM-0232, LUM-0103, LUM-0205, LUM-0206, LUM-0214, LUM-0230, LUM-0231

## Problem statement and user impact

From the owner's live meeting (reported 2026-08-26):

1. **Too many speakers detected** — a meeting with 5 real participants produced 9–10
   speakers, rendered as `Speaker 1, Speaker 2, …` alongside real library names.
2. **Many short transcription rows stuck on "Unknown speaker"** — worst for small chunks.
3. **Words broken with inserted spaces in live captions** — e.g. "Amazing" renders as
   "Ama Zing".
4. **Speaker identification and live transcription feel slow.**

Must hold for all realtime vendors: Soniox, Speechmatics, ElevenLabs. The owner asked for
live testing to identify gaps, then fixes, across all vendors.

## Prior art that constrains this work (do not redo)

- Unknown-over-wrong-name is a **decided owner trade** (LUM-0230): fixes must not buy
  fewer unknowns with more wrong names.
- Overlap-rendering rule (LUM-0230, 2026-08-22): one row per speaker, no merged rows.
- Word-rejoin machinery is built but switched off pending one measured fact — the Soniox
  token whitespace shape (LUM-0227); the probe (`soniox.rs` TokenShapeCounts) is already
  in the tree and needs one live session read.
- Vendor-label gap-fill (66.7%) and nearest-donor matching (adjacency in disguise) were
  measured and rejected (LUM-0232). Vendor labels constrain membership, not attribution.
- Consolidation of clusters in local-first mode is a deliberate no-op (LUM-0206: "15
  readers became 13"). Traps list: see
  `.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/`.

## Root-cause map (from code exploration 2026-08-26)

- **Over-splitting:** unpadded 4 s contexts originate clusters with zero corroboration
  (`speaker_engine/mod.rs:1904-1915`); in-session heal is the deliberate no-op above; the
  acoustically-distinct escape hatch can promote a phantom to a numbered Speaker N
  (`live_transcript_buffer.rs:7189-7192`); frontend sticky numbering is gap-prone after
  fork/merge (`speakerDisplay.ts:238-251`), so the *displayed* count inflates further.
- **Unknown short chunks:** < 1.2 s finals carry no acoustic evidence in vendor mode
  (`live_transcript_buffer.rs:543`); promotion bars are duration-shaped
  (`buffer.rs:626-634`); settle watermark hides the last ~8 s; heartbeat adjacency repair
  covers only ≤ 1.2 s runs within 750 ms of a resolved neighbor.
- **Broken words:** Soniox duration-cap flush cuts blind after the 400 ms defer expires
  (`soniox.rs:2504-2509`); reconnect `StreamEnd` flushes are never deferred; Speechmatics
  glues split tokens with a space at ingest (`speechmatics.rs:2381-2390`); the frontend
  joins committed final + partial suffix with an unconditional space
  (`transcriptTailView.ts:83-89`, `transcript.ts:389,660`, `export.rs:488`).
- **Latency:** 4 s context grid + 2-observation authority bar (~8 s to a name) + ~8 s
  settle watermark + CPU-only ONNX inference (embedder comment: CPU "can't keep real
  time"); transcription lag is vendor finalization (Soniox ~6.4 s provisional window,
  Speechmatics 0.7–4 s by preset, ElevenLabs VAD commit).

## Scope

- Measure the baseline on the paid headless native-core legs (all three vendors) and read
  the Soniox token whitespace shape from the same sessions.
- Fix the word-seam class end to end (adapter seam marking + frontend/export joins).
- Reduce phantom-cluster origination and phantom promotion; compact displayed numbering.
- Reduce unattributed dwell on short chunks without raising mislabels.
- Reduce speaker-ID latency where evidence supports it (e.g. CoreML EP verification).

## Out of scope

- Vendor-side misrecognition (wrong words) — not fixable in this repository.
- Changing the decided unknown-over-wrong-name trade or the overlap-rendering rule.
- Re-opening any reverted approach listed in the traps list without new evidence.

## Implementation plan (living)

1. Baseline paid legs + shape probe read. (live test, all three vendors)
2. Word seams: shape-informed `continues_previous_word` marking where provable;
   seam-aware joins in frontend + export.
3. Over-splitting: corroboration gate on unpadded origination; tighten distinct-escape
   promotion; compact displayed numbering.
4. Short chunks: widen the safe repair envelope; measure dwell.
5. Latency: verify CoreML EP; revisit settle/authority timing with harness gates.
6. Verification: `scripts/speaker-harness.sh` gates, free replay lane, paid legs,
   `pnpm ci:parity`.

## Acceptance criteria

- Speaker-count error ≤ 1 over truth on the registered AMI vendor captures; no phantom
  promoted "Speaker N".
- No committed word split with an inserted space on any vendor (live and saved views).
- Unattributed-row dwell reduced vs the 2026-08-26 baseline with no increase in
  mislabelled rows.
- Speaker harness gates pass (LibriSpeech + AMI DER / tw-B3-F1); `pnpm ci:parity` green.

## Verification plan

- Paid headless legs: `transcription::live_vendor_session` (+ conditions where needed),
  one leg per vendor, `--test-threads=1`.
- Free replay lane: `scripts/build-meeting-evidence-capture.sh` + `LUMEN_CAPTURE_DIR`
  scorers (`meetingCaptionQuality`, `captionRowStability`, `meetingRowTruth`).
- Acoustic gates: `bash scripts/speaker-harness.sh`.
- Repo parity: `pnpm ci:parity` (plus `pnpm tickets:issues`, `pnpm tickets:check`).

## Skills and agents selected (2026-08-26)

- 4 parallel `explore` subagents: speaker engine, vendor adapters, frontend pipeline,
  prior-ticket distillation — chosen because the four areas are independent and each
  needed a full-context read; results fed the root-cause map above.
- Implementation + independent review subagents to follow per phase (reviewer must never
  review its own work).

## Notes

- 2026-08-26 — Ticket, issue #307, and Project item created (Status/Lumen Status: In
  Progress, P1, desktop-quality, Bug). Work started on a branch.

## Log

### 2026-08-26 — Baseline measured, and the fact LUM-0227 waited a week for

**Live baseline (paid headless native-core legs, all three vendors, this branch's
starting point).** Durable speakers 4/4 on every vendor leg (the registered fixtures do
not reproduce the owner's over-split — the gap is real-meeting-only, so the harness
gates plus fresh captures are the guard). Unattributed rows: soniox meeting 1/54,
elevenlabs meeting 2/60, speechmatics meeting 8/266, elevenlabs sequence 16/52,
speechmatics sequence 5/61. Fresh captures regenerated and re-scored: 9 red /
226 green, all in `meetingRowTruth` (mixed-vendor rows ×3, absorbed interjections ×3,
multi-row monologues ×3) — consistent with the known-defect classification.
`soniox_row_sequence_never_rewrites_a_committed_row` failed on its own fixture-suspect
guard (39 rows, 0 resolutions — pre-existing harness condition, recorded; the leg gets
a re-run after the fix).

**Harness gap found and fixed.** `log::info!` lines are silently dropped in the paid
legs because nothing in the test binary installs a logger — which is why the LUM-0227
token-whitespace-shape probe had never produced an answer. `session_scaffold` now
installs a stderr logger once per process.

**The measured answer.** One 32 s Soniox leg with the logger live:
`token whitespace shape (LUM-0227): total=139 leading=78 trailing=0 both=0 neither=61`.
Soniox puts separating whitespace on the **first token of the new word** (leading
convention); 61 of 139 final tokens (44%) are sub-word continuations carrying no
whitespace at all. Two consequences: (1) the old deferral — gated on
`last_token_trailing_whitespace == Some(false)` — was true for 100% of real tokens, so
every duration-cap flush burned 400 ms and then cut blind; (2) the end of an
accumulation is never provably a word boundary under this convention, so no deferral
can fix the cut — only cutting at the last *internal* boundary can.

**WS1 implemented (word seams, Soniox).** The duration-cap flush now cuts at the last
provable word boundary inside the accumulation
(`SegmentAccum::last_word_boundary_index` in `soniox.rs`): the complete-words prefix is
committed and the word still in flight stays in the accumulator with its own timing,
confidence, and lexical evidence. A boundary is provable under either convention
(trailing whitespace on the old token or leading on the new one), so the rule is not
fitted to one vendor's quirk — it is fitted to the measurement. Only a boundary-free
single word still defers, bounded by the existing 400 ms ceiling; vendor- and
stream-signalled flushes are untouched, committed rows stay immutable
(`continues_previous_word` remains unconditionally false), and the live tail seam is
clean by construction because the accumulator always resumes at a word boundary.
Stale "merged at ingest" comments updated in `transcript.ts`, `export.rs`, and the
`TurnEvidence` doc. Unit tests rewritten in the measured convention, including a
defer-then-cut proof: "lik"+"e" defers, " and" cuts — the row holds "like" whole and
the accumulator keeps " and". 49/49 soniox tests green; 97/97 TS transcript tests
green. Live re-verification legs next, then the other workstreams.

### 2026-08-27 — WS1 live-verified; WS2 implemented with live-measured trade-offs

**WS1 live verification (paid Soniox legs).** All three legs pass (the sequence leg
that failed at baseline on its fixture guard now passes). Shape re-measured twice
(trailing=0 both times — the convention is stable). Fresh sequence capture scanned row
by row: every boundary lands on a whole word; no "Ama Zing" class remains. Row counts
shifted (11→16, 54→68, 39→54) because the 400 ms blind-defer burn is gone — that was
added latency on every duration-cap flush, now removed.

**WS2 design (speaker over-splitting).** Root cause: unpadded 4 s audio-clock contexts
originated clusters with zero corroboration (`assign_turn_acoustically_inner`), so any
boundary-mixed or odd embedding minted a phantom `A{n}` that lived for the whole
meeting (in-session consolidation is a deliberate no-op) and could be promoted into a
numbered "Speaker N". Fix, three parts:

1. **Corroborated origination** (`assign_turn_acoustically_corroborated`,
   `speaker_engine/mod.rs`): unpadded origination now requires what padded origination
   always required — clearly distinct (< 0.30) AND a second resembling sighting in the
   [0.40, 0.90) band. First sightings become `PendingFirstSighting` (remembered, not
   minted); gray-zone embeddings (0.30–0.40, where same-voice drift lives) are
   `Refused` and forgotten. The legacy ungated entry stays — it is the baseline the
   offline sweep and ~60 engine test call sites are written against, so the sweep
   parity assert and the harness mirror are untouched. **Path B (the Soniox boundary
   planner) was deliberately left ungated** after a first implementation gated it and
   the sealed-commit tests proved the concept wrong: that pipeline exists because the
   vendor signalled a boundary, and the vendor's signal is itself the corroboration
   analog pyannote's cannot-link provides on the worker path.
2. **Worker span memory + retro heal + evidence fold** (`embedding_worker.rs`): the
   worker remembers each `PendingFirstSighting` with its span. When the second sighting
   originates the voice, the first sighting is (a) folded into the born cluster
   (`attach_embedding_to_cluster`, teach) so it does not start life at one observation
   — without this the authority-grade bars and the distinct-escape promotion measure a
   two-sighting voice as a one-sighting voice (measured live: ElevenLabs' 4th cluster
   sat `provisional` with the same rows it was durable with before); and (b) recorded
   onto the local timeline with its rows re-pointed, so the opening turn of the voice
   heals instead of reading "Unknown speaker" forever.
3. **Stop-time drain** (`originate_pending_voice`): one-shot voices (a speaker who
   says one thing and never returns — the fixture's last reader gets a single context)
   can never corroborate; at worker teardown each remembered sighting is folded into
   the voice it now matches or originated when clearly distinct. Phantom sightings
   cannot promote (one short span, one observation clears no promotion bar), so the
   drain cannot resurrect over-splitting.

**Engine tests:** first sighting pending, second sighting originates, gray-zone
refused-and-forgotten, alternating voices, legacy path unchanged, stop-time drain
distinct/gray/fold cases. Full bin suite green (1406 passed, `--test-threads=2`; two
load-sensitive timing tests + one cloud-sync test are parallel-execution flakes that
pass in isolation and pre-date this work).

**Measurements so far:** speaker harness DER/B3-F1 gates pass with byte-identical
numbers (its pipeline legs drive a simplified mirror, not the worker, so they measure
embedding quality, not assignment policy — noted in the ticket). Free replay lane
before/after: identical (4/4/3 speakers; its input doesn't reproduce the phantom
factory). Paid live legs are the honest measurement: post-WS2 first run showed the
phantom win (Soniox meeting `engine_speakers` 5→4, no over-split anywhere) at a
durable-speaker cost (4/4→3/4 on several legs) — the fold fix + stop-time drain above
are the answer, being live-verified now.

**WS4 partial (latency).** CoreML verdict with numbers: CPU RTF 0.02x vs CoreML 0.04x
on the same machine — CoreML is *slower* on Apple Silicon, so it stays off (the
LUM-0093 question is answered; inference is not the bottleneck here). Found instead:
the compiled default `live_transcript_mode` was `accuracy` (Speechmatics max_delay
3.0 s flexible, ~4 s worst) while the field's own doc comment stated `speed` — the
previous hard-coded handshake (0.7 s fixed) had been silently replaced for every
install that never opened Settings. Default restored to `speed` (0.7 s fixed);
`balanced`/`accuracy` remain selectable.

### 2026-08-27 (later) — WS3 + independent review + all fixes landed

**WS3 (small-chunk unknowns).** Classified the remaining unattributed rows on live
captures: small connective/interjection fragments (120 ms–1.9 s). Measured directly
against AMI word truth: every run in the 1.2–2.0 s band with the same resolved
speaker on both sides healed *correctly* (4/4 runs, 10 rows, Speechmatics; ElevenLabs
added none; 2.5 s added nothing). Widened `FINALIZE_MAX_UNATTRIBUTED_RUN_MS` 1.2 s →
2.0 s with the two refuse-only guards unchanged. The pass order matters for the
residual: Speechmatics' small chunks are mostly claimed by the vendor-epoch bridge
first (95.2 % precision; 51 rows on the final meeting leg), so the widened adjacency
pass is a smaller fallback than the raw counts suggest. The remaining residue —
sub-0.4 s fragments at real handoffs, guard-refused overlap rows — is the decided
unknown-over-wrong-name trade, documented for the owner rather than guessed over.

**Independent review (adversarial, not the author) verdict: land-with-fixes.** All
findings addressed:
- HIGH — the stop-time drain's fold bar was defeated twice over: the originate
  fallback folded at the ordinary 0.40 bar, and sequential fold-then-evaluate let
  each fold move the centroid so the next band sighting cleared the bar (merge
  attractor, reproduced in a test: three band sightings cascaded into one cluster).
  The drain now **decides every sighting against the frozen end-of-meeting roster**
  (fold ≥ 0.60, originate < 0.30, leave [0.30, 0.60) unattributed), then applies.
  New test: `the_stop_time_drain_folds_only_at_the_identity_bar_and_leaves_the_band_unknown`.
- MEDIUM — `finalize_pending_sightings` silently dropped on a full queue: now
  retried to the drain deadline like the barrier itself, and the enqueue result feeds
  the `acoustic_finalized` gate.
- MEDIUM — the re-point's local-first scope documented on the drain and worker
  comments (vendor-authority rollback lane binds by its own dominant-turn path).
- MEDIUM — WS4 swept the frontend too: `useSettings.tsx` normalize, `Settings.tsx`
  select default, and `useSettings.normalize.test.ts` all say `speed` now.
- LOW — vendor-lane finalize flag reset; gray-zone `Refused` spans now record the
  same unresolved marker as the padded path; empty-token confidence drift guarded;
  two stale deferral-era comments updated.
- Test gaps closed: consecutive boundary splits + UTF-8 slicing
  (`consecutive_boundary_flushes_cut_cleanly_across_remainders_and_utf8`), the drain
  fold-bar test above.

**Full suite:** 1409 Rust tests + 2550 TS tests green; `pnpm ci:parity`
local-parity-pass. Paid all-vendor legs (final verification) running.

**Where the numbers landed (paid live legs, all three vendors):**

| leg | unattributed | durable | engine clusters |
| --- | --- | --- | --- |
| soniox live / meeting / sequence | 0 / 2 / 0 | 3/4 · 4/4 · 4/4 | 3 · 4 · 4 |
| speechmatics live / meeting / sequence | 5 / 8 / 5 | 3/4 · 4/4 · 4/4 | 3 · 4 · 4 |
| elevenlabs live / meeting / sequence | 4 / 2 / 20 | 3/4 · 4/4 · 4/4 | 3 · 4 · 4 |

Every meeting and sequence leg: 4/4 durable speakers with engine clusters ≤ 4 — no
phantom anywhere (the Soniox meeting leg had 5 before this work). The short 32 s
legs stay 3/4: the fixture's last reader gets one context, and at the stop-time
drain their sighting is either clearly distinct (originated) or acoustically
indistinguishable from a sibling at the engine's own single-observation identity
bar — the honest unknown-over-wrong-name outcome, documented. ElevenLabs' sequence
residue (tiny VAD fragments at real handoffs) is the same decided trade.
