# LUM-0252 — A Bengali sentence never ends

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-12-28
**Landed:** commit dedd8b39
**Issue:** #319
**Related:** LUM-0202, LUM-0227, LUM-0244

## What happens

Reported as *"Some bangla fonts are not supporting - in transcript"*, with the example
`ানেন। তবে আপনি আমাকে বলতে চান,`.

It is not a font. Two separate defects produce it, and this ticket is the first of them.

`transcriptTurns.ts:132` decides when a transcript row has finished a sentence:

```ts
export const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;
```

Only ASCII `.`, `!` and `?`. Bengali ends its sentences with the danda `।` (U+0964), which this
never matches. Measured against the same regex:

| language | sample | recognised as ending? |
| --- | --- | ---: |
| English | `We shipped it.` | yes |
| Bengali | `তবে আপনি আমাকে বলতে চান।` | **no** |
| Hindi | `हम इसे भेज दिया।` | **no** |
| Chinese | `我们发布了。` | **no** |
| Japanese | `出荷しました。` | **no** |
| Arabic | `هل أرسلناه؟` | **no** |

So this is not a Bengali bug. Every script that does not end sentences with an ASCII full stop is
affected, which is most of the ones Lumen advertises support for.

## Why it is worse than a missing line break

`SENTENCE_END` feeds `isComplete` in five places — `transcript.ts:344`, `transcript.ts:396`,
`transcriptTailView.ts:216`, `:259`, `:445`. A row that is never complete is a row the UI believes
is still being spoken. It renders as in-flight indefinitely, the paragraph never closes, and the
row-boundary rule that is supposed to chunk long paragraphs (`LIVE_TURN_MAX_CHARS`, LUM-0202) has no
sentence boundary to break on, so a whole Bengali meeting collapses toward one unbroken row.

## The second defect, tracked separately

The reported string also *begins* with a bare `া` (U+09BE, a combining vowel sign with no base
consonant). That cannot be a font or a recognition failure — it is text cut between a consonant and
its vowel sign. Soniox emits Bengali tokens below the grapheme cluster, and
`split_for_boundary_flush` cuts at a token's `start_byte`, which is a valid UTF-8 boundary but not a
grapheme boundary, so Rust never objects. That is a separate, larger fix and gets its own ticket
rather than being smuggled in here.

## The fix

Extend the terminator set to the sentence-ending punctuation of the scripts Lumen transcribes, and
extend the trailing-quote group to the closing brackets those scripts use. Nothing else changes:
the rule stays "a row is complete once it ends on sentence punctuation".

## Evidence required

- The table above, as a test, so a future edit that narrows the class back to ASCII fails loudly.
- The existing reflow and sticky-break tests still pass. `isComplete` changes for every already
  stored Bengali row, and LUM-0202 made breaks sticky, so the interaction has to be exercised rather
  than assumed.
- A row of Bengali text ending in `।` renders as complete, not dimmed.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. The eight sentence-end tests pass in hosted CI, including Bengali text ending in a danda. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.
