
## W1c / LUM-0158 — managed batch transcribes in the RECAP language (ORCHESTRATOR, fixed from the verifier's finding)

**Provenance matters here: this was found by the adversarial verifier assigned to refute
LUM-0153, not by the agent that wrote LUM-0153.** It is the strongest argument this
session for keeping the refutation step — the fix under review was correct, and the
review found a worse defect beside it.

### The defect
`POST /transcribe/batch` used one language for two unrelated jobs. `effectiveLanguage`
must always be a concrete tag (routing selectors and usage attribution need one), and it
was also sent to the vendor. With `auto` declared and no confident detection,
`resolveEffectiveLanguage` returns the **fallback** — and the desktop fills that field
from `settings.summary_output_language`, the **recap output language**.

Shipped defaults: `transcription_language = "auto"`, `summary_output_language = "en"`,
`deps.languageDetector` undefined unless `LUMEN_LANGUAGE_DETECT` is set. So the job that
reached Speechmatics was:
```json
{"type":"transcription","transcription_config":{"language":"en","operating_point":"enhanced","diarization":"speaker"}}
```
No `auto`, no `language_identification_config`. **The vendor was never asked to identify
the language.** A Bengali meeting came back as confident, complete English.

**Worse than the 422 it was found beside.** A 422 fails loudly and the user retries.
This returns a full, plausible, wrong transcript that the user discovers only after the
meeting — and it then propagates into the recap and the assistant.

### The asymmetry that proves it is a defect, not a design choice
`speechmatics_batch.rs:112-140` (desktop BYO path) does the opposite and correct thing:
`auto` ⇒ `language:"auto"` + LID with the fallback as `default_language`. Managed path:
`auto` ⇒ recap language as the ASR language. Same product, same setting, two behaviours
— and the managed path is the one every release-build user is on.

Side effect worth recording: this made the whole `language_identification_config` branch
of `buildJobConfig` **unreachable from the API path**, which is why nothing exercised it.

### Fix
`const vendorLanguage = resolvedLanguage.source === 'fallback' ? 'auto' : effectiveLanguage;`
using the `source` discriminant `resolveEffectiveLanguage` already returns, so no new
inference is invented. Applied to **both** submit paths (direct + `SpeechmaticsBatchAdapter`).
Routing and attribution keep `effectiveLanguage`.

### Evidence
- **Live API:** the exact post-fix config was submitted to the real Speechmatics API and
  **accepted, HTTP 201**.
- `apps/api/src/batch-language.test.ts` (new, 5 tests) asserts on the request the
  transcriber actually receives — the HTTP response is identical either way, which is
  why this was invisible.
- **Mutation check:** reverting to `vendorLanguage = effectiveLanguage` turns **3 of 5
  red**, and the 2 that stay green are exactly the cases that must not change (manual
  language, confident detection). The suite discriminates rather than merely failing.
- Full API suite `Test Files 43 passed (43)` / `Tests 355 passed (355)`.

### NOT verified
- **No real non-English meeting has been transcribed end to end.** That is the criterion
  that proves the user-visible fix, and the owner's decrypted real audio is available for it.
- Whether the **live streaming** managed path has the same defect. Only batch was in scope.
  **This should be checked** — the same `fallbackLanguage` plumbing exists there.

### Correction issued against LUM-0153
The verifier PARTLY REFUTED the `default_language: "auto"` claim in LUM-0153. A blank
`fallbackLanguage` cannot reach that branch — `resolveEffectiveLanguage` normalises blank
to `en` first. The branch is reachable only if a caller passes `fallbackLanguage: "auto"`
verbatim, which no shipped client does. `normalizeFallbackLanguage()` is correct hardening
of a latent path; it did **not** contribute to the production 422 and was **not** a second
live defect. LUM-0153 has been amended in place with the correction visible rather than
silently edited.
