# LUM-0271 — The fallback that should rescue a failed meeting answers with a 500

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-01
**Updated:** 2026-09-01
**Issue:** #353
**Landed:**
**Related:** LUM-0270 (the mic-only recording that made these three sessions
produce nothing in the first place)

## Problem

When a live session ends with no transcript, Lumen falls back to batch
transcription of the recorded audio. That fallback is the last thing standing
between a meeting and total loss.

On 2026-09-01 it returned **HTTP 500** three times in a row, from our own API,
within 70 seconds:

```text
[lumen::ipc::pipeline] meeting follow-up error (transcription_unavailable):
  batch proxy http 500 Internal Server Error:
  {"error":"internal","safe":{"code":"INTERNAL-001","category":"internal",
   "userMessage":"Something went wrong on our end. Please report it with this
   code.","action":"report","retryable":false,"correlationId":"…"}}
```

`INTERNAL-001` is `app.ts`'s catch-all `onError` handler. It means an unhandled
exception reached the top of the request, not a refusal the API knows how to
describe. `retryable:false` means the desktop app stops there — three recordings
were left with no transcript and no route to one.

The three sessions were 33 s, 5 s, and 30 s long, and all three had produced
zero live rows for the reason in LUM-0270. So this is the second failure in a
row on the same meetings: the live path heard nobody, and the rescue path
crashed.

## What is known, and what is not

**Known**, from the desktop log:

- Three requests, all 500, all `INTERNAL-001`, each with its own correlation id.
- The desktop side behaved correctly — it detected the empty live transcript,
  attempted the fallback, classified the failure, and recorded
  `transcription_unavailable` in `capture-failures.json`.
- The user had a valid session token; a missing entitlement returns 402/403 and
  is handled separately.

**Not known, and not guessable from here:** what actually threw. The desktop
only sees the sanitized envelope, which is the correct design — the stack stays
server-side. Diagnosing this needs the API's own logs for those correlation ids.

Deliberately not fixed by guessing. The three obvious candidates — a vendor
error not mapped to a safe code, a zero-byte or near-silent upload the provider
rejects, and a multipart body the handler mis-parses — are all plausible, and
shipping a fix for the wrong one would leave the real defect in place while
looking resolved.

## Scope

1. Take the three correlation ids from the owner's desktop log (they are not
   reproduced here — see `~/Library/Logs/app.lumen.desktop/lumen.log`,
   2026-09-01 around 15:44–15:46), read the matching API log lines, and
   identify the throw.
2. Fix it.
3. Whatever it turns out to be, the catch-all is doing too much work here.
   A batch request that fails for a *known* reason should carry a code saying
   so, and near-silent or empty audio in particular should be a described,
   non-alarming outcome rather than an unhandled exception.
4. Reconsider `retryable:false` for this path. A transient server fault on the
   last-resort rescue of a meeting deserves a retry.

## Out of scope

- The reason those three meetings had no live transcript. That is LUM-0270.
- Any change to how the desktop classifies or displays the failure. It behaved
  correctly.

## Acceptance criteria

1. The exception behind those 500s is identified from server logs and named in
   this ticket.
2. It is fixed, with a regression test at the API layer.
3. A batch request that cannot succeed for a known reason returns that reason's
   safe code, not `INTERNAL-001`.
4. Silent or near-silent audio has a described outcome.

## Verification

- API vitest suite, including a new case for the identified cause.
- A local batch request reproducing the original shape returns the described
  error rather than a 500.
