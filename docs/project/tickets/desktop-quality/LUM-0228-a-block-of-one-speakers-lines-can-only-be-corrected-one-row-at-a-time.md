# LUM-0228 — A block of one speaker's lines can only be corrected one row at a time

**Status:** In Review
**Landed:** commit b202f5e6eea22db663b13fa5925224073ce7a1e6
**Issue:** #290
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-09-26
**Related:** LUM-0194 (the accessible name of a transcript block, which this must not damage),
LUM-0207 (the block header and its time span), LUM-0208 (correcting one row relabels its
neighbours — the same hazard this ticket meets again, from the other direction)

## Problem

The transcript groups a run of one speaker's lines under a single header carrying their name.
That header is the root of the block: it stands for every line beneath it, and a reader who
wants the whole block moved to a different speaker reaches for it first.

It did nothing. The name rendered as plain text with `pointer-events-none`, while every line
underneath carried its own picker. So the click landed on nothing, and the only way to fix a
misattributed block was to correct it one row at a time, down the whole meeting.

The reader reported this twice, in their own words the second time: speaker "should be
changeable from the root".

A whole-speaker escalation did exist — a checkbox inside the per-line picker, reading "Apply to
every line from X". It is one level too coarse and one level too hidden. Too coarse because it
rewrites every line of that speaker in the meeting, which is not what "this block is wrong"
means. Too hidden because reaching it requires first clicking a line, which is the very thing
the reader is trying to avoid.

## Scope

The block header opens the same picker, with the block's own span and its real row count.

### The hazard this has to clear first

A range correction moves **every** row overlapping the span, whatever it currently belongs to.
That is safe for a one-row span: the bounds are half-open, so the rows that merely *touch* it
are spared — the fix LUM-0208 already landed after a two-word correction renamed 14 seconds of
somebody else's speech.

A block-wide span is different. It is wide enough to contain a row that genuinely *overlaps* in
time, and half-open bounds do nothing about those. Measured on the local corpus: of 108,991
stored rows, **141 overlap a row with a different owner**, at two repeated overlap widths and
confined to **1 meeting of 278** — so it reads as one degenerate capture rather than ordinary
crosstalk. Rare. Also exactly the damage this whole area exists to repair: somebody's words
silently changing owner.

So the block correction names the owner it means to move, and rows belonging to anyone else stay
where they are. The single-row path keeps its existing behaviour; there is no defect to point at
there, and changing it would be a silent behaviour change.

### Out of scope

- The whole-speaker checkbox. It stays as it is, and from a block header it now escalates from
  "these lines" to "every line from this speaker".
- Why the block was misattributed to begin with. That is LUM-0223 and LUM-0192.

## Acceptance criteria

1. The speaker name at the top of a block is operable, and one correction moves every line under
   it.
2. The span runs from the block's first line to its **last**, not the first line's own end.
3. A row inside that span belonging to a different speaker is not moved.
4. A block of rows the engine attributed to nobody can be named, and the correction is confined
   to those rows.
5. The picker says how many lines it will move, and the count matches what is on screen.
6. A screen reader announces the correction's reach, not just "Speaker corrected".
7. The block's accessible name still reads as speaker and time — adding a control inside the
   header must not fold that control's wording into the block's name (LUM-0194).
8. Every vendor behaves identically: nothing here is vendor-specific.

## Implemented — 2026-08-19

### What a reader now sees

The speaker name at the top of a block is a control. Tapping it opens the same picker the lines
use, titled for the block — "Who spoke these 4 lines?" — and one choice moves all four. The
"Apply to every line from X" checkbox is still there, now as a genuine escalation from this
block to this speaker's whole meeting.

The count comes from the transcript surface, not the picker. The picker can reach a segment
count, but the grouper folds several segments into one visible row, so that number contradicts
what the reader is looking at — and a count the screen disagrees with is worse than no count.
The paragraph component is the only place that knows the true figure, so it passes it down.

### The owner guard

`speaker_correct_lines` gained `restrict_to_current_owner` / `from_speaker_id`, and the two
range writers gained a restricted variant that shares the unrestricted one's code path. Absent,
the command behaves exactly as before, which is what the single-row picker still sends.

`speaker_id IS ?` rather than `=`, so the restriction can say "the rows nobody owns" — a block of
unattributed rows is exactly the block a reader most wants to name, and `= NULL` matches nothing.

The live buffer got the same variant as the database. A correction has to mean the same thing
while the meeting is running as it does once the meeting is saved.

### One thing worth disagreeing with

The picker has two exits — picking an option and typing a name — and the first patch guarded
only one of them. A guard that applies to one of two paths is not a guard. The restriction is
now computed once and both exits use it, which is why there is a test for the typed-name path
specifically.

### Accessibility

The block's accessible name comes from its header (LUM-0194). That name is computed by walking
the header's subtree, and a descendant's own `aria-label` wins there — so naming the new control
"… Change speaker for all 3 lines here" would have folded that instruction into the name of
every block in the transcript. The control carries its action as a *description* instead, which
a screen reader announces after the name and role, on the control itself, where it belongs.

### Files

- `apps/desktop/src-tauri/src/db/mod.rs` — `RangeOwnerRestriction`,
  `assign_speaker_for_range_restricted`.
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs` — the in-memory twin.
- `apps/desktop/src-tauri/src/ipc/pipeline.rs` — the two new command parameters, threaded through
  all four correction targets, plus two tests.
- `apps/desktop/src/lib/speakerAssignActions.ts` — `LineAssignOwnerRestriction`.
- `apps/desktop/src/components/SpeakerQuickPicker.tsx` — `lineCount`, `restrictToOwner`,
  count-aware wording, one restriction shared by both exits.
- `apps/desktop/src/components/TranscriptSpeakerAssignMenu.tsx` — block scope on the anchor,
  `actionAsDescription` on the badge.
- `apps/desktop/src/components/TranscriptSentenceRow.tsx` — the header name becomes a control.
- `apps/desktop/src/components/TranscriptParagraph.tsx` — the block's span and row count.
- `apps/desktop/src/components/LiveTranscript.tsx` — block picker state, kept mutually exclusive
  with the line picker's.

### Acceptance criteria

1. ✅ `opens one correction for the whole block, spanning first line to last`
2. ✅ same test — asserts the block's end, not the first line's
3. ✅ `block_correction_restricted_to_its_owner_spares_an_overlapping_row`
4. ✅ `block: an unattributed block restricts to the rows nobody owns`
5. ✅ `block: names the number of lines it will move`, `counts only the lines under this header`
6. ✅ the announcement names the count; `finish` takes it from the same value the copy does
7. ✅ `names the block by speaker and time, not by what its controls do`, and the LUM-0194 suite
   passes unchanged
8. ✅ nothing added is vendor-conditional; the restriction lives in the two shared range writers

### Verification

Local runs, per `.rules/blocked-verification.mdc`:

- `cargo test --bin lumen -- --test-threads=1` — 1316 passed, 0 failed (1314 before; the two new
  tests are the difference).
- The two Rust tests are a matched pair: same overlapping row, opposite restriction, opposite
  outcome. Neither can pass by accident.
- Full desktop suite — 18 failures, unchanged against the recorded pre-existing baseline.
- The three header tests were proved failing first: reverted the component, 3 failed; restored,
  11 passed. The fourth (the inert fallback) passes either way and is a regression pin, not a
  proof.
- `cargo fmt --check`, `cargo clippy --all-targets`, `npx tsc --noEmit`, `npx biome check` — clean.
- `node scripts/check-repository-privacy.mjs` — OK, zero findings.

Still outstanding: a real desktop pass, and a screen reader confirming the control announces its
description after its name.

## Board sync — 2026-09-26

In Review: Implemented, merged, all 8 acceptance criteria checked with named tests; only a manual desktop/screen-reader pass is outstanding per the ticket itself
