
## W1d / LUM-0153 CORRECTIONS after adversarial verification (ORCHESTRATOR)

The verifier could not break the core diagnosis or fix, but it broke **three surrounding
claims** and found a **P0 the fix had introduced into its own test file**. All corrected
in place rather than quietly edited.

### 🔴 P0 found and fixed — `default_language` is rejected for real users
The vendor supports a **narrower language set for identification than for transcription**.
Live-verified 2026-07-29 (all on eu1, real key, jobs deleted):

| Request | Result |
|---|---|
| `language: "bn"` transcription | **201** |
| `default_language: "bn"` | **400** `default_language bn is not supported for language identification` |
| `language: "zh"` | **400** `Languagepack 'zh' is not supported` |
| `language: "cmn"` / `"yue"` | **201** |
| LID block with `default_language` **omitted** | **201** |
| bare `auto`, no LID block | **201** |

`default_language` came from the user's **recap output language**, and both pickers offer
`bn` and `zh`. Combined with LUM-0158 (which correctly made the LID branch the default
path for everyone), a Bengali or Chinese user would have got **400 on every managed batch
job** — same blast radius as the 422, different field.

**`batch.test.ts` asserted `default_language: 'bn'` was correct, and was green.** The new
test file certified a value the vendor rejects: exactly the "coverage of the fake, not of
the integration" failure the ticket was written to cure. A fake that is not itself
validated against the vendor becomes a second source of false confidence.

**Fix:** `default_language` is no longer sent at all, in **both** implementations, and
`zh` maps to `cmn` in both. Rationale is recorded in the code so it is not "tidied" back.

### The Rust path was NOT clean — "do not re-investigate" was wrong
`speechmatics_batch.rs` never had the multipart defect (its `config` part genuinely has no
`filename`), but it carried the `default_language` defect and had since LUM-0042. The
original ticket said "NOT affected — do not re-investigate", based on checking only the
thing that had just been fixed elsewhere. **A clean bill of health is only as broad as the
check behind it**, and that instruction would have frozen the wrong conclusion in place.

### The "21 of 30 red" mutation score was inflated — withdrawn
The strict fake submit endpoint made `transcribe()` *throw*, so one root cause cascaded
into 19 extra reds that never reached their own assertions; the flagship wire-byte test
failed at the `await`, not at the assertion it advertises. Suite restructured: assertion
tests now run against a permissive stub and fail at their assertion; exactly one test uses
the strict stub end to end. Honest per-mutant scores:

| Mutant | Tests red |
|---|---:|
| `config` back to a `Blob` | **2** |
| `default_language` restored | **7** |
| `zh → cmn` alias removed | **2** |
| `language.ts` `config` back to a `Blob` | **1** |

### `language.ts` had zero coverage — closed
Reverting `language.ts` left every test green; `language.test.ts` never mentioned
`HttpSpeechmaticsLanguageDetector`. Two wire-encoding tests added; mutation-confirmed red.

### The `default_language: "auto"` severity was overstated — see the correction in LUM-0153
Blank `fallbackLanguage` cannot reach that branch (`resolveEffectiveLanguage` normalises
blank to `en` first). Correct hardening of a latent path; **not** a live defect and **not**
a contributor to the production 422.

### Verification after all corrections
`batch.test.ts` 40/40 · `language.test.ts` 10/10 · `cargo test speechmatics_batch`
`test result: ok. 7 passed; 0 failed` · full API suite **43 files / 367 tests passed** ·
`pnpm typecheck` 14/14 · biome clean on every file I changed.

### Still NOT verified (unchanged)
End-to-end desktop recovery run post-fix; automatic post-meeting batch post-fix; the poll
and transcript-fetch stages against the real API on a job that runs to completion. Note
the verifier reports it ran one full submit→poll→transcript job successfully — see its
section for the payload-shape findings (a P2: the vendor returns
`metadata.language_identification.predicted_language`, which
`speechmatics_batch.rs:493-508` does not read, so the detected language is never
persisted; and a P3 punctuation-joining defect in the desktop mapper).

### Meta
This is the second time this session that the **verifier**, not the implementer, found the
worse defect (the first was LUM-0158). The refutation step is paying for itself; a fix
reviewed only by its author would have shipped a 400 for every Bengali and Chinese user.
