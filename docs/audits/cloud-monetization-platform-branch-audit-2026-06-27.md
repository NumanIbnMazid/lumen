# Audit: feat/cloud-monetization-platform

**Scope slug:** cloud-monetization-platform
**Kind:** branch audit
**Date:** 2026-06-27
**Revision:** r1
**Base:** main @ 3e6af899562f5242617cb1d8a96f3658fc2a7ac2
**Head:** feat/cloud-monetization-platform @ 5388c43454891e0ed88aff934ab7722b0af8e203
**Auditor:** fugu
**Supersedes:** _none_
**Superseded by:** _none yet_
**Related plans:** [cloud-monetization-platform-branch-audit-2026-06-27-plan-2026-06-27.md](./plans/cloud-monetization-platform-branch-audit-2026-06-27-plan-2026-06-27.md)

## Branch intent

This branch converts Lumen from a mostly BYOK local desktop app into a managed SaaS: `apps/api` owns vendor credentials, signs entitlements/config, meters usage, processes Paddle, and exposes admin/user endpoints. It adds `apps/dashboard` for operators, `apps/landing` for pricing/checkout/account, `packages/shared-contracts` and `packages/billing-core` as cross-app sources of truth, and desktop integration for signed plan/config snapshots, managed transcription/recap/chat, quotas, and usage outbox flushing. It also touches recording responsiveness, cloud sync queue behavior, batch transcription cost controls, live transcription quality, speaker identification, and settings/first-run UX.

## Verdict

**Ship-blocking issues.**
The branch has real progress, but production auth can fail open to dev admin tokens, suspended users are not actually blocked, Postgres concurrency is not enforced, production can return fake AI completions, and several brief-promised managed-mode paths are incomplete or inconsistent.

## Counts

| Severity | Count |
|----------|-------|
| Critical | 2 |
| High | 10 |
| Medium | 9 |
| Low | 3 |
| Nit | 0 |
| Total | 24 |

## Findings

### [CRIT-1] Production API falls back to static dev tokens when JWT verification is missing

- **Severity:** Critical
- **Category:** Security
- **Location:** `apps/api/src/auth/verifier.ts:52-63`, `apps/api/src/auth/verifier.ts:38-45`, `apps/dashboard/src/lib/admin-api.ts:29-40`
- **Problem:** `buildAuthVerifier` enables static tokens outside production, but if no verifier is configured it returns `new StaticAuthVerifier(devStaticAuthTokens())` unconditionally. The static map includes `tok-admin`. The dashboard client also defaults its bearer to `tok-admin`.
- **Impact:** A production API deployed without `LUMEN_SUPABASE_JWKS_URL` accepts `Authorization: Bearer tok-admin` for every admin route. That is a complete admin-auth bypass on misconfiguration.
- **Recommendation:** Fail closed in production when JWKS is missing; only allow static tokens in non-production or explicit local-dev mode. Add tests for `NODE_ENV=production` with no JWKS and for `LUMEN_ALLOW_DEV_AUTH=1` behavior.
- **Effort:** S

### [CRIT-2] Admin “suspend/delete user” does not block cloud features

- **Severity:** Critical
- **Category:** Security | Product-Gap
- **Location:** `apps/api/src/app.ts:778-792`, `apps/api/src/services/app-user.ts:17-26`, `apps/api/src/services/entitlements.ts:47-68`, `apps/dashboard/src/pages/UsersPage.tsx:172-181`
- **Problem:** The dashboard claims suspend “Blocks managed cloud features,” but the API only writes `app_user.status`. `authed()` provisions or returns users without checking status, and `buildEntitlement()` ignores `app_user.status`; token mint, recap/chat, usage ingest, trial, and account endpoints continue for suspended/deleted users.
- **Impact:** Operators cannot actually revoke abusive or compromised users. A deleted/suspended user can continue spending STT/LLM quota and receiving signed entitlements until their subscription/trial changes.
- **Recommendation:** Enforce app-user status at the API trust boundary or in entitlement construction. Non-admin routes should reject `suspended`/`deleted` with 403 and a stable reason such as `account_suspended`; tests should cover `/session/token`, `/me/entitlements`, `/recap`, and trial claim.
- **Effort:** S

### [HIGH-1] Postgres backend never tracks active live sessions, so concurrency limits are ineffective

- **Severity:** High
- **Category:** Correctness | DB
- **Location:** `apps/api/src/app.ts:296-311`, `apps/api/src/db/postgres.ts:787-791`, `packages/billing-core/src/quota.ts:40-56`
- **Problem:** `/session/token` asks `getActiveSessionCount()` before minting, but the Postgres implementation always returns `0` and `openSession`/`closeSession` are no-ops. Only the in-memory dev store has session sets.
- **Impact:** In production every plan’s `concurrencyLimit` is bypassed; one account can open unlimited Speechmatics real-time sessions until vendor limits or spend explode.
- **Recommendation:** Add a `live_session` table (or equivalent) with `user_id`, `session_id`, `opened_at`, `closed_at`, indexes on `(user_id, closed_at)`, implement count/open/close, and preferably atomically reserve before token mint or release on mint failure.
- **Effort:** M

### [HIGH-2] Live-session concurrency check and reservation are not atomic

- **Severity:** High
- **Category:** Concurrency
- **Location:** `apps/api/src/app.ts:296-311`, `apps/api/src/db/port.ts:86-89`, `apps/api/src/db/memory.ts:270-280`
- **Problem:** The route does `count -> decision -> mint token -> openSession`. Concurrent requests can all observe the same count below the limit, all mint tokens, then all open. The port has no compare-and-open primitive.
- **Impact:** Even after Postgres starts counting sessions, realistic multi-click or multi-device races can exceed plan/vendor concurrency.
- **Recommendation:** Replace the split port with `tryOpenSession(userId, sessionId, concurrencyLimit)` inside a DB transaction/advisory lock; mint only after reservation, and close/release if minting fails.
- **Effort:** M

### [HIGH-3] Production recap/chat can return fake completions when AssemblyAI is not configured

- **Severity:** High
- **Category:** Correctness | Product-Gap
- **Location:** `apps/api/src/server.ts:25-27`, `apps/api/src/providers/llm.ts:31-42`, `apps/api/src/app.ts:1003-1064`
- **Problem:** `buildDeps` silently uses `FakeLlmGateway` when `LUMEN_ASSEMBLYAI_API_KEY` is missing. Unlike Speechmatics (`speechmaticsUnconfiguredResponse`), `proxyAi` does not block the route when the key is missing.
- **Impact:** Production users can receive `[fake completion for ...]` recaps/chat, while the server records AI usage. This is a broken core flow and undermines trust in recap quality.
- **Recommendation:** Return `503 { error: 'assemblyai_unconfigured' }` outside tests when no AssemblyAI key is present, and map that to actionable desktop copy.
- **Effort:** S

### [HIGH-4] Managed live caption quality is ignored and always sent as enhanced

- **Severity:** High
- **Category:** Brief-Gap | Correctness
- **Location:** `apps/desktop/src-tauri/src/ipc/transcription.rs:88-128`, `apps/desktop/src-tauri/src/transcription/speechmatics.rs:340-350`, `apps/desktop/src-tauri/src/transcription/speechmatics.rs:488-519`, `docs/phase3/04-DESKTOP-INTEGRATION-SPEC.md:50-53`
- **Problem:** The IPC layer resolves `managed.liveAccuracy.value`, and `SpeechmaticsStreamer::new` stores an `operating_point`, but `stream_once` names the parameter `_operating_point` and hard-codes `effective_operating_point = "enhanced"`.
- **Impact:** Admin-managed plans cannot actually choose standard vs enhanced live accuracy/cost. Lower-tier plans may incur enhanced COGS, and users/admins see settings that do not match runtime behavior.
- **Recommendation:** Use the validated `operating_point` in `StartRecognition`; keep enhanced as the default plan value if enrollment quality requires it, but do not ignore signed managed config.
- **Effort:** S

### [HIGH-5] Managed speaker identification settings are displayed in config but not applied at runtime

- **Severity:** High
- **Category:** Cross-layer | Product-Gap
- **Location:** `packages/billing-core/src/config-merge.ts:70-79`, `apps/desktop/src-tauri/src/cloud/types.rs:55-64`, `apps/desktop/src-tauri/src/transcription/speechmatics.rs:443-458`, `apps/desktop/src/components/ManagedConfigPanel.tsx:88-111`
- **Problem:** `EffectiveManagedConfig` includes `maxSpeakers` and `speakerThreshold`, but the live Speechmatics handshake loads local disk settings (`settings.speaker_match_threshold`, `settings.max_speakers`) instead of the signed managed config. The desktop panel also omits those two fields.
- **Impact:** Speaker identification is inconsistent and hard to debug: admins can change values that do not affect live sessions, while users cannot see the actual diarization sensitivity/max-speakers policy being applied.
- **Recommendation:** Pass managed `speakerThreshold` and `maxSpeakers` through `TranscriptionHandle::start_speechmatics` into the handshake, with local settings as BYOK fallback; show them in `ManagedConfigPanel`.
- **Effort:** M

### [HIGH-6] First-run wizard does not complete sign-in or trial activation

- **Severity:** High
- **Category:** UX | Product-Gap | Brief-Gap
- **Location:** `apps/desktop/src/components/FirstRunWizard.tsx:147-180`, `briefs/0025-cloud-monetization-platform.md:55-59`, `docs/phase3/04-DESKTOP-INTEGRATION-SPEC.md:14-22`
- **Problem:** The ready step only tells the user to sign in later under Settings. The brief/spec requires the API-key step to become “sign-in / start-trial → fetch entitlement + config.”
- **Impact:** New managed-mode users finish onboarding without an active plan snapshot, then hit “sign in required” on live captions/recap. This is a high-friction dead end for the new SaaS flow.
- **Recommendation:** Add a first-run cloud account step with OAuth/email entry, trial claim, entitlement/config refresh, and clear fallback to local-only mode.
- **Effort:** L

### [HIGH-7] Batch transcription is not actually proxied through the API

- **Severity:** High
- **Category:** Brief-Gap | Architecture
- **Location:** `apps/api/src/providers/batch.ts:1-30`, `apps/api/src/app.ts:371-400`, `apps/desktop/src-tauri/src/cloud/api_client.rs:191-249`, `apps/desktop/src-tauri/src/post_meeting.rs:296-372`, `docs/phase3/04-DESKTOP-INTEGRATION-SPEC.md:55-58`
- **Problem:** `/transcribe/batch` returns a fake job from `FakeBatchTranscriber`; the desktop calls it as a quota gate, ignores the job, calls `/session/batch-token`, then uploads decrypted audio directly to Speechmatics using a short-lived batch token.
- **Impact:** The branch does not deliver the stated “batch proxy” architecture. Server-side metering cannot recompute actual batch cost from provider responses, data-plane observability is split, and the endpoint contract is misleading.
- **Recommendation:** Either implement true server-side upload/job proxy (preferred per brief) or rename/scope the endpoints as “batch token gate” and update docs/contracts/tests. Do not keep a fake server submit path in production.
- **Effort:** L

### [HIGH-8] API signing keys are generated ephemerally when not configured

- **Severity:** High
- **Category:** Correctness | Build
- **Location:** `apps/api/src/server.ts:13-18`, `apps/desktop/src-tauri/src/cloud/entitlements.rs:87-104`, `docs/guides/09-CLOUD_MONETIZATION_SETUP.md:293-315`
- **Problem:** When `LUMEN_SIGNING_PRIVATE_KEY` is absent, the API generates a new Ed25519 keypair at startup. Desktop verification requires the matching public key baked/provided as `LUMEN_ENTITLEMENT_PUBLIC_KEY`.
- **Impact:** A production misconfiguration signs snapshots that clients cannot verify, and restarts invalidate the key relation. Users see “signature invalid” or no plan/config despite a working subscription.
- **Recommendation:** Fail startup in `NODE_ENV=production` without a configured signing private key/key id. Keep ephemeral keys only for dev scripts that also write the matching desktop env.
- **Effort:** S

### [HIGH-9] User management page omits signed-in users with no trial/subscription

- **Severity:** High
- **Category:** Product-Gap | UX
- **Location:** `apps/api/src/app.ts:605-637`, `apps/api/src/db/port.ts:32-36`, `apps/dashboard/src/pages/UsersPage.tsx:204-223`
- **Problem:** `/admin/users` builds `userIds` only from subscriptions and trial grants. It never calls `listAppUsers()`, even though `ensureAppUser` provisions app users on first authenticated request.
- **Impact:** Operators cannot find, suspend, support, or diagnose users who signed in but have not paid or claimed a trial. The empty state says users appear once Paddle/trial land, which is not adequate for user management.
- **Recommendation:** Base `/admin/users` on `listAppUsers()`, then left-join subscriptions/trials/usage. Include email/status in the response and table.
- **Effort:** M

### [HIGH-10] BYOK secrets remain in desktop settings in managed branch

- **Severity:** High
- **Category:** Brief-Gap | Security
- **Location:** `apps/desktop/src-tauri/src/ipc/settings.rs:195-205`, `apps/desktop/src/hooks/useSettings.tsx:61-67`, `apps/desktop/src/pages/Settings.tsx:145-153`, `apps/desktop/src/pages/Settings.tsx:587-603`, `apps/desktop/src/pages/Settings.tsx:938-955`
- **Problem:** The spec says delete/ignore vendor API key fields and remove inputs. The code hides inputs only when cloud is configured or `VITE_LUMEN_MANAGED_RELEASE` is set; otherwise it still persists Speechmatics/AssemblyAI keys in `config.json`.
- **Impact:** The branch can still ship a client surface that encourages vendor-key storage, conflicting with the SaaS security invariant and confusing managed-vs-BYOK support.
- **Recommendation:** Decide explicitly between “managed-only” and “community BYOK fallback.” For managed builds, strip UI and ignore persisted keys with serde compatibility shims; update About/help copy.
- **Effort:** M

### [HIGH-11] About copy contradicts managed-vendor behavior

- **Severity:** High
- **Category:** UX | Docs
- **Location:** `apps/desktop/src/components/AboutPanel.tsx:35-41`, `apps/desktop/src/pages/Settings.tsx:418-427`
- **Problem:** About says “Cloud vendors only receive data when you configure API keys in Settings,” but managed mode sends audio/transcripts to cloud vendors through the API when the user signs in with a plan.
- **Impact:** This is materially misleading privacy/security copy in the new SaaS model.
- **Recommendation:** Change copy to distinguish local-only/BYOK from managed plan processing, and link to privacy/legal docs.
- **Effort:** S

### [HIGH-12] Existing subscribers can “Switch” plans through a fresh checkout instead of a subscription-change flow

- **Severity:** High
- **Category:** Product-Gap | Billing
- **Location:** `apps/landing/src/pages/AccountPage.tsx:333-369`, `apps/landing/src/lib/api.ts:88-104`, `apps/api/src/services/account.ts:80-135`
- **Problem:** Account plan options render a `Switch` link to `/checkout?plan=...` when a Paddle price exists. That starts a new checkout rather than a portal/subscription update flow.
- **Impact:** Existing customers may create duplicate subscriptions instead of upgrading/downgrading the current one. Billing support and entitlement state become confusing.
- **Recommendation:** Use Paddle portal/update-subscription APIs for existing subscriptions; reserve `/checkout` for first purchase. If not implemented, label as “Contact support”/disabled.
- **Effort:** M

### [MED-1] Admin dashboard refreshes the entire control plane every minute without request cancellation

- **Severity:** Medium
- **Category:** Perf | Concurrency
- **Location:** `apps/dashboard/src/hooks/useAdminData.tsx:30-46`, `apps/dashboard/src/lib/admin-api.ts:143-165`
- **Problem:** The provider starts `reload()` every 60 seconds, each reload fans out to seven endpoints, and there is no `AbortController` or in-flight guard.
- **Impact:** Slow admin APIs can overlap and race stale data into the UI; large user tables make the dashboard feel sluggish and chatty.
- **Recommendation:** Add in-flight dedupe/cancellation, route-level/lazy data loading, and pagination for users/transactions/audit.
- **Effort:** M

### [MED-2] `/admin/users` has N+1 usage/session queries and no pagination

- **Severity:** Medium
- **Category:** Perf | DB
- **Location:** `apps/api/src/app.ts:605-637`, `apps/api/src/db/postgres.ts:460-605`
- **Problem:** For every user id, the route calls `resolveEffectiveUsage()` and `getActiveSessionCount()` separately. It returns all users without `limit`/cursor.
- **Impact:** Admin user management slows super-linearly as the subscriber base grows; each page load can aggregate usage from `usage_event` repeatedly.
- **Recommendation:** Add pagination/search params and a bulk user summary query or cached rollup read path.
- **Effort:** M

### [MED-3] Desktop cloud refresh blocks a Tauri command thread with network and disk work

- **Severity:** Medium
- **Category:** Perf | UX
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_platform.rs:14-24`, `apps/desktop/src-tauri/src/cloud/api_client.rs:94-143`, `apps/desktop/src/hooks/useCloudEntitlements.ts:116-194`
- **Problem:** `cloud_refresh_platform` is a synchronous Tauri command that performs blocking HTTP fetches, signature verification, cache writes, and usage flush. The frontend masks it with minimum-duration feedback, but the Rust command still occupies a sync IPC worker.
- **Impact:** Manual refresh/sign-in can feel slow under poor network, and multiple cloud/sync actions compete for Tauri IPC capacity.
- **Recommendation:** Make cloud refresh async and run blocking reqwest/disk work via `spawn_blocking`, or move the Rust client to async reqwest.
- **Effort:** M

### [MED-4] Usage outbox partial-ack handling assumes server ack order

- **Severity:** Medium
- **Category:** Correctness | Data Integrity
- **Location:** `apps/desktop/src-tauri/src/cloud/usage.rs:347-379`, `apps/api/src/app.ts:407-412`, `apps/api/src/db/postgres.ts:557-605`
- **Problem:** The desktop computes `acked = accepted + duplicates` and keeps `events.into_iter().skip(acked)`. The API returns counts only, not accepted/duplicate IDs, and the DB loop can accept/duplicate rows in any positions.
- **Impact:** On partial success, the client can drop unacked billable events or keep already-acked ones. The comment says partial ack should not happen, but DB/network failures make it possible.
- **Recommendation:** Return per-event results or accepted/duplicate `clientEventId`s; rewrite the outbox by ID set.
- **Effort:** M

### [MED-5] Postgres usage event insert and rollup update are not transactional

- **Severity:** Medium
- **Category:** DB | Data Integrity
- **Location:** `apps/api/src/db/postgres.ts:557-605`, `apps/api/src/db/postgres.ts:476-533`
- **Problem:** Each event insert and rollup update happen as separate statements without a transaction. `getUsageRollup()` later reconciles from events, but entitlement checks immediately after partial failure may see drift.
- **Impact:** A crash or DB error after inserting usage but before updating the rollup can temporarily over-allow quota until a reconciliation read occurs.
- **Recommendation:** Wrap per-batch ingest in a transaction or make entitlement always aggregate from events before enforcement; keep the repair path as defense-in-depth.
- **Effort:** M

### [MED-6] Paddle webhook idempotency check is not transactional

- **Severity:** Medium
- **Category:** Concurrency | Billing
- **Location:** `apps/api/src/app.ts:434-445`, `apps/api/src/db/postgres.ts:919-930`
- **Problem:** The route does `hasProcessedWebhook -> process -> markWebhookProcessed` without a transaction or first-writer insert guard.
- **Impact:** Concurrent Paddle retries can process the same event twice. Many writes are upserts, but side effects/audit/ledger rows are not guaranteed globally atomic.
- **Recommendation:** Insert the webhook id first with `on conflict do nothing returning`, process only if claimed, and transactionally mark processed status/error.
- **Effort:** M

### [MED-7] `app_config` is not protected by RLS in the migration

- **Severity:** Medium
- **Category:** Security | DB
- **Location:** `supabase/migrations/0001_control_plane.sql:138-146`, `supabase/migrations/0001_control_plane.sql:192-207`, `supabase/migrations/0001_control_plane.sql:231-243`
- **Problem:** RLS is enabled for `app_config_override` and other tables, but not for the singleton `app_config` table.
- **Impact:** Depending on Supabase grants, direct anon/auth clients may read admin-managed config internals that were intended to flow only through signed `/me/config`.
- **Recommendation:** Enable RLS on `app_config` and add explicit admin/service read policy or keep all client access through API only.
- **Effort:** S

### [MED-8] Landing checkout conflates sign-in failure with sign-up

- **Severity:** Medium
- **Category:** UX | Product-Gap
- **Location:** `apps/landing/src/pages/CheckoutPage.tsx:110-128`, `apps/landing/src/lib/auth.tsx:68-113`
- **Problem:** `signInOrUp()` attempts password sign-in, then immediately attempts sign-up when sign-in fails. Wrong password for an existing user becomes a sign-up error, and there is no OAuth option on landing.
- **Impact:** Checkout/account creation feels unreliable, especially for users who signed into the desktop with Google/Apple and have no password.
- **Recommendation:** Split explicit “Sign in” vs “Create account” flows, add OAuth parity with desktop/dashboard, and provide password reset.
- **Effort:** M

### [MED-9] Managed config panel hides speaker identification policy

- **Severity:** Medium
- **Category:** UX | Cross-layer
- **Location:** `apps/desktop/src/components/ManagedConfigPanel.tsx:88-111`, `packages/billing-core/src/config-merge.ts:77-78`
- **Problem:** The panel shows region, quality, latency, and models, but not `maxSpeakers` or `speakerThreshold`, even though they are part of signed config.
- **Impact:** Users/admins cannot confirm the effective speaker identification settings while debugging buggy diarization.
- **Recommendation:** Add read-only rows for max speakers and speaker strictness/sensitivity; ensure labels explain effect in plain language.
- **Effort:** S

### [LOW-1] Duplicate migration numbering makes operator application order harder to reason about

- **Severity:** Low
- **Category:** DB | Standards
- **Location:** `supabase/migrations/0002_control_plane_extend.sql:1-9`, `supabase/migrations/0002_plan_revision_paddle_price.sql:1-7`
- **Problem:** Two migrations start with `0002_`. Lexicographic ordering will usually apply them deterministically, but the numbering no longer communicates sequence.
- **Impact:** Operators and future agents can misread which migration is newer; conflict likelihood rises on follow-up migrations.
- **Recommendation:** Renumber the later file in a new migration lineage before public release, or document the ordering if already applied.
- **Effort:** S

### [LOW-2] Trial “device fingerprint” is just resettable localStorage

- **Severity:** Low
- **Category:** Security | Product-Gap
- **Location:** `apps/landing/src/lib/api.ts:39-63`, `apps/api/src/services/trial.ts:19-36`, `briefs/0025-cloud-monetization-platform.md:86-88`
- **Problem:** Trial abuse mitigation relies on a random UUID in browser `localStorage`; clearing site data or using another browser resets it.
- **Impact:** This does not meet the brief’s “device fingerprint + one-per-identity” mitigation for abuse beyond light friction.
- **Recommendation:** Treat this as beta-only; add server-side identity/payment/email verification checks before launch.
- **Effort:** M

### [LOW-3] Cloud sync “Sync now” success message compares stale state

- **Severity:** Low
- **Category:** UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:72-89`
- **Problem:** `onSyncNow` captures `before = summary?.lastSyncedAtUnixMs` and then compares `summary?.lastSyncedAtUnixMs !== before` immediately after invoking the command. The React `summary` value has not reloaded yet.
- **Impact:** Users often see “Sync requested. Will retry…” even when a sync just completed, contributing to the perception that cloud sync is inconsistent.
- **Recommendation:** Call `refreshSyncStatus()`/await a fresh status after the IPC command, then decide the message.
- **Effort:** S

## Out of scope

- Full manual QA of Speechmatics/AssemblyAI/Paddle against live vendor accounts; this audit is static plus local code inspection.
- Full visual design review across every dashboard/landing breakpoint; the findings focus on functional UX gaps and obvious consistency problems.
- Turso meeting-data consolidation into Postgres, explicitly out of scope for brief 0025.

## Positive notes (not counted as findings)

- Shared contracts and billing-core are a strong direction; core plan/quota concepts now have zod schemas and unit coverage.
- The desktop recording path has meaningful responsiveness improvements: transcription kickoff is off-thread, stop is two-phase, and live transcript polling is incremental.
- Usage outbox is durable JSONL and idempotent at the server boundary, which is the right basic shape once partial-ack semantics are tightened.
- The speaker engine has substantially better invariants and tests than earlier direct DB/update approaches.
