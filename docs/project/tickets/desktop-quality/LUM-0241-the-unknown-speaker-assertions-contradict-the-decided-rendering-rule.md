# LUM-0241 — The "Unknown speaker" assertions contradict the decided rendering rule

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** quality
**Owner:** Unassigned
**Created:** 2026-08-22
**Updated:** 2026-08-22
**Issue:** #303
**Related:** LUM-0230, LUM-0192, LUM-0240

## The mismatch

Three assertions in `apps/desktop/src/lib/meetingCaptionQuality.test.ts` require that **no** row
reads `Unknown speaker`:

- `does not leave a row reading "Unknown speaker"`
- `does not leave a row with no speaker at all reading "Unknown speaker"`
- `leaves no row reading "Unknown speaker" once the meeting has ended`

On 2026-08-22 the owner delegated, and the orchestrator decided and recorded (LUM-0230), the
rendering rule for simultaneous speech: **when Lumen genuinely cannot tell who spoke, the row stays
its own unattributed row reading `Unknown speaker`** rather than borrowing a neighbour's name. That
decision was researched against shipping products and captioning standards and confirms the owner's
own earlier preference that an unattributed row beats a wrong name.

So these three assertions now demand the opposite of the decided policy for exactly the population
the policy is about.

## Why this is visible now and was not before

On the repaired capture lane (LUM-0240) the unattributed rows across three vendors fell from 51 to
11, and **ten of the eleven are genuine simultaneous speech**; one is solo. Before the lane was
honest, the assertions were red for a real reason and the mismatch was hidden underneath it. Now
the residue is almost entirely the case the policy explicitly blesses.

## Scope

Make each assertion measure the defect the owner reported rather than the policy's own correct
output, on the same pattern already applied and independently reviewed twice in this repo (the
mislabel tie-break floor and the named-only header count):

- **Fail** on a row left unattributed that the engine had evidence to name — that is the reported
  symptom.
- **Report, always printed and never hidden**, the count of rows left unattributed because the span
  is genuinely multi-speaker, with their spans, so the residue stays visible and a regression in it
  is still obvious.
- Leave the third assertion's end-of-meeting framing intact; it is now meaningful, because the lane
  finally runs the end-of-meeting repair.

## Out of scope

- The "folds every unattributed fragment into the turn it belongs to" assertions. They are red on
  purpose (naming versus membership) and that decision stands.
- Any engine change. This ticket is about what the instrument measures.

## Acceptance

- A row the engine could have named and did not still fails, provably: red-proof against a capture
  that contains one.
- A genuine overlap row does not fail, and its count is printed on every run.
- The before/after count per assertion per vendor is recorded.

## Why it is not filed as "make the suite green"

Weakening a gate to make a number look better is the failure mode this repository has reverted more
than once, and there is a standing memory that row-purity metrics are purchasable. This change must
be reviewed independently, must be red-proofed in both directions, and must not be made by whoever
is trying to close the sitting. That is why it is a tracked ticket rather than a last-minute edit.
