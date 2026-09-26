# LUM-0066 — Acoustic-first speaker clustering (originate identity, not just refine vendor labels)

**Status:** Deferred (superseded by LUM-0286 and LUM-0287, 2026-09-26)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-09
**Updated:** 2026-09-26
**Issue:** #106
**Related:** LUM-0055 (acoustic engine), LUM-0063 (tap clock — prereq), LUM-0064 (acoustic naming — prereq), LUM-0056 (DER tuning), LUM-0032 (vendor routing)

## Problem

Owner-reported (2026-07-09): speaker detection / matching / labelling is still poor on Soniox and ElevenLabs.

**Root cause (investigation, code-confirmed):** the LUM-0055 acoustic engine is a post-hoc *authority* over vendor diarization labels, not a diarizer. It seeds clusters only from vendor labels (`SpeakerEngine::resolve_label`) and `observe_turn_embedding` explicitly *never creates a cluster for an unseen label*. So it can fork / merge-veto labels a vendor already produced, but it cannot originate speaker identity:

- **ElevenLabs**: no diarization at all — `push_final_segment(..., speaker_label = None)` (`elevenlabs.rs:519-520`). Zero clusters → every turn unattributed → no speakers.
- **Soniox** (relay): diarization enabled (`enable_speaker_diarization: true`) and flowing, but inherently weak → quality capped at Soniox's labels.
- Voice-library **naming** is wired only for Speechmatics (WireEcho / PrintOverlap); on Soniox/EL an enrolled voice is never named (see LUM-0064).

This contradicts the LUM-0055 north star ("the acoustic embedding space is the CANONICAL speaker identity; vendor diarization labels are ephemeral turn hints only, never identity"). Today identity is de-facto vendor-owned.

## Goal

Speaker identity is originated by the local acoustic model, so detection / matching / labelling quality is vendor-independent — good even when the vendor gives no labels (ElevenLabs) or poor ones (Soniox).

## Fix direction

Extend `observe_turn_embedding` (and the final-commit path) so that when a turn has **no usable vendor cluster** (no label, or a low-confidence/over-merged label), the engine assigns it to the nearest existing acoustic cluster above `MIN_ACOUSTIC_COSINE_FOR_MATCH`, and **creates a new acoustic cluster** when none matches. Concretely:

1. A turn's embedding is matched against all current cluster centroids (authority-grade). Best match above threshold + runner-up margin → assign; else → new cluster (`A{n}` acoustic label).
2. For vendors with labels (Soniox), the vendor label stays a *prior*: agree → reinforce; the existing fork/merge-veto gates already handle disagreement. For vendors without labels (ElevenLabs), the acoustic cluster IS the identity.
3. Late-binding: embeddings trail finals by one turn, so the first final for a new voice may commit under a provisional id and get re-pointed when its embedding lands (reuse the existing fork/re-point machinery + `MergeEffect` segment reassignment).
4. Cold-start / short-turn / silence gates stay (`MIN_EMBED_SAMPLES`, RMS, `MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`): a turn with no reliable embedding stays "Speaker ?" rather than spawning noise clusters.

## Scope

### In scope
- Engine: acoustic assignment + cluster creation on the embedding path; provisional→acoustic re-point for the label-less case.
- Wire ElevenLabs (and any label-less vendor) through the acoustic assignment so its turns get speakers.
- Unit tests: two alternating voices with NO vendor labels resolve to two stable clusters; a third voice creates a third; short/quiet turns don't spawn clusters.

### Out of scope
- Threshold tuning / DER validation (LUM-0056).
- Replacing the live vendor (LUM-0032).

## Acceptance
- On ElevenLabs, a 2-person meeting shows two distinct speakers (not one blob).
- On Soniox, acoustic clustering corrects obvious vendor over-/under-merges.
- Known enrolled voices are named on all vendors (with LUM-0064).
- `verify-speaker-acoustic.sh` green incl. new label-less clustering tests.
- **Live-validation gate (LUM-0056):** on-device DER on real 2- and 3-person meetings on Soniox AND ElevenLabs improves vs. today.

## Risk
Largest of the speaker slices — changes how identity is formed on the live path. Land after LUM-0063 (correct audio) and LUM-0064 (naming), with DER validation. Precision-first: when unsure, prefer "Speaker N" over a wrong split/merge.

## Board sync — 2026-09-26

Deferred: This ticket's whole goal — let the acoustic engine originate identity instead of only refining vendor labels — is exactly what the already-landed row-anchored attribution does, and goes further
