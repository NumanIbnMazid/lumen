# LUM-0253 — A transcript row begins with a vowel sign torn from its consonant

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-12-28
**Landed:** commit 438f89c9
**Issue:** #320
**Related:** LUM-0227, LUM-0244, LUM-0252

## What happens

The second half of the Bangla report. A row renders as `ানেন। তবে আপনি আমাকে বলতে চান,` — it begins
with U+09BE, BENGALI VOWEL SIGN AA, a combining mark that cannot start anything, and its consonant
`জ` is stranded at the end of the row above.

No font can produce that and no recogniser mis-hears that way. It is text cut between a letter and
its mark.

## The mechanism

Soniox tokenises Bengali **below the grapheme cluster** — it emits a consonant and its dependent
vowel sign as separate tokens. Lumen's only protection against cutting mid-word is
`SegmentAccum::last_word_boundary_index`, which looks for **whitespace** between tokens. Whitespace
is a sound test for a *word* boundary and says nothing about a *grapheme* boundary, so a cut that
looked safe could still land between `জ` and `া`.

`split_for_boundary_flush` then slices at the token's `start_byte`. That is a valid UTF-8 boundary,
so Rust never objects — the type system cannot see the difference between "this is a character" and
"this character can begin a word".

## The fix

`starts_with_combining_mark` (`live_common.rs`) answers one narrow question: can this character
begin text? `last_word_boundary_index` now refuses any cut whose remainder would start with a mark.

**Hand-written ranges rather than a Unicode crate, deliberately.** This is a guard on a cut point,
not a segmentation algorithm, and it is conservative in the safe direction: a mark the list misses
means a cut that could have been refused is allowed, which is exactly today's behaviour. A false
positive is the dangerous case — it would move a cut that was fine — so the list contains only
characters that genuinely cannot begin text.

## What this does NOT fix, stated plainly

Only the cut **Lumen owns** is guarded. `SonioxFlushReason::may_land_mid_word()` returns true for
`DurationCap` alone, on the stated assumption that every other reason is "a vendor- or
stream-signalled close, and a word certainly ended there". Bengali is the counterexample to that
assumption: if the vendor signals a speaker switch between a consonant and its vowel sign, the cut
still happens.

That case is deliberately left alone. Moving a vendor-signalled cut means moving speech from one
speaker to another, and LUM-0227 already tried relaxing this rule and produced
`opening wordsbrief replyopening returns` — three speakers welded into one row. Changing it needs a Bengali capture
showing it actually occurs, not a guess that it might.

## Evidence

- Red-proofed: with the guard removed, `a_cut_that_would_orphan_a_vowel_sign_is_refused` fails on
  the exact token split Soniox emits (`জ` then `ানেন`).
- `an_ordinary_word_boundary_is_still_offered` guards the other direction — a guard that made text
  uncuttable would stall captions.
- The detector is tested against marks from twelve scripts and against ordinary text in ten,
  including Bengali consonants and independent vowels, which must stay cuttable.
- `cross_vendor_acceptance_soniox_raw_tokens_keep_aba_and_reconnect_truth` — the test that caught
  LUM-0227's welding — passes unchanged. Full suite 1478 passed / 0 failed.

## Still owed

A fresh Bengali capture on all three vendors, to establish whether the orphan is persisted in
`transcript_segment` or only rendered, and whether Speechmatics and ElevenLabs tokenise Bengali the
same way. The existing probe capture is from 2026-07-31 and its
Soniox leg reported `status: failed` after 1.5 s, so it proves nothing about current models.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. The five tests for cuts before a vowel sign pass in hosted CI. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.
