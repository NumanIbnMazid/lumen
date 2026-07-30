# LUM-0161 — Short rows can inherit the wrong acoustic speaker

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #202
**Landed:**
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
