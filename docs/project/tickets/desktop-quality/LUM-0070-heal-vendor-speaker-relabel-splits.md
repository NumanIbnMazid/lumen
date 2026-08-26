# LUM-0070 — Heal vendor speaker re-label splits acoustically

**Status:** Blocked (needs owner on-device verification — see the GitHub issue comment)
**Track:** desktop-quality
**Priority:** P0
**Created:** 2026-07-11
**Updated:** 2026-07-11
**Issue:** #110
**Related:** LUM-0069 (engine-fork over-splitting — sibling defect, fixed), LUM-0068 (live segmentation), LUM-0064 (acoustic recognition), LUM-0055 (speaker identity core)

## Problem

Owner re-test after LUM-0069 (2026-07-11): a 2-speaker meeting STILL produced 4
identities. New evidence changed the diagnosis: "Speaker 2" appeared **instantly,
mid-sentence** on a ~1 s fragment ("updated yet") — too short for the engine to even
embed (1.2 s floor), so no engine fork can explain it. The **vendor** (Speechmatics)
re-labelled the host S1 → S2 (→ S4) around the interjection and never went back.

## Root cause (code-confirmed)

The engine had no way to heal a vendor re-label:

1. `find_consolidation_candidate` accepted only **voice-prints** as same-voice
   evidence; prints rarely arrive for the re-labelled cluster → no consolidation.
2. `apply_acoustic_recognition` **refused** when the matched profile already lived on
   another cluster (one-profile-one-cluster / D-SPK-2 defense) — the exact re-label
   shape — silently discarding library-match proof that the clusters are one person.
3. Consolidation was only triggered from the Speechmatics prints path, never as
   acoustic evidence accumulated.

## Fix (landed 2026-07-11)

1. **Acoustic consolidation**: candidate pairs merge when both centroids are
   authority-grade (≥2 turns each) and cosine ≥ the strict fixed
   `MIN_CENTROID_COSINE_FOR_AUTO_MERGE` (0.70 — never the managed assignment
   threshold; collapsing two real people is the D-SPK-1 no-compromise failure).
   All identity guards unchanged.
2. **Recognition heal**: when the profile lives elsewhere and neither a
   correction-detach nor the acoustic veto blocks it, the anonymous cluster merges
   into the holder; `AcousticRecognition.merged` carries the effect and the buffer
   re-points segments.
3. **Worker trigger**: consolidation runs after every embedding fold.

Regression tests: `vendor_relabel_same_voice_consolidates_acoustically`,
`acoustic_consolidation_never_merges_distinct_voices`,
`recognition_heals_vendor_relabel_into_profile_holder`,
`recognition_refuses_heal_when_user_separated_the_clusters`.
speaker_engine 106 + buffer 15 + speechmatics 61 green.

## Remaining

- Owner on-device re-verify (2 speakers + interjections). Expected behavior now:
  a re-labelled "Speaker N" may appear briefly, then **merges back into the named
  speaker** once it has ~2 embedded turns (segments re-point, row disappears).
- If same-voice centroids under ResNet34 sit below 0.70 on-device, the anonymous
  heal won't fire (the enrolled-profile heal still will) — retune the auto-merge
  floor via der_eval in that case.
