# LUM-0288 — Configurable diarization preserves identities across providers

**Status:** In Review
**Issue:** #420
**Created:** 2026-09-08
**Updated:** 2026-09-26
**Landed:** commit 3da345d0511e224474bfd537938b9c527b0cbcdf (PR #423, 2026-09-26)
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P0
**Type:** feature
**Related:** LUM-0287 (#419)

## Problem
Decouple the source of speaker turns from permanent voice identity. The current vendor option is a rollback path, while users need local and vendor modes to share profiles, corrections and enrollment.

## Goals
Configurable diarization preserves identities across providers.

## Scope
### In scope
Audit and repair speakerIdentitySource through managed config, desktop audio, live buffer, shared acoustic library and saved attribution. Expose local and vendor modes clearly in all admin configuration surfaces. Keep transcription routing independent.
### Out of scope
Unrelated redesign, production data changes, unverified provider features, and universal accuracy guarantees.

## Plan
Inspect existing paths: packages/shared-contracts/src/config.ts; packages/billing-core/src/config-merge.ts; apps/dashboard/src/pages/ConfigPage.tsx; apps/desktop/src-tauri/src/audio/mod.rs; apps/desktop/src-tauri/src/live_transcript_buffer.rs; apps/desktop/src-tauri/src/speaker_engine/
Implement bounded changes and regression tests, review independently, then verify the supported real-provider and desktop lanes.

## Acceptance criteria
Switch vendor to local and back across separate recordings without changing stored profile ids or corrections. Never persist vendor labels as biometric identity. Short, noisy, mixed and overlapping evidence cannot contaminate a known profile. Configuration is authenticated and applies predictably to new recordings.

## Verification
Focused TypeScript and Rust tests; affected package typechecks and lint; registered synthetic/public replay fixtures; native desktop and admin UI checks where OS access permits; pnpm tickets:issues; pnpm tickets:check; pnpm rules:check; full applicable verification before shipping. Report untested provider and audio conditions explicitly.

## Rollout
Preserve current defaults and existing signed configuration compatibility. Enable new routing only for deployed, configured adapters. No private data migration or production settings changes.

## Notes
2026-09-08: Owner requested implementation and board updates. M1 supervised sequential integration; repository ceilings apply, cost unmetered. Capabilities selected: explorer for official provider protocol and file mapping; independent reviewer and security reviewer at integration; repository verification workflow and live-testing runbook. Assumption: local mode uses the existing on-device acoustic stack, including its installed segmentation models; no new model family without evidence it is required.

2026-09-08 implementation: reproduced and repaired reused connection labels inheriting earlier manual identities. Five continuity regressions and affected Soniox, Speechmatics and buffer suites passed; independent epoch review found no blocking defect. Native relay revisions and enrollment retry repair remain in progress. Admin mode wording now describes shared profiles and new-recording application.

2026-09-08 verification: provider/epoch changes committed as commit 9079710e and commit e1340771. Reused labels no longer inherit a previous connection's manual identity. Native source corrections retain the supported session and fail explicitly on capacity exhaustion. Early or failed acoustic enrollment can retry; successful stop retries require the current persisted manual profile link. Seven enrollment regressions pass; independent reviews accepted the guards. Real AssemblyAI local-mode transport completed, but a long mixed turn remained unassigned despite four engine clusters. Shared-profile live quality and native UI acceptance remain open.

2026-09-08 admin repair: selecting inherit after an explicit mode now removes only that override. Global settings, per-user edits, bulk updates and staged rollouts normalize the explicit clear operation before persistence, so signed runtime configuration never stores null. Rendered form-save and API readback regressions pass; 983 affected tests pass with eight existing database skips, and independent review accepted the change in commit 24ce4786. Other override fields remain unchanged.

2026-09-08 live configuration check: normal admin requests against the existing test-account API verified vendor selection, field-specific clearing, effective local inheritance, and unchanged unrelated overrides. The original test configuration was restored and read back. No global routing change or provider request was made by this check.

2026-09-08 review handoff: [draft PR #423](https://github.com/NumanIbnMazid/lumen/pull/423) is stacked on the existing unmerged speaker-engine PR #418. Status remains In Progress. The branch is published; no merge or full-feature acceptance is claimed.

2026-09-09 integration scope: owner explicitly requests review and merge of PRs #345, #347, #348, #349, #418 and #423 to main, with hosted billing CI bypass. Use their existing tickets for repairs, independent review per area, recorded local verification, sequential dependency-aware squash merges, and synchronized final board evidence. Scope excludes production data changes and permanent protection changes. M1 and existing repository ceilings continue; costs unmetered.

## Landed — 2026-09-26
PR #423 merged to `main` as commit 3da345d0, after an independent review of its rebase and a clean-commit local parity pass (hosted CI is billing-blocked). Local and provider diarization, shared permanent profiles and the admin mode controls are now on `main`.

**Why In Review, not Done.** The acceptance criterion is about real recordings: switching local ↔ provider across separate recordings must keep stored profile ids and corrections. That still needs a native desktop run with the test account, which is blocked on this machine (macOS Accessibility for the automation host, and the test stack's database is unreachable — see LUM-0287). Unit and headless tests cover the mechanisms.
