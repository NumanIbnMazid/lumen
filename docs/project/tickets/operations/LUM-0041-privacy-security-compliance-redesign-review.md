# LUM-0041 — Privacy, security, and compliance redesign review

**Status:** Todo  
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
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
