# LUM-0290 — Meta Muse speech-to-text provider integration

**Status:** Blocked
**Issue:** #422
**Created:** 2026-09-08
**Updated:** 2026-09-08
**Landed:**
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
