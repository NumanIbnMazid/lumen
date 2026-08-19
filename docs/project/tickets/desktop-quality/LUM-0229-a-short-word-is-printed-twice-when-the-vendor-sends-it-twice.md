# LUM-0229 — A short word is printed twice when the vendor sends it twice

**Status:** In Progress
**Issue:** #291
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-19
**Related:** LUM-0198 (the duplicate guard whose first version was too broad and was cut back),
LUM-0192 (short turns), LUM-0227 (the other defect in the same reported batch)

## Problem

A one-word reply prints twice, on two lines, one after the other — "Ok" then "Ok". The reader
reported it as duplication, and it is: the vendor sent the same final twice and both were kept.

There is already a guard against exactly this. It refuses a final whose `(start_ms, end_ms,
text)` matches one recently committed. It never ran on these rows.

## Why it never ran

The guard only applies to a final the vendor *positioned*, and the test for that was
`start_ms >= 0 && end_ms > start_ms` — the span must have width.

That excludes a final stamped at a single instant, where `end_ms == start_ms`. Those are not
untimed. The vendor named the moment.

Measured on the local corpus:

- **1,383 rows** are zero-length at a **non-zero** instant. Every one of them was classed as
  "no timing" and skipped the replay check.
- **5 rows** in the entire corpus sit at `(0, 0)`.
- **11 pairs** are exact adjacent repeats — same instant, same text, same visible row. That is
  the reported defect, in the data.

## Why the width test was there, and why it stays for `(0, 0)`

The first version of this guard keyed on text alone for untimed vendors and was cut back after
review, correctly. ElevenLabs zeroes the stamps when a final carries no word timing, and Soniox
and the relay both fall back to `0`, so for those every final is `(0, 0)`. There the only
discriminator left is the text, and any short line repeated inside the lookback window would be
silently dropped — real transcript loss in exchange for a cosmetic stutter.

That reasoning is about **absent** timing, and it is untouched here. `(0, 0)` stays unpositioned.
What changes is that a real instant stops being mistaken for an absent one.

## Scope

- A final repeated at the same non-zero instant with the same text is one final, sent twice.
- A final at `(0, 0)` is still never deduplicated on text alone.
- The same short word at two different instants is two utterances and both survive.
- Vendor-independent: the check lives in the shared live buffer, not in any vendor adapter.

### Out of scope

A second signature seen in the same measurement: **38 pairs** where both rows last exactly 60 ms
and sit exactly 180 ms apart. Identical durations and an identical gap, 38 times, is a machine
artifact rather than speech — but the spans are genuinely distinct, so the replay guard cannot
and should not catch them. It needs its own investigation and its own ticket; folding it in here
would mean loosening a guard that exists to prevent transcript loss.

Also out of scope: 323 adjacent zero-gap repeats that share a `turn_key`. Those render inside one
row, which is ordinary segmentation of a word said twice, not the reported defect.

## Acceptance criteria

1. The same word at the same real instant, sent twice, appears once.
2. The same word at two different instants appears twice.
3. A repeat at `(0, 0)` still appears twice — absent timing cannot prove a replay.
4. A negative span is still unpositioned, and two distinct negative spans do not collapse.
5. A positioned span with width, sent twice, still collapses as before.

## Withdrawn — 2026-08-19

**The fix was wrong and is reverted.** An adversarial review of this session's own changes found
it, and the reasoning is worth keeping because the mistake was in the measurement, not the code.

### What was shipped, briefly

`positioned` was widened to admit a zero-length span at a **non-zero** instant, on the reasoning
that `(0, 0)` means "the vendor sent no timing" while `(3058920, 3058920)` means "the vendor named
the moment". Both pre-existing `(0, 0)` guards passed, so it looked safe.

### Why it was wrong

`normalize_provider_ms` adds the epoch's `audio_origin_ms` to every provider stamp. An untimed
vendor's `(0, 0)` therefore reaches the buffer as `(300000, 300000)` five minutes into a meeting,
or after any reconnect.

So "non-zero instant" does **not** mean the vendor named the moment. It means the vendor said
nothing and the clock had moved. Two distinct "Yeah."s from an untimed vendor collapsed into one
— the exact transcript loss the guard was cut back to prevent, arriving through the door built to
protect it.

The two existing guards passed only because they push raw `(0, 0)` without normalization, which
is not what any adapter does.

### The measurement was not evidence

The 11 exact adjacent repeats at zero-length non-zero instants, counted on the corpus, cannot be
distinguished from exactly this: genuine repeated utterances from an untimed vendor, normalized
off zero. They were read as duplicates because duplication was the hypothesis. They are equally
consistent with two people saying "Okay" a second apart.

The 1,383 rows "zero-length at a real instant" are the same story — that is what an untimed
vendor's whole output looks like after normalization, not a rare timing quirk.

### One more measurement, which closes the timing route entirely

After the revert, one hypothesis was left standing: perhaps zero-width finals are simply what an
untimed *vendor* produces, so they could be recognised per-meeting and handled. Measured across
the 279 meetings, by the share of each meeting's rows that are zero-width:

| meeting | meetings | zero-width rows |
| --- | ---: | ---: |
| no zero-width rows at all | 245 | 0 |
| under 10% zero-width | 31 | 1,383 |
| 10–90% | 1 | 4 |
| over 90% | 1 | 1 |

So zero-width rows are **not** a vendor signature. They are a small minority *inside meetings that
are otherwise timed* — a few percent of rows in 31 meetings where the rest carry real spans. The
gap is per-final, not per-vendor: an individual final arrives without timing and falls back to
`unwrap_or(0)`, in a stream that is timing everything else.

That closes the route. There is no per-meeting or per-vendor switch that would let the replay
guard treat these safely, and within a final there is nothing left to distinguish "the vendor
sent this twice" from "somebody said it twice". Recognising a true retransmission would need
vendor-level message identity — something that says *this is the same message*, not *this is the
same words at the same clock reading* — and no adapter carries one today.

Also worth recording, because it is the load-bearing detail: `normalize_provider_ms` adds a
constant offset to both endpoints, so `end_ms > start_ms` is **invariant** under normalization
while `start_ms > 0` is not. The original guard was normalization-safe for exactly that reason,
and the clause added here was the only part that was not.

### Where that leaves the reported defect

Unfixed, and correctly so at this cost. A visible stutter is worth strictly less than a line
nobody said twice disappearing, which is the trade the earlier review made and this ticket
overturned on evidence that could not support it.

A real fix needs adapters to say **"this final is untimed"** explicitly, rather than encoding it
as `0` and letting normalization erase the distinction. That is a per-vendor change of the same
shape as LUM-0227's `continues_previous_word`, and it should be built there rather than guessed
at here.

### What remains in the tree

`an_untimed_final_normalized_off_zero_is_still_not_a_replay` — it builds the epoch with real
audio behind it, asserts the precondition that normalization moves the stamp off zero, and then
requires both utterances to survive. It fails against the reverted widening, so this cannot be
re-introduced quietly.

### Verification

- `cargo test --bin lumen -- --test-threads=1` — 1326 passed, 0 failed.
- The four pre-existing guards pass unchanged.
- `cargo fmt --check`, `cargo clippy --all-targets`, `npx biome check`, privacy — clean. Desktop
  suite unchanged against the 18-failure pre-existing baseline.
