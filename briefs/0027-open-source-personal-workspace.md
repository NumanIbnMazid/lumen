# Open-source personal workspace

Tracked by LUM-0345 / #560. Status: delivered on main through PR #561; publication and release verification remain tracked in #562 and #563.

## Outcome

A person can build and use Lumen with their own speech and AI providers, keep
their data locally, and optionally back up portable recordings to a folder
managed by their own storage provider. Contributor and release documentation
must describe the software that actually ships.

## Product decisions

- Retain AGPL-3.0-only. Preserve the optional managed service and its security
  checks; personal builds must not depend on maintainer service credentials.
- Keep SQLite on the local device. Never recommend placing the working database
  or its journal files in a cloud drive.
- Personal backup is opt-in. A selected Google Drive desktop folder (or another
  locally mounted storage folder) is a useful cross-provider destination.
  Lumen can confirm local export completion, not the drive client's remote
  upload. The UI must distinguish these states.
- Portable backups need versioned data, safe filenames, completion markers,
  integrity checks, and restore behavior. Copying device-encrypted audio alone
  is not recovery. API keys, session tokens and device keys never enter exports.
- Speaker display names and acoustic signatures are different data. Biometric
  portability requires explicit consent and a separately documented boundary.
- Use official provider APIs and supported assistant integrations only. A paid
  chat subscription is not an API key. Never extract or repurpose CLI tokens.
- Existing private application data remains untouched during development and
  verification. Repository publication and history rewriting are separate
  release actions after readiness review.

## Ordered work units

1. Audit providers, personal storage and repository readiness, with primary
   source citations and a coverage matrix across apps and packages.
2. Database safety: reject unsupported populated database versions without
   replacing them; prove fresh/current schemas still open. This is independent
   of provider and backup implementation and owns `src-tauri/src/db/mod.rs`.
3. Personal providers: a shared local AI transport, supported user credentials,
   safe CLI integrations where supported, and truthful native capabilities.
4. Personal backup: portable recording bundles, safe restore, auto-export and
   retry/status controls. Use existing dependencies and synthetic fixtures.
5. Onboarding/settings and distribution: a clear personal-user path, optional
   managed services, consistent build configuration, current contributor and
   operator documentation, full license and release readiness checks.
6. Separate cleanup, independent correctness/security review, focused tests,
   repository verification, light/dark browser QA, and a reviewable PR.

Units 3–5 own native text transport/CLI, portable backup/import, and onboarding/build/docs respectively. Shared settings and
IPC registration changes integrate sequentially. Each implementation unit uses
its own branch/worktree; Rust builds share the governed cache sequentially.

## Acceptance

Fresh personal setup requires no maintainer credentials. Selected speech and AI
providers have clear requirements and errors. Credentials stay out of sync and
backup. Backups are portable and distinguish local completion from remote
upload. Unsupported database versions cannot silently produce an empty
library. Contributor instructions and public capability claims match code.

## Verification

Use synthetic data for provider protocol tests, database startup and portable
backup round trips, malformed/untrusted input, retries, and credential
exclusion. Run focused tests before package and repository gates. UI changes
require daybreak and a dark theme, including loading, error, disabled and empty
states. Run ticket/rules/privacy checks and `pnpm verify`; record any real
account/native tests that could not run. No live vendor billing is needed for
the contract tests.

## Work record

2026-11-03: User delegated product decisions and implementation. Deep research
and three independent evidence artifacts selected for the architecture phase.
M1 supervised work, maximum three concurrent workers, session-judgment budget
within repository ceilings; monetary usage is not measured.
