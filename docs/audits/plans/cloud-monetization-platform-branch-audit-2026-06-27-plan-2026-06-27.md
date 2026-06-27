# Implementation Plan: feat/cloud-monetization-platform audit fixes

**Scope slug:** cloud-monetization-platform
**Kind:** implementation plan
**Plan date:** 2026-06-27
**Revision:** r1
**Audit:** [cloud-monetization-platform-branch-audit-2026-06-27.md](../cloud-monetization-platform-branch-audit-2026-06-27.md) @ 2026-06-27
**Audit verdict:** "Ship-blocking issues."
**Plan scope:** All Critical + High findings (12 findings), with selected Medium quick wins that share the same files
**Plan authors:** fugu
**Supersedes:** _none_
**Superseded by:** _none yet_

---

## 1. Executive summary

The branch should land only after the managed SaaS trust boundaries become fail-closed and the desktop behavior matches the signed plan/config it displays. The first implementation slice hardens production auth/config, enforces user revocation, makes Postgres live-session accounting real, blocks fake AI output, applies managed live transcription/speaker settings, fixes the most misleading privacy copy, and exposes all app users to the dashboard.

The larger remaining work is true server-side batch STT proxying and first-run trial activation. Those need separate PRs because they change data-plane upload flow and onboarding UX, but the plan below sequences them after the smaller ship blockers so the branch can stabilize safely.

## 2. Scope & out-of-scope

- **In scope now:** CRIT-1, CRIT-2, HIGH-1, HIGH-3, HIGH-4, HIGH-5, HIGH-8, HIGH-9, HIGH-11, plus MED-7/MED-9 where touched.
- **Planned next PRs:** HIGH-2 atomic reservation, HIGH-6 first-run sign-in/trial, HIGH-7 true batch proxy, HIGH-10 managed-only BYOK removal decision, HIGH-12 subscription-change flow.
- **Out of scope for this plan:** live vendor QA, complete dashboard redesign, Turso-to-Postgres meeting sync consolidation, and organization/seat pooling.

## 3. Constraints & non-goals

- Desktop Rust mirrors shared-contract shapes manually; field names must remain camelCase-compatible.
- Existing local `config.json` files may contain BYOK keys; managed-only cleanup must deserialize old files without leaking or logging secrets.
- Supabase Auth JWT verification is the production auth boundary; static opaque tokens are local-dev only.
- Vendor API keys must not reach the desktop except short-lived Speechmatics tokens until the true batch proxy lands.
- We are not redesigning the speaker engine; this plan only wires managed config into existing thresholds/limits.

## 4. Architecture overview

```text
Supabase JWT -> apps/api authedActive() -> app_user.status gate
                                      -> signed entitlements/config
                                      -> live_session table tracks concurrency
                                      -> provider proxies fail closed if keys missing

Desktop signed cache -> quota preflight + managed Speechmatics config
                     -> live STT handshake uses signed quality/speaker settings
                     -> plan UI shows the same values that runtime uses
```

The API becomes fail-closed in production: no JWKS, no signing key, no vendor key means startup failure or route-level 503 rather than dev-token/fake-output behavior. The dashboard user list becomes an app-user view with joined billing/usage state. The desktop consumes signed managed config as the runtime source for live quality, max speakers, and speaker sensitivity.

## 5. Work items

### 5.1 Fail-closed production auth and signing (resolves: CRIT-1, HIGH-8)

- **Findings addressed:** CRIT-1 static dev admin fallback; HIGH-8 ephemeral signing keys.
- **Goal / desired end state:** Production API refuses to start or verify requests unless Supabase JWT verification and signing keys are configured. Dev keeps `tok-admin` only outside production.
- **Approach (chosen):** Update `apps/api/src/auth/verifier.ts` so production with no JWKS returns a verifier that rejects all tokens or throws during dependency build. Update `apps/api/src/server.ts` to throw in production when `LUMEN_SIGNING_PRIVATE_KEY` is absent. Tests in `apps/api/src/auth/verifier.test.ts` pin both dev and prod behavior.
- **Design details:**
  - **Data model changes:** none.
  - **API contract changes:** misconfigured production returns 401 for user/admin routes or fails startup; no successful dev-token auth in production.
  - **Algorithm:** `allowDevStatic = NODE_ENV !== 'production' || LUMEN_ALLOW_DEV_AUTH === '1'`; if no verifiers and production, use `RejectAllAuthVerifier` or throw from `buildDeps`.
  - **Invariants:** `tok-admin` works in local dev; Supabase JWT works when JWKS is configured; no generated prod signing key.
- **Failure modes & idempotency:** startup failure is explicit and recoverable by setting env; no persisted state changes.
- **Observability:** startup error names missing env vars without printing secret values.
- **Test plan:** Vitest unit tests for dev token accepted in dev, rejected in production without JWKS, and static+JWKS accepted only outside production.
- **Rollout:** set required envs before deploy.
- **Effort:** S.
- **Risks & mitigations:** mis-set `NODE_ENV` can preserve dev auth; add setup-guide warning and CI env smoke.

### 5.2 Enforce app-user status and make dashboard user inventory complete (resolves: CRIT-2, HIGH-9)

- **Findings addressed:** CRIT-2 suspend/delete does not block; HIGH-9 `/admin/users` omits app users.
- **Goal / desired end state:** Suspended/deleted users cannot use managed cloud endpoints, and admins can see every app user with status/email plus joined billing/usage.
- **Approach (chosen):** Add status enforcement in `authed()` after `ensureAppUser()`: if an `app_user` row exists and status is not `active`, reject non-admin use. Expand `/admin/users` to start from `listAppUsers()` and join subscriptions/trials/usage. Extend shared contract/admin dashboard types as needed.
- **Design details:**
  - **Data model changes:** none.
  - **API changes:** user routes return 401/403 for suspended users; `/admin/users` rows include app-user status/email.
  - **Algorithm:** list app users, collect user ids, map subscription/trial by user id, compute effective usage and active sessions per row.
  - **Invariants:** admin users with active status keep access; dev non-UUID tokens remain usable in memory mode.
- **Failure modes & idempotency:** status flips are idempotent; old clients see auth/blocked errors they already route through user-facing error mapping.
- **Observability:** audit log already records status changes; add optional warn log for rejected suspended users without PII.
- **Test plan:** API tests: set user suspended then assert `/me/entitlements` and `/session/token` fail; assert `/admin/users` includes an app user without trial/subscription.
- **Rollout:** no migration.
- **Effort:** M.
- **Risks & mitigations:** locking out admin accidentally; keep admin setup docs and allow DB status reset.

### 5.3 Real Postgres live-session accounting (resolves: HIGH-1; partially HIGH-2)

- **Findings addressed:** HIGH-1 no Postgres active sessions; HIGH-2 split count/open race partially remains until `tryOpenSession` lands.
- **Goal / desired end state:** Production active-session counts reflect open live sessions and close on stop.
- **Approach (chosen):** Add `public.live_session` migration and idempotent DDL in `PostgresStore.ensureSchemaPatches()`. Implement `getActiveSessionCount`, `openSession`, and `closeSession`.
- **Design details:**
  - **Data model changes:**
    ```sql
    create table if not exists public.live_session (
      user_id uuid not null references public.app_user(id) on delete cascade,
      session_id text not null,
      opened_at timestamptz not null default now(),
      closed_at timestamptz,
      primary key (user_id, session_id)
    );
    create index if not exists live_session_active_user_idx
      on public.live_session(user_id, opened_at desc) where closed_at is null;
    alter table public.live_session enable row level security;
    create policy live_session_admin_read on public.live_session for select using (public.is_admin());
    ```
  - **Algorithm:** count `closed_at is null`; `openSession` upserts with `closed_at = null`; `closeSession` sets `closed_at = now()`.
  - **Invariants:** close is idempotent; repeated token mint for same `sessionId` keeps one active row.
- **Failure modes & idempotency:** if token mint fails after open in the later atomic design, release the row; current first patch can still open after mint only.
- **Observability:** admin users page active session count becomes meaningful.
- **Test plan:** Postgres integration if available; memory-store parity unit remains.
- **Rollout:** migration is additive and online.
- **Effort:** M.
- **Risks & mitigations:** leaked active rows after crashes; follow-up adds stale-session expiry/heartbeat.

### 5.4 Block fake provider output in production (resolves: HIGH-3)

- **Findings addressed:** HIGH-3 fake LLM completions.
- **Goal / desired end state:** Missing AssemblyAI key fails visibly and actionably; no fake summaries/chats are served to users.
- **Approach (chosen):** Mirror Speechmatics unconfigured handling in `apps/api/src/app.ts` for `/recap` and `/chat`, bypassing only during Vitest.
- **Design details:** no schema changes; route returns `503 { error: 'assemblyai_unconfigured' }`; desktop maps this through `userFacingError`.
- **Failure modes:** users see setup copy rather than fake output.
- **Test plan:** API route test for 503 without key; existing proxy tests with Vitest fakes continue.
- **Effort:** S.
- **Risks:** local dev without key loses fake recaps outside tests; mitigate with docs/dev seed if fake mode is desired behind explicit env.

### 5.5 Wire signed managed STT/speaker config into runtime (resolves: HIGH-4, HIGH-5, MED-9)

- **Findings addressed:** HIGH-4 hard-coded enhanced; HIGH-5 maxSpeakers/speakerThreshold ignored; MED-9 panel hides speaker policy.
- **Goal / desired end state:** The values shown in Plan/Managed Config are the values used in the Speechmatics handshake.
- **Approach (chosen):** Extend `TranscriptionHandle::start_speechmatics` and `SpeechmaticsStreamer` with `speaker_match_threshold` and `max_speakers`; pass managed values from `ipc/transcription.rs` when signed config is present. Replace hard-coded enhanced with the validated `operating_point`. Add UI rows.
- **Design details:**
  - **API/IPC:** internal Rust signature changes only; no Tauri command contract changes.
  - **Algorithm:** `strictness = threshold.clamp(0.6,0.95)`, same remap to 0.30..0.70; `max_speakers = normalize_max_speakers(managed.max_speakers as u32)`.
  - **Invariants:** BYOK behavior keeps local settings; managed mode honors signed config; invalid config still normalizes safely.
- **Failure modes:** missing config falls back to local/default settings; signature-invalid cache is ignored as today.
- **Test plan:** Rust unit for operating point in config builder; add/adjust test asserting standard maps to standard in handshake helper if exposed.
- **Effort:** M.
- **Risks:** standard mode may reduce speaker identifier quality; keep default plan enhanced and monitor diarization feedback.

### 5.6 Correct misleading managed-mode copy (resolves: HIGH-11, quick part of HIGH-10)

- **Findings addressed:** HIGH-11 About copy; part of HIGH-10 messaging confusion.
- **Goal:** Privacy copy accurately describes local-only/BYOK versus managed plan processing.
- **Approach:** Update `AboutPanel` and settings descriptions to say managed plans send audio/transcripts to Lumen cloud/vendor processors for STT/AI, while local recording remains local.
- **Test plan:** visual smoke; no unit needed.
- **Effort:** S.

### 5.7 Add RLS for app_config (resolves: MED-7)

- **Findings addressed:** MED-7.
- **Goal:** Direct Supabase clients cannot read singleton config unless admin/service.
- **Approach:** Add migration `0007_live_session_and_config_rls.sql` (or include in same additive migration as live sessions) enabling RLS on `app_config` with admin read policy.
- **Effort:** S.

### 5.8 Next-slice product work (planned, not first implementation)

- **Findings addressed:** HIGH-6, HIGH-7, HIGH-10, HIGH-12, HIGH-2 full atomicity.
- **Plan:**
  1. **Atomic session reservation:** port method `tryOpenLiveSession` with Postgres transaction/advisory lock.
  2. **First-run cloud onboarding:** shared desktop sign-in component, trial claim, refresh cache, local-only skip.
  3. **True batch proxy:** server accepts upload or pre-signed object, submits/polls Speechmatics, records authoritative usage, returns transcript JSON; desktop no longer uses batch token.
  4. **Managed-only BYOK cleanup:** remove visible key fields in managed release and ignore persisted vendor keys.
  5. **Subscription switch:** replace account “Switch” checkout with Paddle portal/subscription update.
- **Effort:** L overall.

## 6. Alternatives considered

| Decision | Option A | Option B | Pick |
|---|---|---|---|
| Production auth | Reject-all verifier when JWKS absent | Throw at startup | Throw in `buildDeps` for startup, reject-all in lower-level tests; clearer ops failure. |
| User suspension | Enforce centrally in `authed()` | Only alter entitlements | Central gate; avoids missing recap/chat/trial endpoints. |
| Live sessions | Implement existing count/open/close | Redesign atomic port now | Implement table now, atomic port next; reduces immediate production gap with smaller patch. |
| Managed speaker config | Read trusted config inside `speechmatics.rs` | Pass resolved values from IPC | Pass values; keeps Speechmatics streamer free of cache/signature concerns. |

## 7. Cross-cutting concerns

- **Security:** no raw secrets in logs; production must not accept dev tokens or generated signing keys.
- **Logging & PII:** status rejection logs should use user id only if already used in existing audit logs; no email in warn logs.
- **Backwards compatibility:** migrations are additive; desktop command contracts stay stable.
- **Performance:** dashboard user list remains N+1 after the first fix; pagination/bulk query is a later performance PR.
- **Accessibility/theming:** ManagedConfigPanel additions use existing tokenized rows.

## 8. Sequencing & dependencies

1. Fail-closed auth/signing (blocks all cloud trust work).
2. Provider fake-output block (small, independent).
3. User status enforcement + dashboard inventory (depends on auth helper changes).
4. Live-session table/migration (independent but required before concurrency QA).
5. Managed STT/speaker config wiring + copy updates.
6. Run API/desktop targeted tests and full `pnpm test` if time allows.
7. Next PRs: atomic reservation, first-run onboarding, batch proxy, subscription switch.

Candidate PR split: PR1 security fail-closed; PR2 entitlement/user/session DB; PR3 desktop managed config/runtime; PR4 onboarding/batch/billing product flows.

## 9. Migration & rollback

- **Forward:** apply additive migration for `live_session` and `app_config` RLS. Verify with `select count(*) from public.live_session;` and Supabase policy list.
- **Rollback:** code can ignore `live_session`; table can remain. RLS on `app_config` can be loosened by dropping policy/enabling admin-only access through API if direct reads were unexpectedly used.
- **Not rollback-safe:** removing BYOK fields from persisted settings should wait for a dedicated compatibility PR.

## 10. Acceptance criteria

- [ ] `NODE_ENV=production` with no JWKS does not accept `tok-admin`.
- [ ] `NODE_ENV=production` with no signing private key fails before serving traffic.
- [ ] Suspended/deleted app users cannot mint live tokens or fetch usable entitlements.
- [ ] `/admin/users` shows an app user even with no trial/subscription, including status/email.
- [ ] Postgres `getActiveSessionCount` reflects open/closed rows.
- [ ] `/recap` and `/chat` return actionable 503 when AssemblyAI is missing outside Vitest.
- [ ] Managed `liveAccuracy=standard` reaches Speechmatics as `operating_point=standard`.
- [ ] Managed `maxSpeakers` and `speakerThreshold` reach `speaker_diarization_config`.
- [ ] About/settings copy no longer claims vendors only receive data when the user configures API keys.

## 11. Open questions

- Should production ever allow `LUMEN_ALLOW_DEV_AUTH=1` for emergency access? If yes, require an additional explicit random admin token and loud startup warning.
- Should suspended admin users retain dashboard access to unsuspend themselves? Current plan blocks all suspended users.
- What provider-side shape should true batch proxy use: direct multipart upload through API or object-storage handoff? This affects cost, latency, and API memory limits.

## 12. Follow-ups

- Full dashboard UX pass with pagination, route-level loading, empty/error states, and cancellation.
- Landing OAuth parity and explicit sign-in/create-account modes.
- Usage ingest per-event ack IDs and transactional rollup update.
- Paddle webhook first-writer transaction and DLQ/error state.
