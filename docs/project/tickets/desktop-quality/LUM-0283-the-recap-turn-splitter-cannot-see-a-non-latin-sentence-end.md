# LUM-0283 — The recap's turn splitter cannot see a non-Latin sentence end

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-04
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/393
**Landed:** commit b8e3f829
**Related:** LUM-0252, LUM-0278, LUM-0279

## Problem

A third copy of "does this end a sentence" lived in `model_transcript.rs`, and
it was ASCII-only — `.`, `!`, `?` and nothing else. No Devanagari danda `।`,
no CJK `。`, no Arabic `؟` or `۔`, no fullwidth forms. The same defect LUM-0252
fixed on the TypeScript side, still present in Rust.

It is user-facing. `coalesce_model_transcript` uses it as the **only** condition
under which an over-long turn may split:

```rust
|| (current.text.chars().count() >= MODEL_TURN_MAX_CHARS && ends_natural_sentence(&current.text))
```

and that function feeds `ipc/recap_summary.rs`, the AI recap path. So in any
non-Latin script, a speaker talking without a 1.5 s pause produces a turn that
can never split, however long it grows.

Measured — identical fragment count, identical shape, different script:

| script | turns | longest turn |
| --- | ---: | ---: |
| Latin | 3 | 399 chars |
| Bengali | **1** | **629 chars** |

Bengali is not incidental. FLEURS `bn_in` is a registered fixture suite for
"Unicode-safe Bengali WER/CER, explicit-language and auto-language" behaviour.
The app supports the language; this path did not.

## Cause, and the lesson in it

Three definitions of a sentence ending existed: the correct table in
`export.rs` (LUM-0278), its TypeScript twin in `transcriptTurns.ts`, and this
ASCII-only third.

`export.rs` kept its predicate private with the comment that this stops any
caller elsewhere growing "a second, drifting definition". That reasoning was
sound and the outcome still happened, because the second definition already
existed a few files away and privacy cannot reach backwards. **Privacy does not
prevent drift; a shared definition does.**

## Fix

`crate::sentence` — one predicate, one terminator table, one trailer table,
used by `export.rs` and `model_transcript.rs` alike. The tables keep step with
`transcriptTurns.ts`, and the ellipsis stays excluded for the reason LUM-0252
recorded: it trails off mid-thought at least as often as it ends a sentence.

## Out of scope

- The TypeScript twin. Keeping one Rust definition in step with one TS
  definition is the tractable version of this; collapsing across the language
  boundary is a different job.
- Turn coalescing behaviour for Latin scripts, which is unchanged — the shared
  terminator set is a superset, so `.`, `!` and `?` behave exactly as before.

## Acceptance criteria

1. An over-long turn splits in a non-Latin script, as it already did in Latin.
2. Latin behaviour is unchanged — the pre-existing
   `splits_a_long_turn_only_after_a_natural_sentence_boundary` still passes.
3. One definition remains in Rust; the ASCII-only copy is gone.

## Verification

`cargo nextest run`: 1586 passed. Clippy clean. Local CI parity, since hosted CI
is billing-blocked (LUM-0282).
