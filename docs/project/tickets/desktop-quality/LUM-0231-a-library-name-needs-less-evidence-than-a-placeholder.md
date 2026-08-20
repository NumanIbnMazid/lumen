# LUM-0231 — A library name needs less evidence than a placeholder

**Status:** In Progress
**Landed:** <not merged — at commit 544fed6b (the gate) and commit ef9df060 (the enrolled-library proof) on `feat/phase1-app-hardening`; `main` is not a descendant, so the status guard keeps this In Progress>
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-21
**Issue:** #297
**Related:** LUM-0192, LUM-0230, LUM-0055

## What the owner sees

> for some small transcription, speaker detection is incorrect and showing wrong speaker. I
> think it's when the speaker isn't identified yet for that meeting and identifying for the
> first time from speaker library.

A short line early in a meeting is printed under a real, enrolled person's name — the wrong
one — and it never corrects itself.

## Why it happens

Three facts compose into the defect.

1. **A cluster can be judged on 1.2 s of audio.** `speaker_engine/embedder.rs:53` is the
   minimum. `apply_acoustic_recognition` (`speaker_engine/mod.rs:2099`) checks a brand-new
   cluster against the persistent library in the same step that created it, with one
   observation behind it.
2. **The bar does not scale with the evidence.** `speaker_engine/gates.rs:247-264` requires
   cosine >= 0.60 and a >= 0.05 margin over the runner-up, whether the embedding came from
   1.2 s or 8 s. A short or noisy embedding can clear 0.60 against the wrong enrolled voice.
3. **The name then sticks.** `apply_acoustic_recognition` re-checks only clusters still marked
   Anonymous (`speaker_engine/mod.rs:2104-2109`). A named cluster is never re-evaluated, however
   much correct audio arrives afterwards.

## The inversion, which is the real bug

Lumen already has the right safety net, and applies it to the wrong case.

Before a newly invented `Speaker N` **placeholder** becomes durable, it must earn 5 s of speech
across 3 finalised captions, or 8 s sustained, or prove acoustic distinctness
(`live_transcript_buffer.rs:6452-6518`, thresholds at `607-615`).

A row named from the **library** is treated as already-confirmed and skips that gate entirely
(`live_transcript_buffer.rs:6462-6467`).

So it takes **less** evidence to print a real person's name than to print "Speaker 2". Naming a
real person is the higher-stakes claim and must carry the higher burden.

## Scope

- A first library match must earn at least the confirmation budget a placeholder earns.
- The similarity bar scales with how much audio backs the embedding.
- A thinly-evidenced library name stays revisable until it is confirmed, instead of sticking.

## Out of scope

- The enrollment/offline path.
- Changing what a *confirmed* match means, or the 0.60/0.05 values for well-evidenced clusters.
- Vendor diarization fusion — that is LUM-0232.

## Acceptance

- A 1.2 s first utterance cannot print an enrolled person's name before the confirmation budget
  is met; it renders as unattributed or provisional until then.
- A thin library match that later gains contradicting audio is corrected, not kept.
- No regression in `pnpm --filter @lumen/desktop exec vitest run src/lib/meetingCaptionQuality.test.ts src/lib/captionRowStability.test.ts src/lib/meetingRowTruth.test.ts` under `LUMEN_CAPTURE_DIR`.
- The Rust speaker-engine suite stays green.

## Verification plan

Free lane first (no vendor key, no network): the three meeting scorers plus
`cargo test -p lumen --bins speaker_engine`. Then live desktop legs on all three vendors per
`docs/guides/11-LIVE-DESKTOP-TESTING.md`, with a pre-enrolled library and a short opening line.
