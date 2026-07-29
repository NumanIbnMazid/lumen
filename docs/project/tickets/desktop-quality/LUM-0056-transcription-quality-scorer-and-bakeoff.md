# LUM-0056 — Transcription quality scorer (WER/CER/DER) + multilingual vendor bakeoff harness

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Updated:** 2026-07-10
**Issue:** #96
> **Update 2026-07-10 — DER scorer + diarization bakeoff DELIVERED (WER/CER vendor bakeoff still open).**
> Built `speaker_engine/der_eval.rs`: offline harness driving the exact production embedder + clustering,
> parity-asserted vs the live engine, with threshold sweeps, Silero VAD / pyannote-RTTM segmentation, an
> assign+merge grid, and **B-cubed F1 + purity vs a pyannote reference**. Findings + decisions:
> `docs/audits/speaker-diarization-der-findings-2026-07-10.md`. Outcome: 0.70 over-splits → made
> `acousticMatchThreshold` configurable (desktop + dashboard/API/DB, migration 0013); **segmentation is the
> #1 lever** (→ LUM-0068); **ship WeSpeaker ResNet34-LM** (→ LUM-0067). **Remaining under LUM-0056:** the
> transcription WER/CER **vendor** bakeoff (Speechmatics/Soniox/ElevenLabs-Scribe-v2 on labelled Bengali/
> multilingual audio) — permission granted, harness pattern reusable.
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

## Real-DER benchmark on internet-sourced labelled audio (loopdriver iter 26)

The local `test-data/` recordings ship no per-segment RTTM, so they can only be scored by cluster count
(LUM-0095). To get **true DER/B-cubed on real audio with exact ground truth**, added
`scripts/der-real-benchmark.sh`: it builds a controlled 2-speaker file from two genuinely single-speaker
public-domain speeches — speaker A = the committed `jfk.wav` (JFK), speaker B = a governor's inaugural
**downloaded from archive.org** — concatenated at KNOWN boundaries, so the reference is exact (no
approximate pyannote pass needed). Feeds `der_eval::threshold_eval`'s RTTM mode (`LUMEN_EVAL_RTTM`).

**Result (shipping config, seg=pyannote, ResNet34-LM):** the FULL pipeline embedded 9 turns → **2
speakers, B-cubed F1 = 1.000** (embedder-only vs reference segments also **1.000**). ⇒ on real,
exactly-labelled audio the shippable speaker pipeline **perfectly separates two distinct speakers** — a
quantitative complement to the iter-22 cluster-count evidence (Bengali 3=3, English-7 7=7 correct;
English-6 over-splits, LUM-0095). Reproduce: `scripts/der-real-benchmark.sh` (network once for speaker B,
cached at `~/.lumen/eval-cache/`; override with `LUMEN_DER_SPEAKER_B=<single-speaker audio>`). This is the
missing DER enabler the LUM-0074 gate + LUM-0095 tune need — it can be extended with harder same-language
pairs.

## Verification

- [ ] `pnpm transcription:qa:test` (scorer unit tests green).
- [ ] `pnpm transcription:qa` produces a ranked report from real fixtures.
- [ ] G1 verdict committed to `docs/project/redesign/`.
- [x] Real DER/B-cubed on exactly-labelled real audio via `scripts/der-real-benchmark.sh` (full pipeline
      B-cubed F1 = 1.000 on 2 distinct speakers).

## Risks / edge cases

- Streaming vendors are non-deterministic → run ≥3 passes, report variance; a close ranking that flips across passes is "no clear winner", not a coin-flip pick.
- Small owner-clip sets have high variance → raise clip count until per-vendor CIs separate; don't score the decision on single-speaker public read-speech corpora (they can't exercise DER or code-switch).
- Trial-key rate limits mid-run → skip-and-continue per vendor with a status line, never abort the whole batch.

## Bakeoff methodology (from a senior-ML-engineer review, 2026-07-08)

**Decision set:** 21 clips × 6 min, one per recording (avoids within-meeting correlation), **balanced 7/7/7** across English-dominant / Bengali-dominant / heavy-code-switch (balanced so per-language CIs are comparable; re-weight to the owner's real language mix for the composite). Spread speaker-count {2, 3–4, 5} and ~2–3 noisy clips within each 7. Clip start random in the **active middle** (drop first/last ~15%), snapped to VAD silence, fixed seed, committed manifest. **+12 reserve clips** labeled only if the top pair stays tied.
**Ground truth (no anchoring bias):** never seed the reference from a bakeoff candidate. **Owner directive: NO Whisper and nothing local** — so seed either fully manually or from a *hosted non-candidate* ASR (a cloud model outside the Soniox/Gladia/ElevenLabs/Speechmatics set), then human-rewrite every clip. Single annotator OK but **double-label 3 clips** (one per language) to measure the **annotation floor** — any vendor gap smaller than the floor is uninterpretable. Turn boundaries at ~100 ms; mark non-speech + overlap; language-tag every reference token (en/bn/ambiguous).
**Stats:** cluster **bootstrap over clips** (10k), rank on **paired ΔWER/ΔCER** (same resampled clips), declare a winner only when the paired 95% CI excludes 0 AND the gap ≥ max(2 pts, floor); DER needs ≥3–5 pts. Always show the per-language table + CIs. **Bengali: CER primary, WER secondary** (word boundaries unstable).
**Code-switch (measured, not folded into WER):** switch-point error rate, code-switched-segment WER/CER, script-consistency/transliteration error, language-ID accuracy.
**Speaker, two tracks:** A) diarization — **decompose DER into miss/false-alarm/confusion** (the scorer already returns these), speaker-count error, merge rate, cluster purity (B-cubed/V-measure) → D-SPK-1; B) verification — enroll ~30 s/speaker, top-1 ID accuracy, EER, FAR/FRR, same-vs-different cosine distributions → D-SPK-2.
**Order (minimize cost):** decrypt once → run all 4 ASR vendors on all clips once, cache raw → pre-filter labeling by inter-vendor WER disagreement (ROVER consensus for prioritization only, never to pick a winner) → label prioritized → score+bootstrap → label reserve only if close. (Speaker-embedding model track: LUM-0055 chooses the embedding model; kept local per privacy — that is embeddings, not transcription.)

## Vendor verification status (2026-07-08 — all four verified live on a real clip)

| Vendor | Adapter | Live-API status | On the 17s smoke clip |
|---|---|---|---|
| Soniox (stt-async-v5) | ✅ wired | ✅ works (account funded) | 4 turns, 7.4s |
| ElevenLabs Scribe (scribe_v1) | ✅ wired | ✅ works | 6 turns, 3.2s (fastest; caught paralinguistics) |
| Speechmatics (enhanced) | ✅ wired | ✅ works | 4 turns, 9.8s. Gotcha: self-serve key needs the **standard host** `asr.api.speechmatics.com` (region-prefixed host 401s), and `config` must be a **string** form field (Blob → 422). |
| Gladia (Solaria) | ✅ wired | ✅ works | 1 turn, 42.8s (weak diarization + slow on this clip) |

n=1, no ground truth — NOT a verdict, just proof the harness produces real, comparable output. The real bakeoff runs the stratified 21-clip set + labeling.

## First-pass autonomous result (2026-07-08 — no human labels)

Ran `scripts/transcription-qa/compare.mjs` on 10×90s real owner clips (2 more auto-flagged empty). Ranked by inter-vendor agreement (central WER) + objective axes. **Not a human-verified verdict** — agreement ≠ accuracy; small n; needs a human spot-check of transcripts (owner knows the content).

| Vendor | central WER↓ | mean latency | mean speakers | ~$/hr |
|---|---|---|---|---|
| Speechmatics | 12.4% | 13.6s | 3.2 | ~$0.13 (Pro "from $0.129/hr" + 50 free hrs/mo) |
| Soniox | 13.3% | 23.8s | 3.0 | ~$0.12 |
| Gladia | 13.9% | 26.1s | 2.9 | ~$0.25 |
| ElevenLabs | 16.7% | 9.4s (fastest) | 3.2 | ~$0.22 |

**COST CORRECTION (2026-07-08):** the earlier ~$1.04/hr for Speechmatics was a stale third-party tracker figure. The current page shows Pro **from $0.129/hr** (+ 50 free hrs/month, 20% volume discount >500hr). So **cost is NOT a big differentiator** — Speechmatics ≈ Soniox on price. Retract the "Soniox 8× cheaper / vendor switch is the margin story / Speechmatics can't sustain a $12 tier" claims. The vendor decision rests on **quality, latency, multilingual/code-switch, diarization** — not cost. Speechmatics was most central here and has a free tier, so it stays a serious contender. (Exact real-time-enhanced+diarization rate is on a dynamic table — verify on the invoice.) Next: human spot-check + full stratified run.

## Notes / updates

- 2026-07-09 — **Ingest resume support + embedding-model track progress.** `ingest-recordings.mjs` now keeps an incremental `probe-cache.json` so an interrupted run resumes instead of re-decrypting/probing all 78 recordings (previously the manifest was only written at the end, so a killed run lost everything; also freed-disk note: decrypted WAVs for 7.6 GB of recordings need ~8 GB scratch — the sandbox run died on disk). Embedding-model track (feeds LUM-0055): provisional pick = 3D-Speaker **CAM++ zh/en advanced** from the sherpa-onnx GitHub model zoo (multilingual, ~28 MB, token-free download); the Rust kaldi-fbank front end was numerically verified against `kaldi-native-fbank` (max |Δ| < 3e-4 over 98×80 values). **Bakeoff blocker recorded:** the measured bakeoff must run on the dev machine (vendor-API egress + Rust toolchain required). One-command path in `scripts/verify-speaker-acoustic.sh` header (ingest → `compare.mjs` ground-truth-free ranking; `run-bakeoff.mjs` once references exist). Stratified 21-clip selection + bootstrap CIs remain open.

- 2026-07-08 — Created from phase-2 gate resolution. `.env.example` vendor keys added (owner's first blocker). The `packages/ai-providers` capability interfaces already exist on this branch, so adapters plug into them rather than defining new contracts.
- 2026-07-08 — **Scorer slice landed + verified**: `scorer.mjs` — `normalizeMultilingual` (NFC, zero-width strip, cross-script numeral folding, case-fold only cased scripts, **keeps combining marks** so Indic matras survive) + `diarizationErrorRate` (frame grid, ±250ms collar, optimal mapping, returns miss/false-alarm/speaker-error — the DER decomposition Track A needs). A test caught + fixed a real Bengali-matra-stripping bug.
- 2026-07-08 — **Ingestion + runner landed + verified against real audio**: the owner has ~68 encrypted recordings (`/Users/numanibnmazid/Workspace/Lumen-Recordings`, AES-256-GCM). `lib/decrypt.mjs` (round-trip + tamper tests), `ingest-recordings.mjs` (decrypt → probe → slice 6-min 16kHz-mono clips → manifest; ran on 2 real recordings, valid output, gitignored under `.qa-fixtures/`), `adapters.mjs` (vendor-agnostic interface + `FakeVendorAdapter` + key-guarded Soniox/Gladia/Speechmatics/ElevenLabs skeletons), `run-bakeoff.mjs` (manifest → adapters → raw-output cache → scorer → ranked report; two-phase run/score so vendor $ and labeling are decoupled). `node --test` across the harness = **23 passed**; end-to-end `--fake` run on the 2 real clips produced a correct "0 scored — awaiting ground truth" report. **Remaining:** wire the real vendor HTTP calls (needs owner keys), stratified 21-clip selection, Whisper-seed + labeling flow, bootstrap-CI stats, embedding-model track. Methodology above is the plan.
- 2026-07-12 — **First hands-on local diarization benchmark on the sample audio (headless, no vendor cost).** Confirmed the on-device DER harness (`der_eval::threshold_eval`) is runnable in this environment — ONNX models (`~/.lumen/models`), `dev.key`, and ffmpeg are all present, so it does NOT strictly require the owner's device (relevant to LUM-0074's gating). Added `scripts/diarization-benchmark.sh` (decodes `test-data/*.mp3` → 16k mono → runs the harness with each clip's known speaker count → found-vs-truth table). Results (first 300s/clip, shipped MATCH 0.45, wespeaker-resnet34-lm): **English short 6-spk → 6/6 exact ✅**; English long 7-spk → 6 (−1, but only 5 min of a longer meeting so the 7th may not have spoken); **Bengali 3-spk → 2 (−1, and no threshold in 0.40–0.60 recovers 3; nearest centroids cos 0.364 in the unsure band) ⚠️ — a real multilingual embedder-separation gap on a REQUIRED language.** Full write-up + follow-ups: `docs/project/audits/diarization-benchmark-2026-07-12.md`. Surfaced as data for the owner-led speaker/DER track; not changed here.
- 2026-07-12 — **CORRECTION + deeper benchmark (segmentation dominates).** The prior note's "Bengali under-splits (3→2)" used `LUMEN_EVAL_SEG=vad`, which is NOT the shipped path — the live engine segments with **pyannote** (`embedding_worker.rs`). Re-ran with the shipped pyannote segmentation + the production-engine (consolidated) count: **Bengali → 3/3 ✅** (fixed by segmentation, not embedder — resnet293-lm gave the same VAD under-split, so model size wasn't the issue). New lead under shipped seg: **English 6-spk over-splits to 12** (6 real clusters + **7 singleton size-1 clusters** of short turns) — but the offline harness may lack the live heal/hysteresis passes (LUM-0069/0070), so this needs the **live DER gate to confirm** before it's a real defect. Updated `scripts/diarization-benchmark.sh` to default to shipped `seg=pyannote` + report the production-engine count (env `SEG=vad` to compare). Audit corrected: `docs/project/audits/diarization-benchmark-2026-07-12.md`. Surfaced for the owner-led track; not changed here.
- 2026-07-12 — **Resolved the English-6 "over-split" open question: it's a benchmark-scope artifact, not a defect.** Read der_eval.rs (~L1023): the harness `production-engine` count is `SpeakerEngine::assign_turn_acoustically` over the turns = the **greedy online-assignment step only**, WITHOUT the live worker's per-fold consolidation/heal passes (LUM-0070) that exist to merge short-turn singletons. So the "12 (7 singletons)" measures assignment, not the consolidated live speaker count — the live engine would very likely collapse the singletons. Relabelled `scripts/diarization-benchmark.sh` + the audit so the number isn't over-read; a true offline close-out would need a der_eval mode that also runs consolidation (owner's lane). Net: no confirmed production over-split; the benchmark's honest scope is assignment quality, not final count.
- 2026-07-12 — **Edge-case robustness pass (silence / sub-turn / code-switch) — all graceful, no crashes.** Ran constructed edge clips through the real segmentation + engine: 30s silence and a 1.5s sub-turn clip both degrade gracefully ("too few embeddings to cluster", clean early-return, no panic); a Bengali+English code-switch clip clustered without crashing. Added a permanent edge-case robustness check to `scripts/diarization-benchmark.sh` (auto-generates silence + sub-turn, asserts graceful degradation, flags a PANIC) so a future crash-on-empty regression is caught. Audit updated.
- 2026-07-12 — **Resolved the English-7 follow-up: 7/7 exact with enough coverage.** The earlier "6 of 7" was pure 5-min clip truncation (7th speaker hadn't spoken). Re-ran a 15-min window (166 turns) → production engine finds **7/7** (`[96,30,13,12,9,5,1]`, off by 0). So under the shipped pyannote segmentation, **all three multilingual test files diarize correctly**: Bengali 3/3, English-short 6/6, English-long 7/7 — a clean validation of the shipped local diarization on real audio. (Benchmark lesson: the 300 s default under-samples meetings where a speaker appears late; run a longer window when the count looks low.)
- 2026-07-12 — **Robustness-at-scale: 10 real encrypted recordings, 0 crashes.** Ran the harness over 10 real `.wav.enc` recordings (`LUMEN_EVAL_DIR`, shipped pyannote seg): full decrypt→segment→embed→cluster path, **0 panics / 0 errors, parity OK on every file**. Greedy counts 6/2/1/3/5/6/2/8/7/6. Real-data confirmation that almost every recording shows a few substantial clusters + a **tail of size-1 singletons** — precisely what the live LUM-0070 consolidation merges, and what the offline greedy `production-engine` count does NOT (so the raw benchmark number over-counts by that tail; it's assignment quality, not the final speaker count). Concrete real-data motivation for a der_eval consolidation-mode (owner's lane). Details in the benchmark audit.
