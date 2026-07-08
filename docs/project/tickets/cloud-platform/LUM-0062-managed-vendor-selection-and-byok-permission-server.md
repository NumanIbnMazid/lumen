# LUM-0062 — Managed-mode vendor selection (dashboard-driven) + BYO-key permission (server side)

**Status:** Todo
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-09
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
