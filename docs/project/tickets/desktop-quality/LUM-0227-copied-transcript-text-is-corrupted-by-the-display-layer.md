# LUM-0227 — Copied transcript text is corrupted by the display layer

**Status:** In Progress
**Issue:** #289
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-19
**Related:** LUM-0194 (screen-reader separators, whose spans are one of the two causes),
LUM-0203 and LUM-0207 (paragraph rhythm, which the second half of this ticket must not undo)

## Problem

A reader copied a stretch of transcript out of the app and pasted it back. Two things were
wrong with the text, and neither is a transcription problem.

**Words were split by a space in the middle** — a word ends one line and resumes the next with
a space wedged into it. The reader read this as poor recognition quality. It is not: the
recogniser heard the word correctly.

**Stray `,` and `;` appeared between every field and every line.** These are the invisible
separators that stop a screen reader hearing a timestamp, a speaker name and a line of text as
one run-together word.

## Why the first one happens

The app appends vendor tokens verbatim, which is right, and then **trims the assembled fragment
before storing it**. Whatever whitespace the vendor used to separate one word from the next is
gone at that point.

Measured on the local corpus: **zero of 108,991 stored fragments carry leading or trailing
whitespace.** Whatever the signal was, it does not survive to storage, for every meeting already
recorded.

The display then re-joins adjacent fragments with an unconditional space, so a fragment that
continued a word becomes a visible break. Three places apply that rule: both grouping paths in
`transcript.ts` and `joined_text` in `export.rs`, so exported files carry it too.

One of those join sites read `const sep = /[.,!?:;]$/.test(c.text) ? ' ' : ' ';` — a test whose
two branches return the same value. It looks like it answers exactly this question and answers
nothing.

Speechmatics reaches the same place from the other direction: `append_speechmatics_token` trims
each token and pushes a space before every non-punctuation one, so a word arriving in two pieces
is glued with a space at ingest rather than at display.

### Scale, measured

Counted by dictionary — neither half is a word on its own, the concatenation is — there are
**172 confirmed splits**: **149 across a row boundary** and **23 inside one row**. So this is
mostly not a joining bug at all. The row boundary itself is landing in the middle of a word, and
the reader sees a word end one line and resume the next.

That count is a floor. The rule cannot see acronyms, contractions, proper nouns or numbers, and
it only inspects adjacent pairs.

### Why timing cannot stand in for the lost signal

At the confirmed splits the gap between fragments is *larger* than at ordinary boundaries
(median 120 ms against 0 ms; 78% of ordinary boundaries have no gap at all). A pause heuristic
would be backwards.

### What is NOT yet established

Which side of a word the separating space sits on, per vendor.

This matters, because the repair depends on it. The claim that Soniox puts the space on the
first token of a new word is **inference, not measurement** — nothing in this repository proves
it. The stored corpus is post-trim. The committed captures are already at row level. The
synthetic token fixtures in `soniox.rs` are inconsistent with each other: most carry a trailing
space (`"opening "`, `"brief "`), one carries a leading space (`" Alice"`), and being synthetic
they are evidence about the tests, not about the vendor.

**Before implementing anything at ingest, capture a raw token stream from a live session per
vendor and record where the whitespace falls.** Building the repair on the wrong side of that
answer would glue words together instead of splitting them, which is a worse defect than the one
being fixed.

## Scope

- Preserve the boundary signal at ingest rather than trimming it away, for every vendor.
- Join fragments on that signal at display and in exports.
- Stop the screen-reader separators reaching the clipboard, without removing them from the
  accessibility tree.

### Out of scope

- Wrong words from the recogniser. A speaker said one word and the vendor heard another; nothing
  in this repository can correct that.
- Repairing meetings already recorded. The signal is already gone for those, and re-deriving text
  is not the same operation as re-deriving speakers.

## Acceptance criteria

1. A word split across two fragments renders and exports as one word, on every vendor.
2. A genuine word boundary still renders with exactly one space — no words glued together.
3. Copying a stretch of transcript yields no separator punctuation that was not spoken.
4. Screen readers still announce the separators; the accessible name is unchanged.
5. Existing meetings render exactly as they do today, since their signal is already lost.

## Progress — 2026-08-19

**Landed:** the clipboard half. The separator spans carry a scoped class that removes them from
selection without removing them from the accessibility tree. Scoped deliberately rather than
applied to `.sr-only` globally, so live regions and announcers are untouched.

**Not landed, deliberately:** suppressing the visual line break where a line continues a
sentence. It was implemented and reverted — measured on the committed captures, **81–92% of
paragraph-internal boundaries fall mid-sentence**, so the suppression removes nearly all of the
paragraph rhythm that was added separately at the reader's request. The two requests conflict
while the boundaries themselves are wrong. The honest fix is to stop splitting mid-sentence, not
to hide it. The measurement is recorded in the stylesheet beside the rule.

**Not landed:** the ingest fix. It is the larger half and it is blocked on the wire-format
question above, not on effort. It needs, per vendor: a recorded raw token stream showing where
the separating whitespace falls; a way to carry that signal past ingest; a row boundary that
refuses to open mid-word (which is 149 of the 172 cases); and a join that uses the signal in both
the display paths and `export.rs`.
