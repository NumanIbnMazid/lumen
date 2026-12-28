# LUM — Regression fixtures for transcription/speaker/sync

**Status:** Done
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Issue:** #63
**Related:** briefs/0019-speaker-misidentification-analysis.md; docs/audits/speaker-identification-feature-audit-2026-06-11.md

## Problem

Core quality bugs are hard to prevent without reproducible fixture data and expected outputs.

## Goals

- Create fixture corpus and tests for transcription segmentation, speaker identity, manual correction, cloud sync conflict resolution, and recap citations.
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

- `tests/fixtures` — update/verify this surface.
- `apps/desktop/src-tauri/src/speaker_engine/tests.rs` — update/verify this surface.
- `apps/desktop/src/lib/*.test.ts` — update/verify this surface.

## Data model / migrations

No production schema changes.

## Acceptance criteria

- [ ] Done requires fixtures checked into repo or generated deterministically, plus tests consuming them.
- [ ] Relevant app typechecks pass.
- [ ] Relevant unit/integration tests pass.
- [ ] User-facing error/loading/empty states are clear where UI is touched.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Run targeted tests for touched app(s).
- [ ] Run typecheck for touched TypeScript package/app.
- [ ] Run `cargo check` or targeted Rust tests when `apps/desktop/src-tauri` changes.
- [ ] Manual smoke test for the user/operator flow if UI or vendor calls are involved.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-06-27 — Not implemented yet. This ticket is ready to be picked up once dependencies are satisfied.
- 2026-07-25 — **Moved In Review after a coverage audit + targeted gap closure**
  (`feat/lum-0023-regression-fixtures`). The ticket predates most of the landed test estate, so the
  first step was a five-area audit of what already exists vs. what is genuinely missing.

  **Audit result (existing coverage, verified):** transcription segmentation — 100+ inline Rust tests
  (`live_transcript_buffer.rs` 40, `speechmatics.rs` 47) + 130+ TS tests across `transcript*`; speaker
  identity — 80 `speaker_engine/tests.rs` tests incl. the CI-run `NAMED_SPEAKER_FIXTURES` catalog;
  manual correction — strong Rust coverage (`db/mod.rs` reassign/merge matrix, pipeline wire-shape
  tests); sync conflict — full OCC decision matrix in `sync/conflict.rs` + ledger tests; recap
  citations — 16-fixture corpus + 39 citation-parser tests + the committed
  `recap-template-contract-fixtures.json` golden file.

  **Gaps closed on this branch (+175 tests, all offline-deterministic):**
  1. `meetingIntelligenceOfflineGate.test.ts` (161 tests) — the 16-fixture corpus and BOTH release
     gates now execute on every test run with no credentials: per fixture, a compliant candidate
     derived from the fixture's own labelled expectations must PASS, and six violation mutations
     (forbidden claim, stripped citation, scrambled sections, unsupported action, dropped
     expectation, missing abstention) must FAIL with the expected failure class. Previously the
     corpus ran only under the credential-gated provider eval (default: 4 of 16 fixtures, never in CI).
  2. `SyncConflictResolveDialog.interaction.test.tsx` (8) — pins the button → IPC payload chain for
     the data-survival choice ("Keep this device" ⇒ `keep_local` for exactly the clicked row), bulk
     dispatch, partial-failure alert + continue-on-error, non-meeting row rendering.
  3. `CloudSyncConflictsSection.interaction.test.tsx` (6) — visibility gating, per-entity grouping,
     bulk dispatch through the real hook, dialog opening.

  **Split off:** the real-audio speaker harness being dead in CI (all 8 `der_eval.rs` fixture tests
  `#[ignore]`d, inputs gitignored, no runner passes `--ignored`) needs owner decisions on fixture
  distribution + CI model provisioning → **LUM-0119**.

  **Known remaining (reviewer's call whether in-scope here or follow-up):** component tests for
  `SpeakerQuickPicker`/`SpeakerManagementPanel` (lib-layer `speakerAssignActions` is tested; the
  hook wiring is not), Rust tests for `ipc/cloud_sync.rs` and `batch_transcript_persist.rs`, and
  hardening the E2E reassign specs that silently pass when the control is absent.

  **Verified:** desktop Vitest 788 passed / 1 skipped (was 613), `tsc --noEmit` clean, Biome clean.

- 2026-07-25 — **Owner: "Yes, do these." → back to In Progress.** Commissioned scope: SpeakerQuickPicker/SpeakerManagementPanel component tests, `ipc/cloud_sync.rs` + `batch_transcript_persist.rs` Rust tests, E2E reassign silent-skip hardening.

- 2026-07-26 — **Done.** Owner merged PR #154 (`6a43ae0`); commissioned scope complete.
