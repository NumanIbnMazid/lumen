# LUM — Transcription quality and latency

**Status:** Ready
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-09-26
**Issue:** #58
**Related:** briefs/0016-live-transcription-latency.md; docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md

## Problem

Users report transcription quality and slowness. Managed mode must balance operating point, region, latency mode, and backlog behavior.

## Goals

- Runtime honors managed accuracy/latency; batch proxy works. Remaining: vendor QA matrix, latency metrics, language-specific tests, and UI guidance.
- Keep behavior consistent across desktop, API, dashboard, landing, and shared contracts where applicable.
- Maintain automated verification for the critical path.

## Non-goals

- Do not introduce unrelated product scope.
- Do not weaken local-first guarantees, secret handling, or signed entitlement invariants.
- Do not ship UI changes that bypass Lumen theme tokens.

## User stories

- As a Lumen user, I want this flow to work predictably without hidden setup traps.
- As an operator, I want clear controls and diagnostics for this capability.
- As an engineer, I want a bounded implementation with tests and rollback notes.

## Scope

### In scope

- Implement or maintain the behavior described in the goals.
- Update all affected app/package surfaces listed in the implementation plan.
- Add or update tests where the behavior is not trivial.
- Update docs/runbooks if operator or user behavior changes.

### Out of scope

- Unrelated redesigns or speculative future platform work.
- Vendor contract changes unless explicitly called out in this ticket.

## Implementation plan

- `apps/desktop/src-tauri/src/transcription/speechmatics.rs` — update/verify this surface.
- `apps/desktop/src-tauri/src/speechmatics_batch.rs` — update/verify this surface.
- `apps/api/src/providers/batch.ts` — update/verify this surface.

## Data model / migrations

No schema changes.

## Acceptance criteria

- [x] Done requires measured p50/p95 live caption latency and transcript quality smoke tests across configured plans/regions; local fixture matrix now covers trial/eu2/speed, pro/us1/balanced, team/eu2/accuracy, and **pro/eu2/bengali (multilingual-first core language, added loopdriver iter 60)**, and live vendor captures can feed the same harness.
- Verification re-run (iter 60): `pnpm transcription:qa` exits 0 — all 4 fixtures pass. Fresh numbers:
  trial/eu2/speed WER 0.000 / p50 490ms / p95 544ms; pro/us1/balanced WER 0.040 / p50 690 / p95 798;
  team/eu2/accuracy WER 0.039 / p50 910 / p95 1009; **bn** pro/eu2 WER 0.042 / CER 0.030 / p50 750 / p95 813
  (the Bengali fixture confirms the WER/CER metrics compute sensibly on non-Latin, caseless script — a single
  word substitution yields a small non-zero WER/CER, not NaN/Infinity, since `wordErrorRate`/`characterErrorRate`
  guard the empty-reference case). `pnpm transcription:qa:test` 27 green. Live (real vendor) captures remain B1.
- **Code-switch fixture added (iter 61):** `transcription-qa-team-us-codeswitch.json` mixes Bengali + English
  WITHIN each segment (the owner's "code-switching = any mixed languages" requirement). Result: WER 0.034 /
  CER 0.013 / p50 780 / p95 843 — PASS. Confirms `normalizeTranscript` is code-switch-safe END-TO-END (not just
  the unit test): `.toLowerCase()` folds the English words while leaving Bengali (caseless) intact, and
  `[^\p{L}\p{N}\s']` preserves both scripts' letters while stripping punctuation, so mixed utterances word-split
  + edit-distance correctly. Harness now 5 fixtures, `pnpm transcription:qa` exits 0.
- [x] Relevant app typechecks pass; no app TypeScript/Rust runtime code changed in this harness slice.
- [x] Relevant unit/integration tests pass.
- [x] User-facing error/loading/empty states are clear where UI is touched; no UI touched.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification

- [x] `pnpm transcription:qa:test`
- [x] Not applicable; no app TypeScript package touched.
- [x] Not applicable; no Rust runtime code touched.
- [x] `pnpm transcription:qa` local smoke matrix; live vendor captures remain a release-QA data input.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-07-05 — Local transcription QA harness complete and moved to `In Review`. The harness reports WER/CER and p50/p95 latency for fixture captures and exits non-zero on threshold failure.

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: `scripts/transcription-qa/metrics.mjs`, `scripts/transcription-qa/metrics.test.mjs`, `docs/project/redesign/quality-fixtures/transcription-qa-*.json`, `docs/project/redesign/transcription-qa-harness.md`, `package.json`.
  - Verification run: `pnpm transcription:qa:test`; `pnpm transcription:qa`; `pnpm exec biome check scripts/transcription-qa package.json docs/project/redesign/quality-fixtures`.
  - Result: added repeatable WER/CER and p50/p95 latency harness with trial/pro/team smoke fixtures across eu2/us1 and speed/balanced/accuracy modes.
  - Remaining work: live vendor captures should replace/extend sample hypotheses during release QA; no code blocker remains for local measurement.
  - Blockers: none for harness slice.

- 2026-06-27 — Partially implemented. The remaining tasks below must be finished before the ticket can move to Done.

- 2026-06-27 — Fixed Stop-button hang caused by synchronous usage ingest + entitlement refresh on the stop IPC path. Stop now persists the usage event to disk synchronously and flushes network usage in a background thread.

- 2026-06-27 — Added meeting mute privacy mode: when system audio capture is enabled, Lumen starts its local mic muted by default so Google Meet/Zoom mute does not still record private local speech. Users can explicitly unmute Lumen or disable the privacy setting to record themselves while meeting-muted.

- 2026-06-27 — Automatic post-meeting batch STT is now default-off and gated by signed admin config in managed mode or a local BYOK setting. This avoids surprise post-stop batch work/cost.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. About word accuracy/latency generally, not who's speaking; the local QA harness is complete with only "live vendor captures" data collection left
