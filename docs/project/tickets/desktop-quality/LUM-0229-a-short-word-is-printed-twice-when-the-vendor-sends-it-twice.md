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

## Implemented — 2026-08-19

One condition, in `push_final_segment_with_turn_evidence`:

```rust
let positioned =
    (start_ms >= 0 && end_ms > start_ms) || (start_ms > 0 && end_ms == start_ms);
```

It is computed before the clamps, so a negative span stays unpositioned rather than being
clamped onto `(0, 0)` and colliding with an unrelated final.

### Acceptance criteria

1. ✅ `a_repeated_final_at_the_same_real_instant_is_recognised_as_a_replay`
2. ✅ `the_same_short_word_at_two_real_instants_is_two_utterances`
3. ✅ `a_repeated_final_at_instant_zero_is_still_not_deduplicated`, and the two pre-existing
   guards `a_line_repeated_by_a_vendor_that_does_not_timestamp_is_not_dropped` and
   `unpositioned_repetition_is_never_deduplicated` pass unchanged
4. ✅ `two_distinct_negative_spans_are_not_collapsed_into_one` passes unchanged
5. ✅ `a_positioned_span_sent_twice_is_still_recognised_as_a_replay` passes unchanged

### Verification

Local runs, per `.rules/blocked-verification.mdc`:

- `cargo test --bin lumen -- --test-threads=1` — 1319 passed, 0 failed (1316 before; the three
  new tests are the difference).
- Proved failing first: with the one-line change reverted and the tests kept, the replay test
  fails with `["Ok", "Ok"]` — the reported symptom, reproduced.
- The three tests bracket the change from both sides: one asserts the new collapse, one asserts
  a genuine repeat survives, one asserts `(0, 0)` is still exempt. The fix cannot pass all three
  by being too aggressive or too timid.
- `cargo fmt --check` — clean.

An earlier attempt at this widened `positioned` without the non-zero condition and broke the two
`(0, 0)` guards. The distinction between "instant zero" and "a real instant" is the whole fix.
