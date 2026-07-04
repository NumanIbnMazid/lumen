# Phase 3 — Security threat model (cloud monetization platform)

This complements `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`. It is the
security baseline for the cloud control/data plane (`apps/api`), the admin
dashboard, the landing checkout, and the desktop's cloud integration.

## Assets

1. **Vendor master keys** (Speechmatics, AssemblyAI) — highest value. Compromise
   = unbounded spend on our account.
2. **Entitlement signing key** (Ed25519 private). Compromise = forged quota /
   feature unlocks.
3. **Customer PII + meeting content** (transcripts, summaries, audio).
4. **Billing identity** (Paddle subscription mapping, webhook secret).
5. **Admin credentials** (dashboard RBAC).

## Trust boundaries

- The **desktop client is untrusted**. Anything it sends can be forged; anything
  cached locally can be edited. Entitlement/quota decisions are authoritative
  **server-side** and delivered to the client as **signed** snapshots.
- `apps/api` is the only trusted holder of vendor keys and the signing key.
- Postgres RLS is defense-in-depth; the API (service role) is the real gate.

## Threats and mitigations (STRIDE-ish)

| Threat | Vector | Mitigation |
| --- | --- | --- |
| Key exfiltration | Vendor keys on client/`config.json`/logs | Keys only in API secret store/env; never returned to clients; never logged. Live STT uses **short-lived (≤60s) per-session tokens**; batch/recap/chat are **proxied**. |
| Quota forgery | User edits cached entitlement | Snapshots are **Ed25519-signed**; client verifies before trust; server re-checks every spend. `expiresAt` bounds offline grace. |
| Replay (billing) | Re-send Paddle webhook | HMAC signature + timestamp tolerance (5 min) + `webhook_event` idempotency table. |
| Replay (usage) | Re-send usage events | `(user_id, client_event_id)` unique → idempotent ingest; server recomputes cost from rate cards. |
| Token abuse | Reuse/long-lived session token | TTL ≤60s, one mint per session, server-side concurrency cap before mint. |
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
- Usage events store counts/costs, not content.
- GDPR: export + delete flows operate on `app_user` cascade.

## Open items before GA

- Pen-test the token mint + proxy paths.
- Load-test `/usage/ingest` burst (offline flush) and `/session/token`.
- Confirm Paddle webhook secret rotation runbook.
