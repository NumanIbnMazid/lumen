# Review of PRs #348 and #349 — 2026-09-09

Reviewed PR #348 at commit e538ac73157513c83ff006384e68a7aa491197cf (`origin/review-pr-348`) and PR #349 at commit 68525d058ab08e1e5ebe884c0ae03bd225d7d73e (`origin/review-pr-349`), against their merge base and current `origin/main` at commit f2fd01b6. Source was read using Git objects; no checkout, source edit, commit, push, or merge was performed.

## Findings, most serious first

1. **[P1] PR #349 introduces an environment/session lock-order deadlock.** At `apps/desktop/src-tauri/src/sync/turso.rs:3319` on `origin/review-pr-349`, `prefers_lumen_cloud_sync_auth_token_over_supabase_access_jwt` acquires the newly shared environment lock and then `test_session_guard()` at line 3320. The same ordering appears at 3335–3336, 3356–3357, and 3369–3370. Conversely, `transcription/speechmatics.rs:3295` acquires the session guard first, then the new `TestEnvVars::set` at line 3325 acquires the environment lock; its second reconnect test does the same at 3404/3439, and `transcription/reconnect_injector.rs` does so at 159/182. If the reconnect test holds session while a credential test holds environment, each waits forever for the other. These are blocking mutex acquisitions before the reconnect test's async timeout, so that timeout does not rescue the suite. This is introduced by replacing the previously independent environment mutex with the shared one. **Fix:** establish one lock order for every test needing both guards (for example environment first, then session), preferably through a combined scoped helper that also restores the variables before either lock is released. Verify the concurrent test groups with a bounded timeout; nextest process isolation alone cannot prove this shared-process deadlock fixed. The finding is confirmed from the two actual call paths; I did not run a hanging reproduction.

No other serious correctness defect was found in the reviewed diffs. PR #348 adds a dated historical handoff only; it does not change executable behavior or gates.

## Integration notes

- PR #349 changes only test-only Rust helpers/call sites and an existing Biome exception's path matching. It does not remove assertions, lower speaker thresholds, or skip tests. The custom combobox already has the inspected ARIA attributes and keyboard handlers; expanding the same existing exception to work from the package directory is reasonable.
- Repair #349's lock ordering before landing it. Preserve the newer `BoundaryPlanningTestOwner` implementation already on the speaker branch when reconciling `embedding_worker.rs`: it adds scoped hook cleanup on drop as well as serialization. Do not replace the modern worker wholesale with this old PR's file.
- #348 can integrate independently, but its August 29 operational claims are stale today: lines 7–8 describe the old main and open branches, lines 62–75 provide an old merge order, and lines 439–442 prescribe reauthentication/recreating board items. Add an explicit archival notice directing readers to the current status board/runbook before merging; preserve the historical measurements rather than presenting them as current acceptance evidence. The opening also says three branches while its table contains six PRs. This is a documentation clarity issue, not an executable merge blocker.
- Neither PR includes the current speaker accuracy repairs. Merging them cannot resolve the latest TypeScript/Rust or live attribution failures, and old claimed parity runs do not establish parity for the current integration commit.

## Verification limits

I read the complete PR diffs, surrounding lock implementations/call sites, relevant main/speaker-branch overlaps, combobox attributes/handlers, and the full added handoff. I did not run compilation, tests, hosted CI, native UI, or vendor calls. Root owns current-commit local verification and merge decisions. No test or CI pass is claimed by this review.
