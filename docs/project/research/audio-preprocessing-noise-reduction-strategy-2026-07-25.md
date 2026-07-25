# Audio preprocessing & noise reduction strategy (LUM-0048)

**Date:** 2026-07-25 · **Status:** Proposed (In Review) · **Owner ticket:** LUM-0048
**Related:** LUM-0031 (competitive synthesis), LUM-0056 (WER scorer), LUM-0074 (DER gate),
`docs/project/redesign/competitive-feature-matrix.md`, `apps/desktop/src-tauri/src/audio/mixer.rs`

## Decision in one paragraph

Lumen does **not** clone Krisp. The dominant 2025–26 evidence is that aggressive denoising
*before* modern noise-robust ASR **hurts** accuracy (systematic studies show WER degradations of
1.1%–46.6% across models/conditions; worse on larger models), and Lumen has a second, sharper
exposure competitors don't: our local speaker-ID pipeline matches acoustic embeddings against a
0.45-cosine floor, and spectral artifacts from NS can shift embeddings and break voiceprint
recall. Strategy: **(1)** surface OS-level Voice Isolation as a user-controlled capture option,
**(2)** keep Lumen's own preprocessing minimal (the shipped AGC) on the model feed, **(3)** apply
optional light noise suppression only to the *human-listening* copy (playback/recording), never
the ASR/speaker-ID feed ("denoise for ears, raw for models"), and **(4)** admit any future
model-feed preprocessing only through the existing WER + DER regression gates.

## Current state (verified in-repo)

Capture: `audio/mic.rs` + `audio/system.rs`/`loopback.rs` → 20 ms chunks → `audio/mixer.rs` with
per-source smoothed **AGC** (peak-tracked, noise floor 0.005, anti-pumping) → mix → resample to
16 kHz mono for vendors and the speaker engine. There is **no** noise suppression today; AGC is
the only preprocessing. This is a defensible default, not a gap.

## Options evaluated (borrow / adapt / reject)

| # | Option | License / cost | Verdict | Rationale |
|---|--------|----------------|---------|-----------|
| 1 | **OS Voice Isolation** (macOS mic-modes, macOS 12+, 2018+ Macs; Windows Voice Clarity) | OS built-in, free | **Adopt (Tier 1)** | User-controlled, OS-applied *before* Lumen captures — so vendors, recordings, and voiceprints all see the *same* audio (no dual-reality drift). Zero deps, zero CPU cost to us, privacy-neutral. Lumen's job is discoverability: detect + deep-link/guide, and record which mode was active in session diagnostics. |
| 2 | **Keep shipped AGC only** on the model feed | — | **Adopt (default)** | Level normalization helps ASR/diarization without spectral surgery. Matches the evidence that noise-robust vendor models prefer unenhanced audio. |
| 3 | **RNNoise-class light NS** (`nnnoiseless`, pure-Rust port, BSD-3, 48 kHz, ~negligible CPU) | OSS, free | **Adapt (Tier 2, ears-only)** | Optional "Enhance playback" applied to the human-listening path only (recording copy / playback monitor), never the vendor/speaker feed. Pure Rust ⇒ no build/toolchain risk. Off by default. |
| 4 | **DeepFilterNet 3** (`deep_filter`, MIT/Apache, 48 kHz, Rust + LADSPA, real-time on CPU) | OSS, free | **Defer** | Best OSS quality, but heavier (model assets, tract/ONNX runtime) and only worth it *if* evidence shows it helps on Lumen's own noisy fixtures. Revisit only through the §Gates below; candidate for the ears-only path if users demand more than RNNoise. |
| 5 | **WebRTC APM** (`webrtc-audio-processing` wrapper: NS+AEC+AGC) | BSD, free | **Reject for now** | C++ sys-crate build burden across mac/win targets; its AGC duplicates what we ship; its AEC solves echo we already avoid architecturally (loopback capture, no speaker re-injection). Reconsider only if real AEC need appears (e.g. speakerphone mode). |
| 6 | **Krisp SDK partnership** | Commercial, per-seat licensing | **Reject** | New vendor contract + cost + closed binary in a privacy-first local pipeline dilutes the wedge (ticket explicitly guards this). The OS already ships "good enough" voice isolation for the demand it addresses. |

## Why not denoise the model feed (the load-bearing evidence)

- Systematic 2025–26 studies (incl. medical ASR, 4 models × 10 noise conditions) found **enhanced
  audio lost to raw noisy audio in all 40 configurations**, degradation 1.1%–46.6%; Whisper-class
  models degrade *more* as they scale, because enhancement artifacts (spectral smearing, unnatural
  formant transitions) push audio off the distribution the ASR learned.
- Lumen-specific: our WeSpeaker/CAM++-class embeddings and the 0.45 acoustic floor were validated
  on unenhanced audio (LUM-0071, DER work). NS on the speaker feed risks silent voiceprint drift —
  the worst failure class we have (wrong names, cross-session identity breaks).
- Our vendors (Soniox/Speechmatics) train noise-robust models; they receive raw 16 kHz today and
  their docs assume unprocessed input.

## Privacy / security / cost review

- **All adopted options are local.** No audio leaves the device beyond the existing vendor
  streams; no new vendor contract; no new billing surface (margin unaffected — no
  `packages/billing-core` change).
- OS Voice Isolation runs inside the OS capture stack (no new permissions beyond mic).
- `nnnoiseless` is BSD-3 pure Rust: license-compatible, no telemetry, no model download.
- DeepFilterNet (if ever adopted): MIT/Apache code+weights, bundled offline — acceptable, but adds
  ~model-asset size to the installer; defer until gated evidence exists.

## Named surfaces (pre-implementation map)

- **Desktop** (only surface with real work):
  - `audio/mixer.rs` — tap point for the ears-only NS branch (post-mix, pre-recording-encode);
    the vendor/speaker feed path stays byte-identical.
  - Settings → Audio: "Enhance playback (reduce noise in recordings)" toggle, default OFF, with
    honest copy that transcription always uses the original audio.
  - Capture setup: detect/hint OS Voice Isolation (macOS mic-mode) + record active mic mode into
    session diagnostics (feeds support + the labelled-fixture registry).
- **Dashboard:** managed-config default for the playback-NS toggle (same pattern as existing
  signed config fields). No schema change beyond one config field.
- **API/shared-contracts:** one optional boolean in managed config; no data-plane change.
- **Landing:** marketing copy may say "works with your Mac's Voice Isolation; never rewrites the
  audio your transcript is based on" — differentiation through honesty, not parity claims.

## Gates for ever touching the model feed (hard requirement)

Any future proposal to put NS/enhancement in the ASR or speaker path must show, on Lumen's own
fixtures, ALL of:
1. **WER**: no regression on `scripts/transcription-qa` fixtures (LUM-0056 scorer), incl. the
   Bengali/code-switch sets;
2. **DER / identity**: no regression on the labelled-audio registry fixtures through the DER gate
   (LUM-0074) — purity, recall, and cross-session voiceprint match-rate;
3. **Live**: a two-vendor live replay (LUM-0088 harness) showing no caption-lag or attribution
   change. Absent all three, the answer stays no.

## Verification plan for the Tier 1/2 implementation ticket

- Unit: mixer branch test proving the vendor feed is byte-identical with playback-NS on/off;
  toggle persistence; managed-config default plumbing.
- Manual smoke: record in a noisy room with (a) OS Voice Isolation on, (b) playback-NS on —
  confirm transcript unchanged vs. raw, playback audibly cleaner, session diagnostics record the
  mic mode.

## Follow-ups

- Implementation ticket (Tier 1 + Tier 2) to be filed when prioritized — this doc is its
  requirements input; it does not block the current redesign ships (per ticket non-goals).
- Revisit trigger: user demand for stronger cleanup than RNNoise (→ DeepFilterNet ears-only), or
  a real AEC need (→ WebRTC APM reconsidered).

### Sources

- [When De-noising Hurts: Speech Enhancement Effects on Modern Medical ASR](https://arxiv.org/abs/2512.17562) · [summary](https://quantumzeitgeist.com/46-6-percent-accuracy-medical-asr-falls-when-speech-enhancement-demonstrates/)
- [When Denoising Hinders: Zero-Shot ASR with SAM-Audio and Whisper](https://arxiv.org/pdf/2603.04710)
- [The Noise Reduction Paradox (Deepgram)](https://deepgram.com/learn/the-noise-reduction-paradox-why-it-may-hurt-speech-to-text-accuracy) · [Noise-robust ASR 2025 practices](https://deepgram.com/learn/noise-robust-speech-recognition-methods-best-practices)
- [DeepFilterNet (Rikorose)](https://github.com/rikorose/deepfilternet) · [deep_filter crate](https://lib.rs/crates/deep_filter)
- [nnnoiseless](https://github.com/jneem/nnnoiseless) · [webrtc-audio-processing](https://crates.io/crates/webrtc-audio-processing)
- [AVCaptureDevice.MicrophoneMode.voiceIsolation](https://developer.apple.com/documentation/avfoundation/avcapturedevice/microphonemode/voiceisolation) · [Mac mic modes](https://support.apple.com/guide/mac-help/use-mic-modes-on-your-mac-mchle82b42f0/mac)
