# LUM-0103 — Sparse-observation speaker over-detection

**Status:** Todo
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-14
**Updated:** 2026-09-26
**Issue:** #138
**Related:** LUM-0089, LUM-0090, LUM-0091, LUM-0118, LUM-0154, LUM-0161

## Problem

Short, sparse, or delayed acoustic observations can create too many provisional
speaker clusters and unstable visible identities. Backchannels, overlapping
speech, noisy audio, provider timestamp compression, and live lag are the
highest-risk cases.

Historical private-runtime measurements were removed under LUM-0186. Future
claims must be reproduced with authoritative AMI and other registered public truth,
or deterministic synthetic fixtures.

## User impact

Users see phantom speakers, labels that change during the meeting, excessive
"Unknown speaker" rows, and corrections that do not reliably converge.

## Goals

- Keep estimated speaker count close to labelled truth.
- Prefer honest abstention over attaching words to the wrong named person.
- Make provisional clusters stable, correctable, and convergent.
- Ensure every provider follows the same speaker-state invariants.

## Non-goals

- Assigning short rows from neighbouring text without labelled accuracy.
- Renaming provisional clusters as people.
- Optimizing only one meeting style, language, or provider.

## Implementation plan

1. Build a public corpus matrix covering two through five speakers, overlap,
   backchannels, silence, noise, accents, code-switching, and degenerate
   timestamps.
2. Measure DER, JER, speaker-count error, named-attribution precision, unknown
   duration, identity churn, and terminal convergence.
3. Compare clustering and assignment thresholds without changing more than one
   policy at a time.
4. Add invariants that named/manual identities are never demoted and a
   correction is not silently reversed.
5. Replay Soniox, Speechmatics, and ElevenLabs through the native desktop seam,
   including delayed and out-of-order events.
6. Present provisional state honestly and retain line-level correction.

## Acceptance criteria

- [ ] Speaker-count error is at most one on every acceptance fixture.
- [ ] Named-attribution precision is at least 95% with confidence intervals
      reported; low-confidence rows abstain.
- [ ] No manual or learned identity is renamed or demoted automatically.
- [ ] Terminal speaker assignments converge and remain stable after stop.
- [ ] Corrections persist through reload and do not alter unrelated rows.
- [ ] All implemented live vendors pass the same matrix.
- [ ] Every committed fixture has public provenance or is fully synthetic.

## Verification

- AMI and registered authoritative labelled scoring
- LibriSpeech multi-reader synthetic composition
- native desktop provider replay and correction/reload workflow
- `bash scripts/speaker-harness.sh`
- desktop TypeScript and Rust suites
- `pnpm privacy:check`

## Rollout and risks

Reducing speaker count can merge real participants; increasing abstention can
make the transcript appear less complete. Ship only after both correctness and
user-visible unknown-label metrics improve or the trade-off is explicitly
documented.

## Notes

- **2026-07-30:** this ticket was rewritten to remove non-reproducible
  private-runtime evidence. It remains In Progress.

## Board sync — 2026-09-26

Todo: Nobody is working on this now, so it moves out of In Progress. No resolution notes since its initial write-up 2 months ago; plausibly helped by the redesign's corroboration rule but not proven
