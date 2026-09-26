# LUM-0290 — Meta Muse speech-to-text provider integration

**Status:** In Review
**Issue:** #422
**Created:** 2026-09-08
**Updated:** 2026-09-26
**Landed:** commit 03c5e26ecdb88e57350ea8aa1c4915adaf2ad9f4 (PR #423, 2026-09-26)
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P0
**Type:** feature
**Related:** LUM-0287 (#419)

## Problem
The requested Meta Muse speech-to-text API is not available as a Lumen provider. Its actual protocol and available capabilities must be established from official documentation before enabling routing.

## Goals
Meta Muse speech-to-text provider integration.

## Scope
### In scope
Verify Meta Muse API documentation, then implement its supported transcription capabilities with managed credentials, response normalization, routing and tests. Advertise only supported capabilities.
### Out of scope
Unrelated redesign, production data changes, unverified provider features, and universal accuracy guarantees.

## Plan
Inspect existing paths: apps/api/src/providers/; apps/api/src/env.ts; packages/ai-providers/src/vendor-seed.ts; packages/shared-contracts/src/; apps/desktop/src-tauri/src/transcription/
Implement bounded changes and regression tests, review independently, then verify the supported real-provider and desktop lanes.

## Acceptance criteria
Documented Muse requests and responses work through Lumen. Unsupported live or diarization features are not advertised. Provider switching preserves speaker profiles through shared acoustic identification. Missing access or credentials has an actionable error.

## Verification
Focused TypeScript and Rust tests; affected package typechecks and lint; registered synthetic/public replay fixtures; native desktop and admin UI checks where OS access permits; pnpm tickets:issues; pnpm tickets:check; pnpm rules:check; full applicable verification before shipping. Report untested provider and audio conditions explicitly.

## Rollout
Preserve current defaults and existing signed configuration compatibility. Enable new routing only for deployed, configured adapters. No private data migration or production settings changes.

## Notes
2026-09-08: Owner requested implementation and board updates. M1 supervised sequential integration; repository ceilings apply, cost unmetered. Capabilities selected: explorer for official provider protocol and file mapping; independent reviewer and security reviewer at integration; repository verification workflow and live-testing runbook. Assumption: local mode uses the existing on-device acoustic stack, including its installed segmentation models; no new model family without evidence it is required.

2026-09-08 implementation: Muse realtime adapter uses server-held credentials, ordered turn completion, bounded lossless PCM, approximate speaker spans and explicit stop drain. Fifteen focused tests passed after review corrections for timer jitter, partial speaker coverage, language bias and sanitized error categories. Live Muse testing awaits a key in the ignored local environment; native interactive testing awaits macOS permissions. Other implementation and test work continues.

2026-09-08 implementation: Muse relay, strict signed provisioning, language validation and server-only credentials are committed in commit 9079710e; native source revisions in commit e1340771. Eighteen focused adapter tests and a signed-ticket loopback test passed, with independent review accepted. A live Muse request remains untested because LUMEN_META_API_KEY is absent from the ignored local environment; the owner has been asked to configure it without sharing the key in chat. No paid Muse or native UI acceptance is claimed.

2026-09-08 review handoff: [draft PR #423](https://github.com/NumanIbnMazid/lumen/pull/423) is stacked on the existing unmerged speaker-engine PR #418. Status is Blocked pending live-test access. The branch is published; no merge or full-feature acceptance is claimed.

2026-09-08 blocked verification: implementation and reviewed protocol tests are complete, but the real Muse service cannot be tested until the owner configures LUMEN_META_API_KEY in the ignored local environment. Do not paste the key into chat or GitHub. Resume live provider verification when access is available.

2026-09-09 resumed: owner reports key and macOS access fixed and authorizes review and merge of all six open PRs with hosted billing CI bypass. Local key-presence and Accessibility/Screen Recording preflights pass; real Muse verification resumes. Independent reviewers cover sync, test isolation/documentation, and speech stack before integration; local verification remains explicit.

2026-09-09 real Muse protocol probe: registered synthetic 48.0515-second fixture, all 131 reference words retained, zero normalized word/character errors, five returned labels, fourteen final turns, no unlabelled final rows, 444 ms stop drain. No error frames. This is direct API evidence; label count alone does not prove correct ownership or native desktop behavior.

## Fresh native integration findings — 2026-09-14
The real native Muse relay produced transcript rows on the registered synthetic fixture, but a stale Pulse plan snapshot incorrectly showed captions off. A separately reviewed UI repair uses backend refusal authority. The diagnostic was stopped after 15 seconds and is not full-fixture accuracy acceptance.
Usage ingest also rejected missing Muse realtime pricing with a generic server error. The reviewed shared repair classifies this as retriable missing pricing, keeps the complete batch queued and accepts it exactly once after an explicitly configured synthetic test rate. No actual vendor price is inferred or seeded. Administrative creation of verified rate cards remains in progress, along with full live/saved/local-provider acceptance.

2026-09-14 administrative pricing repair: create-only live rates now require an explicit verified source and are committed atomically with their audit entry. Startup preserves operator live prices and separate input/output defaults. Independent review accepted all corrections; API/dashboard/package gate passed 1,015 tests with eight existing database skips. Browser testing created a synthetic rate in a separate temporary memory store, verified stored cost and source, rejected a duplicate without replacement, and found exactly one audit entry. No actual vendor price, production write, real PostgreSQL concurrency or native outbox recovery is claimed. Native speaker accuracy remains open. Supabase guidance and an independent database reviewer were selected for this unit.

## Landed — 2026-09-26
PR #423 merged to `main` as commit 03c5e26e, after an independent review of its rebase and a clean-commit local parity pass (hosted CI is billing-blocked). Meta Muse live transcription through the managed relay is now on `main`; a direct probe against the real service passed on 2026-09-09.

**Why In Review, not Done.** Provider switching with preserved speaker profiles still needs a managed native run in the app, which is blocked on this machine (macOS Accessibility for the automation host, and the test stack's database is unreachable — see LUM-0287).
