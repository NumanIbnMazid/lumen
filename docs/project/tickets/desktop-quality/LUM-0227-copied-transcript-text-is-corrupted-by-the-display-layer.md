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

### The wire format does not actually need to be known

An earlier revision of this ticket recorded the repair as blocked on a question: which side of a
word does the vendor put the separating space on? That was stated as known, then corrected to
"inference, not measurement" — nothing here proves it, the stored corpus is post-trim, the
committed captures are at row level, and the synthetic token fixtures in `soniox.rs` contradict
each other (most carry a trailing space, one a leading space).

The question does not need answering. The repair needs only:

> **was there any whitespace at all between these two fragments?**

which is answerable from the untrimmed text on *either* side — `seg.text` still has its
whitespace at the moment `flush_segment` runs, and whether the previous fragment ended in
whitespace is knowable by remembering one flag across flushes. If neither side carried
whitespace, the second fragment continues the first one's word. That holds whether the vendor
puts the space before the new word or after the old one, so it is correct for every convention
and needs no per-vendor capture to establish.

This is what unblocks the ticket. It was recorded as blocked; it is not.

### Where the repair goes

149 of the 172 splits are at a **row boundary**, so the primary fix is not a join at all: a row
boundary must not be minted in the middle of a word. When a fragment continues the previous
word, the ledger keeps the current turn open instead of opening a new one, and the word stays
whole with no display or export change and no schema change.

The remaining 23 are inside one row, where the fix is the join: use the same signal instead of
an unconditional space, in both grouping paths and in `joined_text`.

Speechmatics needs the mirror-image fix. `append_speechmatics_token` trims each token and pushes
a space before every non-punctuation one, so it manufactures the break at ingest rather than
inheriting it.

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

## Row-boundary half implemented — 2026-08-19

The larger half — 149 of the 172 splits — is done. A row boundary is no longer minted inside a
word.

### How

`TurnEvidence` gained a required `continues_previous_word`. Required, not defaulted, so the
compiler names every vendor adapter and none can skip the question by omission — it named all
four the moment the field appeared.

Each adapter answers for its own token model:

- **Soniox** computes it. It streams sub-word tokens, so a word can straddle two finals. The
  accumulator carries one bit across `reset` — did the previous final leave a word open — and
  `flush_segment` reads the untrimmed text before trimming it away.
- **Speechmatics** answers no, for a reason in its own file: `append_speechmatics_token`
  assembles the segment itself, so a word never leaves a final half-written.
- **ElevenLabs** answers no — it commits whole words.
- **The relay** answers no — it forwards assembled finals, not sub-word tokens.

In the ledger, a final that continues a word joins the active membership whatever else
disagrees. It is deliberately the last word on membership rather than one more input to
`can_reuse`: there is no reading of any evidence under which half a word was spoken by somebody
else, so there is nothing to weigh it against. Finals only — a partial is not a row yet, and the
unnamed-partial rule still has to be able to refuse it a key.

### What the adapters are asked

Not "which side of a word does this vendor put the space on". That question is unanswerable from
anything in this repository and does not need answering. They are asked whether there was **any**
whitespace between the two fragments, which both sides can see and which is right whichever
convention the vendor uses.

### Acceptance criteria

1. ✅ `a_word_split_across_two_finals_is_not_torn_across_two_rows`
2. ✅ `an_ordinary_word_boundary_can_still_open_a_row` — the counterweight, without which this
   rule would weld a meeting into one row
5. ✅ existing meetings are untouched; nothing re-derives stored rows

### Verification

- `cargo test --bin lumen -- --test-threads=1` — 1321 passed, 0 failed.
- Proved failing first by disabling the rule with the tests kept: the split test fails with
  `["I was inc", "lined to agree"]` in two different turns — the reported symptom, reproduced.
  The counterweight passes in both states, which is what makes it a counterweight.
- One full-suite run showed `stalled_real_socket_is_bounded_and_records_drained_audio_loss`
  failing. It passes 3/3 in isolation and the change to that file is one inert struct field, so
  it is the load-related flake family in LUM-0222, not a regression. The following full run was
  1321/0.
- `cargo fmt --check`, `cargo clippy --all-targets`, `npx biome check`, privacy — clean. Three
  clippy warnings introduced by LUM-0228 (two wrappers left unused, one argument count) were
  cleaned up here rather than left behind.
- Desktop suite — 18 failures, unchanged against the recorded pre-existing baseline.

### Still not landed, and a correction to what landed

**Correction.** An earlier draft of this section said the remaining work was "the 23 splits
inside one row". That is wrong, and wrong in the direction that matters.

Keeping a continuing fragment in the active turn moves it into the *same row* as the fragment it
continues — and segments inside a row are joined with an unconditional space
(`c.text = \`${c.text} ${text}\`` in `transcript.ts`, `texts.join(" ")` in `export.rs`). So after
this change **all 172 splits are within-row**, not 23.

What that means for a reader:

- **Fixed:** the word no longer ends one line and resumes the next. That was finding 1, and the
  more disorienting of the two symptoms.
- **Not fixed:** the space inside the word. "inc lined" now appears on one line instead of
  across two. That is finding 4, and it is still visible.

This is a strict improvement — two visible defects became one — but it is not the whole repair,
and calling it done would be false.

**What the rest needs.** The join must know which fragments continue a word, which means the bit
has to survive to the renderer and the export. Two cheaper routes were checked and both fail:

- *Merge the fragment into the previous segment in the buffer and re-emit it.* The live store
  drops a repeated id outright — `if (store.seenIds.has(payload.id)) return;` in
  `useTranscript.ts` — so the continuation text would vanish during capture.
- *Stop trimming, and join on the stored whitespace.* Every one of the 108,991 rows already
  stored is trimmed, so joining on absent whitespace would glue their words together. Telling
  new rows from old needs a stored flag, which is the same flag.

So it is a persisted column on `transcript_segment`, threaded to the row struct, the live buffer,
the frontend segment type, both grouping paths and `joined_text`. Mechanical, but it is a schema
migration and it deserves its own pass rather than being rushed onto the end of this one.

Speechmatics' mirror-image defect is also still open: it trims each token and pushes a space
before every non-punctuation one, so if that vendor ever splits a word it manufactures the break
at ingest. Not observed in the corpus.
