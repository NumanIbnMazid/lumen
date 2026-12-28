# LUM-0289 — AssemblyAI live transcription and speaker diarization

**Status:** In Review
**Issue:** #421
**Created:** 2026-09-08
**Updated:** 2026-09-26
**Landed:** commit 3da345d0511e224474bfd537938b9c527b0cbcdf (PR #423, 2026-09-26)
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P0
**Type:** feature
**Related:** LUM-0287 (#419)

## Problem
AssemblyAI is registered for LLM work but lacks a deployed live speech adapter, preventing its use for live transcription and diarization.

## Goals
AssemblyAI live transcription and speaker diarization.

## Scope
### In scope
Implement the documented AssemblyAI streaming protocol, server-issued single-use relay tickets with permanent vendor keys held on the server, capability validation, routing, diagnostics and desktop adapter with shared identity handling.
### Out of scope
Unrelated redesign, production data changes, unverified provider features, and universal accuracy guarantees.

## Plan
Inspect existing paths: packages/ai-providers/src/vendor-seed.ts; apps/api/src/providers/; apps/api/src/env.ts; apps/desktop/src-tauri/src/transcription/; packages/shared-contracts/src/
Implement bounded changes and regression tests, review independently, then verify the supported real-provider and desktop lanes.

## Acceptance criteria
Managed AssemblyAI sessions stream PCM and preserve word timing, speaker labels, partial/final lifecycle and termination. Both local and vendor diarization modes work. Missing keys and unsupported languages fail clearly. Existing providers retain their behavior.

## Verification
Focused TypeScript and Rust tests; affected package typechecks and lint; registered synthetic/public replay fixtures; native desktop and admin UI checks where OS access permits; pnpm tickets:issues; pnpm tickets:check; pnpm rules:check; full applicable verification before shipping. Report untested provider and audio conditions explicitly.

## Rollout
Preserve current defaults and existing signed configuration compatibility. Enable new routing only for deployed, configured adapters. No private data migration or production settings changes.

## Notes
2026-09-08: Owner requested implementation and board updates. M1 supervised sequential integration; repository ceilings apply, cost unmetered. Capabilities selected: explorer for official provider protocol and file mapping; independent reviewer and security reviewer at integration; repository verification workflow and live-testing runbook. Assumption: local mode uses the existing on-device acoustic stack, including its installed segmentation models; no new model family without evidence it is required.

2026-09-08 implementation: managed relay adapter and focused protocol tests are in the working branch. Independent review found cumulative timer drift and multilingual text reconstruction defects; fixes and native integration remain in progress. No paid provider or desktop quality acceptance is claimed.

2026-09-08 live evidence: corrected direct protocol runs in local and vendor mode preserved all 131 reference words in the registered 48-second synthetic fixture (normalized WER/CER zero). Vendor mode returned two labels for five reference voices, so diarization quality is not accepted. Separate 32-second headless native core runs completed in both modes, with the real Rust stream, ring and acoustic engine, zero dropped audio and complete Stop. Local mode exposed one visible speaker plus an unassigned long turn; vendor mode exposed three visible speakers for four readers. These are pipeline results, not native UI or universal accuracy claims. The managed adapter and tests are committed in commit 9079710e, native integration in commit e1340771. Full API tests passed 581 with eight database integration skips. Remaining caption quality and desktop testing are tracked with LUM-0287.

2026-09-08 corrected live diagnostic: the same long 40-word source now separates two supported readers around unknown words, preserving exact text and timing. Rough duration attribution improved from 57.99% to 77.46%, with five unknown rows remaining. The real guarded split succeeded after commit 06a7b054; this establishes the repaired mechanism, not overall diarization acceptance. An earlier expired-ticket attempt correctly returned 401 and sent no vendor audio; issuing the normal short-lived ticket immediately before the test resolved that test-start failure without changing authentication.

2026-09-08 review handoff: [draft PR #423](https://github.com/NumanIbnMazid/lumen/pull/423) is stacked on the existing unmerged speaker-engine PR #418. Status remains In Progress. The branch is published; no merge or full-feature acceptance is claimed.

## Usage integration follow-up — 2026-09-14
Live usage requires verified provider rate cards. Missing AssemblyAI realtime cards currently prevent accounting. The shared repair returns an explicit retriable pricing error and leaves the entire client usage batch pending; it does not invent or substitute a price. Administrative provisioning for new cards is being implemented with validation and audit. Verified actual vendor prices remain required before deferred usage can be accepted. Status remains In Progress.

2026-09-14 administrative pricing repair: create-only live rates now require an explicit verified source and are committed atomically with their audit entry. Startup preserves operator live prices and separate input/output defaults. Independent review accepted all corrections; API/dashboard/package gate passed 1,015 tests with eight existing database skips. Browser testing created a synthetic rate in a separate temporary memory store, verified stored cost and source, rejected a duplicate without replacement, and found exactly one audit entry. No actual vendor price, production write, real PostgreSQL concurrency or native outbox recovery is claimed. Native speaker accuracy remains open. Supabase guidance and an independent database reviewer were selected for this unit.

## Landed — 2026-09-26
PR #423 merged to `main` as commit 3da345d0, after an independent review of its rebase and a clean-commit local parity pass (hosted CI is billing-blocked). Managed AssemblyAI live transcription with local or provider diarization is now on `main`.

**Why In Review, not Done.** Direct AssemblyAI tests kept every reference word with zero error, but the acceptance criterion asks for managed sessions end to end in the app, in both diarization modes. That native run is blocked on this machine (macOS Accessibility for the automation host, and the test stack's database is unreachable — see LUM-0287).
