# Data retention & data-subject requests (DSAR)

_Last updated: 2026-07-12 (LUM-0041). Operational reference — describes what the
system does **today** and what GA requires. Where the two differ, the gap is
called out and owns a follow-up._

Lumen is **local-first**: meeting audio and transcripts live on the user's
device. The cloud control plane (`apps/api` + Supabase/Turso) holds account,
billing, usage, and label-graph data — **not** audio or transcripts. This shapes
both retention and erasure: most Customer Content is deleted by deleting it on
the device; the cloud holds a comparatively small, well-enumerated set.

## Data inventory (cloud control plane)

| Category | Store / rows | PII? | Retention today | Required at GA |
| --- | --- | --- | --- | --- |
| Account | `app_user` (email, status, byokEnabled) | Yes (email) | Indefinite; `status` soft-delete flag only | Hard-erase on verified request |
| Subscription / trial | `subscription`, `trial_grant` (+ device fingerprint) | Pseudonymous | Indefinite | Retain for tax/accounting window, then erase |
| Usage | `usage_event`, `usage_rollup`, adjustments | No content (counts/cost + vendor/capability) | **Indefinite — no TTL** | Rolling window (e.g. 24 mo) then aggregate-only |
| Billing ledger | `billing_transaction` | Billing identity | Indefinite | Retain per MoR/tax law (Paddle is MoR) |
| Label graph | `speaker_correction`, `named_speaker` (labels, no embeddings) | Names user-supplied | Indefinite | Erase with account |
| Voiceprints (Track B) | encrypted blob + escrow (opt-in) | **Art. 9 biometric** | Not yet enabled | Erase on request; key destruction = crypto-erasure |
| Audit | `audit_log` (operator actions) | Actor + target ids | **Indefinite — no TTL** | Retain 1–2 yr for security, then purge |
| API-call observability | `api_call_log` | Request metadata, no content | **Indefinite — no TTL** | Short window (30–90 d) |
| Operational logs | access log / report log (stdout → sink) | Correlation id + routing only | Sink-defined | 30–60 d at the sink |

Local (device) data — audio, transcripts, recordings, summaries, notes, and
voiceprint embeddings — is covered by the desktop delete/trash + `purge_*` paths
and never leaves the device except as noted above.

## Erasure (right to be forgotten)

**Today:**
- **Device:** deleting a meeting purges its transcript/recording/summary rows
  (`sync_purge_meeting_scope` / `purge_transcript_scope`); trash empties locally.
- **Cloud:** `setAppUserStatus('deleted')` is a **soft-delete flag** that
  fail-closes auth (LUM-0003), but the row and its dependents are **retained**.
  Dependent tables use `on delete cascade`, so deleting the `app_user` row would
  cascade — **but no code path deletes it**. There is no hard-erase endpoint.

> **Gap (GA blocker):** there is no server-side hard-erasure. The cascade FKs are
> in place; what's missing is a `DELETE /me/account` (self) + admin erase that
> deletes the `app_user` row (cascading dependents), destroys any voiceprint
> escrow key (crypto-erasure), and records the erasure in the audit log with the
> subject id only. Billing rows kept for the legal window should be pseudonymised
> rather than deleted. **Owns a follow-up implementation ticket.**

## Portability / export

**Today:** `GET /me/export` (authenticated, caller-scoped) returns a
machine-readable JSON export of the cloud-held categories — account,
subscription/trial, usage (rollup + adjustments), and the label graph (speaker
corrections + named speakers). It excludes transcripts, audio, and voiceprint
embeddings, which are local-first and export from the desktop app. Landed
2026-07-12 (906f980, LUM-0041).

A **Download my data** button in the landing account page calls this endpoint and
saves the export as JSON (4161679). The export flow is complete end-to-end.

## Retention enforcement

**Today:** the retention windows are codified in `apps/api/src/retention.ts`
(single source of truth for this doc) and `GET /admin/retention-status`
(admin-only) reports each category's window, cutoff, and how many rows are already
past retention (usage events, API-call logs, and audit logs all counted). Live
sessions are reaped (stale-heartbeat TTL). But **nothing deletes** past-retention
rows yet — the endpoint is visibility only.

> **Gap:** add scheduled retention **enforcement** jobs that delete/aggregate the
> rows the status endpoint flags (owner-gated, since it deletes data). Until then,
> retention is "indefinite" in practice, which must be reflected honestly in the
> privacy policy.

## Cross-references

- Sub-processors: [`sub-processors.md`](./sub-processors.md).
- Threat model / trust boundaries: [`../phase3/01-SECURITY-THREAT-MODEL.md`](../phase3/01-SECURITY-THREAT-MODEL.md).
- Biometric consent + escrow: LUM-0076 / LUM-0077 (owner/legal-gated).
