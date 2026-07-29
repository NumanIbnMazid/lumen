# LUM-0158 — Managed batch silently transcribes in the recap language instead of detecting it

**Status:** In Progress
<!-- Not In Review: uncommitted working-tree change (LUM-0147). -->
**Landed:** <pending>
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #199
**Related:** LUM-0051, LUM-0043, LUM-0153, LUM-0151

## Problem

On the managed batch path, a meeting in any language other than the user's **recap
output language** was transcribed as that recap language, with full confidence and no
error. Under the product's shipped defaults this is every `auto` session.

Found by the adversarial verifier assigned to refute LUM-0153. It is a **worse** defect
than the 422 that ticket fixed: a 422 fails loudly and the user retries, whereas this
returns a complete, confident, wrong-language transcript that the user only discovers
after the meeting — which is unrepeatable.

### Mechanism

`apps/api/src/app.ts` `POST /transcribe/batch` computed one language and used it for
two unrelated purposes:

```ts
const effectiveLanguage = resolveEffectiveLanguage({ declared, detected, fallback }).language;
// ...used for routing selectors AND attribution AND the vendor request
```

`resolveEffectiveLanguage` (`packages/ai-providers/src/language.ts`) must always return
a concrete tag, so under `auto` with no confident detection it returns the **fallback**.
And `deps.languageDetector` is `undefined` unless an operator sets
`LUMEN_LANGUAGE_DETECT` (`apps/api/src/server.ts:70-74`) — so on the shipped
configuration there is never a detection.

The desktop fills those two fields from settings
(`apps/desktop/src-tauri/src/post_meeting.rs:627-643`):

| field | source | default |
| --- | --- | --- |
| `language` | `settings.transcription_language` | **`auto`** (`ipc/settings.rs:739-740`) |
| `fallbackLanguage` | `settings.summary_output_language` | **`en`** (`ipc/settings.rs:733`) |

So the job that reached Speechmatics under stock settings was:

```json
{"type":"transcription","transcription_config":{"language":"en","operating_point":"enhanced","diarization":"speaker"}}
```

No `language: "auto"`, no `language_identification_config`. **Speechmatics was never
asked to identify the language.** The `fallbackLanguage` field is the *recap output*
language — a summary-formatting preference — and it was silently promoted into the ASR
language.

### The asymmetry that proves it is a defect, not a design choice

The desktop-direct (BYO-key) path does the opposite, correctly
(`apps/desktop/src-tauri/src/speechmatics_batch.rs:112-140`):

```rust
let auto = raw.is_empty() || raw.eq_ignore_ascii_case("auto");
if auto { json!({ …"language": "auto"…, "language_identification_config": {
    "low_confidence_action": "allow", "default_language": fallback } }) }
```

Direct path: `auto` ⇒ vendor language identification, recap language only as a *default*.
Managed path: `auto` ⇒ recap language as the **ASR language**, identification never
requested. Same product, same user setting, two behaviours — and the managed path is the
one every release-build user is on.

A side effect: the entire `language_identification_config` branch of `buildJobConfig` was
**unreachable** from the API path, which is why nothing ever exercised it.

## Fix

`apps/api/src/app.ts` — separate the routing/attribution language from the vendor
request language:

```ts
const vendorLanguage = resolvedLanguage.source === 'fallback' ? 'auto' : effectiveLanguage;
```

`source` is already returned by `resolveEffectiveLanguage` (`manual` / `detected` /
`fallback`), so no new inference is introduced:

- `manual` — the user pinned a language ⇒ send it.
- `detected` — a *confident* detection ⇒ send it; asking the vendor to re-identify would
  discard an answer already paid for.
- `fallback` — user asked for auto and we never got a confident answer ⇒ send `auto` and
  let the vendor identify, with the fallback as `default_language`.

Applied to **both** submit paths — the direct `deps.batch.transcribe` call and the
`SpeechmaticsBatchAdapter` capability path. Fixing only one is the exact shape of bug
this project keeps hitting.

Routing (`resolveVendorChain`) and usage attribution keep using `effectiveLanguage`,
which is what they need.

## Evidence

**Tier: live third-party API + route-level tests.**

- The exact config the fixed default path now produces was submitted to the real
  Speechmatics API and **accepted, HTTP 201**:
  `{"type":"transcription","transcription_config":{"language":"auto","operating_point":"enhanced","diarization":"speaker"},"language_identification_config":{"low_confidence_action":"allow","default_language":"en"}}`
- `apps/api/src/batch-language.test.ts` — **new**, 5 tests asserting on the request the
  transcriber actually receives (the HTTP response is identical either way, which is why
  nothing caught this).
- Mutation check: reverting the fix to `const vendorLanguage = effectiveLanguage;` turns
  **3 of 5 red**, and the 2 that stay green are precisely the cases that must not change
  (manual language, confident detection). The suite discriminates rather than just failing.
- Full API suite: `Test Files 43 passed (43)`, `Tests 355 passed (355)`.

## Acceptance criteria

- [x] Under stock settings (`auto` + no detector) the vendor request carries
      `language: "auto"` and a `language_identification_config`.
- [x] A manually pinned language is still sent verbatim.
- [x] A confident detection is still preferred over `auto`.
- [x] Both the direct and the capability-routed submit paths are covered.
- [x] The resulting config is accepted by the live Speechmatics API.
- [ ] **A real non-English meeting is transcribed in its own language end to end.**
      NOT met — this is the criterion that proves the user-visible fix. The owner's real
      meetings are available decrypted for exactly this test.
- [x] Confirm the same defect does not exist on the **live** (streaming) managed path.
      **It does not.** `resolveEffectiveLanguage` has exactly one caller in the whole
      repository — `apps/api/src/app.ts:1170`, the batch route — so the collapse-to-
      fallback mechanism is batch-only. Independently, the live path explicitly asks for
      identification: Soniox is provisioned with `enable_language_identification: true`
      (`apps/api/src/relay/live-relay.ts:830`) and the ElevenLabs realtime URL carries
      `include_language_detection=true` (`providers/live-provisioning.ts:29`). The
      defect was specific to batch, which is also why it stayed hidden — batch runs
      only after the meeting or on recovery, where nobody is watching.

## Notes

The owner's environment makes this more than theoretical: a previous QA session recorded
"clearing the `bn` language selector" to force a vendor, and his meetings involve
Bengali-speaking participants. If any of his sessions ran through post-meeting batch or
the recovery control under stock settings, they were submitted as English.
