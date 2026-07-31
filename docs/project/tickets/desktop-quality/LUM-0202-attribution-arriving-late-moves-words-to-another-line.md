# LUM-0202 — Attribution arriving late moves words to another line

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #263
**Landed:**
**Related:** LUM-0191 (live caption reflow), LUM-0192 (short-turn attribution latency)

## Problem

Reported from a real live session with Speechmatics:

> New transcriptions are appearing under unknown speaker and then jumping back to previous line to
> accurate speaker.

The mechanism is exact:

1. Words arrive before the speaker engine has resolved a voice, so `speaker_id` is null. Grouping
   sees a speaker change against the previous row and **opens a new row** — the "Unknown speaker"
   line the reporter describes.
2. Attribution lands a moment later and the same segments gain a real speaker id.
3. Grouping re-runs and now sees the *same* speaker as the previous row with no intervening pause,
   so it **merges the row away** and the words move up into the line above.

Both steps are individually correct. Together they relocate text somebody is in the middle of
reading, and the first seconds of every new turn are exactly when attribution is slowest
(LUM-0192) — so this fires constantly rather than occasionally.

LUM-0191 removed the mirror-image of this defect: unattributed words used to be painted *inside*
the previous speaker's line and drop out to their own line when the final landed. Fixing that
direction left this one, because both share a cause that neither fix addressed: **row boundaries
are recomputed from whatever is known now, so anything learned late rewrites the past.**

## Goals

- Words never change line after they have been drawn.
- A line may be re-labelled when attribution resolves. It may not be dissolved into another.
- No cap on how late attribution may arrive; lateness must stop being a correctness problem.

## Non-goals

- Delaying words until attribution resolves. Latency is the other half of the complaint; holding
  text back to keep it tidy trades one problem for a worse one.
- Changing the speaker engine. This is a presentation invariant and belongs in grouping.

## Approach

A row break, once established, is sticky. `GroupingCache` already records `firstSegmentIndex` — the
segment that started each row — so grouping can be told which segments must keep starting a row and
only decide the breaks it has not decided before.

This costs at most one extra row per unattributed run, because consecutive unattributed segments
already share a row: `opensNewTurn` compares null against null and finds no change. The visible
result is that a run of not-yet-attributed words is its own line, and that line acquires the right
name in place.

## Acceptance criteria

1. A segment that opened a row keeps its own row after attribution assigns it the same speaker as
   the previous row.
2. The re-labelled row shows the resolved speaker.
3. A regression test drives arrive-unattributed-then-heal and fails against the current code.
4. The incremental/full-regroup equivalence still holds, given the same established breaks.
5. Nothing regresses in the existing reflow guards.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify`

## Risks / edge cases

- Fragmentation if a vendor alternates attributed and unattributed segments rapidly. Bounded by the
  fact that only the first segment of an unattributed run opens a break.
- Sticky breaks must survive the incremental regroup's resume point, or the stability is lost
  exactly where the tail is being rewritten.

## Notes / updates

- 2026-07-31 — Reported by the owner from a live Speechmatics session, with a suggested fallback
  (hold new words on the current line until attribution resolves, then move them). That fallback
  still moves words; making the break sticky removes the movement instead of retiming it.
