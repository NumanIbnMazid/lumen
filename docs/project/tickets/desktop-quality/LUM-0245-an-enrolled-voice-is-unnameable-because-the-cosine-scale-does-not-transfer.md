# LUM-0245 — An enrolled voice is unnameable because the cosine scale does not transfer

**Status:** In Progress
**Issue:** #309
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-27
**Updated:** 2026-08-27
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
