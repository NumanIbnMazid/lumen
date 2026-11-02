# LUM-0349: Make native credential storage durable before adding OAuth

**Status:** Todo
**Issue:** #566
**Created:** 2026-11-03
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Related:** LUM-0348 / #565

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
