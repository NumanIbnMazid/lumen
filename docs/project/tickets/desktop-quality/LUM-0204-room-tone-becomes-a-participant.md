# LUM-0204 — Room tone becomes a participant

**Status:** In Progress
<!-- Not In Review: the corroboration-ceiling fix below (91ccf13) is committed on this branch
     but not merged into `main`. `git merge-base --is-ancestor 91ccf13 main` fails, so the
     guard's own rule (a status of In Review/Done must name a commit reachable from the
     integration branch) is not satisfied yet. Setting this ticket to In Review would be the
     exact defect LUM-0147 exists to prevent. -->
**Landed:** <not merged — committed as 91ccf13 on `feat/phase1-app-hardening`; `main` is at 1b01946 and is not a descendant>
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-08-07
**Issue:** #265
**Related:** LUM-0193 (brief participant merged away — the corroboration rule this defect exploits
was added there), LUM-0199 (unusable vectors; its probe found the *segmentation* path clean),
LUM-0192 (short turns)

## Problem

Feed the live pipeline thirty seconds of stationary low-level noise — no speech at all — and the
local acoustic engine mints **one speaker cluster**. Nobody spoke, and the meeting has a
participant.

Measured against all three real vendors on 2026-08-05, single-threaded, through the production
`TranscriptionHandle`, real ring, real acoustic tap, real embedding worker and real local-context
scheduler:

| vendor | rows | characters | engine_speakers | worker_started | embedder_loaded | acoustic_settled | sent_audio_ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Soniox | 0 | 0 | **1** | true | true | true | 30000 |
| Speechmatics | 0 | 0 | **1** | true | true | true | 30000 |
| ElevenLabs | 0 | 0 | **1** | true | true | true | 30000 |

Input: uniform dither, peak 192, RMS **−49.4 dBFS**, deliberately 5.5 dB above the embedder's own
silence floor of −54.9 dBFS. No vendor transcribed a single character, and Soniox said so in its
own words: `no transcript lines were produced for 30s of audio (completion state: complete)`. The
result is identical on all three vendors because the vendor is irrelevant — this is entirely the
local path.

Evidence: `.plumbline/runs/20260731-speaker-id-live-transcription-perfection/findings/legs-vendor-conditions-f1f8.log`.

### Mechanism

`assign_turn_acoustically_inner` (`speaker_engine/mod.rs:866-889`) lets padded evidence originate a
voice only when it is both **distinct** from every known voice and **corroborated** by a second
sighting that resembles the first. The comment states the reasoning plainly:

> a person who is really in the room speaks more than once, so a second unmatched window that
> resembles the first is corroboration no single window can fake.

Stationary noise fakes it perfectly, and it is the one input that can. Successive windows of the
same noise process embed to nearly the same vector, so:

1. Window 1 — no clusters, so `nearest = -1.0`, distinct. `corroborate_pending_voice` finds no
   pending match, remembers the vector, returns false. Refused, correctly.
2. Window 2 — the same noise. Its cosine to the remembered vector clears
   `MIN_ACOUSTIC_COSINE_FOR_MATCH`, so it counts as corroboration. A cluster is originated.
3. Every later noise window then *matches* that cluster, which is why the count settles at exactly
   one rather than growing.

The rule assumes self-similarity across time is evidence of a person. For speech that holds. For a
constant it is guaranteed.

### Why the earlier probe missed it

LUM-0199 probed this exact input class — "white noise, clipping noise and near-silent noise all
produced zero speaker turns through the real pyannote model" — and was right. That probe went
through **segmentation**. The live path does not: `spawn_local_context_scheduler` enqueues
label-less embedding jobs off the **audio clock**, with no transcript row and no segmentation
decision behind them. Segmentation is not in the way, so its correct refusal never happens.

### Why the harness only just caught it

The near-silence leg has existed for several sessions and passed every time. Its dither was
`DITHER_PEAK = 20`, about −69 dBFS — **14 dB below** the embedder's floor — so no embedding was
ever produced and the leg could not observe the mechanism it was named for. An independent review
found the arithmetic (F1/N7); the dither was corrected to 192 and the leg failed on first contact
with a real vendor. The leg was passing vacuously for its entire life.

## Goals

- No participant is created from audio that contains no speech.
- A brief participant who really speaks is still recovered — the LUM-0193 behaviour must not
  regress. Four short remarks must still become a person.

## Non-goals

- Weakening the near-silence leg, lowering its dither, or relaxing its gate. The leg is correct;
  it is the product that is wrong. Tuning the input back down would restore a green test that
  measures nothing.
- Reworking segmentation, or routing local-context jobs through it. That is a larger change with
  its own latency cost and is not required to close this.
- Changing what a *quiet* meeting recovers. The quiet legs (−60.4 dBFS, below the embedder floor)
  are a separate, already-recorded measurement.

## Scope

`apps/desktop/src-tauri/src/speaker_engine/mod.rs` (`assign_turn_acoustically_inner`,
`corroborate_pending_voice`), possibly `speaker_engine/gates.rs`. Guarded by
`apps/desktop/src-tauri/src/transcription/live_vendor_conditions.rs`'s three near-silence legs plus
new offline tests.

## Candidate directions, none chosen

Recorded so the next session does not re-derive them. Each is cheap to test offline and none is
committed to:

1. **Require separation in time between a sighting and its corroboration.** Stationary noise
   corroborates from consecutive windows; a real second remark is seconds later. This distinguishes
   the two cases directly, and a brief participant clears it easily.
2. **Bound corroboration similarity from above.** Two genuine remarks by one person land around
   cosine 0.8; a constant lands near 1.0. A corroboration that is *too* good is a stationary source,
   not a person.
3. **A speech-presence test before embedding.** The embedder has an absolute RMS floor and no
   spectral test at all, so any sound above −54.9 dBFS is treated as a candidate voice.

Direction 1 or 2 is likely sufficient and neither touches the matching path. Whichever is taken must
be measured against the brief-speaker replay before it is believed — six single-lever attempts on
LUM-0193 failed for want of exactly that.

## Acceptance criteria

1. Thirty seconds of stationary noise at −49.4 dBFS originates **zero** clusters, proven on all
   three vendors by the existing near-silence legs going green for that reason.
2. An offline test reproduces the origination from a synthetic stationary source and goes red
   without the fix.
3. The brief-speaker live replay still finds 4 durable speakers against a truth of 4, with no
   increase in unknown rows.
4. `scripts/speaker-harness.sh` passes both legs with no regression against the recorded baseline
   (LibriSpeech DER 14.37% / B³-F1 0.967; AMI 27.65% / 0.905).
5. Balanced offline fixture unchanged to the digit: DER 14.87% / miss 11.71% / conf 1.08%.
6. `pnpm verify` passes.

## Verification

- `cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' --manifest-path apps/desktop/src-tauri/Cargo.toml --bins transcription::live_vendor_conditions -- --ignored --nocapture --test-threads=1`
  (nine paid sessions — real vendor spend)
- `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bins speaker_engine`
- `scripts/speaker-harness.sh`
- the brief-speaker and balanced replay profiles
- `pnpm verify`

## Risks / edge cases

- **A real speaker who barely moves.** A monotone speaker's consecutive windows are more
  self-similar than a lively one's. Direction 2's upper bound has to sit above real speech and
  below a constant, and where exactly is an empirical question, not a guess.
- **The blast radius is the origination path**, which is the same code LUM-0193's fix depends on.
  That fix took seven attempts because five links had to move together; anything here must be
  re-measured against it rather than reasoned about.
- **What this does not establish.** The harness feeds the ring directly and bypasses the mixer's
  per-source AGC (`audio/mixer.rs:403-408`, `MAX_GAIN 8.0`, `NOISE_FLOOR 0.005`). What is proven is
  that *the speaker engine originates a participant from stationary noise above its own floor*. What
  reaches the engine from a real quiet room depends on the mixer and is unmeasured — measuring it
  means feeding a leg through the mixer.
- **User visibility is not yet established either.** In this scenario the invented cluster owns no
  committed row, and `snapshot_speakers_for_ui_limited` projects only clusters that own rows, so it
  reads `projected_durable=0` and a user would see nothing. The concern is a real meeting, where
  rows do exist and a noise-born cluster created during a pause has a centroid that can then win
  them. That path is plausible and unproven; proving or refuting it is part of this ticket.

## Notes / updates

- 2026-08-05 — Found by the near-silence vendor legs on their first run at a dither level that can
  actually reach the embedder. Not from a user report. Nine paid vendor sessions; six passed, the
  three near-silence legs failed for this reason and no other.
- 2026-08-07 — Status corrected from In Review to In Progress: the fix is written, tested, and
  committed on this branch, but it has not been merged into `main`, so it is not yet evidenced
  as landed.

## 2026-08-05 — fixed, with the measurement that chose the fix

Of the three candidates recorded, the **ceiling on corroboration similarity** was taken, and it was
chosen by measurement rather than argument. Two disjoint windows of the same source, through this
project's own embedder:

| source | n | min | mean | max |
| --- | --- | --- | --- | --- |
| stationary dither | 5 | 0.968 | 0.977 | 0.984 |
| one reader, different words | 5 | 0.699 | 0.770 | 0.823 |

The band between 0.823 and 0.968 is empty, and the reason is structural rather than incidental: a
person saying two different things cannot resemble themselves as closely as a constant signal
resembles itself. `MAX_ACOUSTIC_COSINE_FOR_CORROBORATION` is 0.90 — mid-band, about 0.08 clear of
the most self-similar human measured and 0.07 clear of the least self-similar noise. Small samples,
so the margin matters more than the midpoint.

`corroborate_pending_voice` now requires a second sighting to sit in that band: alike enough to be
the same person, not so alike that it can only be a constant.

**Re-measured against the brief-speaker replay, which is what the ticket demanded** — six earlier
single-lever attempts on LUM-0193 failed for want of exactly this. Run with the ceiling and again
with it removed, same fixture, same run: **B³-F1 1.000 and DER 18.10% both ways.** The
brief-participant recovery is untouched. Release harness also unchanged: LibriSpeech DER 14.37% /
B³-F1 0.967, AMI ES2004a 27.65% / 0.905, both legs PASS.

**Not yet closed**, because the ticket's own two caveats still stand: the harness feeds the ring
directly and bypasses the mixer's per-source AGC, so what reaches the engine from a real quiet room
is still unmeasured; and the original observation was of a cluster owning no committed row. The
30-second dither leg is the standing check.

