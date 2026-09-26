# LUM-0198 — The live transcript trusts whatever the vendor sends

**Status:** Ready
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-09-26
**Issue:** #259
**Landed:**
**Related:** LUM-0191 (live caption reflow), LUM-0197 (live captions on the main window)

## Problem

`LiveTranscriptBuffer::push_final_segment_with_lexical_evidence` validates the *lexical evidence*
attached to a final — non-finite scores are dropped, blank units are dropped, units whose span runs
backwards are dropped — and applies none of that to the segment carrying them. The rule was already
written, three lines from the fields that needed it.

A hostile-input probe against the buffer (`live_transcript_hostile_input.rs`) found four states it
accepts and passes on to every consumer. Each is something a real speech vendor has been observed
to produce:

1. **An exactly repeated final becomes a second row.** Four identical finals produced four rows.
   A socket that reconnects and replays the frames it just sent makes the user watch their own
   sentence appear twice.
2. **A span that runs backwards is stored backwards.** `start 9000, end 1000` was committed as-is.
   Downstream this is not cosmetic: grouping takes `endMs` from the segment and `opensNewTurn`
   measures the pause to the previous row's `endMs`, so one inverted row can force a spurious turn
   break — the same reflow class as LUM-0191 — and karaoke highlighting indexes off the same field.
3. **Negative timestamps propagate**, including `i64::MIN`. Seeking and clip export both treat the
   segment clock as a position in the recording.
4. **`confidence: NaN` reaches consumers.** Every comparison against NaN is false, so a
   confidence-gated branch silently takes one side forever, and the value cannot be rendered.

Six further scenarios were probed and the buffer already handled them correctly: out-of-order
finals, all-zero timestamps, a paragraph-sized final, a 2000-final burst, hostile speaker labels
(empty, 4 KiB, path traversal, SQL), and text the tokenizer did not expect (RTL, ZWJ emoji, stacked
combining marks, bidi overrides, full-width). Those are now pinned rather than assumed.

Blank finals are a fifth case, and the honest answer is different: every vendor already filters
them before the buffer, and `transcript.ts` skips a segment whose trimmed text is empty before it
can become a row. The buffer stores one verbatim if it slips through. That is recorded as a pinned
behaviour, not repaired here — the defence lives at the edges and works.

## Goals

- A vendor cannot put a row on screen that contradicts its own fields.
- A reconnect does not duplicate transcript.
- The repair never costs the user words.

## Non-goals

- Rejecting finals. The words are the product: a line with a bad clock is still the line somebody
  said, and dropping it turns a cosmetic vendor bug into missing transcript.
- Moving the blank-final defence into the buffer.
- Changing any vendor adapter.

## Scope

`apps/desktop/src-tauri/src/live_transcript_buffer.rs` and the new
`apps/desktop/src-tauri/src/live_transcript_hostile_input.rs`.

## Acceptance criteria

1. `start_ms` is never negative and `end_ms` is never before `start_ms` in a committed row.
2. A final whose span and text exactly match one already committed returns the existing row instead
   of committing a second one, and the caller's emit stays idempotent.
3. Confidence is dropped unless it is finite and within `0..=1`.
4. Text, including every hostile-encoding case, survives byte-for-byte.
5. The probe covers all of the above and fails against the previous code.

## Verification

- `cargo test --bin lumen live_transcript_hostile_input`
- `cargo nextest run --bin lumen`
- `pnpm verify`

## Risks / edge cases

- Duplicate detection must not eat a genuine repeat. Two utterances cannot share an identical
  `(start_ms, end_ms)` pair, so matching on the full span plus exact text is safe; matching on text
  alone would not be.
- The lookback is bounded to the recent tail, so a burst stays linear rather than quadratic.

## Notes / updates

- 2026-07-31 — Found by adversarial probing rather than by a report; recorded before fixing.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Real input-hardening work (bad timestamps, duplicate finals, non-finite confidence); 8 weeks stale; the buffer this touches keeps running for turn keys even after the redesign lands
