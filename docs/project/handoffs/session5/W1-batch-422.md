
---

# SESSION 5 (2026-07-29) — orchestrator #3

## W1 / LUM-0153 — batch transcription 422 against the real Speechmatics API (ORCHESTRATOR, COMPLETE)

**Evidence tier: live third-party API.** For an external contract this outranks native
replay — it is the vendor's own parser answering.

### Root cause, confirmed
`apps/api/src/providers/batch.ts` sent `config` as a `Blob`, which serializes as a
**file** part (`Content-Disposition: form-data; name="config"; filename="blob"`).
Speechmatics reads `config` only from non-file fields, so the part was invisible to it:
`422 {"code":602,"message":"config in formData is required"}`.

### Live probe (real key, 3 s fixture audio, jobs deleted afterwards)

| Arm | Shape | Result |
|---|---|---|
| A | `config` as `Blob` — **the shipped code** | **HTTP 422** `{"code":602,"message":"config in formData is required"}` — reproduces the production error byte for byte |
| B | `config` as plain string field — **the fix** | **HTTP 201** `{"id":"…"}` accepted |
| C | `config` field + `default_language:"auto"` | **HTTP 400** `Job config JSON is invalid. Error: default_language auto is not supported for language identification` |
| D | `language.ts` LID config, fixed shape | **HTTP 201** accepted |

The key was never printed; vendor output is redacted before logging. Probe scripts live
in the session scratchpad, not in the repo.

### Three defects, not one

1. **`batch.ts` `config` as Blob** → 422/602. Breaks BOTH the LUM-0151 recovery control
   AND automatic post-meeting batch, i.e. the entire safety net for live-capture
   failure, on the managed path, for every user.
2. **`batch.ts` `default_language`** — `normalizeLanguage(req.fallbackLanguage) || 'en'`
   could never fall through to `'en'`, because `normalizeLanguage` maps blank → `'auto'`.
   A blank `fallbackLanguage` therefore produced `default_language: "auto"`, which
   **ARM C proves the vendor rejects 400**. Found by the new tests, not by inspection.
   Fixed with a dedicated `normalizeFallbackLanguage()`.
3. **`apps/api/src/providers/language.ts:122`** (LUM-0051 LID) had the identical
   `new Blob(...)` construction. Same fix applied; ARM D confirms the config is accepted.

### NOT affected — checked, do not re-investigate
`apps/desktop/src-tauri/src/speechmatics_batch.rs:79-101` hand-builds RFC 7578 and emits
`config` with **no `filename` parameter** — correct. Its `normalize_language_tag`
(`:103-110`) defaults blank → `"en"`, not `"auto"` — also correct. **The direct desktop
batch path was never broken; only the cloud API proxy was.** That asymmetry is why this
survived: whichever path was exercised by hand historically was the healthy one.

### Coverage — `apps/api/src/providers/batch.test.ts` created (30 tests)
It did not exist. The tests assert on the **serialized multipart wire bytes**
(`new Response(form).text()`, which is what `fetch` itself does), NOT on
`FormData.get()`. `FormData.get()` returns the value either way, so an assertion at that
level passes on the broken code — this is precisely why unit-green never caught it.
The suite embeds a fake submit endpoint reproducing the vendor's real validation rule.

**Mutation check (the gate):** reverting both production fixes turns **21 of 30 tests
red**, including every wire-encoding, config, routing and lifecycle test. With the fixes,
30/30 green. A test suite that does not go red on the original defect is not coverage.

### Verification runs (read from the summary line, not an exit code)
- `vitest run src/providers/batch.test.ts src/providers/language.test.ts` → `Tests 38 passed (38)`
- full API suite → `Test Files 42 passed (42)`, `Tests 348 passed (348)`
- `pnpm typecheck` → `Tasks: 14 successful, 14 total`
- `biome check` on all three changed files → clean

### NOT verified — do not claim these
- The **end-to-end desktop recovery run** has not been repeated since the fix. Last
  session proved the button reaches `retranscribe_meeting` and that the request reaches
  the real Speechmatics API; the submit now succeeds in isolation, but the full
  recover → poll → transcript → persist → render path has not been exercised post-fix.
  This is the criterion that also closes LUM-0151.
- Automatic post-meeting batch on a real zero-transcript session, post-fix.
- Whether the **poll and transcript-fetch** stages have their own contract defects. They
  were never reached in production because the submit always failed first, so they have
  never once run against the real API in this codebase. Now unit-covered, still
  live-unverified. **This is a real residual risk and should be named as such.**

### Process finding for LUM-0147
Every existing test used `FakeBatchTranscriber`, which cannot fail the way the real
vendor fails. A fake that cannot reproduce the vendor's validation is coverage of the
fake, not of the integration. The cheap general fix is what this suite does: make the
fake enforce the vendor's actual contract.

**Files changed:** `apps/api/src/providers/batch.ts`, `apps/api/src/providers/language.ts`,
`apps/api/src/providers/batch.test.ts` (new),
`docs/project/tickets/cloud-platform/LUM-0153-batch-config-sent-as-file-part-rejected-422.md` (new).
