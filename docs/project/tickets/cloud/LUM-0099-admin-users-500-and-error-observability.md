# LUM-0099 — `/admin/users` HTTP 500 + un-logged 500 causes (error observability)

**Status:** In Progress — two fixes landed (iter 34); awaiting owner confirmation of the exact trigger
**Track:** cloud (apps/api)
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-13
**Related:** LUM-0060 (safe-error envelope + report flow), LUM-0022 (access log), LUM-0013 (admin users
list), `apps/api/src/app.ts`, `apps/api/src/observability/error-log.ts`

## Symptom (owner report, 2026-07-13)

Dashboard shows `/admin/users HTTP 500`.

## Root cause (investigation)

Reproduced the endpoint locally (memory store + dev seed) — it returns **200** with no params, so the
happy path is sound. Two real defects were found:

1. **Every 500 was undiagnosable (the actual blocker).** `app.onError` mapped uncaught throws to a safe,
   stack-free client response (correct — LUM-0060) but **ignored the error itself** (`_err`), and the
   access log records only routing metadata. So the *cause* of any 500 — including this one — was
   **swallowed**: nothing server-side recorded the message/stack. This is why the 500 is opaque.

2. **Latent NPE in the users search filter.** `app.get('/admin/users')` filtered with
   `appUser?.email.toLowerCase()` — the optional chain guards `appUser`, **not** a null `email`. The
   `email` field is nullable in practice (a Postgres row can violate the `email` contract — OAuth/phone
   users; the endpoint's own output uses `appUser?.email ?? null`). When a search query `q` is present
   and matches no `userId`, the `||` chain evaluates the email branch → `null.toLowerCase()` → **throw →
   500**. The dev seed's users have no appUser row (so `?.` short-circuits), which is why it didn't
   reproduce locally; real data with a null-email appUser + any non-matching search 500s.

## Fixes (iter 34)

1. **Error observability** — new `observability/error-log.ts` (`ErrorLogEntry`/`ErrorLogSink`/
   `describeError`/`defaultErrorLogSink` → structured `t:"api.error"` line to stderr) wired as an
   injectable `errorLogSink` on `AppDeps`; `app.onError` now logs `{requestId, method, path, message,
   stack}` before returning the unchanged safe client response. Every 500 now leaves a diagnosable
   server-side trail joined by request id.
2. **NPE hardening** — the filter now guards the null email:
   `(appUser?.email?.toLowerCase().includes(q) ?? false)` (and the same `?? false` on the status branch).

## Tests
- Extended the LUM-0060 safe-500 test: asserts `errorLogSink` receives the real message (the fake secret)
  + a stack, while the client response stays stack-free.
- New: `/admin/users?q=<no-match>` with a null-email appUser returns **200** (was 500).
- Full api suite green (254).

## Acceptance
- [x] 500 causes are logged server-side (observability).
- [x] `/admin/users` search does not 500 on null-email users.
- [ ] **Owner:** confirm the 500 is gone. If it recurs on plain load (no search), grab the new
  `t:"api.error"` server log line (message + path + requestId) — it now names the exact cause.

## Note
If the owner's 500 was on the *initial* load (no `q`), the NPE fix doesn't cover that specific path — but
the observability fix will now surface its true cause in the API log for a targeted follow-up.
