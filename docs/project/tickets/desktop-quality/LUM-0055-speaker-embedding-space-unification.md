# LUM-0055 — Speaker embedding-space unification + match-confidence gate (fix merge + wrong-label defects)

**Status:** Todo
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Updated:** 2026-07-08
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md` (WS-A0); design doc `numanibnmazid-redesign-phase-2-design-20260708-104500.md`; supersedes framing in LUM-0017 / LUM-0025

## Problem

Owner-reported, reproducible, no-compromise (2026-07-08). Speaker identity has two concrete defects in daily use:

- **D-SPK-1 — under-clustering**: two or more *distinct* speakers are assigned the same label/identity (merged into one).
- **D-SPK-2 — wrong library match**: the wrong name is pulled from the voice library for a turn.

**Actual root cause (grounded in `apps/desktop/src-tauri/src/speaker_engine/gates.rs`, 2026-07-08):** the engine has **NO acoustic voice embeddings**. Its "voice-prints" are opaque **Speechmatics `speaker_identifiers` strings**, matched by **Jaccard set-overlap** (`jaccard_similarity`, `MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE = 0.5`, `MIN_PROFILE_JACCARD = 0.35`) plus a "wire echo" path that trusts Speechmatics' own biometric matcher (`wire_echo_trusted`). Because the engine never compares the actual audio, speaker quality is **hard-capped by the vendor's labels**: when Speechmatics gives two distinct voices overlapping identifiers, they merge (D-SPK-1); when incoming identifier strings coincide with a stored enrollment's strings (or the wire matcher fires), the wrong name is pulled (D-SPK-2). Local threshold-tuning cannot exceed the vendor's identifier quality.

**Fix direction:** give the engine its own **local acoustic speaker embeddings** (open-source pyannote.audio embedding model / SpeechBrain ECAPA-TDNN / wespeaker) computed in the existing Python sidecar, compared by **cosine similarity** — a voice fingerprint independent of the transcription vendor. This becomes the canonical space; the Jaccard-over-vendor-strings logic is demoted to a fast prior, with the acoustic cosine match as the authority. Add a real **confidence gate**: below the cosine threshold → "unknown", never a guessed library name. Embeddings stay **device-local** (biometric). Hosted pyannoteAI is NOT used (work-email-gated + sends biometric data off-device); open models need only a free HuggingFace token.

## Goals

- Kill D-SPK-1: distinct speakers are never merged into one identity.
- Kill D-SPK-2: a below-threshold match resolves to "unknown speaker", never a guessed library name; a similar-but-different speaker is never given an enrolled speaker's name.
- One canonical voiceprint embedding space; live-vendor diarization labels are ephemeral turn hints only, never identity.

## Non-goals

- Cross-device voiceprint sync (embeddings stay device-local in phase 2; biometric-in-cloud is a separate consent-gated ticket).
- Changing the live transcription vendor (that is LUM-0032/A2).

## User stories

- As a user, when two different people speak, I see two speakers — never one merged label.
- As a user, when the app is unsure who is speaking, I see "unknown" I can name, not a confidently wrong name.

## Scope

### In scope

- **Local acoustic embedding capability** in the Python sidecar: an open-source speaker-embedding model (pyannote.audio embedding / ECAPA-TDNN / wespeaker; model choice validated by LUM-0056's bakeoff) that turns an audio turn into a fixed-length vector. Downloads via a free HuggingFace token; no hosted API.
- **Cosine match core** in `gates.rs`: pure functions `cosine_similarity(&[f32], &[f32])` + `acoustic_match(candidate, enrolled, threshold) -> Match | Unknown`, with a confidence gate (below threshold → Unknown, never a name) and a runner-up margin (best must beat 2nd by a margin, else Unknown).
- Make the acoustic cosine match the **authority** for enrollment + cluster identity; keep the existing Jaccard-over-vendor-strings as a cheap prior only.
- Re-tune fork/merge so two clusters with distant embeddings never merge even if their vendor identifier strings overlap (kills D-SPK-1 at the acoustic level).
- One-time re-enroll: existing string-only enrollments gain an acoustic embedding on next encounter; old string-only matches never override an acoustic mismatch.
- Regression fixtures: D-SPK-1 (distinct-embedding speakers never merge) and D-SPK-2 (a similar-but-different embedding never takes an enrolled name; sub-threshold cosine → Unknown).

### Out of scope

- Cross-device sync of embeddings (device-local in phase 2).
- The two-pass live→batch reconciliation UI (A3 surfaces).
- Hosted pyannoteAI (benchmark-only, LUM-0056).

## Implementation plan

**Embedding runtime is ACCURACY-gated by the bakeoff — the model wins, the runtime follows (owner directive 2026-07-08: best accuracy first; Python is OK if needed).** History (brief 0017): the old pyannote Python sidecar was removed as **dead code** (nothing consumed it), not for accuracy/latency — so reviving local embeddings is sound. Rule:
- LUM-0056 picks the embedding model on **measured speaker-separation accuracy** on real audio (candidates: pyannote embedding, ECAPA-TDNN, wespeaker, CAM++/3D-Speaker, NeMo TitaNet).
- Runtime follows the winner: if the most accurate model exports cleanly to ONNX (ECAPA/wespeaker/CAM++ do), ship **Rust-native via `ort`** (accuracy parity, no Python packaging cost). If the materially-most-accurate model is pyannote/PyTorch-only, **bundle a Python sidecar** — accuracy beats packaging convenience, and the owner has authorized Python.
- Packaging is a secondary optimization, never a reason to ship a less accurate model. (The prior "Rust-native, NOT Python" absolute is superseded.)

- `apps/desktop/src-tauri/src/speaker_engine/gates.rs` — `cosine_similarity` + `acoustic_match` + `same_voice_acoustic` + confidence gate + tests. **DONE (first slice).**
- Add `ort` + model loader (new `speaker_engine/embedder.rs` or a `pipeline/` module) that turns an audio turn (from the existing `audio` capture) into an embedding vector.
- `apps/desktop/src-tauri/src/speaker_engine/mod.rs` — store an acoustic embedding per cluster; route match/fork/merge through the acoustic authority; Jaccard-over-vendor-strings demoted to a cheap prior.
- `apps/desktop/src-tauri/src/speaker_engine/tests.rs` — D-SPK-1 / D-SPK-2 fixtures over embeddings.

**Vendor-neutrality invariant (owner Q2, non-negotiable):** the identity of record is OUR own-model embedding + user name. Vendor speaker identifiers (Speechmatics `speaker_identifiers`, Soniox/Gladia labels) are EPHEMERAL session hints, NEVER persisted as identity. Switching the transcription vendor therefore never touches the voice library. The old "keep Speechmatics native enrollment as the fallback" idea is dropped — that is vendor lock-in.

## Data model / migrations

Voiceprint/cluster records gain an acoustic `embedding` (vector) + `embedding_model` tag alongside the existing identifier strings. Migration: additive column(s); string-only records keep working (Jaccard prior) until an acoustic embedding is captured. Cross-device sync of the embedding is **E2E-encrypted** (see LUM-0057). Document rollback (drop the added columns; engine falls back to string matching).

## Acceptance criteria

- [ ] D-SPK-1 regression fixture passes: N known-distinct speakers yield N identities, never fewer.
- [ ] D-SPK-2 regression fixture passes: an enrolled speaker + a similar different speaker never cross-label; a below-threshold match returns "unknown".
- [ ] All voiceprint matches go through one canonical embedding space; no cross-space cosine comparison remains.
- [ ] Existing speakers survive (or are cleanly re-enrolled) after the space decision.

## Verification

- [ ] `cargo test -p lumen speaker_engine` (D-SPK-1/D-SPK-2 fixtures green).
- [ ] `cargo check -p lumen && cargo fmt --check`.
- [ ] Manual: a real 2-speaker recording shows 2 speakers; a similar-voice case stays "unknown" rather than mislabeling.

## Risks / edge cases

- Re-tuning the threshold too tight re-introduces over-splitting (one speaker → many). The fixtures must cover both directions (no merge AND no explosion).
- Space change orphans existing enrollments — the re-enroll path must be explicit, not silent.

## Notes / updates

- 2026-07-08 — Created from phase-2 gate resolution.
- 2026-07-08 — **Root cause corrected after reading the code**: the engine has NO acoustic embeddings; it matches Speechmatics identifier strings by Jaccard. Ticket rewritten around local acoustic embeddings (sidecar) as the authority. Hosted pyannoteAI dropped (owner work-email blocker + off-device biometric) → local open models + free HF token.
- 2026-07-09 — **Live-test evidence (owner, managed Soniox relay)**: with per-speaker segmentation working, Soniox's *raw* diarization quality is poor (speakers merged/mislabelled). Confirms the core thesis: passing a vendor's per-session diarization straight through is not good enough — this ticket's local acoustic engine (embeddings + cross-session voice library + confidence gate) is the fix, not a vendor swap. Also feeds LUM-0056: the bakeoff must score **DER (diarization error rate) per vendor**, not just WER/CER, so we route diarization to the best vendor AND measure the acoustic engine's lift over raw vendor output. This applies to every live vendor (Speechmatics/Soniox/ElevenLabs-none), since managed live now runs any of them (LUM-0062).
- 2026-07-08 — **First slice landed + verified**: added the acoustic-match contract to `gates.rs` — `cosine_similarity`, `acoustic_match` (confidence gate: below-threshold/thin-margin → `Unknown`), `same_voice_acoustic` (D-SPK-1 fork authority), + 6 regression tests encoding D-SPK-1 (distinct voices never merge) and D-SPK-2 (weak/ambiguous match → Unknown, never a name). `cargo test --bin lumen speaker_engine::gates` = 18 passed. **Remaining (next slices):** sidecar embedding endpoint (open model + HF token); store an embedding per cluster in `mod.rs` and route match/fork/merge through the acoustic authority; wire the sidecar into the live/batch speaker path; DB migration for the embedding column; embedding-model choice validated by LUM-0056.
