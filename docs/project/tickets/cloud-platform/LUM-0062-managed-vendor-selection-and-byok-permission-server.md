# LUM-0062 — Managed-mode vendor selection (dashboard-driven) + BYO-key permission (server side)

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-09
**Issue:** #102
**Related:** LUM-0061 (vendor routing + live backends — this completes its managed/server half), LUM-0043 (vendor abstraction). Touches `apps/api`, `apps/dashboard`, `packages/shared-contracts`, `apps/desktop/src-tauri/src/cloud` + `src/ipc/transcription.rs`.

## Problem

Owner directive (2026-07-09): **managed mode is the main model** — every user is fully managed; vendor access lives on Lumen's servers. Two things must be server/dashboard-driven, not client- or env-inferred:

1. **Which live STT vendor a managed user runs** (Speechmatics / Soniox / ElevenLabs) is chosen from the dashboard, and the cloud issues that vendor's credential. Today the managed live path (`kick_off_speechmatics` cloud branch) mints a **Speechmatics** token only, so a managed user cannot run Soniox/ElevenLabs regardless of dashboard config.
2. **Bring-your-own-key ("own key") mode is a per-user permission** an admin grants from the dashboard for selected (e.g. testing) users — a standard entitlement flag, never "a key is present in env." Default: everyone managed.

The desktop + contract halves of (2) are DONE (see LUM-0061 / below). What remains is the server: persisting + setting the permission, and the managed vendor-credential issuance for (1).

## Already done (LUM-0061, commit trail on `redesign/phase-2`)

- `EntitlementSnapshot.byokEnabled` (shared-contracts, default false; ed25519-signed so un-self-grantable) + Rust `cloud::types` mirror + `apps/api` entitlement builder threads it (default false).
- Desktop gate: `hideByokKeys = (cloudConfigured || managedRelease) && !entitlement.byokEnabled`.
- Three live streamers implemented + selectable on the BYO path: Speechmatics (default), Soniox (`soniox.rs`), ElevenLabs Scribe v2 (`elevenlabs.rs`), dispatched by `live_transcription_backend`.

## Scope

### In scope

**BYO permission (server):**
- Persist a per-user `byok_enabled` grant (DB column on the user/account record; default false).
- Read it in the entitlement service (`apps/api/src/services/entitlements.ts` `finalize({ byokEnabled })`) so it flows into the signed entitlement.
- Admin/dashboard control to toggle it per user (dashboard admin surface + an admin API endpoint, authz-gated to staff).

**Managed vendor selection (server + desktop):**
- Add the selected live vendor to `EffectiveManagedConfig` (shared-contracts + Rust mirror), e.g. `liveTranscriptionBackend: 'speechmatics' | 'soniox' | 'elevenlabs'`, chosen from the dashboard per plan/user/experiment (reuse the `VendorRoutingPolicy` selectors from LUM-0061 where possible).
- Managed token/credential issuance: the cloud mints/proxies the **chosen vendor's** credential server-side (keys never on the client). Extend the managed session-token response to carry `{ vendor, credential/token, + vendor-specific params }`.
- Desktop managed live path (`ipc/transcription.rs` `kick_off_speechmatics` cloud branch): dispatch to `start_speechmatics` / `start_soniox` / `start_elevenlabs` based on the issued vendor instead of always Speechmatics.
- Cost/usage: attribute managed live minutes to the actual vendor for margin tracking (feeds LUM-0061 economics).

### Out of scope

- The BYO desktop UI + the three streamers themselves (done in LUM-0061).
- Mid-session vendor swap (rejected in LUM-0061).

## Acceptance criteria

- [ ] An admin can grant/revoke a specific user's BYO permission from the dashboard; the change appears in that user's next signed entitlement (`byokEnabled`) and the desktop own-key surfaces appear/disappear accordingly. No env/key-presence path remains.
- [ ] A managed user with the dashboard set to Soniox (or ElevenLabs) runs that vendor for live captions — the cloud issues the vendor credential, the desktop managed path dispatches to it, and the in-app VendorIndicator shows it.
- [ ] Managed users never receive vendor API keys on the client; credentials are server-issued and short-lived.
- [ ] Managed live minutes are attributed to the actual vendor for cost/margin.

## Verification

- [ ] `pnpm --filter @lumen/api test` (entitlement carries byokEnabled; managed token issues chosen vendor).
- [ ] Desktop live test (owner): grant BYO to a test user → own-key UI appears; set managed vendor = Soniox → managed session runs Soniox.

## Risks / edge cases

- A managed vendor switch changes COGS/margin for existing subscribers — run it through LUM-0061 `previewMidSubscriptionImpact` before flipping the default.
- Routing a paid feature (diarization) to a vendor that lacks it (ElevenLabs Scribe realtime has no diarization) must be blocked by entitlement remap, or the plan's speaker feature silently regresses.
- Short-lived credential refresh mid-session must not drop the live socket.

## Notes / updates

- 2026-07-09 — Created from owner directive splitting LUM-0061's server/managed half out. Governing model recorded in agent memory `project_managed_first_byok_permission`. Desktop + contract for BYO permission already landed; this ticket is the server + managed-vendor-credential work.
- 2026-07-09 (later) — **Managed multi-vendor live provisioning built end-to-end** (owner chose full build; design reviewed via /plan-eng-review → `docs/project/redesign/2026-lum-0062-live-provisioning-architecture.md`; decision logged). Commit trail `496f62c..63d57fc`:
  - **Seam:** `apps/api/src/providers/live-provisioning.ts` `provisionLive()` dispatches on registry `authMode` → discriminated `LiveGrant` (`shared-contracts/live-provisioning.ts`). `/session/token` returns the grant; no hardcoded Speechmatics.
  - **Temp-token (direct):** Speechmatics (existing minter, 60s) + ElevenLabs (`POST /v1/single-use-token/realtime_scribe`, 15-min single-use; key server-side). Client connects direct with a short-lived scoped token.
  - **Relay (server-proxy):** `apps/api/src/relay/live-relay.ts` — `/live-relay` WS verifies a 30s single-use ed25519 ticket (JtiGuard replay-refusal), holds `LUMEN_SONIOX_API_KEY`, forwards PCM to Soniox, does vendor-specific segmentation, streams normalized `{t:partial|final|error}` frames back. Pluggable via `openUpstream`. Pre-open PCM buffer bounded (drop-oldest).
  - **Desktop:** `mint_session_token` carries the grant; managed path dispatches → `start_relay` (new vendor-agnostic `relay.rs`) / `start_elevenlabs` (token mode, `ElevenLabsAuth::Token`) / `start_speechmatics` (unchanged). `active_backend` = real vendor → VendorIndicator shows it.
  - **Security (/cso lens):** vendor master key never reaches the client in either arm; ticket is signed + 30s + single-use + bound to userId/sessionId/vendor; client can't choose mode/vendor. Verified.
  - Tests: api 189 (28 files) + shared-contracts 24 + desktop 45 transcription pass; typechecks/`cargo check` clean.
  - **AC status:** [x] BYO grant/revoke from dashboard (done, b4173de) · [x] managed users never receive vendor keys (server-issued token / relay ticket) · [~] managed user runs routed vendor — **code complete, pending owner live test** (real Soniox/ElevenLabs session; relay can't be verified without live audio) · [x] per-vendor minute attribution — landed below.
  - **Remaining:** owner live test; optional `EffectiveManagedConfig.liveTranscriptionBackend` surfacing (routing policy already drives selection). A full `/review` before merge to main is advisable.
- 2026-07-12 — **Managed live-minute cost rollup per vendor landed (1fdba70).** `stop_recording` reads `TranscriptionHandle::active_backend()` *before* `reset_live_stt_session()` clears per-recording state, so the vendor that actually served the session (Speechmatics/Soniox/ElevenLabs) is stamped into the usage-tick's `metadata.vendorId`. Server enrichment (`usage-enrich.ts`) now costs each event against **that vendor's** rate card instead of a hardcoded Speechmatics rate, closing the margin-attribution gap the ticket flagged (previously every managed relay minute was priced as Speechmatics regardless of which vendor actually served it). Added Soniox ($0.12/hr) + ElevenLabs Scribe v2 Realtime ($0.39/hr) rate-card seeds and pricing-reference observations so `rates(vendorId, channel)` resolves for both. billing-core 73 + api 233 green; desktop `usage`/`recording` targeted Rust tests green; `cargo check` + `cargo fmt --check` clean. Only remaining AC item is the owner live test (real Soniox/ElevenLabs session) — not AI-completable.
- 2026-07-14 — Live managed Soniox QA exposed a seed/runtime mismatch: every usage ingest returned
  HTTP 500 with `no rate card for soniox/rt_standard`, and the routing preview independently reported
  four unpriced Soniox SKUs. The claimed Soniox seed does not cover the desktop's emitted
  `rt_standard` channel in the active Postgres catalog. Treat per-vendor attribution as incomplete:
  align the canonical SKU/channel, seed it idempotently, and add an ingest integration test using the
  exact desktop usage event before closing this ticket.
- 2026-07-25 — Soniox provisioning moved from `server-proxy` to `temp-token`.
  The provider now documents a scoped temporary-key API and identifies direct
  streaming as its lowest-latency architecture. `/session/token` mints a
  single-use, 60-second `transcribe_websocket` key with the Lumen session id
  bound for usage attribution; the native desktop Soniox streamer consumes the
  direct grant and signed endpoint policy. The master key stays server-only.
  The existing relay remains a tested fallback with a 3-second hidden-wire cap
  and 60-second lossless PCM queue. This amends, rather than deletes, the
  original relay threat model and rollback path. Owner live verification of the
  direct managed grant remains open under LUM-0090.
- 2026-07-25 — Corrected the direct-grant contract across all three live
  vendors. `/session/token` now checks the selected vendor's own configured key
  instead of unconditionally requiring Speechmatics, ElevenLabs provisioning
  includes timestamp events, and the desktop consumes the grant's `wssUrl`.
  Before a temporary token is attached, the URL is pinned to the selected
  Speechmatics, Soniox, or ElevenLabs host; redirect/mismatched-host tests fail
  closed. Credentialed paced probes completed successfully for all three
  providers.
- 2026-07-28 — A real v61 Speechmatics → v62 ElevenLabs live-route preview
  returned HTTP 200 but falsely required the replaced vendor's
  `batch_enhanced` and `batch_standard` SKUs for the `stt.live` change. It
  consequently reported `rateCardsResolved: false`, put the test plan below
  target and required pricing verification even though both vendors have
  seeded `rt_standard` / `rt_enhanced` cards. Source inspection confirms the
  preview defaults to **all** SKUs owned by `fromVendorId`, without filtering
  them by the changed capability. The API correctly accepted and persisted the
  otherwise valid route, but the operator preview is not decision-grade. Add a
  failing `stt.live` regression, map capabilities to their canonical SKU
  families, and preserve explicit `requiredSkusByCapability` overrides before
  trusting routing-cost comparisons.
- 2026-07-28 — The active isolated managed ElevenLabs desktop leg retains the
  security boundary. `config.json` contains the legacy provider-key field names
  for compatibility, but Speechmatics, Soniox, ElevenLabs, AssemblyAI and
  Hugging Face values are all empty. A content-free marker scan of
  `config.json`, `cloud_platform_cache.json` and the live SQLite database found
  zero bearer/test-token, key-header, single-use-token or common secret-prefix
  markers. Re-run after terminal persistence, but no managed vendor master key
  has reached disk so far.
