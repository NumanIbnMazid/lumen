# Phase 3 — Security threat model (cloud monetization platform)

This complements `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`. It is the
security baseline for the cloud control/data plane (`apps/api`), the admin
dashboard, the landing checkout, and the desktop's cloud integration.

## Assets

1. **Vendor master keys** (Speechmatics, Soniox, ElevenLabs, AssemblyAI) —
   highest value. Compromise = unbounded spend on our account.
2. **Entitlement signing key** (Ed25519 private). Compromise = forged quota /
   feature unlocks.
3. **Customer PII + meeting content** (transcripts, summaries, audio) — held
   **locally on device** by default; not persisted in the cloud control plane.
4. **Speaker voiceprints** — special-category **biometric** data (GDPR Art. 9).
   Local-only by default; optional cross-device sync is E2E-encrypted + consent-
   gated (Track B, LUM-0076/0077).
5. **Billing identity** (Paddle subscription mapping, webhook secret).
6. **Admin credentials** (dashboard RBAC).

## Trust boundaries

- The **desktop client is untrusted**. Anything it sends can be forged; anything
  cached locally can be edited. Entitlement/quota decisions are authoritative
  **server-side** and delivered to the client as **signed** snapshots.
- `apps/api` is the only trusted holder of vendor keys and the signing key.
- Postgres RLS is defense-in-depth; the API (service role) is the real gate.
- **Live STT audio path**: audio never carries a vendor key. Vendors that accept
  a temp token (Speechmatics, ElevenLabs) get a short-lived per-session token;
  Soniox has no client-token mode, so its audio is streamed through a
  **ticket-authenticated relay** in `apps/api`. The relay is a trust boundary —
  it sees audio in transit but does not persist it.
- **Biometric boundary**: voiceprints never leave the device unless the user
  opts into E2E-encrypted sync; the server holds only ciphertext + an escrowed,
  passphrase-wrapped key it cannot itself open (zero-knowledge).

## Threats and mitigations (STRIDE-ish)

| Threat | Vector | Mitigation |
| --- | --- | --- |
| Key exfiltration | Vendor keys on client/`config.json`/logs | Keys only in API secret store/env; never returned to clients; never logged. Live STT uses **short-lived (≤60s) per-session tokens**; batch/recap/chat are **proxied**. |
| Quota forgery | User edits cached entitlement | Snapshots are **Ed25519-signed**; client verifies before trust; server re-checks every spend. `expiresAt` bounds offline grace. |
| Replay (billing) | Re-send Paddle webhook | HMAC signature + timestamp tolerance (5 min) + `webhook_event` idempotency table. |
| Replay (usage) | Re-send usage events | `(user_id, client_event_id)` unique → idempotent ingest; server recomputes cost from rate cards. |
| Token abuse | Reuse/long-lived session token | TTL ≤60s, one mint per session, server-side concurrency cap before mint. |
| Relay abuse | Stream audio through our Soniox relay without entitlement | Relay requires a short-lived, single-session **ticket** minted only after the same entitlement + concurrency checks as token mint; ticket is not the vendor key. |
| Biometric exposure | Voiceprint intercepted or read server-side | Local-only by default; opt-in sync is **E2E-encrypted** (per-user DEK, Argon2id passphrase-wrapped escrow, AAD-bound, zeroized in memory) — server stores ciphertext it cannot decrypt. Consent + legal sign-off gate egress. |
| Report-ingest abuse | Flood/poison the unauthenticated `/report` | Body must pass the **strict allowlist `ProblemReport` schema** (redacted by construction; no free text beyond a ≤1000-char user note) → malformed/stray-field = 400; **token-bucket rate limit** per client (burst 20, ~1/5s) → 429. |
| Error/log PII leakage | Stack trace or transcript in a user message or log | Errors resolve to a stable **taxonomy code + safe message** (no raw stack to the user); `redactMetadata` is key+value default-deny; access log carries routing metadata only; investigation joins on a **correlation id**, not shipped data. |
| AI cost abuse | Spamming chat / recap-regen | AI-credit pre-check + post-call metering; per-plan credit caps; feature gating; rate limits + anomaly alerts. |
| Trial farming | Many free trials | Email verification + device fingerprint; one trial per identity **and** per device (`trial_grant_device_idx`). |
| Tenant data leakage | Cross-user reads | RLS `user_id = auth.uid()`; API scopes every query; `/usage/ingest` drops events whose `userId` ≠ caller. |
| Privilege escalation | Non-admin hits admin APIs | Admin claim (`app_metadata.role`) checked on every `/admin/*` route + dashboard RBAC + MFA. |
| Margin erosion | Silent vendor price hike | Rate-card drift detector + admin-confirmed plan revisions; existing subs grandfathered. |
| MITM | Network interception | TLS everywhere; signed snapshots; tokens short-lived. |

## Secret management

- Vendor keys, signing private key, Paddle webhook secret: environment / secret
  manager only (`apps/api/src/env.ts`). Never in the repo, DB, or client.
- Rotate signing keys via `LUMEN_SIGNING_KEY_ID`; ship the public key to the
  desktop for verification; support N→N+1 overlap during rotation.

## Logging / privacy

- Never log tokens, keys, signatures, or raw transcript content.
- Usage events store counts/costs + vendor/capability attribution, not content.
- Structured logs carry a **correlation id** (`x-request-id`) and routing
  metadata only; a user's problem report joins to the server trail by that id,
  so the user shares an id, not their data.
- `redactMetadata` (observability-core) is default-deny on both keys and values;
  the `ProblemReport` payload is allowlist-only and shown to the user before send.
- GDPR: retention + DSAR posture is documented in
  [`../legal/data-retention-and-dsar.md`](../legal/data-retention-and-dsar.md).
  Today only a **soft-delete status flag** exists cloud-side (fail-closes auth);
  hard-erasure + export endpoints are a **GA gap** (the `app_user` cascade FKs are
  in place; the trigger endpoint is not). Biometric voiceprints are Art. 9 data —
  local-only unless the user opts into E2E sync (key destruction = crypto-erasure).

## Enforcement

Per-change security review is gated by
[`05-SECURITY-REVIEW-GATES`](./05-SECURITY-REVIEW-GATES.md) — run during
`/review` / `/ship` on any PR touching a security-sensitive surface.

## Open items before GA

- Pen-test the token mint, **audio relay**, and proxy paths.
- Load-test `/usage/ingest` burst (offline flush) and `/session/token`.
- Confirm Paddle webhook secret rotation runbook.
- **Owner/legal sign-off on biometric voiceprint egress** (Art. 9 consent model)
  before enabling Track B sync (LUM-0076/0077).
- Self-hosted GlitchTip retention + scrubbing config before wiring the report
  network sink (LUM-0060).
