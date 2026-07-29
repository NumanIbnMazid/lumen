# LUM-0163 — Local acoustic contexts are ~2× the designed count and overlap, contradicting their own comments

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Landed:**
**Related:** LUM-0161 (this is its confound), LUM-0103, LUM-0146; `docs/project/handoffs/session6/W12-REFUTE.md` Attempt 14

## Problem

Two comments in the tree assert a property the code does not have.

- `embedding_worker.rs:435-446` `spawn_local_context_scheduler`: *"From this point the audio
  clock **exclusively** owns local contexts."*
- `live_transcript_buffer.rs:1313-1315` `attribute_segments_to_local_speakers_in_range`:
  *"Audio-clock contexts at the shipping 4 s cadence are **deliberately non-overlapping**."*

Neither holds. With `local_first == true` and the scheduler running,
`live_transcript_buffer.rs:1151` takes the **`else if`** branch for every vendor final
≥ `MIN_EMBED_TURN_MS` (1_200 ms, `:247`) and enqueues a `TurnJob{start_ms, end_ms}`.
`embedding_worker.rs:585-586` then **rewrites the start** to `end − 4000` via
`local_context_start_ms(e, c) = e − c` with `advance` defaulting to 4_000 ms (`:256`). The
result is an **off-grid, overlapping 4 s context in addition to the cadence grid.**

### Measured on the owner's two real meetings

| meeting | audio | grid contexts | vendor finals ≥1.2 s (= extra off-grid contexts) | extra windows |
| --- | ---: | ---: | ---: | ---: |
| `a6ee2513` | 2 215 s | 554 | **749** | **+135%** |
| `0e2e0bee` | 1 190 s | 298 | **230** | **+77%** |

## Consequences

1. **Roughly 2× the embedding work the design describes.** Embedding is the expensive part of
   the local speaker engine; this is a silent doubling on the live path, during a meeting.
2. **The local timeline is ~2× denser and self-overlapping**, so **more rows clear the
   `overlap > 0` predicate** in `local_speaker_evidence`. That makes this an **amplifier of
   LUM-0161** — it increases the number of short rows that get a (probably wrong) name.
3. **The tie-break becomes load-bearing and is unprincipled.** With a 60 ms probe sitting
   fully inside several overlapping entries, ties are common, and `overlap >= *amount` resolves
   to whatever was recorded **last** — which, under async job completion, is not a principled
   choice. It was not designed to be one, because the design says contexts do not overlap.
4. **It blocks the one measurement LUM-0161 needs.** Every correctness figure in LUM-0161 is
   computed on the replay's *sparse, non-overlapping* timeline. Production's is neither. Until
   this is resolved, the magnitude of LUM-0161 cannot be measured on a production-faithful
   timeline — which is exactly the missing evidence that keeps it at P1 rather than P0.

## What is established and what is not

- **VERIFIED:** the code path, the comments, and the magnitude (+135% / +77%) — all read from
  the tree and measured on the owner's own persisted data.
- **NOT ESTABLISHED:** whether this is intentional. It may be a deliberate belt-and-braces
  addition whose comments were never updated, or it may be a genuine leak of a legacy branch
  into a path that was supposed to be exclusively clock-driven. **Do not assume it is a bug**
  — establish intent from history before removing anything.

## Goals

- Make the code and its comments agree, whichever way that resolution goes.
- Remove the tie-break ambiguity, or make it principled and documented.
- Unblock the production-faithful timeline measurement LUM-0161 needs.

## Non-goals

- Changing `MIN_EMBED_TURN_MS` or the 4 s cadence. Both are calibrated and the embedder's own
  comment records 0.8 s as *calibrated and regressive*.
- Fixing LUM-0161 itself.

## Implementation plan

- `git log -S` the `else if` branch at `live_transcript_buffer.rs:1151` and the scheduler at
  `embedding_worker.rs:435-446` to establish which came first and whether the exclusivity
  comment predates the branch.
- Then either (a) delete the redundant enqueue and keep the clock exclusive as documented, or
  (b) keep it and rewrite both comments to describe overlapping contexts — **and** give
  `local_speaker_evidence` a principled tie-break, since overlap then becomes normal rather
  than exceptional.
- Either way, add a test pinning the invariant that is chosen.

## Acceptance criteria

- [ ] The comments and the code agree, verified by a test rather than by reading.
- [ ] The tie-break under overlapping contexts is either impossible or documented and
      deterministic — **not** "whichever async job finished last".
- [ ] The context count per minute of audio is asserted, so a future change cannot silently
      double it again.
- [ ] A production-faithful timeline can be reconstructed offline, so LUM-0161 becomes
      measurable.

## Verification

- [ ] `cargo test` in `apps/desktop/src-tauri`, read from the **`test result:`** line.
- [ ] If the enqueue is removed, **native replay + WER** before and after. This is the speaker
      engine's live path, and a duration-threshold change on an adjacent path was unit-test
      green and regressed WER **0.0253 → 0.0823**. Unit tests do not close this.
- [ ] Dead-code set unchanged (exactly the four pre-existing warnings; compare the **set** with
      `grep -E "is never (used|read|constructed)"`).

## Risks / edge cases

- Removing the extra contexts **reduces** attribution coverage, so the "Unknown speaker" count
  may rise. Per Decision 0003 that is acceptable if the removed attributions were wrong — but
  it must be reported as **(a) rows repaired, (b) rows attributed, (c) fraction CORRECT**, in
  that order, never (b) without (c).
- The two changes interact: fixing this changes LUM-0161's numbers. Sequence them
  deliberately — **this one first**, because LUM-0161 cannot be measured until it lands.

## Notes / updates

- 2026-07-29 — Found by the adversarial verifier while checking a *different* claim, which is
  the third time this session that the verifier rather than the author found the more
  consequential defect. Nothing committed; status stays In Progress per LUM-0147.
