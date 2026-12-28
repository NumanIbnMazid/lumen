# Audit: cloud sync (feature pass)

**Scope slug:** cloud-sync
**Kind:** feature audit
**Date:** 2026-05-17
**Revision:** r1
**Base:** `main` @ `e79432d`
**Scope:** Cloud sync feature inventory on `main` (not a single-PR diff)
**Auditor:** Cursor agent (Opus 4.7) — composed from three parallel sub-audits
**Supersedes:** _none_
**Superseded by:** _none yet_ — backfill when the next revision lands
**Related plans:** [cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md](./plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md)

> Lineage / versioning convention added retroactively per `docs/guides/06-FEATURE_AUDIT.md` §6 (`docs/guides/06-FEATURE_AUDIT.md`). Body below is unchanged and remains the original audit pass.

## Audit scope & intent

End-to-end cloud sync as it exists today: the Rust sync engine (`apps/desktop/src-tauri/src/sync/{mod,notifier,push_tick,pull_tick,supabase_auth,turso}.rs`), IPC boundary and DB glue (`ipc/{cloud_sync,supabase_auth,sync_queue,devices,diagnostics}.rs`, `batch_transcript_persist.rs`, `db/{transcript_document,long_text_backfill,materialised_view,mod}.rs`, sync schema migrations), and the frontend surface (`hooks/{useOnlineCloudSync,useSyncStatus}.ts`, `components/CloudSync*.tsx`, `pages/SignInPage.tsx`, `pages/Settings.tsx` cloud section, `windows/Main.tsx` init). Audited against `briefs/0014-cloud-sync-and-profiles.md`, `briefs/0015-cloud-sync-document-model.md`, and `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`. Out of scope: Turso server-side behaviour, Supabase GoTrue internals, and the cross-device sync sub-issues covered in `feat-0015-document-model-phase1-audit-2026-05-16.md` (not re-litigated here unless still open).

## Verdict

**Ship with follow-ups.** Cloud sync is functional and event-driven, but: (a) brief 0015's optimistic-concurrency / LWW guard is **not implemented** on transcript document push — concurrent edits across devices can silently overwrite each other (F1, amplified by the lack of a UI conflict path in F50); (b) the **pull watermark uses strict `>` against `max(updated_at)` per batch** so rows sharing the same millisecond at a `LIMIT` boundary can be permanently skipped (F2); (c) **full `encrypted_path` leaks** to the cloud despite the brief saying basename-only (F3); (d) most Turso push calls bypass the `with_remote_timeout` wrapper, so one hung TLS call wedges a whole tick (F4); (e) **batch ASR persistence omits the meeting `updated_at` bump + secondary enqueue** that the streaming path performs, so document/meeting versions drift (F6). On the user-flow side: the always-mounted activity indicator can strand on "Loading…" indefinitely when the status IPC keeps failing (F51), there is no in-app sign-up so first-run cloud adoption requires admin provisioning (F52), and the sole "Last sync error" pane is opaque text with no jump-to-meeting or retry-one affordance (F54). No data is lost on the happy path, and the queue is recoverable on crash, but the conflict-resolution story is currently best-effort LWW with cursor-edge holes and the user has almost no visibility / agency when sync sticks.

## Counts

| Severity | Count |
|----------|-------|
| Critical | 0     |
| High     | 8     |
| Medium   | 29    |
| Low      | 18    |
| Nit      | 6     |
| **Total**| **61**|

> F1–F49 were produced in the original pass; the initial counts table on `main` had Medium/Nit split as 19/8, but recounting the rendered findings showed the actual split was 22/5 (totalling 49 either way). The corrected baseline plus the F50–F61 additions land at the totals shown above. F50–F61 were added in a follow-up pass once the audit guide added the *Product gaps, missing features & user-flow bugs* dimension (see `docs/guides/06-FEATURE_AUDIT.md`). Severity calibration matches the updated rubric.

## Findings

> Numbering: original sub-audit IDs in parentheses (S = Rust sync, D = IPC/DB, U = UI). Severity and location preserved.

---

### [SEV-HIGH] F1 Transcript document push has no optimistic-concurrency guard (S1)

- **Severity:** High
- **Category:** Correctness / DB / Docs
- **Location:** `apps/desktop/src-tauri/src/sync/turso.rs:311-347`
- **Problem:** Remote write is a plain `INSERT OR REPLACE` with no `row_version` guard and no rows-affected check. Brief 0015 §4.3/§6.4 calls for LWW via monotonic `version` (or refused push when the remote is newer, followed by replay).
- **Impact:** Two devices editing the same meeting can silently lose whole-document updates; the sync engine has no conflict signal to drive replay logic, and the user has no visibility into clobbered edits.
- **Recommendation:** Implement guarded `UPDATE … WHERE row_version < ?` (or libsql conditional upsert), branch to pull-merge-replay on conflict, and add tests for concurrent version bumps.
- **Effort:** L

### [SEV-HIGH] F2 Pull cursor uses strict `>` against batch max — same-ms rows can be skipped (S2)

- **Severity:** High
- **Category:** Correctness / DB
- **Location:** `apps/desktop/src-tauri/src/sync/turso.rs:830-841` (and the same pattern at `:498`, `:633`, `:786`, `:886`, `:936`); cursor advances to `batch_max` in `apps/desktop/src-tauri/src/sync/pull_tick.rs:630-653`
- **Problem:** Each table runs `SELECT … WHERE updated_at > ? LIMIT N` and then advances the cursor to `max(updated_at)` in that batch. Rows sharing that max timestamp that fell outside the batch (`LIMIT` truncation, clock quantization) will never satisfy `> batch_max` on the next tick.
- **Impact:** Rare but real missed pulls; divergent libraries across devices until a later edit bumps `updated_at`.
- **Recommendation:** Composite cursor `(updated_at, id/meeting_id)` with lexicographic continuation, or `>=` plus idempotent dedupe, or a tie-breaker column. Add a regression test with duplicate timestamps + `LIMIT`.
- **Effort:** M

### [SEV-HIGH] F3 Full `encrypted_path` is pushed to Turso (S3)

- **Severity:** High
- **Category:** Security / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/sync/turso.rs:285-303`
- **Problem:** `upsert_recording_remote` sends `row.encrypted_path` unchanged to the cloud. Brief 0014 §E.5 specifies basename-only.
- **Impact:** Cloud DB (and anyone with read access to it) sees `/Users/<name>/…` or `C:\Users\<name>\…` paths.
- **Recommendation:** Strip to basename (or fully redact) on push; keep full path local. One-time migration to rewrite existing rows.
- **Effort:** M

### [SEV-HIGH] F4 Most Turso push calls bypass `with_remote_timeout` (S4)

- **Severity:** High
- **Category:** Perf / Errors / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/sync/turso.rs:99-128` (only `ping_remote` uses it); contrast `upsert_meeting_remote` (`:132-156`), `upsert_recording_remote` (`:285-307`), `upsert_transcript_document_remote` (`:311-347`)
- **Problem:** Comments describe per-call deadlines via `REMOTE_OP_TIMEOUT`, but the bulk push paths issue raw `conn.execute(...).await` with no inner timeout.
- **Impact:** A single hung libsql/TLS call blocks the whole tick until the outer 75s wrap-around (`push_tick.rs:174-178`, `:280-283`), holding the sync mutex and showing prolonged "syncing".
- **Recommendation:** Wrap every remote `execute`/`query` in `with_remote_timeout`, or set a global libsql deadline policy.
- **Effort:** M

### [SEV-HIGH] F5 `useSyncStatus` polls independently per consumer — IPC chatter scales with mounts (U1)

- **Severity:** High
- **Category:** Perf
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts:16-52`; consumers `apps/desktop/src/components/CloudSyncActivityIndicator.tsx:8-9`, `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:41-42`
- **Problem:** Each hook instance runs its own `setTimeout`/poll chain to `get_sync_status_summary`. With the indicator always mounted (`windows/Main.tsx:15`) and Settings or SessionDetail open simultaneously, steady-state IPCs roughly multiply (2.5s base; 500ms while syncing).
- **Impact:** Doubled/tripled SQLite + IPC traffic and React re-renders on heavier screens.
- **Recommendation:** Lift the sync snapshot to a singleton store (`useSyncExternalStore` pattern like `useRecording`), with one poll + many subscribers.
- **Effort:** M

### [SEV-HIGH] F6 Batch transcript persistence omits meeting bump + dual enqueue (D1)

- **Severity:** High
- **Category:** Cross-layer / DB / Correctness
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs:4315-4346` vs `apps/desktop/src-tauri/src/db/transcript_document.rs:405-424`
- **Problem:** `clear_and_apply_transcript_document_with_rebuild` only enqueues `transcript_document`, while `apply_transcript_document_with_rebuild_inner` also `UPDATE meeting SET updated_at` and enqueues `meeting`. Batch ASR uses the former (`batch_transcript_persist.rs:216-217`).
- **Impact:** Cloud row versions / "meeting changed" signals diverge from the streaming path; conflict logic keyed on parent freshness misses ordering guarantees.
- **Recommendation:** Align batch path with `apply_transcript_document_with_rebuild_inner` (same `updated_at` bump + `Meeting` enqueue inside the same transaction), or formalise the document-only contract and update consumers.
- **Effort:** S

---

### [SEV-MEDIUM] F7 Refresh token defaults to a JSON file, not OS keychain (S5)

- **Severity:** Medium
- **Category:** Security / Docs
- **Location:** `apps/desktop/src-tauri/src/sync/supabase_auth.rs:249-293`
- **Problem:** Unless `secure_token_storage` is enabled, the refresh token is written to `supabase_refresh_token.json` (0600 on Unix). Brief 0014 §A.2 still calls for Stronghold/keychain; runbook §7 documents the file path. Brief vs runbook vs code are out of sync.
- **Impact:** Higher exposure on synced home directories or malware running as the user vs keychain-isolated storage.
- **Recommendation:** Align default with brief (keychain/Stronghold) or explicitly downgrade the brief + threat model; flip `secure_token_storage` to the shipped default when ready.
- **Effort:** M

### [SEV-MEDIUM] F8 `last_successful_sync_at` stamped while queue still has pending rows (S6)

- **Severity:** Medium
- **Category:** Observability / UX
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:401-412`
- **Problem:** `record_successful_sync_now()` runs when `push_ok && pull_ok`, before the `pending_after == 0` check that gates `SyncTickOutcome::Clean`.
- **Impact:** UI/diagnostics can show "recent successful sync" while `sync_state` still has outstanding `pending_push` (push round cap, transient reverts).
- **Recommendation:** Only record a "successful full round-trip" when `pending_after == 0 && !hit_round_cap`. Optional: split metrics into "remote reachable" vs "queue empty".
- **Effort:** S

### [SEV-MEDIUM] F9 Whole-tick `tokio::time::timeout` cancels in-flight work mid-push/pull (S7)

- **Severity:** Medium
- **Category:** Concurrency / Correctness
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:280-294`
- **Problem:** On timeout the inner future is dropped; partial remote/local side-effects depend on libsql + SQLite drop semantics, not "all-or-nothing".
- **Impact:** Rare torn state + retry reliance; possible duplicate or confusing error patterns.
- **Recommendation:** Document expected behaviour; prefer cooperative deadlines per operation (see F4). Verify `sync_state` machine stays consistent after partial rounds.
- **Effort:** M

### [SEV-MEDIUM] F10 Only `private_note` retries with a fresh remote connection on auth errors (S8)

- **Severity:** Medium
- **Category:** Errors / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs:848-883`
- **Problem:** If the Supabase JWT expires mid-pull, only `private_note` detects `is_turso_auth_error_message` and reconnects; other tables fail until the next tick.
- **Impact:** Inconsistent recovery; long pulls fail "early" tables until next tick even when a fresh JWT would fix auth.
- **Recommendation:** Centralise "open or refresh remote conn" once per table step, or reconnect on auth-error pattern for every table.
- **Effort:** S

### [SEV-MEDIUM] F11 Turso auth-error heuristic omits 403 / forbidden wording (S9)

- **Severity:** Medium
- **Category:** Errors
- **Location:** `apps/desktop/src-tauri/src/sync/turso.rs:57-61`
- **Problem:** `is_turso_auth_error_message` matches `401` / `unauthorized` / `invalid token` only.
- **Impact:** 403 permission revocations may not trigger recovery (needs verification against real libsql error strings).
- **Recommendation:** Capture real Hrana error samples, extend matching, add tests with mocked error strings.
- **Effort:** S

### [SEV-MEDIUM] F12 Push path is N× round-trips and clones large blobs per row (S10)

- **Severity:** Medium
- **Category:** Perf
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:525-857` (per-id loops); `turso.rs:332-334` (`row.content.clone()` into bind tuple)
- **Problem:** Each queued row does `spawn_blocking` + remote `execute`; transcript documents clone full gzip blobs per upsert.
- **Impact:** CPU/memory churn and wall-clock latency on large libraries or big transcripts; competes with the outer tick timeout.
- **Recommendation:** Batch where libsql allows; avoid extra clones (`Arc<[u8]>` / borrowed params); consider streaming or chunking for huge blobs.
- **Effort:** M

### [SEV-MEDIUM] F13 Per-row push for summary/recap/notes (brief 0015 Phase 4 target) (S11)

- **Severity:** Medium
- **Category:** Architecture / Docs / Perf
- **Location:** `apps/desktop/src-tauri/src/sync/mod.rs:127-133`, `SYNC_STATE_CLAIM_ORDER_BY:159-173`; `pull_tick.rs:662-197`
- **Problem:** `SyncPushTable` and pull steps still include `summary`, `summary_section`, `summary_action_item`, `summary_timestamp`, `private_note` alongside `transcript_document`. Brief 0015 targets a single `summary_document` / `private_notes_document` row per meeting.
- **Impact:** Continued multi-row cloud footprint and conflict surface vs the document-LWW plan; more push/pull work than the "~1 row per meeting" goal.
- **Recommendation:** Track as an explicit brief gap; schedule cutover + Turso migration per 0015.
- **Effort:** L

### [SEV-MEDIUM] F14 `pull_once_after_ping` keeps only the last failing table name (S12)

- **Severity:** Medium
- **Category:** Observability
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs:144-154`, `:200-202`
- **Problem:** `last_err` is overwritten in the `pull_step!` macro; earlier failures only land in logs.
- **Impact:** Returned IPC/diagnostic string can hide the root-cause table when multiple pulls fail.
- **Recommendation:** Accumulate a `Vec` of failures, or first-failure-wins with counts.
- **Effort:** S

### [SEV-MEDIUM] F15 `trigger_cloud_sync_now` reports success even when the tick fails (D2)

- **Severity:** Medium
- **Category:** UX / Errors / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:65-74`; `apps/desktop/src-tauri/src/sync/push_tick.rs:271-272`
- **Problem:** Command always returns `Ok(())` after `run_cloud_sync_tick`, discarding the `SyncTickOutcome` (`let _ = run_cloud_sync_tick_bounded…`).
- **Impact:** "Sync now" gives no feedback on failure; users assume success while queue/Turso errors only surface indirectly.
- **Recommendation:** Use `run_cloud_sync_tick_bounded` / `_with_outcome`, map `NeedsRetry` to `Err` or a structured `Result` for the UI.
- **Effort:** S

### [SEV-MEDIUM] F16 Sign-in DB stamps / preference queue failures are swallowed (D3)

- **Severity:** Medium
- **Category:** Errors / Cross-layer
- **Location:** `apps/desktop/src-tauri/src/ipc/supabase_auth.rs:68-76` (password), `:91-99` (OAuth)
- **Problem:** On `spawn_blocking` failure, code only `log::warn!(…)` and still returns `Ok(status)` to the frontend.
- **Impact:** User appears signed in while `cloud_sync_actor_user_id` / preference queue never updated; sync scoped by user can misbehave until next write or restart.
- **Recommendation:** Propagate `Err` to the caller, or return a degraded auth status so the UI can force retry or sign-out.
- **Effort:** S

### [SEV-MEDIUM] F17 LZ1 backfill ignores `sync_transcript_document_snapshot` errors and still marks completion (D4)

- **Severity:** Medium
- **Category:** Errors / DB / Observability
- **Location:** `apps/desktop/src-tauri/src/db/long_text_backfill.rs:76-84`
- **Problem:** `let _ = db.sync_transcript_document_snapshot(mid, "lz1_backfill");` drops errors; `app_meta` flag is written unconditionally afterward.
- **Impact:** Relational text is LZ1-compressed, but `transcript_document` blob may stay stale; cloud push could ship an uncompressed snapshot until another writer fixes it; backfill won't rerun.
- **Recommendation:** Aggregate errors, only set `META_KEY` after snapshots succeed (or store partial progress and retry).
- **Effort:** M

### [SEV-MEDIUM] F18 LZ1 backfill updates `transcript_segment` without bumping `updated_at` (D5)

- **Severity:** Medium
- **Category:** DB / Correctness
- **Location:** `apps/desktop/src-tauri/src/db/long_text_backfill.rs:107-113`
- **Problem:** `UPDATE transcript_segment SET text = ?1 WHERE id = ?2` doesn't touch `updated_at`; enqueue uses `TranscriptDocument` + `Meeting`.
- **Impact:** Consumers comparing relational `transcript_segment.updated_at` (or future partial replication) see inconsistent change metadata; harder to detect doc-vs-relational drift.
- **Recommendation:** Set `updated_at = now_ms()` alongside text changes, or formally deprecate segment-level timestamps and document that only `transcript_document` + `meeting` replicate.
- **Effort:** S

### [SEV-MEDIUM] F19 `sync_recent_push_error` DB error hidden in status summary (D6)

- **Severity:** Medium
- **Category:** Errors / Observability
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:111-114`
- **Problem:** `db.sync_recent_push_error().unwrap_or(None)` converts DB errors into `None`.
- **Impact:** Under DB pressure or schema issues, the UI loses the specific "why pending" string while still showing `Pending`.
- **Recommendation:** `map_err` like `sync_pending_count`; log + surface a generic "Could not read sync diagnostics".
- **Effort:** S

### [SEV-MEDIUM] F20 `peek_sync_queue` exposes primary keys to any IPC caller (D7)

- **Severity:** Medium
- **Category:** Security / Architecture
- **Location:** `apps/desktop/src-tauri/src/ipc/sync_queue.rs:7-16`
- **Problem:** Unauthenticated `#[tauri::command]` returns `(table_name, row_id)` tuples for meetings, devices, notes, etc.
- **Impact:** Easier correlation / enumeration for any code in the webview context; widens blast radius of XSS or malicious bundled scripts.
- **Recommendation:** Gate behind a debug/dev build, capability, or redact `row_id` to hashes; align with the "private command surface" expectation.
- **Effort:** M

### [SEV-MEDIUM] F21 Missing automated tests for enqueue ↔ document ↔ queue semantics (D16)

- **Severity:** Medium
- **Category:** Testing
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs:7356-7374` (only snapshot/peek smoke tests); no in-repo parity test for `clear_and_apply…` vs `apply_transcript_document_with_rebuild_inner`
- **Problem:** No regression test asserting `meeting.updated_at` bump + dual enqueue after batch apply; no document↔relational hash drift check; no idempotent pull/push harness at the IPC boundary.
- **Impact:** Regressions like F6 can ship unnoticed.
- **Recommendation:** Rust tests asserting `sync_state` rows + `meeting.updated_at` after `clear_and_apply…`; doc↔relational hash test after materialised rebuild; optional integration test for enqueue ordering.
- **Effort:** L

### [SEV-MEDIUM] F22 No tests for pull cursor monotonicity, duplicate timestamps, or push round-trip (S17)

- **Severity:** Medium
- **Category:** Testing
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs` (no `#[test]`); `push_tick.rs:1134-1164` (only env-parse / clamp / tick-flag smoke)
- **Problem:** Critical sync semantics (F1, F2) have no in-module regression tests; `turso.rs` / `mod.rs` tests cover credentials and SQL constants only.
- **Impact:** High risk of regressing missed-row or conflict bugs.
- **Recommendation:** SQLite fixture + mock remote for cursor/`LIMIT` tests; document-level conflict tests per brief 0015 §11.
- **Effort:** L

### [SEV-MEDIUM] F23 `busy` flag mislabels "Sync now" while sign-out is in flight (U2)

- **Severity:** Medium
- **Category:** UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:77-103`, `:232-261`
- **Problem:** A single `busy` flag guards `onSyncNow` and `onSignOut`; while signing out, the primary button caption reads "Syncing…".
- **Impact:** Misleading status copy; weakens trust in sync wording.
- **Recommendation:** Split into `syncBusy` / `authBusy`; derive button label from the last invoked action.
- **Effort:** S

### [SEV-MEDIUM] F24 Post-sign-in `trigger_cloud_sync_now` failures are silently dropped (U3)

- **Severity:** Medium
- **Category:** Errors
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:55-58`, `:72-75`
- **Problem:** After successful sign-in, `invoke('trigger_cloud_sync_now').catch(() => {})` discards all errors (already-running, offline, IPC failure).
- **Impact:** Users believe first sync kicked off; queue may stay pending with no surfaced reason.
- **Recommendation:** Non-blocking toast/banner using `describeUnknownError`, or rely on polling copy but avoid the empty catch; consider scheduled retry.
- **Effort:** S

### [SEV-MEDIUM] F25 `get_sync_status_summary` failures collapse to perpetual "Loading…" (U4)

- **Severity:** Medium
- **Category:** UX
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts:32-37`, `:60-62`
- **Problem:** Invoke errors reset state to `null`; `describeSyncStatus(null)` renders "Loading…" with no degraded branch.
- **Impact:** A persistently failing IPC (migration bug, corrupted bridge) strands the headline in an indeterminate loading state with no recovery hint.
- **Recommendation:** After N failures, expose a muted "Cannot read sync status" + retry/diagnostics link.
- **Effort:** S

### [SEV-MEDIUM] F26 Background online sync errors are swallowed entirely (U5)

- **Severity:** Medium
- **Category:** Observability
- **Location:** `apps/desktop/src/hooks/useOnlineCloudSync.ts:15-18`
- **Problem:** `invoke('trigger_cloud_sync_now').catch(() => {})` discards rejection with no telemetry or status pass-through.
- **Impact:** Automated catch-up silently fails on flaky networks; only later polling reveals problems.
- **Recommendation:** Pipe through `recordClientError`/`log` patterns used elsewhere, or propagate to sync summary.
- **Effort:** S

### [SEV-MEDIUM] F27 Runtime sync `status` strings are not narrowed; bogus enum reads as synced (U6)

- **Severity:** Medium
- **Category:** Cross-layer
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts:54-109`, `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:18-32`
- **Problem:** TS typing is exhaustive at compile time, but deserialization can produce unexpected `status` strings if contracts drift; the final branch falls through to "All changes saved to the cloud".
- **Impact:** False-green status on contract drift between serde and TS unions.
- **Recommendation:** Runtime type guard; treat unknown as `warn` / "Sync status unavailable".
- **Effort:** S

### [SEV-MEDIUM] F28 Sign-in / cloud panel tests omit high-risk flows (U13)

- **Severity:** Medium
- **Category:** Testing
- **Location:** `apps/desktop/src/pages/SignInPage.test.tsx:62-225`, `apps/desktop/src/components/CloudSyncSettingsPanel.test.tsx:94-112`
- **Problem:** No coverage for Google OAuth, password reset success/failure, sign-out → immediate re-sign-in, `trigger_cloud_sync_now` rejecting after login, or all five sync states.
- **Impact:** Auth-edge regressions slip past CI.
- **Recommendation:** Extend Vitest mocks to assert IPC ordering / errors; stabilise with fake timers where needed.
- **Effort:** M

---

### [SEV-LOW] F29 Token-refresh failures only `log::warn`, no diagnostic counter (S13)

- **Severity:** Low
- **Category:** Errors
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:309-315`
- **Problem:** Refresh failure only warns; the code continues with the existing bearer (intentional per `supabase_auth.rs:677-680`), but operators won't see that refresh is broken until hard expiry.
- **Impact:** Harder support triage at the moment the access token actually expires.
- **Recommendation:** Increment a diagnostic counter or surface "session refresh failing" in technical details when refresh errors repeat.
- **Effort:** S

### [SEV-LOW] F30 `register_cloud_sync_emitter` silently skips on mutex poison / missing app (S14)

- **Severity:** Low
- **Category:** Standards
- **Location:** `apps/desktop/src-tauri/src/sync/mod.rs:69-87`
- **Problem:** Uses `Mutex` without poison recovery (contrast `supabase_auth`); `emit` ignores send errors.
- **Impact:** After rare poison, transcript-document UI events may never fire until restart.
- **Recommendation:** Mirror the poison-recovery pattern or `try_lock` + log.
- **Effort:** S

### [SEV-LOW] F31 `parse_gotrue_error` may echo raw auth body into errors/logs (S18)

- **Severity:** Low
- **Category:** Security / Observability
- **Location:** `apps/desktop/src-tauri/src/sync/supabase_auth.rs:345-357`
- **Problem:** On unknown error shape, message includes the first 200 chars of the body.
- **Impact:** Low likelihood, but conflicts with "never log secrets" — edge cases could contain sensitive hints.
- **Recommendation:** Redact `password`-shaped fields / clip to structured codes only.
- **Effort:** S

### [SEV-LOW] F32 Diagnostics reads cloud URL from env while UI uses cached config (D8)

- **Severity:** Low
- **Category:** Cross-layer / Observability
- **Location:** `apps/desktop/src-tauri/src/ipc/diagnostics.rs:84-87` vs `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:14-51`
- **Problem:** `get_diagnostic_info` uses `std::env::var("LUMEN_CLOUD_SYNC_URL")` directly; `get_sync_status_summary` uses `CLOUD_SYNC_CONFIG` snapshot.
- **Impact:** Support export can disagree with in-app "sync disabled" after mid-process env / `dotenvy` changes.
- **Recommendation:** Reuse `cloud_sync_url_configured()` / shared helper.
- **Effort:** S

### [SEV-LOW] F33 Empty `sync_transcript_document_snapshot` cleanup is two separate locked operations (D9)

- **Severity:** Low
- **Category:** Concurrency / Correctness
- **Location:** `apps/desktop/src-tauri/src/db/transcript_document.rs:411-426`
- **Problem:** First `lock()` → `DELETE sync_state…` → `DELETE transcript_document…` → return; not one transaction.
- **Impact:** Rare transient inconsistency between queue row and document row (usually self-healing).
- **Recommendation:** Single short transaction for both deletes.
- **Effort:** S

### [SEV-LOW] F34 `sync_state` has no `pending_at` / FIFO metadata (D10)

- **Severity:** Low
- **Category:** DB / Architecture
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs:467-474` (`M17_CLOUD_SYNC_LOCAL_SCHEMA`)
- **Problem:** Columns are `table_name`, `row_id`, `state`, `last_error`, `server_version`; no enqueue-timestamp index.
- **Impact:** Limits fairness, stuck-row debugging, and future worker policies.
- **Recommendation:** If fairness matters, add `pending_at` default `now_ms` on (re)enqueue + index `(state, pending_at)`.
- **Effort:** M

### [SEV-LOW] F35 `peek_sync_queue` ordering differs from push claim ordering (D11)

- **Severity:** Low
- **Category:** Observability / Architecture
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs:2224-2233` vs `apps/desktop/src-tauri/src/sync/mod.rs:159-173`
- **Problem:** Peek sorts by state, `table_name`, `row_id` — not the dependency `CASE table_name …` order used for claims.
- **Impact:** Developers misread queue "head" vs actual push order.
- **Recommendation:** Reuse `SYNC_STATE_CLAIM_ORDER_BY` in peek (for pending rows) or document the mismatch.
- **Effort:** S

### [SEV-LOW] F36 Batch persist runs speaker discovery with silently empty speakers on DB error (D12)

- **Severity:** Low
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/batch_transcript_persist.rs:95-117`
- **Problem:** `if let Ok(mut rows) = db.get_speakers(meeting_id)` swallows errors.
- **Impact:** On transient DB error, overlap-based speaker preservation is skipped; more duplicate "new" speakers than intended.
- **Recommendation:** Bubble `Err` instead of treating as empty.
- **Effort:** S

### [SEV-LOW] F37 Diagnostics bundle includes email + push error samples (PII surface) (D15)

- **Severity:** Low
- **Category:** Security / Observability
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:94-96` (`user_email`); `apps/desktop/src-tauri/src/ipc/diagnostics.rs:67-137` (`SyncQueueSnapshot.pending_push_error_samples` from `db/mod.rs:2194-2205`)
- **Problem:** Error strings could contain snippet fragments; auth status includes email by design but is copied into diagnostic export.
- **Impact:** Support bundles can hold more PII than operators expect when pasted to third parties.
- **Recommendation:** Further clamp/redact error samples; document the `DiagnosticInfo` contents, or gate detailed errors.
- **Effort:** S

### [SEV-LOW] F38 `pending_changes` JS-side precision risk for pathological queues (U7)

- **Severity:** Low
- **Category:** Cross-layer
- **Location:** `apps/desktop/src/lib/diagnosticsTypes.ts:57-60`; `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:329-332`
- **Problem:** Rust `i64` → JSON → JS `number` cannot represent counts beyond `Number.MAX_SAFE_INTEGER`.
- **Impact:** Incorrect counts in diagnostics for pathological installs (unlikely in practice).
- **Recommendation:** Clamp/format on backend when large, or cap display ("10M+").
- **Effort:** S

### [SEV-LOW] F39 Accent buttons use literal `text-white` — daybreak contrast not verified (U8)

- **Severity:** Low
- **Category:** UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:234-243`; `apps/desktop/src/pages/SignInPage.tsx:389-397`
- **Problem:** Primary CTAs use `text-white` on accent gradient. Theming rule requires verifying contrast on `daybreak`.
- **Impact:** Possible insufficient contrast on the lightest theme if accent tokens shift.
- **Recommendation:** Verify against WCAG on `daybreak`; switch to a token-driven text colour if gradient changes.
- **Effort:** S

### [SEV-LOW] F40 Settings cloud summary lacks `aria-live` for the dynamic headline (U9)

- **Severity:** Low
- **Category:** UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:186-200` vs `apps/desktop/src/components/CloudSyncActivityIndicator.tsx:12-15`, `:40-48`
- **Problem:** Activity indicator announces via `aria-live="polite"`; the detailed Settings status text does not.
- **Impact:** Assistive-tech users miss the canonical five-state changes when focused inside Settings.
- **Recommendation:** Add `aria-live="polite"` + `aria-relevant` (avoid chatter every poll).
- **Effort:** S

### [SEV-LOW] F41 Diagnostics may expose low-level paths/schemas in disclosure (U10)

- **Severity:** Low
- **Category:** Security
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:367-378`, `:213-230`
- **Problem:** Renders `lastTursoPingDiagnostic` and `summary.recentPushError` verbatim; relies on backend redaction (`clip_sync_diag_line`).
- **Impact:** Sensitive paths or SQL could appear in screenshots.
- **Recommendation:** Frontend strip path patterns (similar to `redactPaths` in `userFacingError.ts`) before render.
- **Effort:** M

### [SEV-LOW] F42 Sign-in surfaces raw Supabase user id (U11)

- **Severity:** Low
- **Category:** UX
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:183-198`
- **Problem:** Full account id is rendered when present.
- **Impact:** Slightly increased exposure in shoulder-surfing / bug-report screenshots.
- **Recommendation:** Hide behind a disclosure or truncate with expand; keep behind Diagnostics bundle only.
- **Effort:** S

### [SEV-LOW] F43 Minimal email/password sanity beyond disabled state (U12)

- **Severity:** Low
- **Category:** Standards
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:323-332`, `:389-397`
- **Problem:** Button enables on non-empty password without `trim()`; whitespace-only passwords still submit.
- **Impact:** Extra round-trips and generic server errors.
- **Recommendation:** Trim email/password on submit; optional format hint before invoke.
- **Effort:** S

### [SEV-LOW] F44 Mutex `unwrap()` on poison across DB sync helpers (D14)

- **Severity:** Low (aggregated)
- **Category:** Concurrency / Standards
- **Location:** e.g. `db/transcript_document.rs:405, :434, :470, :490`; `db/long_text_backfill.rs:26, :46, :75`; `db/mod.rs:4320`
- **Problem:** `self.conn.lock().unwrap()` panics on poison.
- **Impact:** Rare hard crash vs structured `DbError`.
- **Recommendation:** Map poison to `DbError` (or use `crate::sync_util::safe_lock` introduced in the recording audit).
- **Effort:** M

---

### [SEV-NIT] F45 Stale doc: `max_push_rounds_per_tick` says default 40 (S15)

- **Severity:** Nit
- **Category:** Docs / Standards
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:212-214` vs `:181`
- **Problem:** Doc comment says "default 40"; `DEFAULT_MAX_PUSH_ROUNDS` is `10`.
- **Recommendation:** Update comment to match code and env override text.
- **Effort:** S

### [SEV-NIT] F46 No correlation ID across ping/push/pull within one tick (S16)

- **Severity:** Nit
- **Category:** Observability
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs`, `pull_tick.rs`, `turso.rs`
- **Problem:** Logs are useful but cannot be grouped per tick without timestamps.
- **Recommendation:** Optional short hex `tick_id` in each `cloud sync …` line for one process.
- **Effort:** S

### [SEV-NIT] F47 Module doc contradicts `get_sync_status_summary` behaviour (D13)

- **Severity:** Nit
- **Category:** Docs
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:7-8` vs `:111-114`
- **Problem:** Comment claims the function does "not scan `sync_state`", but implementation calls `sync_pending_count` and `sync_recent_push_error`.
- **Recommendation:** Update doc to "bounded indexed queries, not full queue scans / peek".
- **Effort:** S

### [SEV-NIT] F48 "Sync run complete." copy is optimistic (U14)

- **Severity:** Nit
- **Category:** Observability
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:77-88`
- **Problem:** `setLastAction('Sync run complete.')` fires after `trigger_cloud_sync_now` resolves; downstream queue/network errors only surface via polled summary.
- **Recommendation:** Tie wording to polled `summary.status` / `recentPushError`, or soften copy ("Requested sync").
- **Effort:** S

### [SEV-NIT] F49 Brief mentions a sign-in **modal** but we ship a routed page (U15)

- **Severity:** Nit
- **Category:** Docs
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:19-410` (full-page route)
- **Problem:** Audit checklist references a focus-trapped modal that doesn't exist.
- **Recommendation:** Align docs/brief language with the routed-page pattern.
- **Effort:** S

---

## Product gaps, missing features & user-flow bugs (addendum)

> Added in a follow-up pass on the new audit dimension. These findings ask *"is the product wrong, incomplete, or painful?"* rather than *"is the code wrong?"*. They overlap deliberately with engine-level findings above (e.g. F1, F25, F48) where a code-level bug also produces a user-flow gap — duplication is intentional so the product picture stands on its own.

### [SEV-HIGH] F50 No conflict-resolution surface — clobbered cross-device edits are invisible to the user

- **Severity:** High
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:213-231` (the only "Last sync error" surface); `apps/desktop/src/hooks/useSyncStatus.ts:55-109` (no conflict status in the enum); `apps/desktop/src-tauri/src/sync/turso.rs:311-347` (engine has no conflict signal — F1)
- **Problem:** F1 documents that transcript document push is unguarded `INSERT OR REPLACE`. Even after the engine grows an OCC guard, today's UI has *no* path for the user to: see that a conflict happened, view the local-vs-remote diff, choose a winner, or roll back. The status enum lacks a `conflict` state; "Last sync error" is plain text. Two devices editing the same meeting silently keep the last writer's version with no breadcrumb.
- **Impact:** Data-loss class outcome — users who edit on a phone + laptop (the stated cross-device use case in brief 0014 §E) cannot recover overwritten notes/recap edits, and never learn it happened.
- **Recommendation:** Define a `conflict` status + per-meeting "needs review" badge surfaced on the session list; persist the displaced revision so the user can `Restore` it. Smallest first step: when push 412/409s after OCC lands, write a `conflict_pending` row keyed by meeting id and surface it as a banner in `SessionDetail` and Settings.
- **Effort:** L

### [SEV-HIGH] F51 Activity indicator strands on "Loading…" indefinitely on persistent IPC failure

- **Severity:** High
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/components/CloudSyncActivityIndicator.tsx:10-25`; `apps/desktop/src/hooks/useSyncStatus.ts:32-37`
- **Problem:** When `get_sync_status_summary` rejects, `useSyncStatus` sets `snap = null`, which renders the indicator as a perpetual spinner with title "Loading sync status" — there is no fallback, no escape hatch, no retry button. The indicator is always mounted in the main window (`apps/desktop/src/windows/Main.tsx`), so a stuck IPC bridge (migration bug, panicked actor, packaging mistake) leaves the user staring at a spinning pill they cannot dismiss or diagnose. This is the cross-layer "user-flow dead end" form of the F25 engine finding.
- **Impact:** Permanent on-screen chrome with no recovery affordance; trust-eroding because the user assumes sync is mid-flight when it isn't.
- **Recommendation:** After N consecutive load failures (≥5), switch the pill to a muted "Sync status unavailable — open Settings" with a retry icon, or hide it entirely after a longer streak. Surface the same hint in `describeSyncStatus(null)` so Settings is consistent.
- **Effort:** S

### [SEV-MEDIUM] F52 No in-app sign-up / account creation — first-run cloud adoption requires out-of-band provisioning

- **Severity:** Medium
- **Category:** Brief-Gap / Product-Gap
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:255-259` ("You need an active account from your organization."); `apps/desktop/src/pages/SignInPage.tsx:1-410` (no sign-up route); `apps/desktop/src-tauri/src/ipc/supabase_auth.rs` (no `supabase_sign_up` IPC)
- **Problem:** The sign-in page is the only entry to cloud sync, and it presupposes an admin-created account. There is no in-app "Create account", no invite-acceptance flow, no link to a web sign-up. Brief 0014's positioning (`docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`) does not commit to consumer self-serve, but the desktop install is shipped to individuals too — they hit a dead end at the sign-in screen.
- **Impact:** Cloud sync is effectively gated behind a back-channel; solo / pilot users either give up or run forever local-only.
- **Recommendation:** Either (a) add an in-app sign-up that calls Supabase `signUp` (gated by `LUMEN_ALLOW_SELF_SIGNUP`), or (b) explicitly route to an admin-supplied invite URL with a `Get an invite` button. Update brief 0014 §A to record the decision.
- **Effort:** M

### [SEV-MEDIUM] F53 Single sync status conflates Supabase / Turso / network — user cannot tell what's broken

- **Severity:** Medium
- **Category:** Product-Gap / UX / Observability
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts:60-109` (`describeSyncStatus`); `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:25-55` (`SyncStatusSummary` enum); `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:172-201`
- **Problem:** `SyncStatusSummary.status` collapses three independent dependencies — local queue, Supabase auth/JWT, and Turso reachability — into one of five strings. Examples the user cannot distinguish: (i) signed in but Turso TLS is down → looks like `offline`; (ii) signed in but JWT refresh is failing → looks like `pending`; (iii) authoritative network down → also `offline`. Result: same UI, very different next actions.
- **Impact:** Support burden + confusing self-service ("is my Wi-Fi broken, or is the cloud down, or is my login expired?").
- **Recommendation:** Promote the existing diagnostic dimensions to first-class UI: split the status into `authHealth` (signed in / JWT refresh failing / signed out), `remoteHealth` (reachable / ping failed / disabled), and `queueHealth` (clean / pending / conflict). Render a 3-line "What's working" card; keep the headline as a derived top-line.
- **Effort:** M

### [SEV-MEDIUM] F54 "Last sync error" is opaque — no jump-to-meeting, no retry-one, no dismiss

- **Severity:** Medium
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:213-231`; `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:111-114` (`recentPushError` is a single string)
- **Problem:** The error pane shows a single redacted error string with a generic "Lumen keeps retrying" footnote. The user cannot: identify *which* meeting/row is stuck (the meeting id is redacted but never replaced with a clickable title), force a one-off retry of that row, skip / quarantine it, or mark the message acknowledged. The pane reappears unchanged after every poll until the queue catches up.
- **Impact:** A single poison row silently nags forever; the user has no agency and no diagnostic value from the message.
- **Recommendation:** Backend: surface a small structured `recentPushFailure { table, displayTitle, lastErrorClipped, attempts, firstFailedAt }`. UI: render a list of up to N stuck rows with a `Retry` (re-enqueue) and `Open session` button per row.
- **Effort:** M

### [SEV-MEDIUM] F55 No "pause sync" / metered-network mode

- **Severity:** Medium
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx` (no toggle anywhere on the panel); `apps/desktop/src-tauri/src/sync/notifier.rs`, `push_tick.rs` (no gating predicate beyond signed-in + reachable)
- **Problem:** Transcripts and recap blobs can be large (F12 cites per-row gzip clones for the document push). There is no UI to pause/resume sync, throttle while on cellular tether, or restrict sync to Wi-Fi only. The only escape is sign-out (destructive) or terminating the app.
- **Impact:** Users on metered connections pay for bandwidth without opt-out; conference Wi-Fi captive portals get hammered.
- **Recommendation:** Add a "Pause cloud sync" toggle to Settings (persisted) that gates push_tick at the source; longer-term, a "Wi-Fi only" preference + `navigator.connection.effectiveType` hint on desktop.
- **Effort:** M

### [SEV-MEDIUM] F56 Sign-out is one-click, no confirm, no preview of consequences

- **Severity:** Medium
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:248-260`; `apps/desktop/src/pages/SignInPage.tsx:211-222`; `apps/desktop/src-tauri/src/ipc/supabase_auth.rs` (`supabase_sign_out`)
- **Problem:** Both sign-out buttons are unconfirmed and don't tell the user what changes locally: does the pending queue keep its rows? Does re-sign-in resurrect them? Does `cloud_sync_actor_user_id` reset? The codebase elsewhere uses `window.confirm` for less consequential actions (e.g. `DevicesSettingsPanel.tsx:49`).
- **Impact:** A misclick interrupts in-flight sync mid-tick and stops automatic catch-up; users have no chance to reconsider.
- **Recommendation:** Add a confirm modal with: pending-changes count, "Cloud sync will pause until you sign back in", and a primary `Sign out` + secondary `Cancel`. On confirm, surface a toast with how to re-sign-in.
- **Effort:** S

### [SEV-MEDIUM] F57 `remove_device` IPC arg is single-cased — likely silent no-op (needs verification)

- **Severity:** Medium (Needs verification — see note)
- **Category:** Bug / Cross-layer
- **Location:** `apps/desktop/src/components/DevicesSettingsPanel.tsx:53`; contrast convention in `apps/desktop/src/hooks/useRecording.ts:463` and `apps/desktop/src/pages/SessionDetail.tsx:612-614` (both pass `{ snake_case, camelCase }`); Rust handler `apps/desktop/src-tauri/src/ipc/devices.rs:19` (`device_id: String`)
- **Problem:** `invokeWithFeedback<void>('remove_device', { device_id: id })` passes only the snake_case key. Every other multi-word IPC arg in the codebase ships both `snake_case` *and* `camelCase` aliases to defend against Tauri's default JS-side camelCase convention. If Tauri rejects the call (or the value arrives as `None`), "Remove from list" looks busy then silently does nothing — and the device row stays.
- **Impact:** Power-user/feature flow broken; users cannot prune stale devices that no longer exist. Worse: invisible failure mode because the optimistic UI hides it.
- **Recommendation:** Mirror the codebase convention: `{ device_id: id, deviceId: id }`. Verify in a manual repro: click `Remove from list` and observe the Rust log for `remove_device` invocation + row deletion. Add a Vitest mock asserting both keys are sent. Long-term, codify the convention in `invokeWithFeedback` (auto-include both casings for keys with `_`).
- **Effort:** S

### [SEV-MEDIUM] F58 `useOnlineCloudSync` trusts `navigator.onLine` only — captive portals + DNS holes look online

- **Severity:** Medium
- **Category:** Product-Gap / Errors
- **Location:** `apps/desktop/src/hooks/useOnlineCloudSync.ts:11-35`
- **Problem:** The hook fires `trigger_cloud_sync_now` on mount when `navigator.onLine` is true and on every `online` event. `navigator.onLine` only reports adapter-up; on conference / hotel Wi-Fi captive portals, DNS holes, and split-horizon VPNs it returns true while remote calls all fail. With the catch silenced (`catch(() => {})`, also F26), the user sees no progress and no retry plan.
- **Impact:** On flaky networks, the app appears to keep syncing but every tick fails; the failure surface lives only in `recentPushError` (which is itself opaque per F54).
- **Recommendation:** After an `online` event, schedule one cheap reachability probe (existing `ping_remote`) before firing `trigger_cloud_sync_now`; back off with jitter on consecutive ping failures rather than re-trying per `online` flap.
- **Effort:** M

### [SEV-LOW] F59 Forgot-password success is a dead end — no resend, no "open mail app", no clear next step

- **Severity:** Low
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:96-109`, `:347-372`, `:383-387`
- **Problem:** `onForgotSubmit` closes the disclosure (`setShowForgot(false)`) and renders one line: "If that address has an account, check your inbox for a reset link." There is no resend timer, no `Open Mail` link, no inline `I didn't get it` affordance; the user is left looking at the regular sign-in form again. If they typo'd the email, the only path is to re-open Forgot, retype, and re-submit.
- **Impact:** Friction during a flow that's already an "I forgot" failure path; users blame the product.
- **Recommendation:** Keep the disclosure open after success with success state inside it: "Sent to <email>", a `Resend in 30s` button (rate-limited locally), and a `Use a different email` link that re-focuses the email field.
- **Effort:** S

### [SEV-LOW] F60 Push success ≠ pull success — only one "last sync" timestamp is surfaced

- **Severity:** Low
- **Category:** Product-Gap / Observability
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts:118-125` (`formatLastSynced`); `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:333-338` ("Last successful sync"); backend `apps/desktop/src-tauri/src/sync/push_tick.rs:401-412` stamps a single timestamp (also flagged by F8)
- **Problem:** "Last sync" is one timestamp that covers both push and pull. If push works but pull is broken (broken cursor, F2; auth-error on a single table, F10), the headline reads "All changes saved to the cloud" while the user's library is silently stale relative to other devices. The user has no way to distinguish "my edits made it up" from "the latest from my other device is here".
- **Impact:** False-green on the headline; subtle cross-device divergence that the user only spots by missing data.
- **Recommendation:** Surface `lastPushedAt` + `lastPulledAt` separately in the technical-details disclosure (cheap), and downgrade the headline copy ("All local changes saved" vs "Library up to date with cloud") so wording is honest. Pair with F8's fix so the timestamp only stamps after a clean round.
- **Effort:** S

### [SEV-NIT] F61 "Sign in to back up your sessions" banner only lives inside Settings

- **Severity:** Nit
- **Category:** Product-Gap / UX
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:154-170` (banner); `apps/desktop/src/components/CloudSyncActivityIndicator.tsx:27` (`signed_out` returns null so the pill is hidden); main window has no other surface
- **Problem:** When `status === 'signed_out'`, the always-mounted activity indicator deliberately renders nothing, and the only place that prompts the user to sign back in is buried inside Settings → Cloud sync. A returning user who signed out has zero on-screen cue that cloud is paused until they navigate three layers deep.
- **Impact:** Quiet drift away from cloud usage; lapsed sign-in becomes invisible.
- **Recommendation:** Render a tiny "Cloud paused" pill in the indicator slot for `signed_out`, linking to `/sign-in`. Keep it neutral-toned (`--lumen-text-muted`) so it doesn't nag; verify daybreak contrast.
- **Effort:** S

---

## Out of scope

- **Turso server-side behaviour** (clock skew at the SaaS layer, replica lag, fine-grained permissions migration).
- **Supabase GoTrue internals** (OAuth provider config, Apple sign-in not exposed in the desktop UI).
- **Audio encryption / playback path** — already covered by `recording-feature-audit-2026-05-17.md`.
- **Document model phase-1 cross-device sync** — covered separately in `feat-0015-document-model-phase1-audit-2026-05-16.md`; only references when still open.
- **Voice-profile / speaker matching sync** beyond what touches `sync_state` enqueue helpers.
- **`SessionDetail.tsx` sync subscriber** — observed indirectly but the page itself is out of frame for this UI sweep.

## Positive notes (not counted as findings)

- **Event-driven worker** with `Notify` + recording-aware debounce avoids the old 2-minute polling tick (`sync/notifier.rs`, `push_tick.rs:1097-1108`).
- **Serialized ticks** via `tokio::Mutex` prevent overlapping push/pull against the same DB (`push_tick.rs:128-133`, `:303`).
- **Pull apply + cursor advance** are grouped in `spawn_blocking` transactions so cursors don't advance past unapplied rows (`pull_tick.rs:7-9`).
- **Legacy empty-`user_id` scope** preserves cross-device behaviour for pre-sign-in rows (`mod.rs:59-64`, `PULL_USER_SCOPE_SQL`).
- **Per-table consecutive failure counter** with threshold logging aids stuck-table diagnosis (`pull_tick.rs:15-50`).
- **PII redaction helper** for email-shaped substrings in pull/push error surfaces (`pull_tick.rs:67-114`; `clip_push_error_message` in `push_tick.rs:247-257`).
- **Poison-recovering Supabase session mutex** avoids permanent deadlock after rare panics (`supabase_auth.rs:220-229`).
- **`sync_enqueue_row_push_conn`** centralises queue mutation with `ON CONFLICT` logic that avoids clobbering `in_flight` state and clears `last_error` on re-enqueue (`db/mod.rs:1621-1641`).
- **Materialised view path** purges legacy per-segment `sync_state` before bulk rewrite and ends with `upsert_transcript_document_row` + FTS refresh in one transaction (`db/materialised_view.rs:48-175`).
- **Pull-side `apply_transcript_document_from_remote_pull_tx`** maps gzip/JSON failures to `DbError` rather than swallowing (`db/transcript_document.rs:288-291`).
- **`supabase_auth` IPC** returns a token-free `SupabaseAuthStatus` to the frontend (`sync/supabase_auth.rs:176-183`).
- **Theming** in scoped components consistently prefers `var(--lumen-*)` tokens (`CloudSyncSettingsPanel.tsx`, `CloudSyncActivityIndicator.tsx`, `SignInPage.tsx`).
- **`useSyncStatus`** avoids `setInterval` stale-closure pitfalls via self-chaining `setTimeout` + `cancelled` guard (`useSyncStatus.ts:20-48`).
- **Sign-in errors** use `describeUnknownError` rather than raw stacks (`SignInPage.tsx:32-36`, `CloudSyncSettingsPanel.tsx:84-86`).
- **`CloudSyncActivityIndicator`** uses `<output aria-live="polite">` for mid-flight states.
- **Tests mock at the IPC boundary** (`@tauri-apps/api/core` invoke) rather than React internals.
