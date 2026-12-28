# LUM-0161 — Short rows can inherit the wrong acoustic speaker

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-09-26
**Issue:** #202
**Landed:** commit 62902f4fa07850fa21586890eb713f1308151844, commit 369a0cc345068038cb533cfbe61af9d4b0a5da46, commit 7c4e8fe5451636421465c090f1f2572de351aa07, commit 97a2dcdff9143045c0cebbc17705eb2218341202, commit 04309c87892524d8cc9c81e0674994855e789986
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

- `62902f4` a brief speaker gets their own name
- `a23cd5d` live captions open themselves while recording
- `369a0cc` a speaker's name is never taken away once shown
- `7c4e8fe` a merge keeps the speaker with more evidence, not the earlier one
- `97a2dcd` a long same-speaker paragraph has room to breathe
- `04309c8` a name survives the merge that takes its cluster away

Measured in the native lane on the registered AMI clip: **the live-caption lag is the vendor, not
Lumen** — every final took 4.8–5.6 s at Soniox against a 0.0–0.1 s Lumen uplink, 13 of 13.

## Board sync — 2026-09-26

In Review: Same shipped-and-owner-tested fix batch as LUM-0091/LUM-0206
