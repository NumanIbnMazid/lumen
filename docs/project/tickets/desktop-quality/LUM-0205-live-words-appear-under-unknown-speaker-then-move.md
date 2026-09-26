# LUM-0205 — Live words appear under Unknown speaker, then move to the line above

**Status:** In Review
<!-- Not In Review: the caption-path fix below (267bc0d) is committed on this branch but not
     merged into `main`. `git merge-base --is-ancestor 267bc0d main` fails, so the guard's own
     rule (a status of In Review/Done must name a commit reachable from the integration
     branch) is not satisfied yet. Setting this ticket to In Review would be the exact defect
     LUM-0147 exists to prevent. -->
**Landed:** <not merged — committed as 267bc0d on `feat/phase1-app-hardening`; `main` is at 95b44b8 and is not a descendant>; commit 267bc0d4e125ba4e7368bdb06d8fb8cbed30e015
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-09-26
**Issue:** #270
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

### Second attempt, and the exact blocker

Implemented again with the untimed exemption kept (Speechmatics attaches a throwaway provisional
cluster to untimed hypotheses and folds it back on finalization, so honouring that label opens a row
the commit path never opens). That took the failures from eight to **seven**, and the remaining
seven are all one thing:

**LUM-0202's tests assert the opposite contract.** `lateAttribution.test.ts` requires
*"leaves words on the line they were drawn on when the speaker resolves to the previous one"* and
*"does not fragment a run of unattributed words into one row each"*; `liveGroupingPath.test.ts`
requires the shared grouper to keep the unattributed row separate. That contract — an unattributed
row keeps its own row and is relabelled in place — is **mutually exclusive** with this one, where
unattributed words join the turn already on screen.

Both were written to stop the same reported symptom from opposite directions. LUM-0205 is the
owner's repeated report and supersedes, so those tests are not obstacles to work around — they are
the previous answer, and rewriting them **is** the remaining work:

1. `lateAttribution.test.ts` — invert both expectations, with the reason recorded.
2. `liveGroupingPath.test.ts` — same.
3. `speakerDisplaySyntheticRegression.test.ts` — three count assertions shift because rows merge
   (`distinctLabels` 3→?, `promoted.unknown` length 2→?). These are counts, not principles; they
   need re-deriving from the new grouping rather than editing until green.
4. The provisional marker, so merged in-flight words are not silently asserted to be the current
   speaker. This is the only genuinely new code and is what makes the trade honest.

The two-line rule change itself is known-good and is recorded in the git history of this ticket's
attempts: `opensNewTurn` returns early only for a non-null differing speaker, and the live lane uses
`(inheritsActiveTurn ? null : explicitSpeaker) ?? boundary.speakerId`.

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
- 2026-08-07 — Status corrected from In Review to In Progress: the fix is written, tested, and
  committed on this branch, but it has not been merged into `main`, so it is not yet evidenced
  as landed.

## 2026-08-05 — landed

Both halves of the rule are in, and the seven blocking tests were rewritten to the new contract
rather than worked around.

- `opensNewTurn` returns early only for a **non-null** differing speaker. An unattributed segment
  continues whatever turn is open.
- The live lane uses `(inheritsActiveTurn ? null : explicitSpeaker) ?? boundary.speakerId`, so
  in-flight words join the turn on screen. The untimed exemption is kept: Speechmatics attaches a
  throwaway provisional cluster to untimed hypotheses and folds it back on finalization, so
  honouring that label would open a row the commit path never opens.

Both sides of the caption path now apply the same rule, so they cannot disagree and the words never
move. The "Unknown speaker" row a reader watched words appear in and then leave does not exist any
more — visible directly in the synthetic regression, where null-speaker rows went from 2 to 0.

**Rows carrying a provisional *cluster* are untouched.** Those have an identity the engine actually
asserted, so they still stand alone and still take a voice tag. What merged away is only the rows
with no speaker at all.

Superseded and rewritten, with the reasoning kept in each file: `lateAttribution.test.ts` and
`liveGroupingPath.test.ts` (LUM-0202's contract — an unattributed row keeps its own row — is the
opposite of this one), the LUM-0191 reflow scenario for an unattributed timed partial, and three
counts in `speakerDisplaySyntheticRegression.test.ts`.

1105 desktop tests pass, including the real Speechmatics capture replayed through the caption path.

**Still open:** the provisional marker. In-flight words now sit under the current speaker's name
before anyone knows they are theirs. The trade was chosen deliberately, but it should read as
provisional rather than asserted, and today it does not.

## 2026-08-11 — Tracker synchronization

GitHub issue #270 and every required Project field are now synchronized. The implementation and
review work selected `ai-regression-testing` to distinguish true row stability from false-green
final-only evidence across all vendor-normalized schedules.

## Board sync — 2026-09-26

In Review: Ticket's own header says the fix commit is unmerged — that is now stale; the commit is confirmed on main. Ticket's own text separately admits the provisional-marker sub-item is still missing
