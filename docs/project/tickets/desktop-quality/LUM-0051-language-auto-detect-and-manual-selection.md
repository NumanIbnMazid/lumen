# LUM-0051 — Language auto-detect + manual selection across live and batch

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #91
**Related:** `LUM-0032` (vendor benchmark), `LUM-0043` (vendor routing), owner positioning correction 2026-07-05

## Problem

Lumen is multilingual-first: it must support the most popular languages (Bengali first-class among
them), let users pick the session language manually, auto-detect it when they don't, and keep up
when speakers mix languages in one session (code-switching in general — any language pair, not a
specific one). Today the pieces exist but are not wired end to end:

- `language.detect` is a declared capability in `packages/ai-providers` (interface
  `LanguageDetector`, vendors advertise it in the seed) but no adapter implements it.
- The batch path accepts `language` + `fallbackLanguage` (defaults `auto` at the form layer) —
  behavior for `auto` is vendor-dependent and unverified.
- The live path (`/session/token` provisioning) has no explicit language/auto-detect contract.
- Desktop UI has no clear "Auto / pick a language" selection surface contract.

## Goals

- Manual selection: user picks a session language from the supported list (or per-meeting default).
- Auto-detect: when set to Auto, the language is detected (vendor-native where supported, or via a
  `language.detect` adapter) and recorded on the meeting.
- Code-switching: mixed-language sessions transcribe without forcing a single language; the routing
  policy's per-language selectors still apply to the detected/declared primary language.
- The detected/selected language is attributed on usage/observability rows (`metadata.language`).

## Non-goals

- Per-utterance language tagging in the transcript UI (later polish).
- New vendors; use the existing registry/routing platform.

## Scope

### In scope

- Implement a `language.detect` adapter for at least one active vendor (Speechmatics batch language
  identification) behind the capability registry.
- Define the `auto` contract for `/transcribe/batch` (server resolves `auto` → detect → route with
  the detected language) and document live-path behavior.
- Shared-contracts: meeting language fields (`declaredLanguage`, `detectedLanguage`) where needed.
- Desktop: settings/session contract for Auto vs manual (implementation may be a follow-up slice).
- Tests: auto flows through routing selectors (e.g. detected `bn` hits the `bn` selector), manual
  overrides detection, unknown language falls back to `fallbackLanguage`.

### Out of scope

- Mobile UI.

## Acceptance criteria

- [ ] `language: "auto"` on batch produces a transcript and records the detected language.
- [ ] Manual language selection bypasses detection and routes via the policy selectors.
- [ ] Mixed-language fixtures (e.g. bn-en, hi-en) pass the benchmark harness scoring path.
- [ ] Usage rows carry the effective language.

## Verification

- [ ] `pnpm --filter @lumen/api test` + `--filter @lumen/ai-providers test` green.
- [ ] Benchmark offline run includes at least two different code-switch language pairs.

## Notes / updates

- 2026-07-05 — Created from owner positioning correction: multilingual-first (popular languages,
  auto-detect + manual), Bengali required but not the identity, code-switching = any mixed
  languages in a session.
- 2026-07-06 — Loop turn (devkit): first backend slice DONE (commit 3de5980). Batch `auto`
  contract wired — `language: 'auto'` → `deps.languageDetector.detectLanguage()` → the detected
  language drives `resolveVendorChain` (so detected `bn` hits the bn selector) + attribution;
  manual language is honored and never calls the detector; no detector → `fallbackLanguage`.
  Response exposes `declaredLanguage` + `detectedLanguage`. `FakeLanguageDetector` for tests. 3
  new api tests (auto→bn routed, fallback, manual-not-detected), 179 api pass, typecheck clean.
  REMAINING: real Speechmatics batch language-ID adapter (same `LanguageDetector` seam), live-path
  contract, desktop Auto-vs-manual selection UI, shared-contracts meeting language fields, and a
  second code-switch benchmark pair. Status Ready → In Progress.
- 2026-07-12 — **`auto` resolution core landed (autopilot iter 8, 39b849f).** Added the pure decision the batch/live paths need to wire `auto` end to end: `@lumen/ai-providers` `resolveEffectiveLanguage({ declared, detected, fallback, minConfidence }) → { language, source: 'manual'|'detected'|'fallback' }` (+ `isAutoLanguage`). Manual selection always bypasses detection; a confident detection wins under auto; else the fallback (default `en`); a detected `auto`/empty or sub-threshold confidence counts as no detection. The result feeds `RoutingContext.language`, so the existing per-language selectors route the declared/detected language to its best vendor (test proves detected `bn` → Speechmatics). 7 unit tests; ai-providers 57 green, tsc + biome clean. This satisfies the "manual overrides detection" + "unknown falls back to fallbackLanguage" acceptance criteria at the pure-logic layer. **Remaining:** the `language.detect` adapter (Speechmatics batch language-ID) that supplies `detected`; the `/transcribe/batch` server wiring that calls detect→resolve→route and records `detectedLanguage` on the meeting + usage rows; desktop Auto/manual selection surface.
- 2026-07-12 — **Real Speechmatics `language.detect` adapter landed (autopilot iter 10).** Replaces
  the FakeLanguageDetector-only path: `HttpSpeechmaticsLanguageDetector` (in
  `apps/api/src/providers/language.ts`) submits a `language: "auto"` batch job and rolls the result
  up via a new **pure, fully-tested** parser `summarizeSpeechmaticsLanguages(raw)`. Contract
  researched first (Speechmatics runs LID inside an auto transcription job; per-token language at
  `results[].alternatives[].language` + ASR confidence; LID failures at
  `metadata.language_identification.error`). The parser weights each token by confidence, ranks
  languages, and reports each language's **share** as its confidence — so a monolingual clip scores
  high but a 50/50 code-switch scores ~0.5 for the top language, which is *below* a typical gate and
  makes the caller (`resolveEffectiveLanguage`) fall back rather than force one language onto a mixed
  session (the multilingual-first contract, for free). 8 parser unit tests (dominant pick, confidence
  weighting, code-switch share, code normalization/merge, LID-error → empty, no-tokens → empty,
  malformed-input defense, dedicated-LID shape). api suite **250 green**, tsc + biome clean.
  **Detector now WIRED into `buildDeps` (autopilot iter 22):** `server.ts` constructs
  `HttpSpeechmaticsLanguageDetector` when a Speechmatics key AND the explicit
  `LUMEN_LANGUAGE_DETECT` opt-in are set (else `undefined` → handler skips detection, unchanged
  behavior). Gated behind an opt-in because LID-via-transcription double-transcribes an `auto`
  request — a per-request cost the operator accepts, not a silent default (`env.test.ts` locks the
  default-off). Detector region decoupled to a plain string (from `LUMEN_SPEECHMATICS_REGION`). api
  253 green, tsc+biome clean. **Owner-gated remainder:** enabling the flag + live verification (real
  key + billed job). **Cost note captured in code:** LID-via-transcription
  double-transcribes if run before the main job — call on a short prefix or read the language off the
  main auto-transcription result. **Remaining:** live vendor verify + wire-up; desktop Auto/manual
  selection surface; mixed-language benchmark fixtures (bn-en, hi-en).
- 2026-07-12 — **Server `/transcribe/batch` wired to the shared resolver + confidence-gating (autopilot iter 9, c133472).** The handler already resolved auto→detected inline, but trusted the detector's `primaryLanguage` unconditionally — a low-confidence guess would mis-route (wrong per-language vendor selector) and mis-attribute the whole transcript. Refactored it onto the shared, tested `resolveEffectiveLanguage` (DRYs the inline logic; the ai-providers core was otherwise unused): manual wins, a **confident** detection wins under auto, else the fallback. `detectedLanguage` still records what the detector reported for telemetry even when we decline to trust it. New api test: low-confidence detection (bn@0.3) → `detectedLanguage` = `bn` recorded but effective `language` = `en` (fallback). api suite 199 green; tsc + biome clean. Now satisfies AC "manual bypasses detection" + "records the detected language" + "unknown/low-confidence falls back" on the server. **Remaining:** the real `language.detect` adapter (Speechmatics batch LID) replacing `FakeLanguageDetector` on the live path (owner-run vendor integration); desktop Auto/manual selection surface; mixed-language benchmark fixtures.
