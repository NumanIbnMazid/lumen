# LUM-0201 — The vendor probe truncates a slow-settling vendor's transcript

**Status:** Ready
**Track:** operations
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-09-26
**Issue:** #262
**Landed:**
**Related:** LUM-0200 (probe scored unplayed words), LUM-0090 (desktop stop barrier ordering)

> **Retitled and downgraded on 2026-07-31.** This was opened as a P0 claiming the end of every
> Soniox meeting was cut off in the product. **That was wrong**, and the measurement that
> disproved it is recorded below. The real defect is in the API probe client.

## Problem

On the 7.08 s Bengali FLEURS fixture the probe scored Soniox at WER 0.933, against Speechmatics'
0.133 and ElevenLabs' 0.067. The transcript was:

> এটিকে মঙ্গল

against a reference beginning

> এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল…

That is a **correct prefix**, not a wrong transcription. Soniox settles finals ~6.4 s after the
audio they describe (p95 6.66 s), so on a 7.08 s clip it committed one final and the probe's session
ended before anything else arrived. Roughly 85% of the words were recognised and never delivered.
The probe reports `request_timeout` and a null completion time on every Soniox leg, which is the
same event seen from the other side.

Left alone, this makes Soniox look like a poor vendor for Bengali. It is a client defect, and the
resulting number would have gone into a vendor comparison.

## What was checked, and what it disproved

The obvious suspicion was that the desktop had the same defect. `stop_flush_budget` sizes the stop
wait from the audio still in the ring, and at Stop the ring is nearly empty because the uplink runs
~260 ms behind realtime — so the budget collapses to the 1.5 s slack while the vendor needs 6.4 s.
Instrumented on the real desktop streamer, that reasoning holds exactly:

```text
[soniox] stop flush budget 1500ms (ring backlog 0ms, observed settle p90 6360ms)
```

**And it loses nothing.** The same 45 s four-reader fixture through the real desktop path:

| stop budget | rows | characters |
| --- | --- | --- |
| 1500 ms (current) | 15 | 437 |
| 7880 ms (settle-aware) | 15 | 438 |

One character between them. The desktop's stop path sends a manual finalize barrier, and Soniox
flushes its pending tokens on finalize rather than waiting out its natural commit cadence — so the
6.4 s settle time simply does not apply at Stop.

A settle-aware budget was written, tested red-then-green, and then **reverted**: it would have made
every Stop wait up to six seconds longer to protect against a case that does not occur. A guard with
a real cost and no measured benefit is not worth having.

## Goals

- The probe waits long enough for a slow-settling vendor to finish before scoring it.
- A truncated session is reported as truncated, not as a low accuracy score.

## Non-goals

- Changing the desktop stop path. It was measured and is correct.

## Scope

`apps/api/scripts/live-stt-probe.mjs`.

## Acceptance criteria

1. The probe's completion wait accommodates a vendor whose finals settle seconds after the audio.
2. A session that ends before the vendor finished is reported as incomplete rather than scored.
3. The Bengali Soniox transcript is no longer a truncated prefix, or is explicitly reported as
   truncated.

## Verification

- The Bengali all-vendor probe leg, re-run and compared against WER 0.933 / `request_timeout`.

## Risks / edge cases

- A longer completion wait makes every probe run slower against a vendor that has genuinely
  finished. The wait should end on completion, not on a fixed timer.

## Notes / updates

- 2026-07-31 — Opened as P0 against the product on a plausible mechanism that measurement did not
  support. The harness now reports transcript characters alongside row count, because row count
  alone cannot show whether the tail of a session survived — that is what made the disproof possible.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Retitled/downgraded by its own author: the live product does NOT have this bug (measured); a proposed fix was built, tested, and explicitly reverted as not worth its cost. Remaining scope is a narrow test-probe-script fix, unrelated to the redesign
