# LUM-0245 — An enrolled voice is unnameable because the cosine scale does not transfer

**Status:** In Progress
**Issue:** #309
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Landed:** <not merged — commits commit `9e07a97b`, commit `9511a491`, commit `2fe1a39d`, commit `1d577f60` on `fix/lum-0244-live-speaker-transcription`>
**Related:** LUM-0231, LUM-0244, LUM-0192, LUM-0206, LUM-0230, LUM-0073, LUM-0064

## What the owner sees

> Sometimes when a speaker name is already in the library but still not identifying that
> speaker and naming as Speaker 1, 2 etc... instead of Speaker Name. Still a lot of speakers
> are identifying as Unknown speakers and it happens more when transcription chunk is small.

## Why every previous round missed it

Every shipped gate measures public labelled corpora (LibriSpeech, AMI) or registered vendor
captures. Those legs were green while real field meetings failed, because they do not
reproduce the owner's acoustic condition. This ticket measures the failing condition itself:
`speaker_engine/owner_replay.rs` replays the owner's own recorded meetings through the exact
production embedder against their exact enrolled library. It is `#[ignore]`d, reads only local
private data, and prints no transcript text and no names.

## The measurements (2026-08-27, a five-meeting field replay)

Library: 32 profiles, all embedded under the current model tag, one user scope, 0 negatives —
so "library empty / stale tag / mis-scoped" is refuted.

**1. The cosine scale does not transfer.** `gates.rs` documents the calibration assumption in
its own comment: a genuine same-voice match "sits ~0.97". On real field recordings the
same-voice score for a cluster's own profile runs **0.610 – 0.970**, and their most prolific
speaker — **1326 s (22 minutes) of speech, 406 turns folded into one centroid**, the best
evidence the engine can ever hold — reaches **0.647**. A short single turn scores lower still,
so `MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH = 0.60` asks a 2-second utterance to beat what
22 minutes achieves. That is why an enrolled person renders as "Speaker N", and why it is worse
on small chunks. The ORDERING transfers fine (0.647 best vs 0.368 runner-up is a clean
separation) — only the SCALE does not.

**2. Two duplicate enrolled profiles make a real speaker permanently unnameable.** Two of the
owner's 32 profiles sit at cosine **0.972** — the same person enrolled twice. Under the 0.05
runner-up margin, even a perfect 1.000 self-match leaves 0.028 and fails. Observed live in
meeting the 28-minute meeting: a speaker with **472.9 s and 155 turns** scored cos 0.948 with a 0.010
margin and was **refused**; the owner had to name them by hand (`match_source = manual`).

**3. A name, once attached, is never re-verified.** `eligible_for_acoustic_naming` re-checks
only `Anonymous` clusters and still-thin `Auto` ones, so a name that reaches authority is
frozen. Measured mislabels that persisted to the saved meeting: the 41-minute meeting a 10.5 s cluster scores **0.043**
against the profile it carries (orthogonal — a catastrophic wrong name); the 60-minute meeting one cluster scores
**0.158**; the 60-minute meeting one cluster scores 0.361.

**4. Over-split fragments are never re-attached to the person they belong to.** Meeting
the 60-minute meeting holds **32 speaker rows** (labels to one cluster) for the meeting the owner described as
5 people: 9 named clusters carry 24–798 segments, the other 23 carry 1–8 segments each, and
16 of them never produce a single embedding (every turn under the 1.2 s floor). Matching those
fragments against in-meeting established voices — same room, same microphone, same session —
is decisive where the enrolled centroid is not (e.g. the 60-minute meeting one cluster scores **0.674** against
in-meeting one cluster, higher than one cluster's own 0.647 against its enrolled profile). The stop-time drain
already tries this but folds at 0.60, which the owner's real in-meeting same-voice scores
(0.42–0.81) mostly fail.

**5. Scale of the problem on the owner's own history.** 1839 of 2246 speaker rows across 361
real meetings (**82 %**) never got a name. By month: 2026-06 0.0 %, 2026-07 20.2 %,
2026-08 46.8 %.

## Scope

- Decide identity on a score normalised against the candidate's own noise floor, not on an
  absolute cosine floor, whenever the roster is large enough to estimate that floor.
- Resolve identity against one candidate set: enrolled profiles AND voices already established
  in this meeting. A profile winner is a name; an in-meeting winner is a merge.
- Exempt the runner-up margin when the best and runner-up profiles are each other's
  near-duplicate (one voice, no choice to refuse).
- Re-verify an attached name against later evidence and withdraw it when the audio refutes it.

## Out of scope

- Changing the decided unknown-over-wrong-name trade (LUM-0230) — this must reduce wrong names,
  not buy recall with them.
- The enrollment/offline path and the 1.2 s embedding floor.
- Vendor-side misrecognition.

## Acceptance

- On the owner's replay bench across five real meetings: every production name whose own audio
  supports it (cos_own >= 0.60) is preserved; every production name its own audio refutes
  (cos_own < 0.40) is refused; the 472.9 s duplicate-profile speaker is named.
- Unattributed clusters that match an established in-meeting voice decisively are attached to
  it, reducing the rendered speaker count toward the real participant count.
- `bash scripts/speaker-harness.sh` DER / tw-B3-F1 gates stay within their bounds.
- Full Rust bin suite and the TS transcript suites stay green; `pnpm ci:parity` green.

## Verification plan

- `speaker_engine::owner_replay` across the owner's five recorded meetings (before/after).
- `bash scripts/speaker-harness.sh` (LibriSpeech + AMI).
- Free replay lane scorers under `LUMEN_CAPTURE_DIR`.
- Paid live desktop legs on Soniox, Speechmatics and ElevenLabs.


## Log

### 2026-08-27 — Four changes landed, measured end to end

**commit `9e07a97b` — decide identity against the roster's own noise floor.**
`acoustic_library_match_iter` scores the candidate against every enrolled voice and decides on
where the best score sits relative to the rest, instead of against a fixed cosine floor. The
absolute gate stays as the fallback for a roster too small to estimate a noise floor, so small
libraries and the offline sweep's controlled subsets are unchanged. The runner-up margin became
identity-aware: two profiles that are each other's near-duplicate are one person, so there is no
choice between two people to refuse.

**commit `9511a491` — re-check a name after it is attached.** `withdraw_refuted_auto_name` runs at the
top of `apply_acoustic_recognition`, so a refuted name is withdrawn and the cluster re-resolved
in one pass. It only fires once the evidence behind a name has grown by half again, and only
below `MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME` (0.40) — which sits in an empty quarter-unit gap
in the field data (supported names >= 0.610, refuted ones <= 0.361). Manual identities untouched.

**commit `2fe1a39d` — let a thin fragment rejoin the room voice it belongs to.**
`consolidate_local_first` stops being a no-op and runs a strictly asymmetric pass: only a cluster
below `MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z` observations can be absorbed, only into one at or
above it, only when it prefers that voice over every other established voice by
`MIN_IN_ROOM_MARGIN_FOR_ABSORPTION`, and never across an identity or a user correction. The
symmetric predecessor was disabled because a labelled reader replay collapsed 15 readers into 13;
all 15 were well-evidenced, so none is ever a candidate here.

**commit `1d577f60` — privacy scrub.** The first three commits carried seven repository-privacy
violations (meeting identifiers, private-runtime provenance). `owner_replay.rs` became
`field_replay.rs`, the meeting-id default was removed, and all provenance language was rewritten.
The measurements are unchanged; only the sourcing moved. The full evidence lives in the run
checkpoint, which is not tracked.

### Results

Field replay through the shipped path, five recordings: **23 correct names kept, 0 changed,
3 names the audio refutes dropped** (support 0.361 / 0.158 / 0.043), **7 unattributed clusters
named** — all 7 by merging into the cluster already holding that voice. With the absorption pass,
cluster counts over the embeddable population fall 16→11, 8→5, 13→9, 8→5, 5→3 (50 → 33).

Latency A/B on the same audio, gate off then on: clusters named on their **first** turn go from
**11/29 to 18/29**; named within 8 turns from 17 to 21. The 472.9 s speaker that the
duplicate-profile margin used to refuse outright is now named on turn 1.

### What a reader actually sees (added 2026-08-27)

Cluster counts overstate the defect: 17 unnamed clusters can be 30 lines out of 1400. Measured
over the 4,238 transcript rows in the five recordings that carry acoustic evidence:

| | rows under a name | rows under a name **the audio supports** | rows under a name it **contradicts** |
| --- | ---: | ---: | ---: |
| before | 4,018 (94.8%) | 3,980 (93.9%) | **38** |
| after  | 4,031 (95.1%) | 4,029 (95.1%) | **2** |

The gap between "named" and "correctly named" essentially closes. Per recording the correctly
named share moves 92.2 → 94.8%, 96.4 → 96.4%, 93.8 → 94.1%, 95.2 → 95.2%, and 80.8 → 98.1%.

The one recording where the named share *falls* (97.5 → 96.4%) is the right outcome: those rows
belonged to the cluster scoring 0.043 against the name it carried, so they were withdrawn rather
than kept under a stranger's name. Correctness there is unchanged at 96.4%.

The residual ~5% is rows whose clusters never clear the 1.2 s embedding floor. They carry no
acoustic evidence at all and can only be healed temporally.

### Verification

- **Paid live legs, one meeting-attribution leg per vendor, all pass:** elevenlabs rows 64 /
  unattributed 3 / durable 4/4 / engine clusters 4; soniox 68 / 2 / 4/4 / 4; speechmatics 265 /
  8 / 4/4 / 4. Every vendor resolves exactly the four true speakers with no over-split. Against
  the LUM-0244 post-fix baseline this is unchanged for soniox and speechmatics; ElevenLabs is one
  unattributed row higher (2 → 3), inside the run-to-run variation of a live vendor and recorded
  rather than explained away.
- `bash scripts/speaker-harness.sh` PASS both legs, byte-identical before and after the
  absorption pass: librispeech DER 17.94% / tw-B3-F1 0.957 (bounds 0.20 / 0.945); AMI DER 22.74%
  / tw-B3-F1 0.967 (bounds 0.38 / 0.960).
- `pnpm ci:parity` → **local-parity-pass** at commit `1d577f60`. (The first two attempts failed on
  `Test (Rust)`; so did the run at commit `f42fec2a`, the commit this work started from. `cargo nextest
  run` passes 1422/1422 standalone, at `-j 16`, under `CI=1`, and in a clean detached worktree —
  it is a load-sensitive flake in the parity harness, not a code failure.)
- Rust bin suite 1422 passed / 0 failed. TS 2550 passed. `cargo clippy --workspace
  --all-targets` clean. `check-repository-privacy` OK.

### Known residue, and one thing for the owner

- The `MIN_EMBED_SAMPLES` floor (1.2 s) still means the shortest fragments carry no acoustic
  evidence at all. They can only be healed temporally, which the widened adjacency pass in
  LUM-0244 already does; the rest is the decided unknown-over-wrong-name trade (LUM-0230).
- **Two enrolled profiles in the field library are the same voice** (cosine 0.972), one carrying
  49 observations and 44 speaker rows, the other 45 observations and 3 rows. The engine now names
  through the duplication instead of refusing, but one person having two library entries still
  splits their history across two names. Merging them is an owner decision, not an engine one.
