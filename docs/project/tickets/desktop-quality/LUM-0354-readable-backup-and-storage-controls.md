# LUM-0354: Make personal backups readable, selective and space-aware

**Status:** Done
**Landed:** 1b5f321d198bea63f769e77bfd2500a4da398566
**Issue:** #579
**Created:** 2026-11-04
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Related:** LUM-0348 / #565; LUM-0355 / #581

## Problem
Users cannot navigate hashed backup folders, choose which meeting content leaves the device, or understand and control backup disk use. The current single-folder export is not direct cloud synchronization. An unavailable or oversized audio file can fail an entire text backup; changed notes can duplicate full audio across revisions.

## Scope
Audit and improve local and user-managed cloud-folder backup destinations, explicit off-by-default backup and audio controls, separate transcript/recap/notes selection, readable date/title folders, bounded revision storage, actionable per-destination status, app/backup/free-space accounting and safe cleanup controls. Keep local library and original backups intact during implementation. Direct Google Drive OAuth and verified remote upload require a separately tracked provider integration; a successful local folder write must never be presented as remote synchronization.

## Plan
1. Investigate personal_backup model/files/service, existing local storage accounting, restore and UI; research official cloud requirements and tested open-source patterns.
2. Add content selection applied to every portable payload, readable collision-safe naming, reliable text-only completion when optional audio is unavailable, bounded work and space-aware writes. Preserve older restore formats.
3. Expose explicit local versus cloud-client folder destinations and independent consent, disk usage/free-space/backup status, storage limits and previewed cleanup limited to owned redundant backups. Never delete original recordings automatically.
4. Document defaults, format, restore, cloud-folder boundaries and direct-cloud follow-up. Test synthetic destination failures, selections, naming collisions, space limits and safe cleanup.

## Acceptance
- Automatic backup and audio default off; audio warning states its potentially large size.
- Users choose which text content to include; excluded content does not leak through recording.json or derived exports.
- Folder names are understandable and stable without sacrificing collision safety or integrity validation.
- Text backup can complete with an explicit partial-success notice when optional audio cannot be backed up.
- Disk accounting and limits are honest about scope; cleanup requires explicit selection and preserves local library and unowned files.
- UI distinguishes local write from cloud-client transport and actual remote upload; no fake connected-cloud claim.
- Existing backups restore, current source data is untouched, and changed states work in daybreak and midnight.

## Verification
Focused synthetic Rust/React regression tests, independent correctness/security review, browser design QA with synthetic data, full pnpm verify and ticket/rules/privacy checks. No private library changes, real cloud uploads, credentials, or paid calls during verification.

## Rollout and limits
Existing backup destinations require visible migration/default compatibility; never silently widen exported content or enable cloud/audio. Direct provider integration is tracked separately once research identifies registration requirements. Existing user backups are not automatically renamed or removed. Cleanup only runs after its explicit UI action, never during this development session.

## Refined brief and work record
2026-11-04: Owner requested backup/sync reliability, explicit cloud destinations, per-content controls, readable folders, disk usage and cleanup. Selected independent source/protocol research, scoped native/UI implementation and independent security review. Parent retains ticket and integration ownership.
GOAL: Make backup contents, location and disk cost understandable and controllable.
CONTEXT: Existing portable schema1 uses one folder, all text, hashed meeting folders and UUID revisions; cloud folders are transported externally.
SCOPE: Safe backup/storage foundation described above. Direct OAuth is a separate provider unit, not an implied folder capability.
ACCEPTANCE: Criteria above, including restore compatibility and fail-safe cleanup.
VERIFICATION: Synthetic unit tests, browser QA, full gates, independent review, green CI.
BUDGET: Remains within original run ending 2026-11-03T22:19:44Z; no new units after21:31Z. No paid services.
ASSUMPTIONS: Preserve existing source recordings and backups, cloud and audio opt-in only, report remote verification separately.

2026-11-04 verification: 54 synthetic native tests and 22 component tests passed; 103 combined component/error tests passed. Clippy completed with 30 existing diagnostics outside backup code. Independent correctness/security review approved after fixing content completeness, filename limits, consent handling, manifest arithmetic, cleanup coverage and filesystem-race handling. Browser design QA covered defaults, errors, loading, limits, cleanup and keyboard focus in Daybreak/Midnight with synthetic command responses; no real user folders or cloud accounts were touched. Native cleanup executes on Unix only; other platforms show review-only guidance.

2026-11-04 delivery: PR #587 merged after all 13 hosted CI checks passed. Full local verification passed on the final product branch: 3,301 TypeScript and 2,586 Rust tests, with 84 and 79 skipped respectively. Ticket, rules and privacy checks passed. A separate integration review confirmed the combined ChatGPT and backup surfaces and passed 41 component tests. The personal macOS debug app was built from identical application sources, locally signed, verified and installed under the owner's existing restart authorization after a fresh idle check. Exactly one running instance loaded the verified installed executable; the previous app bundle was retained for rollback. This is local delivery, not a notarized release or native end-to-end QA.

New destinations and audio remain opt-in, with independent local/cloud-client controls, selected text content and a 5 GiB default cap. Existing consent and backups are preserved. Direct cloud sign-in and verified remote uploads remain Todo in LUM-0355 / #581; the current cloud-folder option requires the user's sync client and reports local writes only. No live cloud upload, private recording, backup deletion, restore, credential migration or ChatGPT sign-in/inference was exercised during delivery. Final delivery metadata receives independent review and the same canonical checks before run completion.
