# LUM-0199 — One unusable voice vector fills a meeting with strangers

**Status:** Ready
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-09-26
**Issue:** #260
**Landed:**
**Related:** LUM-0193 (brief participant merged away), LUM-0192 (short turns), LUM-0198 (vendor input)

## Problem

The reported symptom is "a good number of unknown speakers". This is one mechanism that produces
exactly that, and it needs only a single bad vector to start.

`assign_turn_acoustically_inner` picks the nearest voice with:

```rust
let cos = gates::cosine_similarity(centroid, &incoming);
if best.as_ref().is_none_or(|(b, _)| cos > *b) {
    best = Some((cos, c.id.clone()));
}
```

`best` is seeded by whichever cluster the `HashMap` yields first, whatever its cosine. If that
cosine is `NaN`, every later `cos > NaN` is false, so `best` never moves. `cos >= threshold` is
false too, so the turn matches nobody and originates a new cluster — carrying the same `NaN`
onward as its centroid, because `l2_normalize` guards `norm > 0.0` and a `NaN` norm fails that
comparison, leaving the vector untouched.

From then on the meeting has a cluster whose centroid poisons the search. Every subsequent turn
that happens to iterate it first is frozen at `NaN`, matches nobody, and originates yet another
cluster. One bad vector and the speaker strip fills with one-row strangers.

Two things make this hard to catch by hand. It is **nondeterministic** — `clusters` is a `HashMap`,
so whether a given turn hits the poisoned entry first varies run to run. And it is **silent** —
nothing errors; identity just quietly stops working.

Reproduced directly (`speaker_engine/degenerate_audio.rs`): after a healthy embedding established a
voice, three garbage embeddings were pushed, and the *same* healthy embedding then landed in a
different cluster.

Two adjacent holes, same root:

- **A denormal vector normalises to infinity.** `norm > 0.0` passes for a norm around `1e-30`, and
  dividing by it overflows. Same poison, different route.
- **Profile vectors were never checked at all.** `load_profile_embeddings` accepts whatever the
  database and cross-device sync hand it.

What the probe found *healthy* is worth recording too, because it narrows where the owner's
remaining unknown-speaker reports can be coming from: the acoustic front end does not manufacture
anything. Ten-second buffers of digital silence, full-scale DC, a 440 Hz tone, 20 Hz rumble, white
noise, clipping noise and near-silent noise all produced **zero** speaker turns through the real
pyannote model, while a speech control fixture segmented normally in the same run. Empty, one-sample,
sub-window, all-`NaN`, all-infinity and wildly out-of-range buffers produced no panic and no
non-finite embedding.

## Goals

- A vector that cannot be compared can never freeze the search for the nearest voice.
- A vector that cannot be normalised is never stored as a centroid.
- An unusable profile vector is dropped loudly instead of sitting inert.

## Non-goals

- Changing any threshold, gate or clustering policy. This is about admission, not tuning.
- Repairing a bad vector. There is nothing in a `NaN` to recover.

## Scope

`apps/desktop/src-tauri/src/speaker_engine/gates.rs`, `.../speaker_engine/mod.rs`, and the new
`.../speaker_engine/degenerate_audio.rs`.

## Acceptance criteria

1. `cosine_similarity` never returns a non-finite value; two vectors that cannot be compared score
   zero, not `NaN`.
2. A turn embedding containing any non-finite component is refused, and does not originate a voice.
3. After garbage arrives, a voice already established still matches itself.
4. A denormal embedding never becomes a non-finite centroid.
5. An embedding of the wrong dimension cannot join a voice or change its centroid's shape.
6. An unusable profile vector is dropped with a warning naming the profile.
7. Non-speech audio produces no speaker turns, proven against a speech positive control in the same
   run so the result cannot be vacuous.
8. `pnpm verify` and the release speaker harness show no regression on labelled data.

## Verification

- `cargo test --bin lumen speaker_engine::degenerate_audio`
- `cargo test --bin lumen speaker_engine::degenerate_audio -- --ignored` (needs the ONNX models)
- `cargo nextest run --bin lumen`
- `scripts/speaker-harness.sh` — both legs, against the pre-change baseline
- `pnpm verify`

## Risks / edge cases

- Returning `0.0` for an incomparable pair is a real semantic choice: it makes such a pair
  maximally dissimilar rather than maximally similar, which is the safe direction — it declines to
  merge two voices rather than merging them wrongly.
- `f32::MIN_POSITIVE` as the normalisation floor rejects denormals only; every embedding the real
  model produces is orders of magnitude above it.

## Notes / updates

- 2026-07-31 — Found by adversarial probing of the vector layer, not from a user report. The audio
  front end was probed in the same pass and came back clean.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. **High priority.** Foundational numerical-safety gap (NaN cosine similarity, denormal/wrong-dimension vectors) in the layer both the old and new attribution methods share; 8 weeks untouched; could itself explain some "too many strangers" reports
