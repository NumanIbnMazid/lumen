# LUM-0200 — The vendor probe scores words that were never played

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #261
**Landed:**
**Related:** LUM-0192 (short turns — an earlier fixture-drift measurement failure)

## Problem

`live-stt-probe.mjs` accepts `--seconds` to feed a prefix of a fixture, and scores whatever the
vendor returns against the full reference file. Every word after the cut counts as a deletion, and
the resulting WER is reported as vendor accuracy.

The command documented in the live-desktop runbook did exactly this. Run as written:

```text
[live-probe] speechmatics: PASS partial=1229 ms final=2550 ms completion=8230 ms WER=0.510 CER=0.528
```

The fixture is 20.055 s and its reference describes all 20 s; `--seconds 8` played the first 8 s,
which contains 24 of the reference's 49 words. Speechmatics returned:

> Angry with himself, he tried to hide his face from their eyes by gazing down sideways into the
> shallow, swirling water under the bridge.

which is a **word-exact prefix of the reference**. Its WER on the audio actually played is zero.
The 0.510 is precisely the share of the reference never spoken — `(49-24)/49 = 0.510`, matching the
reported figure to three decimals.

So the harness reported a 51% error rate for a perfect transcription, in the command an operator is
told to copy, and the runbook called that command "validated". Anyone following it would have
recorded a vendor accuracy result that is wrong by the whole margin, and it looks plausible enough
to survive review.

This is the second measurement-integrity failure of the same shape in this area: LUM-0192's meeting
fixture recorded nominal turn lengths while ffmpeg wrote shorter files. The lesson there was that
truth must describe the artifact rather than the intention. The same rule was never applied here.

## Goals

- No accuracy number is emitted for audio the reference does not describe.
- The failure is loud and tells the operator how to fix it.
- The documented command produces a number that means what it says.

## Non-goals

- Removing `--seconds`. Feeding a prefix is legitimate for latency and protocol work, where the
  reference is irrelevant.
- Automatically windowing the reference. Guessing which words fall inside a time window is a
  forced-alignment problem, and a wrong guess reintroduces exactly this defect.

## Scope

`apps/api/scripts/live-stt-probe.mjs` and the probe section of
`docs/guides/11-LIVE-DESKTOP-TESTING.md`.

## Acceptance criteria

1. With a reference supplied and `--seconds` feeding less than the fixture holds, the probe refuses
   and exits non-zero.
2. The refusal states both durations and the two ways to resolve it.
3. Without a reference, `--seconds` still works for latency and protocol probing.
4. The runbook's documented command no longer truncates, and warns against it.
5. Fresh all-vendor numbers replace the withdrawn ones on clean, mild and severe audio.

## Verification

- The old command must now refuse:
  `pnpm --filter @lumen/api live:probe -- --vendor speechmatics --file .qa-fixtures/generated/live-probe-exact-1089.wav --reference .qa-fixtures/generated/live-probe-exact-1089.reference.txt --seconds 8`
- The corrected command must score all three vendors on all three fixtures.
- `pnpm verify`

## Risks / edge cases

- The 1 ms slack in the comparison absorbs sample-rounding at the fixture boundary without letting a
  real truncation through.

## Notes / updates

- 2026-07-31 — Found while running the runbook's own command during adversarial testing. **Every
  WER/CER produced by the truncating form of this command is withdrawn**, including any recorded in
  earlier reports.
