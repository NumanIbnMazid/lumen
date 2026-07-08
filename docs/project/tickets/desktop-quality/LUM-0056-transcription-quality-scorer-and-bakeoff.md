# LUM-0056 — Transcription quality scorer (WER/CER/DER) + multilingual vendor bakeoff harness

**Status:** Todo
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Updated:** 2026-07-08
**Related:** LUM-0032 (vendor benchmark decision), LUM-0018 (transcription QA harness), LUM-0043 (routing); design doc `numanibnmazid-redesign-phase-2-design-20260708-104500.md` (WS-A1)

## Problem

The vendor decision (LUM-0032) needs measured numbers on real audio, but **no WER/CER/DER scorer exists**: `scripts/transcription-qa/metrics.mjs` runs on synthetic pre-transcribed JSON fixtures, not audio, and has no diarization-error metric. The "extend the harness" work is really "build the measurement instrument." Without it, the vendor + speaker decisions stay guesses. Positioning is **multilingual** (popular languages + code-switch), NOT Bengali-specific — vendors are judged on overall multilingual + code-switch + diarization, with every popular language (Bengali included) meeting the bar.

## Goals

- A real scorer: per-language WER/CER + pragmatic DER (utterance turns, ±250ms collar) + latency + net-of-fee cost, with confidence intervals.
- A trustworthy ground-truth pipeline that can't bias the result toward a candidate vendor.
- Vendor adapters that run real audio through Soniox, Gladia, Speechmatics, ElevenLabs Scribe v2, pyannoteAI and cache raw responses for offline re-scoring.

## Non-goals

- Production vendor cutover (that is LUM-0043 / A2, gated on this ticket's G1 verdict).
- Bengali-specific tuning — the eval is multilingual; Bengali is one language in the set.

## User stories

- As the owner, I run one command, drop in clips, and get a ranked verdict table with confidence intervals I can trust to pick a vendor.

## Scope

### In scope

- **Scorer** (net-new): WER/CER with a committed Unicode-normalization spec (NFC/NFKC, ZWNJ, numeral systems, code-switch token casing) applied identically to every vendor; pragmatic DER (±250ms collar); D-SPK-1/D-SPK-2 pass/fail hooks; p50/p95 latency; cost/hr with socket-time-vs-audio-time basis explicit.
- **Ground truth**: reference produced blind from audio or from a NON-candidate vendor (never seeded from a bakeoff contender), dual-annotated with adjudication.
- **Correction UI**: a side-by-side view to build/verify ground truth (does not exist today — net-new).
- **Vendor adapters** for real-audio runs; cache raw outputs keyed by (clip, vendor, model-version) for offline re-scoring after a normalization fix; ≥3 passes per streaming vendor with variance reported; completeness assertion (fail the report if any clip×vendor cell is missing).
- **Fixture ingestion**: `docs/project/redesign/quality-fixtures/owner-clips/` + a `manifest.json` per clip (language mix, speaker count, consent flag, format).
- Add speech-vendor key placeholders to `.env.example` (SONIOX/GLADIA/ELEVENLABS/PYANNOTE) — done in this ticket's first commit.

### Out of scope

- Wiring the winning vendor into the Rust live path (LUM-0043 / A2).

## Implementation plan

- `scripts/transcription-qa/` — scorer (WER/CER/DER), normalization module, HTML/markdown report, raw-response cache, completeness assertion.
- `scripts/transcription-qa/*.test.mjs` — scorer unit tests (dependency-free).
- `packages/ai-providers/` — reuse existing capability interfaces (`LiveTranscriber`/`BatchTranscriber`/`Diarizer` already defined) to add real vendor adapters for the bakeoff.
- `docs/project/redesign/normalization-spec.md` — committed BEFORE any scoring.
- `.env.example` — vendor key placeholders with dashboard URLs (mirror the Paddle block).

## Data model / migrations

None (harness + fixtures only).

## Acceptance criteria

- [ ] Scorer computes WER/CER + pragmatic DER on real audio with the committed normalization spec.
- [ ] Ground truth is blind/non-candidate + dual-annotated; no reference seeded from a bakeoff contender.
- [ ] Report ranks vendors with confidence intervals (not point estimates); asserts completeness.
- [ ] Raw vendor outputs cached; a normalization change re-scores offline without re-paying vendors.
- [ ] `.env.example` documents all speech-vendor keys.

## Verification

- [ ] `pnpm transcription:qa:test` (scorer unit tests green).
- [ ] `pnpm transcription:qa` produces a ranked report from real fixtures.
- [ ] G1 verdict committed to `docs/project/redesign/`.

## Risks / edge cases

- Streaming vendors are non-deterministic → run ≥3 passes, report variance; a close ranking that flips across passes is "no clear winner", not a coin-flip pick.
- Small owner-clip sets have high variance → raise clip count until per-vendor CIs separate; don't score the decision on single-speaker public read-speech corpora (they can't exercise DER or code-switch).
- Trial-key rate limits mid-run → skip-and-continue per vendor with a status line, never abort the whole batch.

## Notes / updates

- 2026-07-08 — Created from phase-2 gate resolution. `.env.example` vendor keys added (owner's first blocker). The `packages/ai-providers` capability interfaces already exist on this branch, so adapters plug into them rather than defining new contracts.
- 2026-07-08 — **First slice landed + verified**: `scripts/transcription-qa/scorer.mjs` — the two net-new pieces `metrics.mjs` lacked: (1) `normalizeMultilingual` (the committed normalization spec: Unicode NFC, zero-width strip, cross-script numeral folding, case-fold only cased scripts, **keeps combining marks** so Indic matras aren't destroyed) and (2) `diarizationErrorRate` (pragmatic DER: frame grid, ±250ms collar, optimal hyp→ref speaker mapping, missed/false-alarm/speaker-error). `node --test scripts/transcription-qa/scorer.test.mjs` = 11 passed (a test caught a real Bengali-matra-stripping bug, now fixed); existing metrics tests still 4/4. **Remaining (next slices):** real vendor adapters (Soniox/Gladia/Speechmatics/ElevenLabs) that run audio; raw-response cache keyed by (clip, vendor, model-version); ranked HTML/markdown report with confidence intervals + completeness assertion; ground-truth correction UI; commit the normalization spec doc.
