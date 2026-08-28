# LUM-0268 — Editing a line and teaching Lumen a word are both too hard to find

**Status:** Ready
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-08-29
**Updated:** 2026-08-29
**Issue:** #341
**Landed:**
**Related:** LUM-0251 (the vocabulary library and the first line editor),
LUM-0258 (folders and tags, the same discoverability failure)

## Problem

Owner report after using `main`:

> I cannot see how to add vocabullary and other features i talked about earlier.
> Live transcriotion - transcription editing is not good, this should be just
> inline editing and also all lines are not editable now. It shoul dbe easy to
> edit and anyone can add any word to vocabullary.

Three separate complaints:

1. **Vocabulary cannot be found.** It exists at Settings → Transcription →
   "Custom vocabulary", and there is an `AddSelectionToVocabulary` control on
   the transcript. Neither is where the owner looked. A vocabulary nobody can
   reach stays empty, and an empty vocabulary does nothing for accuracy.
2. **Not every line is editable.** The editor shipped in LUM-0251 is deliberately
   limited: the pencil appears only on **finalized, single-turn** rows, and
   `edit_transcript_line_text` refuses while the meeting is recording. The owner
   is asking for all of them, including during live transcription.
3. **Editing does not feel inline.** Today the pencil swaps the row for a
   textarea with Save/Cancel beneath it. The owner wants to click the text and
   type.

## Why (2) was scoped that way, and what it will cost to lift

The restriction is real, not laziness. During a live session the vendor is still
rewriting that row — partials arrive, finals replace them, and the speaker
engine relabels rows after the fact. An edit made mid-flight can be overwritten
by the next final, or can fight the row-splitting logic in
`live_transcript_buffer.rs`. Lifting it means deciding what happens when a
person's edit and the vendor's correction disagree, and that decision has to be
made before the UI offers it. **Do not simply remove the guard.**

A defensible design: an edited row becomes *owner-authored* and is thereafter
exempt from vendor text replacement, while still accepting speaker relabelling.
That needs a flag on the row, persistence, and a rule in the buffer.

## Approach

**Vocabulary reachability**
- Put "Add to vocabulary" on the transcript line's own controls, next to the
  pencil and the speaker control, not only behind a text selection.
- Offer it on a word, not just a selection — right-click or a hover affordance.
- Surface the vocabulary count somewhere in the session UI so its existence is
  discoverable at all.
- Keep the Settings page as the management surface; it is the editing that has
  to come to where the reader already is.

**Inline editing**
- Click the text to edit in place — `contentEditable` or a borderless input
  sized to the row, no Save/Cancel chrome. Enter commits, Escape reverts, blur
  commits.
- Extend to every row, including multi-turn ones, with a defined rule for how an
  edit maps back onto the spans it covers.
- Then the live case, with the owner-authored rule above.

## Non-goals

- Editing that silently loses the vendor's own later correction with no record.
- Any change that makes a live row jump or reflow while somebody is typing in
  it.

## Acceptance criteria

1. A word can be added to the vocabulary from the transcript in one action,
   without opening Settings.
2. Every transcript line is editable, including multi-turn rows.
3. Editing is click-to-type in place, with no Save/Cancel buttons.
4. A live row can be edited, and the rule for edit-versus-vendor-correction is
   written down and tested.
5. An edit survives a reload and reaches the cloud sync, as
   `edit_transcript_line_text` already does.

## Verification

- `pnpm --filter @lumen/desktop test` and `typecheck`.
- Browser design QA for the interaction, on both themes.
- A native run for the live-recording case; the browser lane cannot exercise a
  real vendor rewriting a row underneath an editor. LUM-0266 is a fresh reminder
  that a lane which cannot reach a failure mode will report success against it.

## Notes / updates

- 2026-08-29 — This is the third time the same shape has been reported: a
  feature exists, works, and is mounted where the owner does not look
  (LUM-0258 folders/tags, LUM-0251 vocabulary, the caption overlay). Worth
  treating "where would the reader already be?" as a review question on any new
  surface, not an afterthought.
