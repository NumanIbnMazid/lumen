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

### The wire format does need to be known — a claim, and the test that disproved it

This ticket has now said three things about the same question. The last one is the measured one.

1. *"Soniox puts the space on the first token of a new word."* Stated as fact. It was inference.
2. *"The convention does not need to be known — just ask whether there was any whitespace
   between the two fragments."* That looked convention-independent and was written into the
   ticket, the issue and a commit message.
3. **It is not sound, and an existing acceptance test proved it.**

`cross_vendor_acceptance_soniox_raw_tokens_keep_aba_and_reconnect_truth` failed with one row
reading `"opening wordsbrief replyopening returns"` — three speakers' turns welded together.

The reason is simple once seen. A segment's last token has no trailing whitespace when the
segment ended **for some other reason**: a speaker switch, an endpoint, a finalize. So "no
whitespace at the seam" is ambiguous between *this word continues* and *the vendor stopped here
and does not trail its last token with a space*. At a speaker change it reliably means the
second.

Nothing here can tell the two apart. The stored corpus is trimmed. The committed captures are at
row level. The synthetic fixtures in `soniox.rs` mostly use a trailing-space convention while one
uses a leading space, and being synthetic they are evidence about the tests.

**So the blocking step stands: capture a raw token stream from a live session, per vendor, and
record where the whitespace falls.** The intermediate claim that this was unnecessary is
withdrawn.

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

## Rejoin machinery implemented, and left switched off — 2026-08-19

The mechanism that puts a split word back together is built, tested and in place. It is not
enabled, because no adapter can yet answer truthfully when a word is split.

### What is built

`TurnEvidence` carries a required `continues_previous_word`. Required rather than defaulted, so
the compiler names every vendor adapter and none can skip the question by omission — it named all
four the moment the field appeared.

When it is `true`, the live buffer joins the fragment onto the previous segment with **no
separator**, extends that segment's span, and returns it. Two guards: same socket epoch only, so
a half-word before a reconnect does not absorb text after it; and the previous segment must be
non-empty.

Merging in the buffer rather than persisting a flag keeps this out of the schema entirely. The
transcript document is built from these segments and `transcript_segment` is materialised from
that document, so a merged buffer is a merged transcript, a merged export and a merged search
index with nothing else to change.

The caller re-emits the previous row's id with longer text, so the live store had to stop
dropping it. `appendLiveFinalSegment` now replaces a held row when the incoming one is a strict
extension of it, and still ignores every other repeat — that guard is what stops a retried socket
printing a line twice, and it keeps doing that job.

### What every adapter currently answers

`false`, all four.

- **Soniox** — the honest retreat. The heuristic described above was implemented here and
  reverted when the acceptance test caught it. The reasoning is recorded at the site so the next
  person does not re-derive the same wrong rule.
- **Speechmatics** — `append_speechmatics_token` assembles the segment itself, so a word never
  leaves a final half-written.
- **ElevenLabs** and **the relay** — they commit whole words.

So behaviour is unchanged from what shipped. Nothing regresses, and nothing is fixed yet either.

### What it will take to switch on

One recorded raw token stream per vendor showing where the separating whitespace falls. With
that, Soniox's answer becomes a two-line computation at the site now holding the retreat, and
everything downstream already works — including the tests below, which drive the mechanism
directly rather than through the heuristic.

### Verification

- `cargo test --bin lumen -- --test-threads=1` — 1323 passed, 0 failed.
- `a_word_split_across_two_finals_is_rejoined_into_one` — the two halves come back as one word.
- `a_rejoined_word_keeps_the_first_halfs_row_and_extends_its_span` — identity and span.
- `a_word_is_not_rejoined_across_a_reconnect` — the epoch guard.
- `an_ordinary_word_boundary_can_still_open_a_row` — the counterweight; without it the rule would
  weld a meeting into one row.
- `replaces a final that came back longer, so a rejoined word is not lost` and `still ignores a
  replayed final that did not grow` — the store, both directions. Proved failing first: with the
  growth path disabled the first fails and the replay guard still passes.
- `cargo fmt --check`, `cargo clippy --all-targets`, `npx tsc --noEmit`, `npx biome check`,
  privacy — clean. Desktop suite unchanged against the 18-failure pre-existing baseline.

## The blocker is now self-answering — 2026-08-19

The missing fact needs a live session, but it does **not** need a single word of what anybody
said. Whether a token *begins* or *ends* with whitespace is the whole question, and that is four
counters.

`TokenShapeCounts` in `soniox.rs` counts exactly that and nothing else: no text, no lengths, no
timings, no speaker labels, no meeting identifiers. There is nothing in it to leak, which is why
it is always on rather than hidden behind a switch somebody has to remember to set. Protocol
sentinels are excluded — they are the vendor's punctuation for the wire, not speech, and counting
them would bias the answer.

One line lands in the log when a stream ends:

```
[soniox] token whitespace shape (LUM-0227): total=… leading=… trailing=… both=… neither=…
```

**Reading it.** `leading` far exceeding `trailing` means the space belongs to the first token of
a new word. The reverse means it trails the last token of the old one. `neither` counts the
tokens that continue a word under whichever convention wins — the ones this ticket exists to
rejoin.

**With that answer**, Soniox's `continues_previous_word` becomes a short computation at the site
now holding the retreat, and everything downstream is already built and tested.

### Verification

- `token_shape_separates_the_two_whitespace_conventions` — the probe distinguishes the two
  conventions, which is the only thing it has to do. It also pins the ambiguity that broke the
  earlier heuristic: under a trailing-space convention the last token before a boundary trails
  nothing.
- `token_shape_counts_a_split_word_as_neither` — a split word registers under either convention.
- `token_shape_ignores_control_tokens_and_empties` — sentinels do not bias the count.
- `cargo test --bin lumen -- --test-threads=1` — 1326 passed, 0 failed.

### Routes to the answer that do not exist — checked, 2026-08-19

Before asking for a live session, every place the convention could already be sitting was
checked. All are closed, with numbers, so nobody spends a day re-checking them:

- **`transcript_segment.text`** — 0 of 108,991 rows carry leading or trailing whitespace.
- **`transcript_document.content`** — the gzipped documents are a *separate* store, read
  independently: 279 of 279 documents parsed, 108,991 segments, **0** carrying leading or
  trailing whitespace. The document's segments carry the same fields as the table and no
  token-level data.
- **No token or lexical-evidence table exists.** `TranscriptLexicalEvidenceJson` travels through
  the buffer but no column in the schema stores it.
- **The application log** (`logs/bootstrap.log`) contains no Soniox frames and no token text.
- **`.qa-fixtures/compare-cache/*__soniox.json`** — 10 captures, all at turn level
  (`speaker`, `startMs`, `endMs`), no text at all.
- **`.qa-fixtures/live-sequence/*-rows.json`** — already rows, post-trim.
- **The synthetic fixtures in `soniox.rs`** disagree with each other and are evidence about the
  tests, not the vendor.

So the answer genuinely is not anywhere in this repository or in the local data. That is why the
probe above was added rather than another search.

### A defect found in the rejoin itself, before it ever ran

A review of this session's own changes found one, and it is worth recording because of *where*
it was: in the fix, not in the code the fix touched.

The normal commit path attaches `lexical_evidence` to the segment it creates. The rejoin path
creates no segment — it grows the previous one — so the continuation's evidence was computed,
filtered, bounded, and then dropped on the floor. Silently, and only for the fragments this rule
touches, which is the hardest kind of loss to notice later.

It is now carried onto the row that absorbed the words, bounded the same way as the normal path.
`a_rejoined_word_keeps_the_lexical_evidence_of_both_halves` pins it, and fails with 1 unit
instead of 2 when the carry is removed.

Worth being plain about the timing: every adapter currently answers `false`, so this path has
never executed in production and the defect was latent. That is exactly why it was worth finding
now — it would have arrived as a mysterious evidence gap the day somebody switched the adapter on,
long after this change stopped being the obvious suspect.

### Still open

The reader still sees "inc lined". What is left is one recorded session: run a meeting on Soniox,
read the shape line out of the log, and switch the adapter on.

### 2026-08-27 — the session ran, the answer is in, the mechanism shipped (LUM-0244)

The recorded session happened, twice, on the paid headless lane: `total=139 leading=78
trailing=0 both=0 neither=61`, then `total=141 leading=77 trailing=0 both=0 neither=64`,
then `total=691 leading=390 trailing=0 both=0 neither=301`. The convention is settled:
**Soniox leads whitespace on the first token of the new word**; 44 % of final tokens are
sub-word continuations. It also turned out the line had never been reachable before —
nothing in the test binary installed a logger, so every `log::info!` from the paid legs
was silently dropped; `session_scaffold` now installs one.

With the convention measured, the fix shipped in LUM-0244 is **not** the rejoin this
ticket had waiting behind `continues_previous_word` — that stays unconditionally
`false`, because `assert_no_committed_row_was_rewritten` forbids the in-place merge it
drove. Instead the duration-cap flush now cuts at the last provable word boundary
*inside* the accumulation (`SegmentAccum::last_word_boundary_index` in `soniox.rs`):
the complete-words prefix commits, the in-flight word stays buffered, and no mid-word
split is created in the first place (the deferred-400 ms blind cut it replaces was
true for 100 % of real tokens — `trailing=0` — so it only ever bought time, never
correctness). Live-verified on the Soniox legs: every row boundary lands on a whole
word. Residual to re-measure on the next corpus pass: the 23/172 in-row class
(Speechmatics space-gluing at ingest) is untouched by this mechanism.
