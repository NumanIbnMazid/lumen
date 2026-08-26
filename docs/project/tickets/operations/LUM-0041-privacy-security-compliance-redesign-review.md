# LUM-0041 — Privacy, security, and compliance redesign review

**Status:** In Review
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-08-19
**Issue:** #81
**Landed:** commits a86f318, 1b1f779, d9274fe, e5a3f02 (merged to `main`)
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The redesigned product handles meeting transcripts, speaker voice identity, billing, and cloud sync. Privacy/security must be designed before implementation.

## Goals

- Threat-model new cloud sync, voice identity, vendor routing, integrations, and admin tooling.
- Review data retention, export/delete, consent, subprocessor, and audit requirements.
- Update legal docs and runbooks.

## Non-goals

- Formal legal advice or compliance certification.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Threat-model new cloud sync, voice identity, vendor routing, integrations, and admin tooling.
- Review data retention, export/delete, consent, subprocessor, and audit requirements.
- Update legal docs and runbooks.

### Out of scope

- Formal legal advice or compliance certification.

## Implementation plan

- `docs/phase3/01-SECURITY-THREAT-MODEL.md` — update.
- `docs/legal/*` — legal updates.
- `apps/api/src/*` — security-sensitive endpoints.
- `packages/shared-contracts/src/*` — privacy/data shapes.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Threat model covers new redesign surfaces.
- [ ] Data retention/export/delete behavior is documented.
- [ ] Subprocessor/vendor list is updated.
- [ ] Security review gates are added before ship.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.

## Notes / updates

- 2026-07-12 — **Security hardening landed (3a470df):** closed a transcript-borne **prompt-injection breakout** in the session AI chat. The system prompt fences participant-controlled transcript text between `--- END TRANSCRIPT ---` delimiters; a spoken line forging that marker could close the fence early and inject system-level instructions. Fix: hoisted the fence to consts (single source of truth) + `sanitize_transcript_for_prompt` neutralizes any forged fence in content (words survive, exact token doesn't) — defense-in-depth atop the per-line `[MM:SS] Speaker:` prefix. 2 Rust tests. This is one concrete finding from the broader review; the full privacy/security/compliance pass (PII in logs, data-retention, GDPR mapping, threat model) remains the ticket's scope.

- 2026-07-12 — **Moved Todo → In Progress. First slice: threat model + sub-processor register updated for the redesign surfaces (75a5bff).** The threat model and sub-processor list predated the multi-vendor audio pipeline, biometric voiceprints, and the error-report path. Fixed a **real GDPR disclosure gap** — `sub-processors.md` now lists **Soniox + ElevenLabs** (both process meeting audio; were undisclosed), corrects Turso's scope (label graph + usage, not transcripts/audio), and documents transcripts/audio staying on-device + voiceprints as Art. 9 biometric data (local-only unless E2E opt-in). The threat model gains voiceprints as a first-class asset, the audio-relay + biometric trust boundaries, and STRIDE rows for relay abuse, biometric exposure, report-ingest abuse, and error/log PII leakage; pre-GA open items updated. All claims verified against code (relay `jti`-burn, Argon2id escrow + AAD + zeroize, ElevenLabs/Speechmatics single-use tokens). **Advances 2 of 4 acceptance criteria** (threat model covers new surfaces; sub-processor list updated). **Remaining:** data retention/export/delete behaviour documented end-to-end (per data store); "security review gates before ship" (a checklist/CI gate); consent model + DPA/legal doc refresh for biometric egress (owner/legal-gated, tracked in LUM-0076/0077).
- 2026-07-12 — **Data retention + DSAR posture documented (536b6bf); surfaced a real GA/GDPR gap.** New `docs/legal/data-retention-and-dsar.md` — per-store inventory (cloud + local), PII sensitivity, current vs GA-required retention, grounded in the schema. **Finding:** the prior threat-model claim that "export + delete flows operate on app_user cascade" was inaccurate — there is **no server-side hard-erasure or export**, only a soft-delete `status` flag (LUM-0003) that fail-closes auth while retaining data; cascade FKs exist but nothing deletes the `app_user`, and there are **no retention TTLs** on usage/audit/api-call logs (device-side delete/purge does work). Documented honestly + specified required `DELETE /me/account` + `GET /me/export` (incl. voiceprint key crypto-erasure, billing pseudonymisation) + retention jobs; corrected the threat model. **Advances 3/4 acceptance criteria** (retention/export/delete documented). **Remaining:** (1) file + implement a **DSAR erasure/export** ticket (GA blocker — endpoints don't exist); (2) retention-enforcement jobs; (3) "security review gates before ship" checklist; (4) biometric consent/DPA refresh (owner/legal-gated).
- 2026-07-12 — **Pre-ship security review gate added (5cbd8c2); moved to In Review.** New `docs/phase3/05-SECURITY-REVIEW-GATES.md` — a per-change checklist run during `/review`/`/ship` on any security-sensitive PR (authz, secrets, new sub-processor/egress, biometric, PII/logging/reports, unauthenticated/client-body endpoints, data shapes/migrations/retention), each gate mapped to a real codebase mechanism; threat model links it as enforcement. **All 4 acceptance criteria now addressed:** threat model covers new surfaces (iter 29), retention/export/delete documented (iter 30), sub-processor list updated (iter 29), security review gates added (this slice). **Awaiting owner confirmation + follow-ups** (not part of the *review* deliverable): DSAR erasure/export implementation (spawned task; GA blocker), retention-enforcement jobs, `privacy-policy.md` text refresh to match the documented retention/erasure reality, and the biometric consent model + DPA refresh (owner/legal-gated, LUM-0076/0077).
- 2026-07-12 — **`GET /me/export` implemented (906f980)** — closed the read-only half of the DSAR gap surfaced above. Authenticated, caller-scoped JSON export of cloud-held data (account, subscription/trial, usage, label graph); excludes transcripts/audio/voiceprints (local-first). Composed from existing user-scoped store reads (structurally tenant-isolated). 2 tests, api 221 green. The **destructive erasure** half (`DELETE /me/account` + retention jobs) stays owner-initiated per the new pre-ship security gate (spawned follow-up task). Ticket remains In Review; this is a bonus implementation beyond the review deliverable.
- 2026-07-12 — **Download-my-data button wired (4161679)** — the GDPR portability feature is now end-to-end: landing account page → "Download my data" → `GET /me/export` → JSON file. `fetchMyExport` + 2 tests, landing 24 green, build. **Export (Art. 20) is complete.** Erasure (Art. 17) + retention jobs remain owner-initiated (spawned task).
- 2026-07-12 — **Retention-status endpoint + policy module (a86f318).** `retention.ts` codifies the documented windows (usage/audit 730d, api-logs 90d) as the single source of truth (doc ↔ code can't drift); `GET /admin/retention-status` (admin, read-only) reports each category's window + cutoff + past-retention count (`countUsageEventsBefore` added to the store). Non-destructive visibility — enforcement (deletion) stays a separate owner-gated job. 5 tests, api 229 green. Operationalizes the retention half of the GA gap; erasure + enforcement jobs remain owner-initiated.
- 2026-07-12 — **Retention-status operator view (1b1f779)** — the retention feature is now end-to-end: a `RetentionStatusCard` on the managed-config page fetches `GET /admin/retention-status` and shows each category's window + past-retention count, badged amber for debt. Read-only (deletion stays owner-gated). Pure `retention-view.ts` formatters unit-tested; 3 tests + dashboard 50 green, build. Retention **visibility** is complete (policy module → endpoint → operator UI); enforcement (deletion jobs) + erasure remain owner-initiated.
- 2026-07-12 — **Retention-status now counts `api_call_log` too (d9274fe)** — the shortest-window (90d) category, most likely to carry debt; `countApiCallLogsBefore` added (memory + postgres), endpoint resolves counters via a key→fn map. 2/3 categories counted; **`audit_log` stays policy-only** because `appendAudit` uses a non-injectable clock (making an expired-audit count untestable) — a small follow-up (thread the store clock through `appendAudit`). api 230 green.
- 2026-07-12 — **Retention counting complete for all 3 categories (e5a3f02)** — added `countAuditLogsBefore`; `audit_log` now reports a real count (was policy-only). The non-injectable `appendAudit` clock isn't a blocker — the count is tested directly with explicit cutoffs. Retention **visibility is now complete** (policy → endpoint counts all 3 categories → operator card). api 231 green. Remaining owner-gated: enforcement (deletion) jobs + erasure endpoint + biometric consent/DPA.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
