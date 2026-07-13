# LUM-0103 — Sparse-observation speaker over-detection under live lag

**Status:** In Review  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-14  
**Updated:** 2026-07-14  
**Related:** LUM-0089, LUM-0090, LUM-0091, LUM-0095, `speaker_engine/gates.rs`, `speaker_engine/mod.rs`, `live_transcript_buffer.rs`

## Problem

Owner live session on 2026-07-13 still showed far more detected speakers than were present, alongside severe live-caption lag:

- Acoustic diagnostics: `16 embedded`, `42.3s lag · peak 48.8s`, `8 voices loaded`.
- Logs show tap time advancing normally while vendor-final timestamps stalled behind: e.g. `tap 145140ms vs vendor final 102000ms`, then a long ~42s plateau.
- Logs also show several clusters created or recognized for different enrolled voices in a session where that many speakers were not present.

Prior LUM-0090 work exonerated on-device inference throughput. The new issue in the speaker engine is a sparse-observation consolidation dead zone: when a vendor over-diarizes or re-labels one physical voice into two fresh clusters, and each cluster receives only one turn embedding (common when vendor finals arrive sparsely/late), neither existing acoustic consolidation path can heal it:

- both-authority consolidation requires both clusters to have at least two observations;
- the confident single-observation heal requires one side to already be authority-grade;
- therefore two same-voice one-observation clusters can persist as multiple phantom speakers.

A second local-first bug compounds this: engine merges reassigned transcript rows but did not canonicalize `LiveTranscriptBuffer.local_timeline`, so later local-first attribution could point future finals back to a merged-away orphan cluster id.

## Goals

- Heal same-voice 1-observation-vs-1-observation cluster splits without lowering the calibrated match threshold.
- Preserve no-compromise over-merge safety for distinct speakers, manual identities, and the 0.30–0.60 unsure band.
- Keep high managed `acousticMatchThreshold` values authoritative.
- Canonicalize the local-first speaker timeline after merges so merged-away cluster ids cannot be resurrected by future attribution.
- Add focused regression tests for all boundaries.

## Non-goals

- This does not claim to fix the vendor/relay finalization lag itself. The lag still needs LUM-0090 per-hop/live instrumentation and vendor-path fixes.
- This does not loosen fork hysteresis or short-turn embedding floors; those were measured and rejected in LUM-0091.
- This does not change vendor routing/dashboard configuration.

## User stories

- As a user in a live meeting, I want one actual speaker to remain one speaker in the UI even if the vendor emits multiple fresh labels, so that the transcript is usable.
- As a user, I want speaker correction/heal events to stay stable after a merge, so that labels do not flicker back to old phantom identities.

## Scope

### In scope

- `apps/desktop/src-tauri/src/speaker_engine/gates.rs` — add a pure sparse single-observation same-voice gate at the effective single-observation floor.
- `apps/desktop/src-tauri/src/speaker_engine/mod.rs` — use the new gate in acoustic consolidation for the both-1-observation dead-zone only.
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs` — rewrite local timeline segments from orphan to canonical cluster when applying merge effects.
- Rust regression tests for same-voice sparse heal, distinct-voice no-merge, unsure-band wait, pure gate behavior, and local timeline canonicalization.

### Out of scope

- Per-hop relay/Soniox latency instrumentation and fixes (LUM-0090).
- Live vendor harness automation and labelled-audio end-to-end replay (LUM-0088/LUM-0094 follow-up).

## Implementation plan

- `speaker_engine/gates.rs` — add `sparse_single_obs_same_voice(cosine, count_a, count_b, floor)`.
- `speaker_engine/mod.rs` — in `find_consolidation_candidate`, after computing centroid cosine, allow consolidation when both counts are exactly 1 and cosine clears `merge_threshold.max(MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH)`.
- `live_transcript_buffer.rs` — extend `apply_merge_effect` to rewrite local timeline orphan ids to canonical ids.
- Add tests around the new boundary.

## Data model / migrations

None.

## Acceptance criteria

- [x] Same-voice one-observation clusters consolidate into one speaker.
- [x] Distinct one-observation speakers do not merge.
- [x] Single-observation pairs in the unsure band below 0.60 do not merge.
- [x] High managed acoustic thresholds are honored by using the effective floor.
- [x] Local-first timeline spans are canonicalized after engine merges.
- [ ] Owner live session no longer shows runaway phantom speakers under the same meeting shape.
- [ ] LUM-0090 remains open for the unresolved 40s+ vendor-finalization lag.

## Verification

- [x] `cargo test speaker_engine::gates::tests::sparse_single_obs_heal_is_precision_first -- --nocapture`
- [x] `cargo test speaker_engine::tests::sparse_single_obs -- --nocapture`
- [x] `cargo test live_transcript_buffer::tests::local_timeline_rewrites_orphan_after_speaker_merge -- --nocapture`
- [x] `cargo test speaker_engine::tests -- --nocapture`
- [x] `cargo test live_transcript_buffer::tests -- --nocapture`
- [x] `cargo check`
- [x] `scripts/der-real-benchmark.sh` — exact 2-speaker real-audio DER stayed perfect (best pipeline B3-F1 1.000).
- [x] `scripts/der-nspeaker-benchmark.sh scripts/der-manifest-real12.txt` — exact 12-speaker real-audio DER stayed strong (best pipeline B3-F1 0.969).
- [x] `scripts/der-shortturn-benchmark.sh` — short-turn baseline unchanged (best pipeline B3-F1 0.800), confirming no hidden segmentation/floor change.
- [x] `cargo test --bin lumen` attempted: all touched speaker/Soniox/live-buffer tests pass; full binary suite still has unrelated pre-existing timing-sensitive failures (`audio::mixer::timeline_tests::mixer_keeps_sample_count_aligned_with_realtime_feed`, and an order-dependent DB visibility flake seen once then passed isolated).

## Risks / edge cases

- Risk: merging two real one-turn speakers. Mitigation: the sparse heal requires the higher single-observation floor, never the 0.45 two-observation match floor, and only applies to both-1-observation pairs; the 0.30–0.60 unsure band waits for more evidence.
- Risk: admin raised the managed threshold to split more aggressively. Mitigation: the heal floor is `managed_threshold.max(0.60)`.
- Risk: manual/user-corrected speakers get merged. Mitigation: existing consolidation guards remain unchanged and still skip manual/manual, different names/profiles, and correction-detached clusters.

## Adversarial identity-guard audit (2026-07-14)

The new sparse 1-obs/1-obs merge path was adversarially audited for the owner-critical over-merge / manual-override defect (the standing NEXT ACTION), because it opens a merge cell where the D-SPK-1 `acoustic_veto_on_merge` cannot fire (that veto needs authority-grade centroids on BOTH sides).

- **Distinct voices cannot merge here:** the sole guard at 1-obs is the `max(managed, 0.60)` cosine floor. ResNet34 different-voice cosine is ~0.17, far below 0.60; the same 0.60 bar already gates 1-obs enrolled-name attachment (`confident_single_observation_names_immediately`), so it is an established precision threshold.
- **Manual identities are never eaten:** the name-mismatch, profile-mismatch, and two-manual guards all `continue` before the acoustic block, and rank(Manual) > rank(Auto) > rank(Anonymous) forces a manual cluster to be the CANONICAL side (an anonymous same-voice fragment folds INTO it, keeping the name).
- **General, not pair-only:** after a 1+1 heal `merge_inner` sums counts, so the canonical becomes authority-grade and any further same-voice fragments cascade-heal through the existing 2-obs path WITH the distinct-voice veto active.

Added engine-level regression tests locking these invariants at the new cell: `sparse_single_obs_never_overrides_a_manual_identity` (same-voice folds anonymous into manual, name kept) and `sparse_single_obs_distinct_voice_never_touches_a_manual_identity` (different voice never merges into a manual identity). Full `speaker_engine` (127) + `live_transcript_buffer` (17) + `transcription::soniox` (2) suites green; `cargo fmt --check`, `cargo check`, API `tsc`/relay tests/biome all clean.

## Notes / updates

- 2026-07-14 — Implemented sparse single-observation acoustic consolidation and local timeline canonicalization. Focused Rust tests green. The runtime lag analysis from the owner logs still points to vendor/relay finalization (tap advances at ~1.0x; vendor-final timestamps temporarily advance at ~0.25–0.38x and plateau ~42s behind), so LUM-0090 remains the live-path latency ticket.
