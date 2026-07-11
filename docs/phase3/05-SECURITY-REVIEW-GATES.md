# Security review gates (pre-ship)

_Last updated: 2026-07-12 (LUM-0041). A per-change gate — run it during `/review`
/ `/ship` on any PR that touches a trigger below. Complements the one-time
[`03-LAUNCH-CHECKLIST`](./03-LAUNCH-CHECKLIST-AND-PLAN-NUMBERS.md); the threat
model it enforces is [`01-SECURITY-THREAT-MODEL`](./01-SECURITY-THREAT-MODEL.md)._

## When this gate is REQUIRED

Run the checklist if the change touches any of:

- Authn/authz, entitlements, quota, or admin routes.
- Secrets / vendor keys / signing keys.
- A **new sub-processor or vendor**, or a new data egress.
- **Biometric** data (voiceprints) or other Art. 9 special-category data.
- Personally identifiable data, logging, error messages, or reports.
- An **unauthenticated** endpoint, or one that accepts client-supplied bodies.
- Data shapes / DB migrations / retention.

If none apply, note "no security-sensitive surface" in the PR and skip.

## Checklist

### Authn / authz / entitlements
- [ ] Entitlement/quota decisions are **server-authoritative**; the client only
      consumes **Ed25519-signed** snapshots and the server re-checks every spend.
- [ ] Admin routes check the admin claim on **every** request (not just the UI).
- [ ] Tenant scoping: every query is scoped to the caller; cross-user reads are
      impossible (RLS + explicit `user_id` filter). `/usage/ingest`-style writes
      drop rows whose `userId` ≠ caller.

### Secrets
- [ ] No vendor/signing key is returned to a client, written to the DB, or logged.
- [ ] New secrets are read only from env/secret store (`apps/api/src/env.ts`),
      never committed, and have a rotation story.

### Vendors / sub-processors / egress
- [ ] Any new vendor that receives customer data is added to
      [`../legal/sub-processors.md`](../legal/sub-processors.md) with its data
      category, and customers with a DPA can be notified.
- [ ] Audio/transcript egress is transient (processing only); nothing new is
      persisted at the vendor beyond its processing.

### Biometric / special-category
- [ ] Voiceprints stay **local-only** unless the user opted into E2E sync.
- [ ] Any biometric egress is E2E-encrypted (client-held key; zero-knowledge
      escrow) **and** consent- + legal-gated (LUM-0076/0077 sign-off).

### PII / logging / errors / reports
- [ ] User-facing errors show a **safe taxonomy message** (no stack, no raw
      error, no PII); detail joins to logs by **correlation id** only.
- [ ] New logs pass through default-deny redaction; no transcript/name/token/path
      in any log line or metric.
- [ ] Anything sent off-device on a report is the **allowlist `ProblemReport`**
      (or an equally strict shape) and is shown to the user before sending.

### Unauthenticated / client-body endpoints
- [ ] Body is validated against a **strict** schema (unknown/stray fields → 400).
- [ ] Endpoint is **rate-limited** (or otherwise abuse-bounded); no unbounded
      work or unbounded log/DB growth from anonymous input.

### Data shapes / migrations / retention
- [ ] Shape changes update `packages/shared-contracts` first; migration +
      rollback documented; prod-migration deploys are owner-gated.
- [ ] New PII categories are added to
      [`../legal/data-retention-and-dsar.md`](../legal/data-retention-and-dsar.md)
      with a retention window and covered by erasure/export.

## Sign-off

- Reviewer records the gate outcome in the PR (pass / N-A per section).
- A failed gate blocks `/ship`. Owner-gated items (biometric egress, prod
  migrations, payments) escalate rather than being waived by an agent.
