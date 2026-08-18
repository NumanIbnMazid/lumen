# LUM-0099 — `/admin/users` HTTP 500 + un-logged 500 causes (error observability)

**Status:** In Review — live Postgres count query and pool crash path fixed
**Track:** cloud (apps/api)
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-13
**Issue:** #216
**Landed:** commits db1be0e, 2b53755, 26c13a9, aea000b (merged to `main`)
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

## Update — owner reports the 500 STILL recurs (iter 37)

Confirmed the endpoint is fine on the **memory** store (200). The owner runs cloud work → almost certainly
the **Postgres** backend (`LUMEN_DATABASE_URL` set), which the local memory repro can't exercise. Traced
the Postgres `/admin/users` path: the per-user `resolveEffectiveUsage` → `getUsageRollup` →
`aggregateUsageFromEvents` runs `select … in_tokens, out_tokens from usage_event`, and **`ensureSchemaPatches`
does NOT patch those columns**. A DB created before the token columns were added throws `column "in_tokens"
does not exist` inside the per-user map → the whole `Promise.all` rejects → **500 for the entire list**.

**Resilience fix (iter 37):** the per-user block now wraps `resolveEffectiveUsage` in try/catch — on failure
that ONE row degrades to zeroed usage and the cause is logged via `errorLogSink` (`api.error`, tagged with
the userId), so the admin list still loads and the failing account/column is named. One bad row can no
longer 500 the whole admin view. Test: a store whose `getUsageRollup` throws a column error → endpoint
returns 200 with that user zeroed + the cause logged. Full api suite green (255).

**Durable fix landed (iter 40, commit `aea000b`):** added idempotent `add column if not exists` patches to
`ensureSchemaPatches` for the five `usage_event` columns the read path selects by name — `billable_seconds`,
`in_tokens`, `out_tokens`, `est_cost_usd`, `metadata` (one statement per column, mirroring the proven
`app_user`/`app_config` patches; nullable, no backfill → strict no-op when present). A migration-lagged DB
now self-heals on the next API connect, so the affected users' usage is ACCURATE (not degraded-to-zero).
Caveat: could not validate against a live Postgres from here (docker daemon unavailable) — the DDL is
character-for-character the same form as the existing proven patches. If the owner's `t:"api.error"` line
names a column OUTSIDE `usage_event`, add that one too (same pattern).

**Still helpful from the owner:** confirm the list loads after pull+restart; if any user still shows zeroed
usage, paste the `t:"api.error"` line so any remaining non-usage_event column can be patched.

## Note
If the owner's 500 was on the *initial* load (no `q`), the NPE fix alone didn't cover it — the iter-37
per-user resilience + the observability line do.

### 2026-07-14 live dashboard finding

The vendor-routing QA session repeatedly logged the remaining Postgres cause while `/admin/users`
degraded to HTTP 200 as designed: `getActiveSessionCounts` fails with
`operator does not exist: uuid = text`. The query compares `live_session.user_id` (UUID in this
database) with `$1::text[]`. Resilience prevents a page-wide 500, but active-session counts are
missing. Fix the query/schema cast and add a Postgres integration regression before closing this
ticket.

### 2026-07-14 live Postgres verification

The live failure was reproduced and fixed. `getActiveSessionCounts` now binds
the filtered UUID user ids as `$1::uuid[]` instead of `$1::text[]`; the real
Postgres-backed `/admin/users` response returned both users with
`activeSessions: 0` and no degraded count error. The same replay uncovered an
independent process-kill path: `pg.Pool` idle-client network errors had no pool
listener, so Node treated a transient `EADDRNOTAVAIL` as an unhandled event and
terminated the API during recording. The pool now logs a sanitized code/message
and remains alive. API typecheck plus focused database tests are green; release
deployment remains outside this local verification.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
