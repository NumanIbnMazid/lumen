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

Root cause (grounded review): speaker reconciliation crosses **incompatible embedding spaces** (the local Rust `speaker_engine`, Speechmatics live-diarization labels, and any hosted diarizer), which are not cosine-comparable; there is **no match-confidence gate** (a weak match still emits a name instead of "unknown"); and the clustering threshold is too loose. Speaker identity is a core feature and must be stable.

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

- Choose ONE canonical embedding space for enrollment + clustering + matching (the Pass-2 diarization winner from LUM-0032; until then, the current local `speaker_engine` space).
- Add a **match-confidence gate** in the voiceprint-match path: below threshold → "unknown", never a library name.
- Re-tune the clustering threshold with a validated value; add hysteresis so a single ambiguous frame can't merge two established clusters.
- One-time re-enroll path for existing speakers when the canonical space changes (prior enrollments in another model's space are invalidated, not silently reused).
- Regression fixtures: D-SPK-1 (2+ known-distinct speakers must not collapse) and D-SPK-2 (enrolled speaker + similar-but-different speaker must not mislabel; weak match → unknown).

### Out of scope

- Cross-device sync of embeddings.
- The two-pass live→batch reconciliation UI (LUM-0056 / A3 surfaces).

## Implementation plan

- `apps/desktop/src-tauri/src/speaker_engine/mod.rs` — canonical-space enforcement; clustering threshold + hysteresis.
- `apps/desktop/src-tauri/src/speaker_engine/gates.rs` — add/adjust the match-confidence gate (weak → unknown).
- `apps/desktop/src-tauri/src/speaker_engine/tests.rs` — D-SPK-1 / D-SPK-2 regression fixtures.
- Voiceprint-library match call sites (verify: wherever a stored voiceprint is matched to a live/batch turn) — route all through the single canonical-space matcher.
- Re-enroll migration for existing voiceprints on space change.

## Data model / migrations

Voiceprint records gain (or assert) an `embedding_space`/model-version tag so a mismatched-space embedding is never cosine-compared. Migration: mark existing embeddings with their origin space; invalidate + queue re-enroll if it differs from the chosen canonical space. Document rollback.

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

- 2026-07-08 — Created from phase-2 gate resolution. Canonical space is decided by the LUM-0032 Pass-2 winner; this ticket can start on the current local space and swap the space constant once G1 lands.
