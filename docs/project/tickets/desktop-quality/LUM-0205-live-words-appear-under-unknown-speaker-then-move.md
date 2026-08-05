# LUM-0205 — Live words appear under Unknown speaker, then move to the line above

**Status:** Open
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-08-05
**Issue:**
**Landed:**
**Related:** LUM-0191, LUM-0202 (both fixed a *different* half of this)

## Problem

Reported three times, most recently after LUM-0202 was called fixed:

> Live words are coming and showing under Unknown Speaker then jumps to previous line where speaker
> name is identified.

**LUM-0202's proof did not cover this.** That work captured `snapshot_segments()` — committed
finals — from a real Speechmatics session and proved committed rows never reflow. The report is
about the **partial**: the in-flight words, which were never captured. So the proof was sound about
the wrong thing, and the defect is still there.

## Mechanism

`resolveLiveTurnViewState` places a *timed* partial by its own speaker, which is null until the
acoustic engine resolves one — a second or two into every turn. Null differs from the active turn's
speaker, so `opensNewTurn` gives it a row: the "Unknown speaker" line. When the final commits with a
speaker, grouping places it by that speaker and it merges into the line above.

Sticky breaks (LUM-0202) do not help. They key on segment index, and the partial is not a segment —
the tail row it drew was never recorded as a break, so the commit path has no memory of it.

## The owner's proposed design

> Adding live words under current speaker until it detects as new speaker; if new speaker or
> different speaker, then move the lines or words for that speaker below.

In-flight words join the turn already on screen; only an explicit, *different* speaker opens a row.
The trade is deliberate: words move once, at a real speaker change, instead of on almost every turn.

## What was tried, and why it is not landed

Both halves were implemented — the live lane taking `explicitSpeaker ?? boundary.speakerId`, and
`opensNewTurn` treating a null speaker as "continue the open turn" so the commit path agrees. The
reflow guard went green: live and committed placed the words identically, no movement.

**Eight other tests failed, and at least three protect a property worth keeping**:
`does not invent identities for provisional clusters`, `adds stable tags only where a diarization id
exists`, and `groups adjacent finals and keeps null and provisional rows honest`.

That is the real tension, and it is a product decision rather than a bug: merging unattributed words
into an attributed row means **rendering them as that speaker**. LUM-0191 rejected exactly this —
"unattributed words must not be shown as somebody's" — and the voice-tag work (LUM-0134) depends on
a provisional row staying distinguishable.

So the change is not one line; it needs the row to be able to say "these words are provisional"
while sitting inside another speaker's turn. That is a rendering affordance that does not exist yet.

## Acceptance criteria

1. In-flight words do not appear under "Unknown speaker" and then move.
2. Words move only when attribution resolves to a *different* speaker than the line they were drawn
   in, and no more than once.
3. Unattributed words are still not *asserted* to be the current speaker — a provisional marker
   survives the merge.
4. Proven against a real Speechmatics **partial** capture, not only committed finals, and not the
   simulator.

## Verification

- A partial-stream capture leg, which does not exist yet: `speechmatics_row_sequence_*` records
  `snapshot_segments()` only. The partial is emitted as a `transcript-partial` event and is not
  stored in the buffer, so capturing it needs an event listener in the harness.
- `pnpm verify`

## Notes / updates

- 2026-08-05 — Opened after the third report. The two prior fixes were real and are not being
  reverted; they addressed committed-row reflow, which was a genuine and separate defect.
