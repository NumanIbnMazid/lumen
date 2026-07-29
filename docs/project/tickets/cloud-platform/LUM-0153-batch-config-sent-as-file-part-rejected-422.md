# LUM-0153 — Managed batch transcription is rejected by Speechmatics: `config` is sent as a file part

**Status:** In Progress
<!-- Deliberately NOT "In Review": the fix exists only as an uncommitted working-tree
     change. LUM-0147 exists because tickets in this project reach In Review with zero
     commits and the owner then hits the bug in a real meeting. Promote only once the
     code is merged AND the two unchecked acceptance criteria below are met. -->
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #194
**Related:** LUM-0007, LUM-0051, LUM-0151, LUM-0152

## Problem

Every managed batch transcription submitted through the Lumen API failed against the
real Speechmatics API:

```
POST /transcribe/batch -> 500 (11,377 ms)
Speechmatics batch submit failed: 422 {"code":602,"message":"config in formData is required"}
  at HttpSpeechmaticsBatchTranscriber.transcribe (apps/api/src/providers/batch.ts:106)
```

`batch.ts` did set `config`, but as a `Blob`:

```ts
form.set('config', new Blob([JSON.stringify(buildJobConfig(req))], { type: 'application/json' }));
```

A `Blob` value is serialized as a **file** part (`Content-Disposition: form-data;
name="config"; filename="blob"`). Speechmatics reads `config` only out of the non-file
fields, so to their parser the part is not there at all. Their own reference request is
`-F config='{...}' -F data_file=@audio.wav` — field first, file second.

**Blast radius — this is not a recovery-only bug.** The same transcriber backs
both paths that exist to survive live-capture failure:

1. the user-facing **"Transcribe from saved audio"** recovery control (LUM-0151), and
2. the **automatic post-meeting batch** run.

So the safety net for "live transcription died" was itself dead, on the managed path,
for every user. This was found only because a QA pass pressed the new recovery button
against the real API — it is invisible to the fake transcriber used in every test.

**`apps/api/src/providers/batch.test.ts` did not exist.** The file with zero coverage
was the one guarding the failure path of the product's most important feature.

### Second defect, found by the new coverage — SEVERITY CORRECTED, see below

`buildJobConfig` computed the language-identification fallback as
`normalizeLanguage(req.fallbackLanguage) || 'en'`. `normalizeLanguage` maps a blank
string to `'auto'`, so the `|| 'en'` guard could never fire. Where that branch is
reached, it produced `default_language: "auto"`, which the live API rejects:

```
HTTP 400 {"code":400,"detail":"Job config JSON is invalid. Error: default_language auto
is not supported for language identification","error":"Job rejected"}
```

> **⚠ CORRECTION (adversarial verification, same day).** The severity first recorded here
> was **overstated and the stated trigger was wrong**. A blank `fallbackLanguage` cannot
> reach this code: `resolveEffectiveLanguage` (`packages/ai-providers/src/language.ts:51`)
> does `const fallback = norm(input.fallback) || DEFAULT_FALLBACK`, so a blank fallback
> becomes `'en'` *before* `buildJobConfig` runs and the non-LID branch is taken. Driving
> the real `/transcribe/batch` route across every reachable input showed the LID branch is
> reachable only when a caller passes `fallbackLanguage` literally `"auto"` — and **no
> shipped client does** (it comes from `settings.summary_output_language`, whose UI offers
> only concrete codes and whose default is `"en"`).
>
> So `normalizeFallbackLanguage()` is **correct hardening of a latent, unreachable path**.
> It did **not** contribute to the production 422 and it was not "a second live defect".
> Recorded rather than deleted because a corrected claim is more useful than a quiet edit.
>
> The verification did, however, find a genuinely worse defect in the same code — the LID
> branch was unreachable from the API path *at all*, because `auto` was being collapsed
> into the recap output language before the vendor saw it. That is **LUM-0158**, P0.

### Third instance, same defect

`apps/api/src/providers/language.ts:122` (LUM-0051 language identification) used the
identical `form.set('config', new Blob(...))` construction and would fail the same way.

### The Rust path — CORRECTED, it was NOT clean

First recorded as "not affected — do not re-investigate". Adversarial verification struck
that. What is true: `apps/desktop/src-tauri/src/speechmatics_batch.rs:86` hand-builds
RFC 7578 and emits `config` with **no** `filename` parameter, so it never had the 422/602
defect. But the same file carried the `default_language` defect below, and had since
LUM-0042. **"Do not re-investigate" was the wrong instruction to leave behind** — it was
based on checking the one thing that had just been fixed.

### 🔴 Fourth defect (P0) — `default_language` is rejected for real users

Found by adversarial verification of this very ticket, and it invalidated the fix's own
test file.

The vendor supports a **narrower language set for identification than for transcription**
and 400s on the rest. Live-verified 2026-07-29:

| Request | Result |
| --- | --- |
| `language: "bn"` (transcription) | **201** — Bengali transcribes fine |
| `default_language: "bn"` (identification) | **400** `default_language bn is not supported for language identification` |
| `language: "zh"` | **400** `Languagepack 'zh' is not supported` |
| `language: "cmn"` / `"yue"` | **201** |
| `language_identification_config` with `default_language` **omitted** | **201** |

`default_language` was fed from `fallbackLanguage`, i.e. the user's **recap output
language**, and both pickers offer Bengali and Chinese (`Settings.tsx:1197,1200`,
`RecordingInputControls.tsx`). Combined with LUM-0158 — which correctly made the LID
branch the default path for everyone — a Bengali or Chinese recap user would have got
**400 on every managed batch transcription**. Same blast radius as the original 422, a
different field.

**Worst part: `batch.test.ts` asserted `default_language: 'bn'` as correct, and was
green.** The new test file certified a value the vendor rejects — the exact "coverage of
the fake, not of the integration" failure this ticket was written to cure.

**Fix:** `default_language` is no longer sent at all, in **both** implementations
(`apps/api/src/providers/batch.ts` and `speechmatics_batch.rs`). Two independent reasons:
the only value available is a *recap formatting preference* that says nothing about what
was spoken, and omitting it is vendor-accepted and needs no allowlist that would rot when
the vendor's LID coverage changes. `low_confidence_action: 'allow'` means a low-confidence
identification is used anyway, so the field was rarely load-bearing.

Also fixed in both implementations: `zh` → `cmn`, so a Chinese user is not hard-failed.

## Fix

- `apps/api/src/providers/batch.ts` — `form.set('config', JSON.stringify(...))`, a plain
  string field. Comment records why a `Blob` is wrong so it is not "tidied" back.
- `apps/api/src/providers/batch.ts` — new `normalizeFallbackLanguage()`, blank or
  `auto` ⇒ `en`.
- `apps/api/src/providers/language.ts` — same `config` fix.
- `apps/api/src/providers/batch.test.ts` — **new**, 30 tests.

The tests assert on the **serialized multipart wire bytes**, not on `FormData.get()`.
`FormData.get()` returns the value either way, so an assertion at that level passes on
the broken code — which is exactly why unit-green never caught this. The suite includes
a fake submit endpoint that reproduces the one real validation rule (`config` must be a
non-file field ⇒ else 422/602), so the whole suite fails on the pre-fix code rather than
a single assertion.

## Evidence

**Tier: live third-party API** (stronger than native replay for an external contract).
Probe against `https://eu1.asr.api.speechmatics.com/v2/jobs` with the real key, 3 s of
fixture audio, jobs deleted afterwards:

| Arm | Request shape | Result |
| --- | --- | --- |
| A | `config` as `Blob` (the shipped code) | **HTTP 422** `{"code":602,"message":"config in formData is required"}` — reproduces production exactly |
| B | `config` as string field (the fix) | **HTTP 201** `{"id":"…"}` — accepted |
| C | `config` field, `default_language:"auto"` | **HTTP 400** `default_language auto is not supported for language identification` |
| D | `language.ts` LID config, fixed shape | **HTTP 201** — accepted |

**Mutation check — CORRECTED.** This ticket first claimed "reverting the fixes turns 21
of 30 tests red". That number was **inflated and has been withdrawn**: the strict fake
submit endpoint made `transcribe()` *throw*, so one root cause cascaded into 19 extra
reds that never reached their own assertions. A test that fails by throwing is still red
on a regression, but it reports the wrong reason — and it makes a mutation score look
far better than it is.

The suite was restructured so assertion-level tests run against a permissive stub and
fail *at their assertion*, with exactly one end-to-end test using the strict stub. Honest
per-mutant scores now:

| Mutant | Tests red | Which |
| --- | ---: | --- |
| `config` back to a `Blob` | **2** | the wire-encoding assertion + the strict end-to-end submit |
| `default_language` restored | **7** | the `auto` config shape + all 6 fallback values |
| `zh → cmn` alias removed | **2** | the alias test + the case-folding test |
| `language.ts` `config` back to a `Blob` | **1** | the new LID wire-encoding test |

Each mutant is killed by tests that are *about* that mutant, with no cascade.

- `vitest run src/providers/batch.test.ts` → `Tests 40 passed (40)`
- `vitest run src/providers/language.test.ts` → `Tests 10 passed (10)`
- `cargo test speechmatics_batch` → `test result: ok. 7 passed; 0 failed`
- Full API suite → `Test Files 43 passed (43)`, `Tests 367 passed (367)`
- `pnpm typecheck` → `Tasks: 14 successful, 14 total`
- `biome check` on all changed TS files → clean

## Acceptance criteria

- [x] `config` is transmitted as a plain multipart form field, asserted on the wire bytes.
- [x] A real submit to the live Speechmatics API is accepted (HTTP 201), and the
      pre-fix shape is confirmed to produce the exact production 422/602.
- [x] `apps/api/src/providers/batch.test.ts` exists and fails on the pre-fix code.
- [x] The `default_language: "auto"` defect is fixed and confirmed rejected by the live API.
- [x] The same defect in `language.ts` is fixed **and covered** — it initially had zero
      coverage, so reverting it left every test green. A wire-encoding test now goes red.
- [x] The Rust batch path is confirmed free of the *multipart* defect — but **not clean**;
      it carried the `default_language` defect and is now fixed too.
- [x] `default_language` is never sent, in both implementations, asserted over the whole
      fallback input range.
- [x] `zh` is mapped to `cmn` in both implementations.
- [ ] **End-to-end through the desktop recovery control against the real API** — the
      button was proven to invoke `retranscribe_meeting` and reach Speechmatics, but the
      full recovery run has not been repeated since the fix. This is the criterion that
      closes LUM-0151 as well, and it is NOT met.
- [ ] Automatic post-meeting batch re-verified on a real zero-transcript session.

## Notes

The probe never printed the API key; vendor output is redacted before logging. Three
short jobs were submitted and deleted (one returned `423` on delete because it had
already started — ~3 s of audio, negligible cost).

Process point for LUM-0147: this defect sat behind a `FakeBatchTranscriber` that every
test used. A fake that cannot fail the way the real vendor fails is not coverage of the
integration — it is coverage of the fake.
