# LUM-0050 — Speechmatics diarization capability adapter

**Status:** In Review
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Type:** Feature
**Created:** 2026-07-05
**Issue:** #90
**Landed:** commits 5ccc2ec (merged to `main`)
**Related:** `LUM-0043`, `packages/ai-providers/src/index.ts`, `apps/api/src/providers/registry.ts`, `apps/api/src/providers/batch.ts`

## Problem

The vendor capability registry (LUM-0043) has adapters for `stt.batch` and `llm.recap`/`llm.chat`, but not `diarization`. Speechmatics batch transcription already returns speaker labels; we need a `diarization` capability adapter so flows can resolve speaker turns by capability.

## Scope

### In scope

- In `apps/api/src/providers/registry.ts`, add `SpeechmaticsDiarizer` implementing the `@lumen/ai-providers` `Diarizer` interface (`diarize(req: DiarizationRequest): Promise<SpeakerTurn[]>`).
  - It wraps the existing `BatchTranscriber` (`apps/api/src/providers/batch.ts`): run `transcribe(...)` for the audio, then map the returned Speechmatics transcript to `SpeakerTurn[]`.
  - Map each `transcript.results[].alternatives[0]` to a `SpeakerTurn`: `speakerLabel` from `.speaker` (default `'S1'`), `startMs` from `.time * 1000`, `endMs` from `.end_time * 1000`, `confidence` from `.confidence` when present.
  - Vendor id `'speechmatics'`, capability `'diarization'`.
- Register it in `buildProviderRegistry` when `wiring.batch` is provided (reuse the batch transcriber): `vendorId 'speechmatics', capability 'diarization'`.
- Add tests in `apps/api/src/providers/registry.test.ts` using `FakeBatchTranscriber`: assert `diarize` returns mapped `SpeakerTurn[]` and that the registry resolves `('speechmatics','diarization')`.

### Out of scope

- Any real Speechmatics API change; standalone diarization vendors (Deepgram etc.).

## Acceptance criteria

- [ ] `SpeechmaticsDiarizer` implements `Diarizer` and maps the batch transcript to `SpeakerTurn[]`.
- [ ] `buildProviderRegistry({ batch })` registers `('speechmatics','diarization')`.
- [ ] Tests cover the mapping and the registry resolution.

## Verification

- [ ] `pnpm --filter @lumen/api typecheck`
- [ ] `pnpm --filter @lumen/api test -- src/providers/registry.test.ts`

## Notes / updates

- 2026-07-05 — Created as a tightly-scoped, machine-verifiable slice so the AI loop can implement it autonomously.
- 2026-07-05 — `/spec` loop: executable spec authored before implementation (red-first).
  - Behavioral contract: `docs/project/redesign/LUM-0050-diarization-adapter-spec.md` (job defaults, transcript→SpeakerTurn mapping table, error semantics, registration rule).
  - Executable form: `SpeechmaticsDiarizer (LUM-0050 executable spec)` block in `apps/api/src/providers/registry.test.ts` — 6 tests, currently failing by design. `SpeechmaticsDiarizer` exists in `registry.ts` as a typed throwing stub so `pnpm --filter @lumen/api typecheck` and lint stay green and the 7 pre-existing tests still pass.
  - Spec decisions beyond the ticket text: timestamps read from `alternatives[0].time/.end_time` with fallback to result-level `start_time`/`end_time` (real Speechmatics json-v2 puts them on the result item; `FakeBatchTranscriber` puts them in the alternative — the adapter must handle both); malformed transcript throws, empty `results` returns `[]`; job defaults mirror `SpeechmaticsBatchAdapter` (accuracy `enhanced`, region `opts → context → eu2`, language `context.language → auto`).
  - Next loop: implement `diarize()` + the `buildProviderRegistry` registration to turn the 6 spec tests green. No contract changes needed — `Diarizer`/`SpeakerTurn`/`diarization` already exist in `@lumen/ai-providers` and `shared-contracts`.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
