# LUM-0050 executable spec — Speechmatics diarization capability adapter

**Created:** 2026-07-05
**Ticket:** `docs/project/tickets/cloud-platform/LUM-0050-speechmatics-diarization-adapter.md`
**Executable form:** `SpeechmaticsDiarizer (LUM-0050 executable spec)` describe block in
`apps/api/src/providers/registry.test.ts` — authored red, turns green when the ticket is implemented.

## 1. Intent

Flows must be able to resolve speaker turns by capability — `registry.resolve('speechmatics',
'diarization')` — without binding to a vendor. Speechmatics batch jobs already run
`diarization: 'speaker'` (`apps/api/src/providers/batch.ts` `buildJobConfig`), so the adapter
is a mapping layer over the existing batch transcriber, not a new vendor integration.

## 2. Verified context (code reality as of 2026-07-05)

- `packages/ai-providers/src/index.ts` already defines `Diarizer`, `DiarizationRequest`,
  `SpeakerTurn`, and `ProviderAdapterMap.diarization`. No contract changes are needed.
- `packages/shared-contracts/src/vendor-routing.ts` already lists `'diarization'` as a
  capability and `'speechmatics'` as a vendor id.
- `apps/api/src/providers/batch.ts` `BatchTranscriber.transcribe` returns
  `{ jobId, transcript: unknown }`; `FakeBatchTranscriber` yields one result whose
  `alternatives[0]` carries `speaker`, `time`, `end_time` (no `confidence`).
- **Discrepancy the ticket text misses:** real Speechmatics json-v2 places `start_time`/
  `end_time` on the *result* item, with `speaker`/`confidence` inside the alternative. The
  Fake places `time`/`end_time` inside the alternative. The mapping below reads both so the
  adapter is correct against the fixture *and* the live API without any API change.

## 3. Behavioral contract

### 3.1 Class

`SpeechmaticsDiarizer` in `apps/api/src/providers/registry.ts`, implementing the
capability-level `Diarizer`. Constructor `(inner: HttpBatchTranscriber, opts?:
SpeechmaticsBatchOptions)` — same option shape as `SpeechmaticsBatchAdapter`.

### 3.2 Batch job the adapter must submit

`diarize(req)` calls `inner.transcribe(...)` exactly once with:

| Field | Value |
|---|---|
| `meetingId` | `req.context.meetingId ?? 'meeting'` |
| `durationSeconds` | `req.durationSeconds` |
| `accuracy` | `opts.accuracy ?? 'enhanced'` |
| `language` | `req.context.language ?? 'auto'` |
| `fallbackLanguage` | `req.context.language ?? 'en'` |
| `region` | `opts.region ?? req.context.region ?? 'eu2'` |
| `audio` | `req.audio` |

These defaults deliberately mirror `SpeechmaticsBatchAdapter` so the two Speechmatics
adapters never drift on region/accuracy behavior.

### 3.3 Transcript → SpeakerTurn[] mapping

For each item of `transcript.results[]`, take `alternatives[0]`; skip items whose
`alternatives` is missing or empty. For each kept item:

| SpeakerTurn field | Source |
|---|---|
| `speakerLabel` | `alternatives[0].speaker` when a non-empty string, else `'S1'` |
| `startMs` | `round((alternatives[0].time ?? result.start_time ?? 0) * 1000)` |
| `endMs` | `round((alternatives[0].end_time ?? result.end_time ?? start) * 1000)` |
| `confidence` | `alternatives[0].confidence` when a number, else omitted |

Turns are returned in transcript order (Speechmatics already emits chronologically);
no merging of adjacent same-speaker turns in this slice.

### 3.4 Error semantics

- Malformed transcript (`transcript` not an object, or `results` not an array) →
  **throw** an `Error` mentioning the transcript, so capability routing can surface or
  fall back on vendor format drift instead of silently reporting "no speakers".
- `results: []` → return `[]` (a valid "no speech" outcome, not an error).
- Errors from `inner.transcribe` propagate unchanged.

### 3.5 Registration

`buildProviderRegistry({ batch })` additionally registers
`{ vendorId: 'speechmatics', capability: 'diarization', factory: () => new
SpeechmaticsDiarizer(batch, wiring.speechmatics) }`. No `batch` wired → capability absent.

## 4. Executable acceptance criteria

Six red tests in `apps/api/src/providers/registry.test.ts`, describe block
`SpeechmaticsDiarizer (LUM-0050 executable spec)`:

1. `FakeBatchTranscriber` → single turn `{ speakerLabel: 'S1', startMs: 0, endMs: 42000 }`,
   one inner call.
2. Alternative-level `time`/`end_time`/`speaker`/`confidence` map correctly (s → ms).
3. Result-level `start_time`/`end_time` fallback works; missing speaker defaults `'S1'`;
   empty/missing `alternatives` are skipped.
4. `results: []` → `[]`; malformed transcript rejects with `/transcript/i`.
5. Inner job receives ticket defaults (`meetingId`, `durationSeconds`, `enhanced`,
   context language/region).
6. `buildProviderRegistry({ batch })` has + resolves `('speechmatics', 'diarization')`;
   without `batch` it does not.

Verification commands (from the ticket):

- `pnpm --filter @lumen/api typecheck` — must pass already (stub is typed).
- `pnpm --filter @lumen/api test -- src/providers/registry.test.ts` — 6 failures now,
  0 after implementation, with the pre-existing tests untouched.

## 5. Out of scope, risks, follow-ups

- Out of scope (per ticket): real Speechmatics API changes; standalone diarization vendors.
- **Cost note:** `diarize()` runs a full batch transcription job. The `Diarizer` interface
  returns no `ProviderUsageEstimate`, so diarization usage is not metered in this slice —
  callers pairing it with `stt.batch` on the same audio pay twice. Fine for the adapter
  slice; flag before any production flow calls `diarization` standalone (follow-up when
  LUM-0043 routing consumes this capability).
- The word-level granularity of json-v2 means turns are per-word, not per-utterance;
  merging adjacent same-speaker words is deferred to the consuming flow or a later slice.
