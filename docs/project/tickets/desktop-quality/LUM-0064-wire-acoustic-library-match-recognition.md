# LUM-0064 — Wire acoustic library-match into recognition (vendor-agnostic voice recognition)

**Status:** In Review (code landed + verified green; awaiting owner on-device DER validation)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-09
**Updated:** 2026-08-19
**Issue:** #104
**Landed:** commits ebd0ca7 (merged to `main`)
**Related:** LUM-0055 (acoustic engine — built the matcher), LUM-0025 (negative learning), LUM-0056 (DER validation gate)

## Problem

Found in the LUM-0055 8-angle code review (LIB-MATCH-DEAD, confirmed). The acoustic voice-library matcher — the whole point of D-SPK-2 — is fully implemented and unit-tested but **has zero production callers**:

- `SpeakerEngine::acoustic_library_match` (`speaker_engine/mod.rs:623`) and its buffer wrapper `acoustic_library_match_for_label` (`live_transcript_buffer.rs:455`) are called only from tests.
- `profile_embedding_candidates` (`mod.rs:705`) has no callers at all.

Today the acoustic centroid only acts as a **veto** inside `recognize()` (it can refuse a vendor's string/wire match that the audio contradicts). It is never used to **recognize** a voice on its own. Consequence: recognition against the voice library is wired **only for Speechmatics** (WireEcho + PrintOverlap, `speechmatics.rs:1089/1162/1636`). For **Soniox, ElevenLabs, and the relay path there is no library recognition at all** — an enrolled voice is never auto-named on those vendors, even when its acoustic centroid clearly matches an enrolled profile. This is the core LUM-0055 value (vendor-neutral acoustic identity) sitting unreachable.

## Goal

A cluster whose acoustic centroid confidently matches an enrolled profile is auto-recognized **regardless of vendor** — precision-first (below threshold / ambiguous / negative-evidence → stays "Speaker N", never a guessed name).

## Fix direction

Run the acoustic library match once a cluster reaches authority, and on a confident `Match` apply recognition through the existing safe path:

1. Carry profile **names** through the seed: `get_voice_profile_acoustic_embeddings` already returns `(id, name, embedding)` but `seed_acoustic_voice_library` (`ipc/transcription.rs:53`) drops the name. Store `profile_names` alongside `profile_embeddings` in the engine.
2. Add `SpeakerEngine::try_acoustic_recognition(cluster_id) -> Option<(profile_id, name, cosine)>` that runs `acoustic_library_match` against the seeded candidates and resolves the name.
3. Call it from the embedding worker right after a successful `observe_turn_embedding` fold (the cluster just gained evidence). On `Match`, apply recognition via a new `RecognitionSource::Acoustic` — reusing `recognize()` so all existing safety (identity lattice, one-profile-one-cluster, acoustic veto, manual-terminal) still holds.
4. Emit the `speaker-updated` event + persist so the UI/name updates, matching the Speechmatics recognition path.

Precision guardrails already exist and must be kept: `MIN_ACOUSTIC_COSINE_FOR_MATCH` (0.70), `MIN_ACOUSTIC_RUNNER_UP_MARGIN` (0.05), `MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` (2), and negative-evidence blocking → `Unknown`. Worst case on doubt is unchanged from today (stays anonymous).

## Scope

### In scope
- Seed profile names; engine `try_acoustic_recognition`; `RecognitionSource::Acoustic`; worker-side trigger + event emit + persist.
- Unit tests: confident acoustic match auto-recognizes on a non-Speechmatics label; ambiguous/negative/thin-count stays anonymous; a manual cluster is never overridden.

### Out of scope
- Threshold tuning (LUM-0056).
- Cross-device voiceprint sync (LUM-0057).

## Acceptance
- On Soniox/ElevenLabs/relay, an enrolled voice with ≥2 authority-grade turns is auto-named from the acoustic library; a similar-but-different voice stays "Speaker N".
- All existing recognition/veto tests stay green; new tests cover the acoustic-recognition path.
- **Live-validation gate (LUM-0056):** on-device DER shows correct auto-naming on a real meeting with a non-Speechmatics vendor, with no wrong-name attachments.

## Risk
Adds a new recognition source on the live path. Bounded by the precision gate (worst case = no name), but still a behavior change — land as its own slice with the DER validation above.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
