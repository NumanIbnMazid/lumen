# LUM-0154 — Excessive unknown-speaker lines in saved transcripts

**Status:** In Review
**Landed:** commit f3b87cb97a745a0df689e57d524a1bac17c854b3
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-10-06
**Issue:** #195
**Related:** LUM-0103, LUM-0128, LUM-0129, LUM-0134, LUM-0146, LUM-0161

## Problem

Saved transcripts can contain too many visible "Unknown speaker" lines. The
metric must be computed through the actual grouping and display path because
segment counts do not equal the number of labels a user reads. Some rows have a
provisional cluster and can be corrected; others lack acoustic evidence and
must remain honestly unknown.

The prior regression fixture was derived from private meeting structure and was
removed under LUM-0186. It is replaced by a small deterministic synthetic
display fixture; accuracy claims must use public labelled corpora.

## User impact

Large runs of indistinguishable unknown speech make the transcript hard to scan,
reduce recap attribution quality, and make line-level correction tedious.

## Goals

- Measure visible unknown lines, unknown duration, and correctability.
- Preserve stable markers for evidence-bearing provisional clusters.
- Reduce unknown speech without assigning words to the wrong named person.
- Ensure the saved transcript is not less informative than the live transcript.

## Non-goals

- Inventing numbered people for provisional fragments.
- Filling identity from neighbouring text without labelled accuracy.
- Claiming unknown speech is fixed by visual relabeling alone.

## Implementation plan

1. Keep synthetic regression coverage for grouping, stable voice tags, named
   identity protection, and visible-rail projection.
2. Score unknown duration and visible unknown lines on authoritative AMI and
   multilingual public fixtures.
3. Partition failures into missing speaker ID, provisional cluster, timestamp
   mismatch, sub-floor audio, overlap, and persistence loss.
4. Evaluate remedies per partition with named-attribution precision as a hard
   safety metric.
5. Verify line correction, reload, and summary/Assistant propagation.

## Acceptance criteria

- [x] Synthetic tests cover unknown, provisional, named, manual, and learned
      display behavior.
- [x] Saved provisional clusters retain stable, groupable markers.
- [x] Named/manual/learned identities are not demoted by display policy.
- [ ] Public-fixture unknown-line and unknown-duration baselines are recorded.
- [ ] The selected remedy improves visible unknowns without reducing
      named-attribution precision below 95%.
- [ ] Corrections persist and update recap/Assistant evidence consistently.
- [ ] Native all-vendor replay passes after stop and reload.

## Verification

- `speakerDisplaySyntheticRegression.test.ts`
- authoritative AMI visible-display projection
- native Soniox, Speechmatics, and ElevenLabs replay
- correction/reload/recap/Assistant workflow
- `bash scripts/speaker-harness.sh`
- `pnpm privacy:check`

## Rollout and risks

Unknown is an absence of identity; a wrong named speaker is an active
falsehood. Do not improve the headline count by lowering attribution precision
or splitting one person into multiple labels.

## Notes

- **2026-07-30:** the private-derived fixture and its exact measurements were
  removed. The remaining ticket requires reproducible public-corpus evidence.

## Board sync — 2026-09-26

In Review: Saved-view fix landed (0% unnamed on all six synthetic shapes); real-vendor unnamed share is reduced but not zero, which the redesign treats as a deliberate unknown-over-wrong-name trade, not a bug

## 2026-10-06 — LUM-0318 raises the unknown share on purpose

LUM-0318 (#494) saves a speaker the live engine founded only once it holds a share of the meeting's
talk (3%, from 2 s to 20 s). On whole public meetings that removes most phantom "Speaker N" groups
and turns their wrong labels into "Unknown speaker": the unnamed share at Stop rises from 9.3% to
17.4% and from 13.5% to 25.8% of the talk on the replay bench, with right speech unchanged. By lines,
which is what a reader sees, the share reading "Unknown speaker" rose from 20-55% to 44-63% on six
headless runs of whole meetings, because the hidden groups are mostly short replies. That is this
ticket's own rule (unknown over a wrong name), not a regression of its saved-view fix.
