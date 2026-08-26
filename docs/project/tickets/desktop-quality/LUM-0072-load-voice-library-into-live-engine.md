# LUM-0072 — Load the enrolled voice library into the live acoustic engine

**Status:** In Review (fix landed + tested; awaiting owner on-device re-verify)
**Track:** desktop-quality
**Priority:** P0
**Created:** 2026-07-11
**Issue:** #112
**Landed:** commits a288e2f (merged to `main`)
**Related:** LUM-0064 (vendor-agnostic acoustic recognition — this supplies its inputs), LUM-0071 (threshold), LUM-0055 (identity core)

## Problem

Owner report: switching vendor Speechmatics → Soniox, a new session no longer identifies
enrolled ("labelled") speakers. Cross-session identity was silently Speechmatics-only.

## Root cause (code-confirmed)

The vendor-agnostic acoustic recognition (LUM-0064) was implemented but **never given its
inputs**. `SpeakerEngine::load_profile_embeddings/names/negatives` were called only from
tests — there was **no seed at live-session start** (`audio/mod.rs` has no DB access; the IPC
`start_recording`, which does, never loaded the library). So in production the library-match
candidate set is always empty → `apply_acoustic_recognition` always returns `None` → no
enrolled voice is ever recognized acoustically.

Speechmatics masked this with its OWN vendor-side enrollment echo (`speaker_identifiers`
wire-labels → `try_apply_wire_label_name_on_final`). Soniox and ElevenLabs have no such
path, so they had zero cross-session speaker identity.

## Fix (landed 2026-07-11)

`start_recording` now loads the current embedder tag's profile embeddings + names +
negatives from the DB and seeds them into the active engine via a new DB-free
`RecordingHandle::seed_active_voice_library`. Stale-model vectors are filtered by the DB
query's `acoustic_embedding_model` match, so the ResNet34 swap can't poison matching.
Also helps over-splitting: once the enrolled Host is recognized from turn one, the LUM-0070
recognition-heal can merge vendor re-labels back into him. speaker_engine 106 + buffer 15 +
recording 10 green.

## Remaining

- Owner on-device re-verify on Soniox: enrolled speakers should now be named without
  Speechmatics.
- Note: this recognizes voices enrolled with the CURRENT embedder. Voices enrolled under the
  old CAM++ model have no ResNet34 embedding and must be re-enrolled (named once) to seed one.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
