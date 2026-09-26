# LUM-0056 — Multilingual transcription and diarization bakeoff

**Status:** Ready
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Updated:** 2026-09-26
**Issue:** #96
**Related:** LUM-0032, LUM-0055, LUM-0067, LUM-0068, LUM-0088

## Problem

Vendor and speaker-engine changes need a repeatable quality gate covering word
accuracy, multilingual text, speaker attribution, latency, stability, and cost.
Private recordings cannot be copied, decrypted into fixtures, or used as
committed evidence.

## User impact

Without a common labelled scorecard, improvements for one language, vendor, or
meeting style can silently regress another.

## Goals

- Score WER, CER, DER, JER, speaker count, named-attribution precision, latency,
  completion, stability, and cost.
- Compare every implemented live vendor on identical registered public audio.
- Cover English, Bengali, code-switching, accents, noise, overlap, short turns,
  long sessions, and adverse network conditions.
- Make fixture provenance, license, checksum, and preprocessing reproducible.

## Non-goals

- Ingesting or decrypting private recordings.
- Declaring one universal vendor winner from a single corpus.
- Tuning on the held-out acceptance split.

## Implementation plan

1. Use the fixture registry as the only audio source, with pinned checksums and
   licences.
2. Maintain development and held-out acceptance splits by meeting, not clip.
3. Normalize vendor output without erasing raw timing or speaker semantics.
4. Produce per-language/per-condition results with bootstrap confidence
   intervals and paired deltas.
5. Replay Speechmatics, Soniox, and ElevenLabs through the native live seam;
   evaluate batch-only vendors in a separate lane.
6. Fail on material quality, latency, loss, duplication, instability, or cost
   regression.

## Acceptance criteria

- [ ] LibriSpeech, authoritative AMI, QMSum, FLEURS Bengali, and adverse
      transformations are registered and reproducible.
- [ ] All implemented live vendors run on an identical manifest.
- [ ] Reports include WER/CER, DER/JER, speaker-count error, attribution
      precision, unknown duration, p50/p95/p99 latency, completion, cost, and
      confidence intervals.
- [ ] Held-out results are not used for threshold tuning.
- [ ] Raw vendor outputs and reports contain no credentials or private data.
- [ ] The bakeoff can run from a clean clone with documented cache setup.
- [ ] The report records the exact production API/model and diarization capabilities for each
      vendor before interpreting quality differences.
- [ ] Vendor diarization is scored both raw and as bounded temporal evidence for Lumen's local
      acoustic engine; vendor labels never become persistent cross-session identity.
- [ ] Native replay scores visual paragraph/header repetition and partial motion as well as raw
      transcript rows.

## Verification

- scorer unit tests with hand-calculated fixtures
- public-corpus checksum/licence validation
- native all-vendor replay
- long-session and adverse-network soak
- `bash scripts/speaker-harness.sh`
- `pnpm privacy:check`

## Rollout and risks

Corpora differ by language and meeting style. Publish per-stratum results and
paired comparisons, not a single misleading average. Provider tests can incur
cost; use a frozen manifest and record the pricing version.

## Notes

- **2026-07-30:** the private-recording ingestion path and derived measurements
  were removed. The public-fixture WER/CER all-vendor bakeoff remains open.
- **2026-08-09:** the owner requested a fresh current-API audit, transcription-quality improvement,
  and investigation of Soniox diarization as evidence for the vendor-neutral acoustic engine.
  Initial primary-source/code audit confirms Lumen already selects Soniox `stt-rt-v5` with token
  speaker labels and ElevenLabs `scribe_v2_realtime`; the latter exposes timestamps but not
  realtime diarization. Soniox documents that low-latency endpointing/manual finalization can
  reduce diarization accuracy, so the bakeoff must measure the shipped endpoint/flush policy rather
  than assume more vendor labels are always better. `agentic-engineering` owns the cross-layer
  discipline and `ai-regression-testing` owns labelled, held-out, and native replay evidence.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Real, valuable, unfinished measurement infrastructure the redesign's own verification plan will need
