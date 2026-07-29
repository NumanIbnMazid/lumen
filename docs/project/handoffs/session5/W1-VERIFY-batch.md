
---

# W1 ADVERSARIAL VERIFICATION of LUM-0153 — part 3 (live API, and a P0 the fix reintroduces)

> **Timing note, and it matters.** Between my first and second probe run (04:41 → 04:47) a
> concurrent agent edited `apps/api/src/app.ts` and landed a `vendorLanguage` change
> (`app.ts:1185`: `resolvedLanguage.source === 'fallback' ? 'auto' : effectiveLanguage`) that
> fixes NEW DEFECT 1 in part 2. Everything below was measured against the working tree **with**
> that change. It converts a previously-dead code branch into the default path for every user,
> and that is how the P0 below became reachable.

---

## ATTACK 4 — the poll and transcript-fetch stages, live. → **CONFIRMED (they work)**

Ran a real job end to end: `.qa-fixtures/audio/1781120571.clip.wav` trimmed to 3.0 s
(`ffmpeg -t 3 -ac 1 -ar 16000`), submitted to `https://eu1.asr.api.speechmatics.com/v2`,
polled to terminal, transcript fetched, job deleted. Key read from `.env` programmatically and
redacted from all output; it was never printed or written anywhere.

```
SUBMIT -> 201 {"id":"knrgde0dlw"}
POLL RAW (first) -> 200 {"job":{"config":{…},"created_at":"…","data_name":"session.wav","duration":3,"id":"knrgde0dlw","status":"running"}}
POLL RAW (terminal) -> {"job":{…,"status":"done"}}
STATUS VOCABULARY OBSERVED: ["running","done"] terminal= done
TRANSCRIPT -> 200 bytes= 2125
TOP-LEVEL KEYS: ["format","job","metadata","results"]
distinct result.type: ["word","punctuation"]
alternatives[0] keys of first: ["confidence","content","language","speaker"]
has result-level start_time on first: true
DELETE -> 200
```

- `detail.job?.status ?? detail.status` — **correct**: status really is nested under `job`.
- Terminal set `done|completed|finished` — `done` is what the vendor sends. `completed`/`finished`
  are dead but harmless.
- Failure set `failed|rejected` — `rejected` is real (vendor docs). Not observed live; I could
  not force it, because a bad `data_file` is rejected **at submit** with 400, not asynchronously:
  `400 {"code":400,"detail":"data_file is too small for valid audio, size: 35, …","error":"Malformed request"}`.
- `GET /jobs/{id}/transcript?format=json-v2` — **correct**, 200, shape as the code expects.
- `DELETE` on a running job → `423 Resource Locked` (`"To delete running job provide 'force=true'"`),
  and a `GET` after that still reports `status: running`. No `deleted` status observed.

**Residual gap, unchanged:** `expired` is a documented Speechmatics status and is in **neither**
the terminal nor the failure set in `batch.ts:136-139`. A job in an unhandled status makes the
loop spin for the full `maxWaitMs` (60 min at 900 ms ⇒ ~4,000 polls) before throwing "timed out".
Low likelihood, ugly failure mode. Suggested hardening: treat any status outside a known
in-progress allow-list (`running`, `queued`) as terminal-failure rather than "keep polling".

---

## ATTACK 5 — Is `'auto'` ever legitimate for `default_language`? → **CONFIRMED (it is not)**

The vendor's validator rejects it, and I reproduced the same validator answering on a sibling
value (below). The error family is identical to the orchestrator's ARM C. No caller intentionally
passes `auto`; `normalizeFallbackLanguage` mapping `auto ⇒ en` is right.

---

## 🔴 NEW DEFECT 2 (P0) — `default_language` rejects **`bn`** and **`zh`**; the new test suite asserts the rejected value as correct

This is the finding that matters. **It is worse than the 422 that was fixed**, because it is
green in CI, blessed by the new test file, and it kills exactly the same feature for a subset of
users — while the ticket declares the area verified.

**Live evidence.** Submitted the *exact* config `apps/api` now builds for the default desktop
input, varying only `default_language`:

```
[ARM1 auto+LID(en)] SUBMIT -> 201 {"id":"mimvoavmoc"}   … status done, transcript 200
[ARM2 auto+LID(bn)] SUBMIT -> 400 {"code":400,"detail":"Job config JSON is invalid. Error: default_language bn is not supported for language identification","error":"Job rejected"}
```

Then a zero-cost sweep of every value the desktop's two recap-language dropdowns can write.
(Config validation runs **before** the audio-size check, so a 35-byte `data_file` asks
"is this language accepted?" without ever creating a billable job — every request below is a 400
and no job was created.)

```
en   400   ACCEPTED (config ok)
es   400   ACCEPTED (config ok)
fr   400   ACCEPTED (config ok)
de   400   ACCEPTED (config ok)
bn   400   REJECTED (config)        <-- Bengali
hi   400   ACCEPTED (config ok)
ja   400   ACCEPTED (config ok)
zh   400   REJECTED (config)        <-- Chinese
pt   400   ACCEPTED (config ok)
ar   400   ACCEPTED (config ok)
ru   400   ACCEPTED (config ok)
```

**Reachability.** `default_language` comes from `fallbackLanguage`, which the desktop sets from
`settings.summary_output_language` (`post_meeting.rs:629` managed, `:676` direct). Both writers
offer `bn` and `zh`: `apps/desktop/src/pages/Settings.tsx:1197,1200` and
`apps/desktop/src/components/RecordingInputControls.tsx:52-64`. With the concurrent
`vendorLanguage` change, `transcription_language = "auto"` (**the shipped default**,
`ipc/settings.rs:739`) now always emits `language_identification_config`. So:

> **A user with recap language = বাংলা or 中文 and transcription language on the default "auto"
> gets `HTTP 400 Job rejected` on every managed batch transcription — the automatic post-meeting
> run *and* the "Transcribe from saved audio" recovery control.** Same blast radius as LUM-0153,
> different field.

**The new test suite actively certifies the broken value.** `apps/api/src/providers/batch.test.ts:234-247`:

```ts
it('adds language identification with a fallback when the language is auto', async () => {
  expect(await configOf(req({ language: 'auto', fallbackLanguage: 'bn' }))).toEqual({
    …
    language_identification_config: { low_confidence_action: 'allow', default_language: 'bn' },
  });
});
```

Green, 30/30. It encodes a config the live vendor answers 400 to. This is precisely the failure
the ticket itself diagnoses — *"a fake that cannot fail the way the real vendor fails is not
coverage of the integration"* — reproduced inside the fix that was written to cure it.

**`apps/desktop/src-tauri/src/speechmatics_batch.rs` has the same bug, and has had it since
LUM-0042.** `build_transcription_job_config` (`:112-140`) puts `normalize_language_tag(fallback)`
straight into `default_language`, fed from `summary_output_language` at `post_meeting.rs:676`.
The ticket's **"NOT affected — checked, do not re-investigate"** (claim 5) is therefore true only
for the multipart-shape defect and **wrong as a general statement** — and worded so as to stop
anyone looking. That instruction should be withdrawn.

**Proposed diff (NOT applied).** Constrain `default_language` to the LID-supported set instead of
trusting the recap language:

```diff
--- a/apps/api/src/providers/batch.ts
+++ b/apps/api/src/providers/batch.ts
@@
+/**
+ * Speechmatics' language identification accepts only a subset of its ASR languages as
+ * `language_identification_config.default_language`. Verified live 2026-07-29 against
+ * eu1: `bn` and `zh` are REJECTED —
+ *   400 {"code":400,"detail":"Job config JSON is invalid. Error: default_language bn is
+ *        not supported for language identification","error":"Job rejected"}
+ * `fallbackLanguage` is the user's RECAP language (a dropdown that offers bn and zh), so
+ * it must never be passed through unchecked. Unsupported => `en`, which downgrades LID
+ * accuracy rather than failing the whole job.
+ */
+const LID_DEFAULT_LANGUAGES = new Set([
+  'en', 'es', 'fr', 'de', 'hi', 'ja', 'pt', 'ar', 'ru',
+]);
+
 function normalizeFallbackLanguage(fallbackLanguage: string): string {
-  const trimmed = fallbackLanguage.trim();
-  return trimmed && trimmed !== 'auto' ? trimmed : 'en';
+  const trimmed = fallbackLanguage.trim().toLowerCase();
+  return LID_DEFAULT_LANGUAGES.has(trimmed) ? trimmed : 'en';
 }
```

and the mirrored change in `speechmatics_batch.rs`. **The allow-list above is only the 11 values
the Lumen UI can produce** — before shipping it, enumerate the vendor's full supported set from
their documentation or by extending the zero-cost oracle
(scratchpad `lid-langs.mjs`), otherwise a future dropdown entry silently degrades to `en`.
`batch.test.ts:234-247` must be changed from `'bn'` to a supported code, and a new test added
asserting `bn`/`zh` are coerced to `en`.

---

## 🔴 NEW DEFECT 3 (P2) — detected language is never persisted: the code reads `detected_language`, the vendor sends `predicted_language`

Live payload from the LID job (ARM1):

```
ARM1 metadata keys: ["created_at","language_identification","language_identification_config",
                     "language_pack_info","orchestrator_version","transcription_config","type"]
ARM1 metadata.language_identification = {"predicted_language":"en"}
```

`apps/desktop/src-tauri/src/speechmatics_batch.rs:493-508` looks only at
`/metadata/language_identification/detected_language`,
`/metadata/language_identification/language`, and
`/job/metadata/language_identification/detected_language`. **None matches `predicted_language`.**

Consequences, both silent: `meta_lang` is always `None`, so (a) LUM-0054's
"persist the language auto-detection resolved to" (`:607-617`) never fires, and (b)
`default_for_segments` falls back to the recap language, so every segment is tagged with the
recap language regardless of what LID actually predicted. This was invisible before because the
managed path never ran LID; the concurrent `vendorLanguage` change makes it live.

```diff
--- a/apps/desktop/src-tauri/src/speechmatics_batch.rs
+++ b/apps/desktop/src-tauri/src/speechmatics_batch.rs
@@ fn predominant_language_from_transcript_root
     let try_paths = [
+        // Verified live 2026-07-29: json-v2 emits
+        //   "metadata":{"language_identification":{"predicted_language":"en"}}
+        "/metadata/language_identification/predicted_language",
         "/metadata/language_identification/detected_language",
         "/metadata/language_identification/language",
+        "/job/metadata/language_identification/predicted_language",
         "/job/metadata/language_identification/detected_language",
     ];
```

---

## NEW DEFECT 4 (P3, pre-existing) — punctuation is spaced out in persisted batch transcripts

I replayed the **real** json-v2 payload through a faithful port of
`collect_words_from_results` (`speechmatics_batch.rs:406`) + `words_to_segments` (`:511`):

```
RAW tokens: ["And",",","um","uh","."]
SEGMENTS the desktop would persist:
   [600,2640,"And , um uh .","S1","en"]
```

`collect_words_from_results` does not filter on `result.type`, so `type:"punctuation"` tokens
become words, and `words_to_segments` joins every token with a space. The repo's own QA adapter
gets this right (`scripts/transcription-qa/adapters.mjs:334-338`: filters `type === 'word'`, then
`.replace(/\s+([.,!?])/g,'$1')`). Pre-existing, affects both batch paths, cosmetic but visible in
every batch transcript. Separate ticket.

---

## ATTACK 6 — Did the fix break anything? Is `language.test.ts` also fake-only? → **CONFIRMED fake-only; the `language.ts` fix has ZERO coverage**

`apps/api/src/providers/language.test.ts` has 8 tests and **does not mention
`HttpSpeechmaticsLanguageDetector`, `FormData`, or `fetch` at all** — it covers only the pure
`summarizeSpeechmaticsLanguages`. So:

- it would not have caught the original Blob bug, and
- it does not guard the fix. Revert `language.ts:125` to a `Blob` and **nothing goes red.**

The "38 passed (38)" figure in the handoff is 30 batch + 8 language, and **none of the 8 touch
the changed line**. Ticket criterion *"[x] The same defect in `language.ts` is fixed"* is
satisfied in code and unsatisfied in coverage — the same "zero coverage on the failure path"
condition that caused LUM-0153. Needs a `language.test.ts` wire-bytes test mirroring
`batch.test.ts`'s.

---

## ATTACK 7 — Are there MORE Blob-as-config instances? → **CONFIRMED: there is no fourth**

Swept `apps/`, `packages/`, `scripts/` and the Rust tree (excluding `node_modules`, `dist`,
`target`) for `new Blob(` / `new File(` / `FormData`. Every remaining multipart construction is
correct:

- `scripts/transcription-qa/adapters.mjs:308-313` — `form.append('config', JSON.stringify(config))`, already a string field.
- `apps/desktop/src-tauri/src/speechmatics_batch.rs:79-101` — hand-built RFC 7578, `config` with no `filename`.
- `apps/desktop/src-tauri/src/cloud/api_client.rs:412-456` — hand-built, scalar fields with no `filename`, only `audio` carries one.
- Remaining `new Blob(...)` hits are browser file downloads / audio playback, not requests.

The orchestrator's "three instances" is complete for this defect class. Confirmed.

---

## ATTACK 8 — Verification-run claims → **PARTLY REFUTED (drifted, both green)**

`pnpm exec vitest run --project api`, read from the summary line:

```
 Test Files  43 passed (43)
      Tests  355 passed (355)
```

Not the claimed `42 / 348` — the tree has grown under concurrent agents. Both green; the claim
was true when written and is now stale. Note what stayed green: `app.test.ts` (117 tests) passes
both **before and after** another agent inverted the vendor-facing language from `en` to `auto`
at `app.ts:1185`. **No test in the repo asserts what language is actually sent to the vendor** —
which is why NEW DEFECT 1 lived and why NEW DEFECT 2 could be introduced without a single red.

---

# VERDICT SUMMARY

| # | Claim | Verdict |
|---|---|---|
| 1 | `config` as Blob ⇒ file part ⇒ 422/602; fix is `JSON.stringify` | **CONFIRMED** — could not break it |
| 2 | Verified live: pre-fix 422, fixed 201 | **CONFIRMED** — I reproduced 201 + full done/transcript |
| 3 | Blank `fallbackLanguage` ⇒ `default_language:"auto"` ⇒ 400 | **PARTLY REFUTED** — blank is impossible; only literal `"auto"` reaches it, and no client sends it. Fix correct, severity overstated |
| 4 | Third instance in `language.ts` fixed | **CONFIRMED in code, REFUTED as verified** — zero test coverage; reverting it turns nothing red |
| 5 | Rust batch path unaffected, do not re-investigate | **PARTLY REFUTED** — unaffected by *this* defect, but carries NEW DEFECT 2 and NEW DEFECT 3. Withdraw the "do not re-investigate" |
| 6 | 30 tests on wire bytes; reverting turns 21/30 red | **PARTLY REFUTED** — 21 is real but 19 are one cascade; **2** are independent detections, and the flagship test's own assertion never executes on the defective code |
| 7 | 348/42 green, typecheck 14/14, biome clean | **PARTLY REFUTED** — now 355/43 green (drift, not error); no test anywhere asserts the vendor-facing language |

**What I could not break:** the core diagnosis and the core fix. `new Response(form)` is
byte-identical to the socket, `Blob ⇒ filename="blob"`, the vendor rejects it, the string field
is accepted, and the full submit → poll → transcript path works live. That part is solid and I
tried hard.

**What must not ship as-is:** NEW DEFECT 2. Bengali and Chinese recap users are 400ed on every
managed batch transcription under default settings, the regression is *asserted as correct* by
the very test file added to prevent this class of bug, and the ticket tells the next engineer not
to look at the Rust file that has the same flaw. LUM-0153 should not close, and its
"NOT affected — do not re-investigate" line should be struck.

_All experiments in scratchpad: `wire-fidelity.mjs`, `mut/`, `mut2/`, `probe/route.test.ts`,
`live-e2e.mjs`, `live-e2e2.mjs`, `lid-langs.mjs`. No production source was edited. No API key was
printed, copied, or written to any file. Jobs created: 4 × ~3 s; 2 deleted 200, 1 deleted 200,
1 returned 423 (already running) and expires on its own._
