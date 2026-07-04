# Phase 6 — Desktop integration spec

This is the line-by-line plan for wiring `apps/desktop` to the cloud platform.
It is written as a spec (not yet implemented in code) because the Rust changes
must be validated with `cargo clippy`/`cargo nextest` in CI, and the live STT /
proxy paths require the running `apps/api`. Server contracts it depends on are
already implemented and tested in `apps/api` + `@lumen/shared-contracts` +
`@lumen/billing-core`.

## 0. Dependencies

- Add `@lumen/billing-core` and `@lumen/shared-contracts` to
  `apps/desktop/package.json` (workspace deps) for client-side enforcement and
  types. Mirror the same shapes in Rust (serde structs) — see §5.

## 1. Remove vendor keys from the client

- `src-tauri/src/ipc/settings.rs`: delete the Speechmatics/AssemblyAI/Google API
  key fields from `Settings` (keep `#[serde(default)]` shims so existing
  `~/.lumen/config.json` still deserialises, but ignore the values).
- `src/hooks/useSettings.tsx`: remove key fields from the `Settings` interface
  and any inputs reading them.
- `src/pages/Settings.tsx`: remove the API-key inputs and the admin-managed
  controls (region, transcription mode, accuracy, models). Replace with a
  **read-only "Managed by your plan"** panel populated from `/me/config`, plus a
  **Plan & usage** panel from `/me/entitlements`.
- `src/components/FirstRunWizard.tsx`: replace the API-key step with
  **sign-in / start-trial** (Supabase auth) → fetch entitlement + config.

## 2. Cloud API client (Rust host)

New module `src-tauri/src/cloud/api_client.rs`:

- Holds the Supabase access token (from the sign-in flow) in the OS keychain
  (`secure_token_storage`), never in `config.json`.
- `GET /me/entitlements` → cache the `SignedEntitlement` (see §3).
- `GET /me/config` → cache the `SignedConfig`; apply to live/batch settings.
- `POST /session/token` → returns `{ token, wssUrl, expiresAtMs }` for live STT.
- `POST /transcribe/batch`, `/recap`, `/chat` → proxied AI/STT.
- `POST /usage/ingest` → flush queued `UsageEvent`s (idempotent).

## 3. Signed snapshot cache + offline grace

New module `src-tauri/src/cloud/entitlements.rs`:

- Verify the Ed25519 signature against the shipped public key **before trusting**
  any cached snapshot (reject on mismatch).
- Persist the verified snapshot; expose it to the frontend via an IPC command.
- Offline grace: while offline, allow usage until `expiresAt`. After that, block
  cloud spend (mirror `isSnapshotUsable`). Local recording always continues.
- Client-side enforcement uses `@lumen/billing-core`
  (`canStartLiveSession`, `canConsumeAiCredits`, `checkFeature`) for instant UX;
  the server remains authoritative.

## 4. Live STT via temporary token

`src-tauri/src/transcription/speechmatics.rs`:

- Before opening the WebSocket, call `/session/token` and use the returned
  short-lived token (replaces the locally stored master key).
- Use `wssUrl` + `region` from the response/config.
- On `402`/`429`, surface "upgrade" / "limit reached" UX instead of connecting.
- Honour the **managed** `liveAccuracy` from `/me/config` (today this file pins
  `operating_point` to "enhanced" regardless of setting — make it config-driven).

## 5. Route batch/recap/chat through the proxy

- `src-tauri/src/speechmatics_batch.rs`, `assemblyai_gateway_recap.rs`,
  `session_chat_ai.rs`: replace direct vendor calls with calls to the
  corresponding `apps/api` endpoint; the server injects vendor keys + meters.
- Mirror `EffectiveManagedConfig`, `EntitlementSnapshot`, `UsageEvent` as serde
  structs in `src-tauri/src/cloud/types.rs` (keep field names identical to the
  zod schemas; add a Rust unit test asserting a sample payload from
  `@lumen/shared-contracts` deserialises).

## 6. Double-transcription COGS fix (high priority)

`src-tauri/src/post_meeting.rs` (`run_meeting_followup`):

- **Today**: every stopped meeting auto-runs batch *enhanced* STT even when a
  full live transcript already exists → roughly doubles STT COGS.
- **Change**: if a usable live transcript exists, **skip** the automatic batch
  enhanced re-transcription. Use the live transcript as the final transcript.
- Make full-accuracy batch re-transcription an **explicit, credit-metered**
  user action ("Re-transcribe at high accuracy"), gated by `batchReprocess` and
  routed through `/transcribe/batch`.
- Emit a `stt.batch.complete` usage event only when batch actually runs.

## 7. Usage metering on the client

- Emit `stt.stream.tick` events periodically during live capture (billable
  seconds), `recap.complete` / `chat.complete` after AI calls (the **server**
  recomputes authoritative cost; client estimates only).
- Queue events locally; flush via `/usage/ingest` on reconnect (idempotent on
  `clientEventId`).

## 8. Quota UX

- Show remaining minutes / AI credits from the entitlement.
- Warn at ≥85% (mirror `WARN_FRACTION`); block + prompt upgrade at 0.
- Map server `reason` codes to copy: `minutes_exhausted`, `credits_exhausted`,
  `concurrency_limit`, `feature_not_in_plan`, `subscription_inactive`,
  `snapshot_expired`.

## 9. Tests

- Rust: serde round-trip of mirrored contracts; `run_meeting_followup` skips
  batch when a live transcript is present.
- TS (desktop, vitest): enforcement/quota UI logic using `@lumen/billing-core`;
  snapshot expiry/grace behaviour.

## Theming note

All new desktop UI (plan/usage panel, managed-config panel, quota banners,
sign-in) must use `--lumen-*` tokens and work on midnight/eclipse/daybreak
(`.cursor/rules/lumen-theming.mdc`).
