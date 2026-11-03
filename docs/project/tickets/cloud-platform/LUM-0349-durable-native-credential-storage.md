# LUM-0349: Make native credential storage durable before adding OAuth

**Status:** Done
**Issue:** #566
**Landed:** df370ab6f16332f9bb9594b2472906436b254e4e
**Created:** 2026-11-03
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Related:** LUM-0348 / #565; LUM-0346 / #562

## Problem
The default secure_token_storage feature enables keyring 3.6.3 without a platform backend. Root Cargo.lock records only log and zeroize dependencies for keyring. Upstream documents that absent backend features select the mock store. A successful write therefore does not prove durable OS credential storage. The mock is entry-local: a fresh entry can lose the key before a process restart. Voiceprint load/create and explicit restore can remove the fallback file after reported keyring success. The demonstrated risk concerns encrypted voiceprint sync and escrow continuity; loss of ordinary recordings, transcripts or plaintext local embeddings is not established. No real library was tested. Existing managed authentication also writes a refresh-token file. New OAuth must not inherit a false keychain-only guarantee.

## Scope
Review every native keyring consumer and configure appropriate maintained platform backends or an explicit safe unsupported-store path. Preserve existing secrets and encrypted data through migration. Do not access or alter a real user's stores during tests. New OAuth/inference and broad database changes are out of scope.

## Implementation plan
Inspect apps/desktop/src-tauri/Cargo.toml, Cargo.lock, sync/supabase_auth.rs, speaker voiceprint key storage and transcript/device key storage. Prove actual enabled backend features. Design injectable credential-store tests and a migration that requires a known persistent backend plus exact key-and-ID readback through a fresh entry before removing any fallback. Review platform dependencies and fail closed on locked/unavailable stores. Document the existing file fallback accurately and separate any protected-only policy change.

## Acceptance criteria
- Production credentials never use an in-memory mock as durable storage.
- Restart and failed-write/readback tests preserve old credentials and encrypted data.
- Platform backend and unavailable-store behavior are explicit on macOS, Windows and Linux.
- No test reads the owner's keychain or application library.
- Independent security review and dependency audit cover the feature/migration changes.

## Verification
Synthetic credential-store and restart/migration tests; Cargo feature inspection; dependency audit; platform tests with disposable entries when available; full pnpm verify and ticket/rules/privacy checks. Do not equate mocked persistence with native keychain validation.

## Rollout
Treat this as a prerequisite for a durable ChatGPT plan connection and open-source release claims about secure token storage. Preserve old data until a known persistent backend and fresh-entry readback are verified. A containment-only first change may reject nonpersistent stores as unavailable and retain the documented restricted-file fallback, without enabling new platform backends. Incomplete key/ID pairs must fail clearly rather than silently mint replacements. Do not silently delete or migrate private user files in the unattended review.

## Work record
2026-11-03: Independent provider/security research identified the backend-feature gap while designing subscription integration. Official upstream documentation and current Cargo manifests inspected; no private data access or real credential probe. Select independent security review and platform verification for implementation. [Upstream keyring 3.6.3 documentation](https://docs.rs/keyring/3.6.3/keyring/) describes backend selection.

2026-11-04: User requested other AI connections including ChatGPT. Selected the existing credential prerequisite before implementing app-owned OAuth. Independent planning found that voiceprint rotation tests can reach the fixed production keyring when backends are enabled, incomplete key/ID pairs can mint replacements, and fallback removal lacks fresh-entry readback. Selected a dedicated native implementer, independent correctness/security review and canonical verification; tests must use injected stores only.

### Refined implementation brief
GOAL: Make the native credential boundary safe and durable before a separate ChatGPT plan connection.
CONTEXT: Existing keyring consumers are voiceprint keys, transcript keys and managed auth; default platform feature selection currently allows a mock.
SCOPE: Explicit platform stores, injected test boundary, preservation and readback checks, accurate documented fallback policies. No private-store migration by this run, OAuth or inference.
ACCEPTANCE: Existing criteria above, plus tests cannot reach production namespaces; partial/corrupt material and failed deletion cannot be silently replaced.
VERIFICATION: Focused synthetic storage tests, dependency feature audit, independent security/correctness review, full canonical gates and hosted CI.
BUDGET: Part of the current four-hour user run ending 2026-11-03T22:19:44Z; stop new units by 21:31Z and reserve delivery time. Costs unmetered.
ASSUMPTIONS: Existing fix/merge authorization applies. Work in a separate checkout, preserve owner processes/library; credential material remains untouched by tests.

2026-11-04 verification: 58 focused synthetic credential/key/auth/caller tests passed, including fail-before partial-key and interrupted-cleanup regressions, concurrent first mint and cross-process namespace locking. Feature-off production check, formatter and normal Clippy pass; 30 pre-existing test warnings remain. Independent source security/correctness review approved after two findings were fixed. No live OS credential-store access was performed. Cargo audit still reports eight vulnerabilities in unchanged h2/rustls/webpki versions; no package versions were introduced by the native-backend feature edges. This is recorded dependency debt, not a passing audit.

2026-11-04 delivery: PR #580 merged after all 13 hosted CI checks passed. Full local verification passed with 3,257 TypeScript and 2,511 Rust tests; 84 TypeScript and 79 Rust tests were skipped under existing configuration. The ticket, issue and both Project statuses are Done. Existing dependency advisories are tracked in LUM-0346 / #562. Native OS-store runtime validation remains unperformed; no private credentials were touched.
