# LUM-0161 — Short rows can inherit the wrong acoustic speaker

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-09-26
**Issue:** #202
**Landed:** commit 65bbcef7200aa70057b9a7b7549a5bb27d57d4ba, commit 408ca521802f725778ca6087eacff9536f032b89, commit b4bc84316c60ba0f8b700807c5e18b1d6d355e34, commit eb7c12866d734b3c2dee776427c06c86b58a3b49, commit a8531f51f3f3225ee7172a6b5fa761fce3e9a085
**Related:** LUM-0103, LUM-0146, LUM-0154, LUM-0163, LUM-0068

## Problem

Very short transcript rows can be assigned to the acoustic context with the
largest overlap even when the timestamp covers little or none of the utterance.
Backchannels are especially dangerous because they are often spoken by a
listener while the longer surrounding floor belongs to somebody else.

Any prior accuracy figure derived from private recordings was removed under
LUM-0186. Only public word/speaker-aligned truth may support the final decision.

## User impact

A wrong named attribution puts words into a real person's mouth and can
contaminate grouped transcript lines, summaries, decisions, action items, and
Assistant answers.

## Goals

- Measure short-row attribution on production-faithful acoustic timelines.
- Prefer abstention when evidence cannot support a named identity.
- Preserve readability without hiding wrong rows inside named paragraphs.
- Keep the remedy provider- and language-independent.

## Non-goals

- Assuming adjacent speech has the same speaker.
- Using a language-specific backchannel word list as the primary guard.
- Shipping abstention without measuring its visible unknown-label cost.

## Implementation plan

1. Reconstruct production cadence and off-grid contexts on AMI and other
   registered word/speaker-aligned corpora.
2. Score attribution by true duration, timestamp offset, overlap, provider
   event shape, and whether the result is named.
3. Compare current overlap assignment, calibrated confidence, abstention, and
   conservative display grouping.
4. Prevent low-confidence short rows from merging invisibly into a named line.
5. Validate corrections and downstream recap/Assistant evidence.

## Acceptance criteria

- [ ] Public-corpus short-row named-attribution precision and confidence
      intervals are published for the production-faithful path.
- [ ] Low-confidence rows do not acquire a named identity.
- [ ] No wrong short row is hidden inside a named grouped sentence.
- [ ] The selected policy reports its change in unknown lines and duration.
- [ ] Manual/learned corrections remain authoritative.
- [ ] All implemented live vendors pass native replay.

## Verification

- AMI word/speaker-aligned scoring
- provider-timestamp synthetic cases
- native Soniox, Speechmatics, and ElevenLabs replay
- grouped-display and correction integration tests
- recap/Assistant evidence regression
- `bash scripts/speaker-harness.sh`
- `pnpm privacy:check`

## Rollout and risks

Abstention improves truthfulness but can make transcripts look less complete.
The ship decision must show named-attribution precision and visible unknown cost
side by side; do not optimize a single metric.

## Notes

- **2026-07-30:** private-corpus figures and raw handoff references were
  removed. Severity remains P1 pending public production-faithful measurement.

## 2026-08-12 — the owner tested the shipped product, and this is what changed

The owner ran the real desktop app and reported five symptoms. Work landed the same day, verified in
the native interactive lane and by red-before/green-after tests. Commits on
`feat/phase1-app-hardening`:

- `65bbcef` a brief speaker gets their own name
- `02beacc` live captions open themselves while recording
- `408ca52` a speaker's name is never taken away once shown
- `b4bc843` a merge keeps the speaker with more evidence, not the earlier one
- `eb7c128` a long same-speaker paragraph has room to breathe
- `a8531f5` a name survives the merge that takes its cluster away

Measured in the native lane on the registered AMI clip: **the live-caption lag is the vendor, not
Lumen** — every final took 4.8–5.6 s at Soniox against a 0.0–0.1 s Lumen uplink, 13 of 13.

## Board sync — 2026-09-26

In Review: Same shipped-and-owner-tested fix batch as LUM-0091/LUM-0206
