# LUM-0234 — Two vendors' row-sequence legs can never measure anything

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-21
**Issue:** #295
**Related:** LUM-0227, LUM-0230, LUM-0232

## What happens

`transcription::live_vendor_session::{soniox,elevenlabs}_row_sequence_never_rewrites_a_committed_row`
spend real vendor money and then fail on their own precondition:

```
soniox: the capture holds 11 row(s) and 0 speaker resolution(s), so it cannot contain the
reported jump and a clean replay of it would certify nothing.
```

```
elevenlabs: the capture holds 18 row(s) and 0 speaker resolution(s), …
```

Speechmatics is fine — 61 rows, 14 speaker resolutions.

## Why it is not a product defect

`assert_capture_can_answer_the_question` (`live_vendor_session.rs:3292`) requires the capture to
contain at least one row whose **speaker resolved after the row was drawn**. Its reasoning is
sound: a clean sequence proves nothing unless it contains the event the defect is about.

But on this fixture:

- **Soniox** attributes every row at draw time (`unattributed=0` in the sequence leg), so there is
  no later resolution to observe. The leg fails *because the engine did well.*
- **ElevenLabs** commits only on a detected pause, so near-continuous read speech yields too few
  rows. The runbook already predicts this: *"ElevenLabs commits on detected pauses … near-continuous
  fixtures need a separate naturally paused leg; do not turn a row-count limitation into a false
  speaker verdict."*

## Why it was invisible until now

`assert_no_committed_row_was_rewritten` runs **first** (`live_vendor_session.rs:3257`). Until
2026-08-19 the Soniox leg always panicked there, so the precondition below it was never reached.
Fixing the rewrite defect is what surfaced this.

## It is not only the paid legs

The same precondition fails in TypeScript once a fresh capture is present:

```
realVendorReflow.test.ts > a real soniox session … > never moves a settled row's words to another line
  no speaker ever resolved in the soniox capture: expected 0 to be greater than 0
```

Identical on ElevenLabs; Speechmatics passes. So this blocks the **reflow regression guard** too —
the test that would catch a settled row's words moving. Four of that file's six tests pass, and
the assertion itself is fine; two vendors simply cannot reach it.

## Scope

- Give ElevenLabs a naturally paused registered fixture, which the minimum all-vendor matrix
  already lists as leg 6.
- Decide what the Soniox leg should assert when the engine resolves everything immediately.
  Failing a paid leg because attribution was *too good* is the wrong signal; "no late attribution
  occurred, and none was needed" is a pass, not an unmeasurable.

## Out of scope

- Weakening `assert_no_committed_row_was_rewritten`. That invariant is correct and caught a real
  regression the same day this was written.

## Acceptance

- All three vendors' row-sequence legs either pass or fail for a product reason, never because the
  fixture cannot express the question.
- A leg that measured nothing still says so loudly rather than passing quietly.

## 2026-08-21 — the fixture exists; wiring the legs to it remains

One correction to this ticket's framing, established from the captures themselves: the
row-sequence legs do not stream the AMI window — they stream `fixture()`, the four LibriSpeech
readers back to back, 32 s with zero silence (`SESSION_SECONDS = 32`). That is exactly why a
VAD-commit vendor produces too few rows and a fast vendor resolves everything at draw.

`paused-meeting-late-entry` (v1, registered, checksum-pinned, 105.1 s, 27 turns, four CC BY
readers) makes both missing events certain by construction: every turn is followed by ≥800 ms of
sub-floor silence, and two speakers enter with sub-embed-floor utterances placed 400 ms before a
context boundary and then earn promotion tens of seconds later. The deterministic build
(`scripts/transcription-qa/build-paused-meeting-fixture.mjs`, tested) refuses to write unless
every guarantee measures true in the produced audio. Landed at `c9349de5`.

Remaining scope: point the two vendors' row-sequence legs (and the TS reflow guard's captures)
at this fixture and run one paid validation leg per vendor. If Soniox still attributes
everything at draw time on genuinely paused audio, the fix moves to the assertion's semantics,
not the fixture.
