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

The vendor streams sub-word tokens, and the space that separates two words belongs to the
*first token of the next word*. So a word split across two tokens arrives as a fragment with no
leading space, and a new word arrives as a fragment that has one. The app appends those tokens
verbatim, which is right, and then **trims the assembled fragment before storing it**. That trim
deletes the only signal distinguishing "this continues the previous word" from "this starts a
new one".

Measured on the local corpus: **zero of 108,991 stored fragments carry leading or trailing
whitespace.** The signal is gone at rest, for every meeting already recorded.

The display then re-joins adjacent fragments with an unconditional space, so a continuation
becomes a visible break. Three places apply that rule: both grouping paths in `transcript.ts`
and `joined_text` in `export.rs`, so exported files carry it too.

One of those join sites read `const sep = /[.,!?:;]$/.test(c.text) ? ' ' : ' ';` — a test whose
two branches return the same value. It looks like it answers exactly this question and answers
nothing.

### Scale, and why the cheap fix does not exist

A conservative count — both halves are non-words, the join is a word — finds **144 splits across
51 meetings**. That rule cannot see acronyms, contractions or numbers, so it undercounts.
Loosened to "a fragment ending in a lowercase non-word", **1,852 boundaries across 178 meetings**.

Timing cannot substitute for the lost signal. At the 144 confirmed mid-word splits the gap
between fragments is larger than at ordinary boundaries (median 120 ms against 0 ms; 78% of
ordinary boundaries have no gap at all). A pause heuristic would be backwards.

**So the repair belongs at ingest, where the signal still exists — not at display, which cannot
invent it.**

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

**Not landed:** the ingest fix. It is the larger half and needs its own change, per vendor, with
a test that a split word survives storage.
