# Audit: feat/0015-document-model-phase1

**Date:** 2026-05-16
**Base:** `main` @ `a6a80b9`
**Head:** `feat/0015-document-model-phase1` @ `3a86c76`
**Scope:** 50 commits, 97 files, +23,434 / −2,237 LOC
**Auditor:** Claude Opus 4.7 (5 parallel sub-audits per `docs/guides/05-BRANCH_AUDIT_PROMPT.md`)

---

## Branch intent

Phase 1 of the brief-0015 rewrite: move cloud sync from per-row replication to a **transcript-document model** (one JSON blob per meeting), and add the supporting infrastructure: Supabase auth (email + Google OAuth), Turso/libsql remote, a `sync_state` queue with `in_flight` claim/recovery, per-table pull cursors, an event-driven background worker, long-text codec + blob storage, materialised-view rebuild, schema migrations through local v24 / Turso 0016, and the user-facing UI: SignIn page, AccountProfile page, CloudSync settings panel, Devices settings panel, sidebar activity indicator, and Help diagnostics.

## Verdict

**Ship-blocking issues present.** 8 Critical and 22 High findings span correctness, concurrency, security, and UX. Two of the Critical items are runaway-polling bugs in React (will visibly degrade the app within seconds of use); two are sync-correctness bugs (silent data loss on schema drift or rapid edits); the rest are auth/security, transaction atomicity, and missing destructive-action guardrails.

## Counts

| Severity | Count |
|----------|-------|
| Critical | 8 |
| High | 22 |
| Medium | 31 |
| Low | 24 |
| Nit | 10 |
| **Total** | **95** |

By subsystem: Sync 20 · DB 21 · IPC 17 · Frontend 24 · SQL/CI/Docs 13 (after de-duplicating one false "Phase 1–3 missing" finding — those modules do exist in this branch).

---

## Resolution status (post-audit)

Progress on `feat/0015-document-model-phase1` **after** this audit was written. Severity tags in the tables below are the **original** audit labels, not a re-triage.

### Addressed (finding intent met in current branch)

| F-id | Notes |
|------|--------|
| **F1** | Pull apply + `sync_pull_cursor` advance share one SQLite transaction (`DbHandle::run_pull_apply_transaction`, `apply_*_from_remote_pull_conn`, transcript pull on `Transaction`). |
| **F2** | Summary child rows carry parent `created_at` floor; Turso pull uses `COALESCE(updated_at, summary.created_at)`; regression test for pull watermarks. |
| **F9** | Covered by the F2 watermark / `created_at` floor (NULL `updated_at` children no longer cap the batch at `0`). |
| **F17** | Push error text stored on `sync_state` is redacted for PII before length clipping. |
| **F22** | Transcript document rebuild enqueues cloud push inside the same transaction as commit (no mutex gap). |
| **F23** | Clear + apply uses transactional `clear_and_apply_*` paths. |
| **F24** | `speaker_embedding.server_version` preserved on materialised-view upsert (hotfix / migration path). |
| **F25** | Bulk speaker-embedding fetch when building transcript JSON (`WHERE speaker_id IN (...)`). |
| **F28** | `user_id` resolution for replicated meetings runs inside the document upsert transaction. |
| **F29** | Long-text LZ1 backfill releases the DB mutex between batch rounds. |
| **F32** | M20 sync-state backfill skips rows under meetings with `deleted_at IS NOT NULL`. |
| **F33** | Empty decoded speaker-embedding vectors log a warning. |
| **F41** | `get_sync_status_summary` uses a cached “URL configured?” snapshot (`ipc/cloud_sync.rs` + bootstrap init), not `env::var` on every poll. |
| **F45** | `remove_device` verifies device ownership via `cloud_sync_actor_user_id()`. |
| **F46** | `trigger_cloud_sync_now` errors when a tick is already active. |
| **F57** | Sidebar steady poll uses `usePolling` with stable deps (no leaked interval per render). |
| **F58** | Cloud sync settings tech-details poll uses the same `usePolling` pattern. |
| **F61** | Sidebar account menu closes on route change (`useEffect` on `location.pathname`). |
| **F62** | Sidebar poll pauses when the window is hidden or offline (`usePolling` options). |
| **F63** | Sign-in OAuth handler guards re-entry when `busy` or `googleOauthBusy`. |
| **F64** | Cloud sync activity indicator shows a skeleton until the first summary resolves. |
| **F68** | `useOnlineCloudSync` debounce is cancelled on unmount and guarded after async work. |
| **F74** | Activity indicator uses `role="status"` with the live region. |
| **F75** | “Time ago” clamps to `Math.max(0, …)` for clock skew. |
| **F82** | `docs/sql/turso-cleanup-0015.sql` for FK-safe drops of legacy Turso transcript tables. |
| **F83** | Destructive Turso SQL gated behind explicit operator confirmation in `turso_migrate.py` (per migrations guide). |
| **F84** | Turso `_schema_version` in baseline + migrate recording for drift detection. |
| **F86** | `turso_migrate.py` dry-run prints statement-kind summary without logging secrets. |
| **F89** | Migration guide states baseline vs incremental Turso paths are mutually exclusive contexts. |
| **F90** | Migrate script redacts tokens / sensitive fragments in HTTP error paths. |

### Partially addressed (follow-up still warranted)

| F-id | Notes |
|------|--------|
| **F11** | `secure_token_storage` Cargo feature + optional `keyring` removes `unexpected_cfgs` and enables OS keychain when built with the feature; **default** installs may still use the on-disk JSON fallback until that policy changes. |
| **F12** | **`user_preferences` pull:** merge failures return `DbError::PullApply` so the **pull cursor does not advance**. Broader “log + continue” paths, **`sync_state.last_error`**, and Help/diagnostics surfacing for **all** pull tables are not fully implemented. |
| **F85** | Inline `Cargo.toml` comments added for several dependencies; full dependency audit / unused-dep removal not completed. |
| **F95** | `briefs/0014-cloud-sync-and-profiles.md` links brief 0015 at the top; explicit **§B / §D** supersession notes called out in the audit are not fully expanded there yet. |

### Open (not in the tables above)

**Sync:** F3, F4, F5, F6, F7, F8, F10, F13, F14, F15, F16, F18, F19, F20, F21.

**DB:** F26, F27, F30, F31, F34, F35, F36, F37, F38, F39, F40.

**IPC / main:** F42, F43, F44, F47, F48, F49, F50, F51, F52, F53, F54, F55, F56.

**Frontend:** F59, F60, F65, F66, F67, F69, F70, F71, F72, F73, F76, F77, F78, F79, F80.

**SQL / CI / docs:** F81, F87, F88, F91, F92, F93, F94.

Reconcile this section whenever the branch advances; counts here are **not** subtracted from the original severity totals in **Counts**.

---

## Findings

Numbered F1…F95. Within each section, sorted Critical → Nit.

### Section A — Sync layer (`apps/desktop/src-tauri/src/sync/**`)

#### F1 [CRITICAL] Pull cursor watermark update not atomic with apply
- **Category:** Sync-Semantics | Concurrency
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs:85-89` (and 12 sibling pull fns)
- **Problem:** The apply loop and cursor update sit in the same `spawn_blocking` closure but there's no transaction boundary. A future change that catches/resumes on apply error will silently advance the cursor past unapplied rows.
- **Impact:** Under schema drift or FK ordering, remote changes are silently lost; users see stale state indefinitely on re-download.
- **Fix:** Wrap apply loop + cursor update in a local SQLite transaction; roll back cursor on any apply error.
- **Effort:** M

#### F2 [HIGH] Watermark uses `unwrap_or(0)` for `summary_section/action_item/timestamp`
- **Category:** Sync-Semantics | Idempotency
- **Location:** `apps/desktop/src-tauri/src/sync/turso.rs:826-828, 875-877, 916-918`
- **Problem:** Three tables compute watermark as `row.updated_at.unwrap_or(0)` while the query filters `COALESCE(updated_at, 0) > ?`. Rows with NULL `updated_at` cap the watermark at 0 and never get re-fetched. Other tables (meeting, device, voice_profile) use the correct `unwrap_or(created_at)` pattern.
- **Impact:** Orphaned summary rows never sync; multi-device users see incomplete summaries.
- **Fix:** Use `unwrap_or(row.created_at)`. Add a regression test.
- **Effort:** S

#### F3 [HIGH] Unbounded retry loop in OAuth loopback bind
- **Category:** Errors | Resilience
- **Location:** `apps/desktop/src-tauri/src/sync/supabase_auth.rs:94-109`
- **Problem:** `try_lock_exclusive` spins inside `spawn_blocking` with `std::thread::sleep`; on stale lock from a crashed process it burns CPU for the full 75 s window. No iteration cap, no exponential backoff.
- **Impact:** App appears hung during OAuth.
- **Fix:** Bounded retries + exponential backoff, or use `tokio::time::sleep`.
- **Effort:** S

#### F4 [HIGH] Unbounded concurrent `spawn_blocking` in push tick
- **Category:** Performance | Concurrency
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:417-1052`
- **Problem:** 13 nested per-table loops, each `spawn_blocking` per row. With `PUSH_BATCH_SIZE=200` and ~1k pending rows, the runtime can be flooded with 1000+ tasks. No semaphore / no batched upsert.
- **Impact:** Tokio executor stalls; UI unresponsiveness; OOM risk on low-end devices.
- **Fix:** Bounded semaphore (~20) around upsert tasks, or bulk INSERTs.
- **Effort:** M

#### F5 [HIGH] Turso bearer re-resolved per batch without pre-validation
- **Category:** Security | Observability
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:417-418`
- **Problem:** `remote_credentials()` called once per batch; no early JWT exp check. Stale token discovered only after expensive local reads. Mid-tick rotation can leave half the batch with one token, half with another.
- **Impact:** Wasted work; partial-batch failures.
- **Fix:** Decode JWT and validate exp once at tick start; abort tick on rotation.
- **Effort:** M

#### F6 [HIGH] Poisoned `SESSION` mutex wedges auth permanently
- **Category:** Concurrency | Errors
- **Location:** `apps/desktop/src-tauri/src/sync/supabase_auth.rs:302,578,586,741,756`
- **Problem:** Multiple sites map poisoned-lock to a fatal error string; subsequent operations all silently fail. User sees "Offline" forever without crash.
- **Impact:** Wedged auth state; cannot sign in/out without restart.
- **Fix:** Recover from poison (clear session) or use `RwLock`; surface a diagnostic warning.
- **Effort:** M

#### F7 [MEDIUM] Partial-batch failure leaves rows stranded `in_flight`
- **Category:** Sync-Semantics | Errors
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:373-388`
- **Problem:** Upserts are one-per-row; on error mid-batch, the loop breaks but previously-upserted rows stay `in_flight` until the stale-recovery job ages them out. Compounds when parent rows haven't synced.
- **Fix:** Either wrap each batch in a single TX (all-or-nothing) or revert all claimed rows on first error.
- **Effort:** M

#### F8 [MEDIUM] Pull cursor not scoped to user on multi-account swap
- **Category:** Sync-Semantics | Correctness
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs:36-41`
- **Problem:** Cursors are ensured before the `user_id.is_empty()` guard; on multi-user device the second user inherits the first's cursor.
- **Impact:** Second user never sees their remote rows.
- **Fix:** Move empty-user-id check to the very top; or include `user_id` in the cursor key.
- **Effort:** S

#### F9 [MEDIUM] Watermark monotonicity not guaranteed under concurrent remote writes
- **Category:** Sync-Semantics | Correctness
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs:77-81`
- **Problem:** If watermark fn returns 0 for some rows (see F2) and the batch's max is from another row, NULL-watermarked rows updated remotely between ticks are silently skipped.
- **Fix:** Ensure watermark fn never returns < `created_at`; covered by the same change as F2.
- **Effort:** S

#### F10 [MEDIUM] Fixed retry intervals burn quota during outages
- **Category:** Performance | Standards
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:156,161,166,172`
- **Problem:** Retry constant is 30 s regardless of consecutive failures.
- **Fix:** Exponential backoff `min(30s * 2^n, 15min)`, reset on success.
- **Effort:** M

#### F11 [MEDIUM] Supabase refresh token persisted in plaintext JSON
- **Category:** Security
- **Location:** `apps/desktop/src-tauri/src/sync/supabase_auth.rs:220-229`
- **Problem:** Refresh token written to `~/.local/share/app.lumen.desktop/supabase_refresh_token.json` in cleartext. On synced folders (OneDrive/iCloud) or shared accounts it leaks.
- **Fix:** Use OS keychain via `keyring` crate. macOS Keychain / Win Credential Manager / Linux Secret Service.
- **Effort:** L

#### F12 [MEDIUM] Pull apply errors logged-and-continue without surfacing
- **Category:** Observability | Errors
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs:181-183`
- **Problem:** Failed `apply_user_preferences_from_remote_pull` warns then continues; user sees no signal that some rows failed; cursor still advances.
- **Fix:** Return error count; record into `sync_state.last_error`; surface in diagnostics.
- **Effort:** S

#### F13 [MEDIUM] `CLOUD_SYNC_TICK_ACTIVE` ordering race
- **Category:** Concurrency | Observability
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:302-306`
- **Problem:** Flag set after lock acquire; on panic between set-flag and guard-construction, flag stays true forever.
- **Fix:** Put flag in the guard; set before acquiring lock.
- **Effort:** S

#### F14 [MEDIUM] Push order dispatched via stringly-typed match
- **Category:** Architecture | Correctness
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:432-444` + `sync/mod.rs:113-127`
- **Problem:** New tables silently become "unsupported" if developer forgets the match arm; FK violations follow.
- **Fix:** Enum-based dispatch so missing arms are compile errors.
- **Effort:** M

#### F15 [MEDIUM] `LUMEN_CLOUD_SYNC_URL` re-read multiple times per tick
- **Category:** Errors | Performance
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:225-229,333-335,351-357`
- **Fix:** Cache once at startup or behind a `OnceCell`; revalidate behavior if URL changes mid-run is undefined today.
- **Effort:** S

#### F16 [LOW] No correlation IDs on tick logs
- **Category:** Observability
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs` (log sites)
- **Fix:** 16-char random tick ID at `run_cloud_sync_tick_with_outcome` entry, included in every log line.
- **Effort:** S

#### F17 [LOW] Error strings clipped at 400 chars may include PII
- **Category:** Security | Observability
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs:247-256`, `supabase_auth.rs:490-493`
- **Fix:** Redact emails / data values before storing in `sync_state.last_error`.
- **Effort:** S

#### F18 [LOW] No recovery for schema-drift retry loop
- **Category:** Errors | Resilience
- **Location:** `apps/desktop/src-tauri/src/sync/pull_tick.rs`
- **Fix:** After N consecutive table-level failures, surface to diagnostics with a force-reset cursor option.
- **Effort:** M

#### F19 [LOW] No tests for multi-batch push scenarios
- **Category:** Testing
- **Location:** `apps/desktop/src-tauri/src/sync/push_tick.rs` (no tests beyond `max_push_rounds`)
- **Fix:** Mock `DbHandle` + `libsql::Connection`, test partial-fail / multi-round / empty-queue.
- **Effort:** M

#### F20 [LOW] OAuth callback HTML inlined
- **Category:** Standards
- **Location:** `apps/desktop/src-tauri/src/sync/supabase_auth.rs:415`
- **Fix:** Move to a const module or template file.
- **Effort:** S

#### F21 [NIT] Misc — `let _ = credentials_missing` dead binding (`push_tick.rs:365`); `MSG_OAUTH_ANOTHER_IN_FLIGHT` says "minute" but constant is 75 s; test name contradicts doc-comment on `access_token_for_turso_available_inside_last_two_minutes_of_jwt_lifetime`.


### Section B — DB layer (`apps/desktop/src-tauri/src/db/**`, `batch_transcript_persist.rs`, `live_transcript_buffer.rs`)

#### F22 [CRITICAL] Two-phase lock race in `apply_transcript_document_with_rebuild_inner`
- **Category:** Correctness | Concurrency
- **Location:** `apps/desktop/src-tauri/src/db/transcript_document.rs:351-371`
- **Problem:** `drop(conn)` at line 361 releases the mutex, then enqueue re-acquires it at 363. Between those, another writer can apply a different document and the second enqueue records a push for stale state.
- **Fix:** Hold lock through both commit and enqueue; or call enqueue inside the same txn before commit.
- **Effort:** S

#### F23 [CRITICAL] `clear_meeting_live_transcript_and_speakers` + rebuild not atomic
- **Category:** Integrity | Atomicity
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (M21/22 region)
- **Problem:** If apply fails after clear succeeds, queue rows reference deleted segments; push worker hangs reading nonexistent rows.
- **Fix:** Wrap clear + apply in one transaction; or add rollback cleanup that reverts the queue.
- **Effort:** M

#### F24 [HIGH] Materialised-view `speaker_embedding` upsert drops `server_version`
- **Category:** Correctness | Cloud-Sync
- **Location:** `apps/desktop/src-tauri/src/db/materialised_view.rs:137-141`
- **Problem:** `ON CONFLICT` does not preserve prior `server_version`; local rebuild after remote pull silently regresses the version, allowing older local data to win.
- **Fix:** Preserve via `CASE WHEN ... IS NULL THEN excluded.server_version ELSE sync_state.server_version END`.
- **Effort:** M

#### F25 [HIGH] N+1 embedding fetch in `build_json_from_db`
- **Category:** Performance
- **Location:** `apps/desktop/src-tauri/src/db/transcript_document.rs:86-101`
- **Problem:** Per-speaker `get_speaker_embedding(&id)?` loop; 50+ round-trips on large meetings.
- **Fix:** Single `WHERE speaker_id IN (...)` query into HashMap.
- **Effort:** S

#### F26 [HIGH] Sync claim query may not hit the new index
- **Category:** Performance | Schema
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (M17 index region)
- **Problem:** `idx_sync_state_table_state(table_name, state)` may not cover the claim's `WHERE state=? ORDER BY ...` ordering. Needs `EXPLAIN QUERY PLAN`.
- **Fix:** Verify plan; add `(state, table_name, claim_at)` covering index if needed.
- **Effort:** S — *Needs verification*

#### F27 [HIGH] `updated_at` lacks `NOT NULL DEFAULT 0` in fresh-install schema
- **Category:** Schema | Data Integrity
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (SCHEMA + M17)
- **Problem:** Backfilled-but-nullable on upgrade vs nullable on fresh. Cloud-sync filters that assume non-null silently miss fresh-install rows.
- **Fix:** Add `NOT NULL DEFAULT 0` to all `updated_at` columns in `SCHEMA`.
- **Effort:** M

#### F28 [MEDIUM] `resolve_replicated_user_id_for_meeting_conn` outside txn
- **Category:** Correctness | Concurrency
- **Location:** `apps/desktop/src-tauri/src/db/transcript_document.rs:279`
- **Problem:** Resolve runs on a bare `Connection`; concurrent `meeting.user_id` change can stamp the document with stale user_id, mis-routing on cloud.
- **Fix:** Resolve inside the upsert transaction or snapshot user_id at call site.
- **Effort:** S

#### F29 [MEDIUM] Long-text backfill holds DB lock across all batches
- **Category:** Concurrency | Performance
- **Location:** `apps/desktop/src-tauri/src/db/long_text_backfill.rs:40-61`
- **Problem:** Mutex acquired once, released after all 200-row batches. UI freezes 1–5 s on startup with large DBs.
- **Fix:** Acquire/release per batch.
- **Effort:** M

#### F30 [MEDIUM] `ensure_cloud_sync_schema` heal lacks rollback on partial failure
- **Category:** Schema | Reliability
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (~line 675-750)
- **Problem:** Manual `PRAGMA user_version` bump after M17 isn't rolled back on partial ALTER failure; subsequent startups skip the migration.
- **Fix:** Wrap heal in TX; use a separate metadata flag to track heal attempts.
- **Effort:** M

#### F31 [MEDIUM] `sync_enqueue_row_push_conn` pulse failures swallowed silently
- **Category:** Concurrency | Architecture
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (`sync_enqueue_row_push_conn`)
- **Problem:** Notifier pulse marked "best-effort"; on failure background worker may not wake until next idle tick.
- **Fix:** Log warn on pulse failure; bound idle-tick interval.
- **Effort:** S

#### F32 [MEDIUM] M20 sync-state backfill includes soft-deleted meetings' rows
- **Category:** Data Integrity | Sync
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (M20)
- **Problem:** Backfill inserts `pending_push` for rows under meetings with `deleted_at IS NOT NULL`; deleted meetings partially resurrect on Turso.
- **Fix:** Add `WHERE NOT EXISTS (... meeting.deleted_at IS NOT NULL ...)` to the backfill.
- **Effort:** M

#### F33 [MEDIUM] `blob_to_f32` silent empty-return drops embeddings
- **Category:** Correctness | Data Integrity
- **Location:** `apps/desktop/src-tauri/src/db/materialised_view.rs:128-129,131-132`
- **Fix:** Return error or warn-log on empty result so the embedding loss is visible.
- **Effort:** S

#### F34 [MEDIUM] `apply_*_from_remote_pull` purged-meeting guard — verify ordering
- **Category:** Data Integrity | Sync — *Needs verification*
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (recording/summary apply fns)
- **Problem:** Confirm the `meeting_locally_purged_conn` check runs *after* extracting `meeting_id` from the inbound row, not before. If reversed, hard-deleted meetings resurrect on pull.
- **Effort:** S — verification

#### F35 [LOW] Batch enhance ignores DB-stored embeddings for existing speakers
- **Category:** Consistency
- **Location:** `apps/desktop/src-tauri/src/batch_transcript_persist.rs:94-106`
- **Fix:** Document the intent (live-buffer wins) or load embeddings from DB on reuse.
- **Effort:** S

#### F36 [LOW] `decode_from_sqlite` silently returns original on decode failure
- **Category:** Errors | Correctness
- **Location:** `apps/desktop/src-tauri/src/db/long_text_codec.rs:62-73`
- **Fix:** Return `Result` so the caller can detect corruption; at minimum warn-log.
- **Effort:** S

#### F37 [LOW] `user_preferences` has no per-user pull cursor seeding
- **Category:** Standards
- **Location:** `apps/desktop/src-tauri/src/db/migrations/sql/0024_user_preferences.sql`
- **Fix:** Either seed a cursor entry on first run, or document as push-only.
- **Effort:** S

#### F38 [LOW] Test for clear-meeting doesn't assert document-table cleanup
- **Category:** Testing
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (~3250)
- **Fix:** Add `SELECT COUNT(*) FROM transcript_document WHERE meeting_id=...` assertion.
- **Effort:** S

#### F39 [LOW] `SpeakerRow.updated_at: Option<i64>` mismatches schema intent
- **Category:** Standards | Type-Safety
- **Location:** `apps/desktop/src-tauri/src/db/mod.rs` (SpeakerRow)
- **Fix:** Make field non-optional or `COALESCE(?updated_at, ?created_at)` in INSERT.
- **Effort:** S

#### F40 [LOW] `doc_schema = 1` hardcoded with no forward-compat plan
- **Category:** Architecture | Extensibility
- **Location:** `apps/desktop/src-tauri/src/db/transcript_document.rs:191,255`
- **Fix:** Document the upgrade plan; validate schema on deserialize.
- **Effort:** S


### Section C — IPC + main + integration (`apps/desktop/src-tauri/src/ipc/**`, `main.rs`, `pipeline.rs`, `build.rs`)

#### F41 [HIGH] `get_sync_status_summary` reads env on every UI poll
- **Category:** State | Observability
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:28-31`
- **Problem:** Called every 1–2 s; `env::var` syscall + race when `.env` is touched. Sidebar may flicker between "Disabled" and live state.
- **Fix:** Cache config in a `OnceLock` or Tauri State; expose explicit reload.
- **Effort:** M

#### F42 [HIGH] `assign_speaker_name` can emit wrong meeting_id
- **Category:** State | Architecture
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:245-280`
- **Problem:** Falls back to live-buffer `meeting_emit` when DB lookup misses; if speaker has been reassigned to another meeting in DB, the wrong tab refreshes.
- **Fix:** Prefer DB meeting_id; require live-buffer meeting_id to match request context.
- **Effort:** M

#### F43 [HIGH] Sign-in doesn't enforce single-account device
- **Category:** Security | Architecture
- **Location:** `apps/desktop/src-tauri/src/ipc/supabase_auth.rs:13-72`
- **Problem:** `stamp_cloud_actor_user_id_if_missing` only stamps once; switching Supabase accounts without explicit sign-out pushes account A's queue rows under account B's user_id.
- **Fix:** Detect user_id change on sign-in; either block or run a reset that scrubs the queue.
- **Effort:** M-L

#### F44 [MEDIUM] Avatar filename validation incomplete
- **Category:** Security | IPC-Contract
- **Location:** `apps/desktop/src-tauri/src/ipc/account_profile.rs:49`
- **Problem:** Prefix check is decent but doesn't whitelist characters; a hand-crafted IPC call could include `..`.
- **Fix:** Strict allow-list (alphanum/dot/hyphen); canonicalize and verify path stays under `lumen_home()`. Better: ignore the name and generate `avatar_<uuid>.<ext>`.
- **Effort:** M

#### F45 [MEDIUM] `remove_device` lacks ownership check
- **Category:** Security | IPC-Contract
- **Location:** `apps/desktop/src-tauri/src/ipc/devices.rs:17-21`
- **Problem:** Takes `device_id` from the frontend without verifying it belongs to the signed-in user.
- **Fix:** Load the device, verify `user_id` matches `cloud_sync_actor_user_id()`; return error otherwise.
- **Effort:** M

#### F46 [MEDIUM] `trigger_cloud_sync_now` allows concurrent ticks
- **Category:** Concurrency | State
- **Location:** `apps/desktop/src-tauri/src/ipc/cloud_sync.rs:18-22`
- **Problem:** No gate against the background worker also ticking; double-click can collide on `in_flight` state.
- **Fix:** Atomic gate (`CLOUD_SYNC_TICK_ACTIVE`); return "already running" error.
- **Effort:** M

#### F47 [MEDIUM] No validation of Supabase env format at bootstrap
- **Category:** Observability | Standards
- **Location:** `apps/desktop/src-tauri/src/main.rs:359-442`
- **Problem:** Logs "configured" on any non-empty string; malformed URL discovered only on first ping.
- **Fix:** Lightweight validation (URL parses, starts with `https://`).
- **Effort:** S

#### F48 [MEDIUM] `save_settings` event order races sync enqueue
- **Category:** State | Architecture
- **Location:** `apps/desktop/src-tauri/src/ipc/settings.rs:613-618`
- **Problem:** Emits "settings-changed" before queue enqueue; if enqueue fails the UI shows success but the cloud replica won't get the change.
- **Fix:** Reorder: write → enqueue → emit (with success flag).
- **Effort:** M

#### F49 [LOW] Background sync worker has no graceful shutdown
- **Category:** Concurrency | Architecture
- **Location:** `apps/desktop/src-tauri/src/main.rs:514`
- **Fix:** Store abort handle; cancel on app exit. (Recovery exists; this is a polish item.)
- **Effort:** M

#### F50 [LOW] Session restore failure not surfaced to UI
- **Category:** Concurrency | Observability
- **Location:** `apps/desktop/src-tauri/src/main.rs:550-577`
- **Fix:** Emit a one-time event when configured-but-failed; show in diagnostics.
- **Effort:** M

#### F51 [LOW] `last_auth_diagnostic` may carry PII
- **Category:** Security | Observability
- **Location:** `apps/desktop/src-tauri/src/ipc/diagnostics.rs:18`
- **Fix:** Strip email addresses and provider names before storing.
- **Effort:** S

#### F52 [NIT] Avatar files accumulate by extension
- **Location:** `apps/desktop/src-tauri/src/ipc/account_profile.rs:33-39`
- **Fix:** UUID-based names + cleanup on import.
- **Effort:** S

#### F53 [NIT] `dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))` swallowed
- **Location:** `apps/desktop/src-tauri/src/ipc/account_profile.rs:5-9`
- **Fix:** Warn-log when home_dir is None; fail with a clearer message.
- **Effort:** S

#### F54 [NIT] `replace_existing_recap` param flows unannotated
- **Location:** `apps/desktop/src-tauri/src/post_meeting.rs:88,182-184`
- **Fix:** Document on the calling IPC command.
- **Effort:** S

#### F55 [NIT] `build.rs` 0-byte stub `expect` lacks the path
- **Location:** `apps/desktop/src-tauri/build.rs:71`
- **Fix:** Include `&dest` in the expect message.
- **Effort:** S

#### F56 [NIT] Shadowed `meeting_emit` hurts readability
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:276-280`
- **Fix:** Rename to `fallback_meeting_id`.
- **Effort:** S


### Section D — Frontend (`apps/desktop/src/**`)

#### F57 [CRITICAL] Sidebar poll re-installs interval on every render
- **Category:** React-Correctness
- **Location:** `apps/desktop/src/components/Sidebar.tsx:91-95`
- **Problem:** `useEffect(..., [load])` where `load` is recreated each render. Each render leaks a new 5 s interval.
- **Impact:** Polling rate spirals upward, flooding the backend within seconds.
- **Fix:** `useEffect(() => { ... }, [])` and call `load()` from inside; or stabilize `load` with stable refs.
- **Effort:** S

#### F58 [CRITICAL] CloudSyncSettingsPanel tech-details poll has the same bug
- **Category:** React-Correctness
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:71-76`
- **Fix:** Same shape as F57.
- **Effort:** S

#### F59 [HIGH] Avatar effect depends on `form.avatarFileName` while `form` mutates per keystroke
- **Category:** Perf
- **Location:** `apps/desktop/src/pages/AccountProfilePage.tsx:57-78`
- **Problem:** Currently correct, but fragile — any deps change to `[form]` triggers an avatar re-fetch per keystroke.
- **Fix:** Pull avatar state into its own hook or `useReducer` slice.
- **Effort:** M

#### F60 [HIGH] Password-reset and delete modals lack focus trap + Escape handling
- **Category:** A11y
- **Location:** `apps/desktop/src/pages/AccountProfilePage.tsx:394-450,473-519`
- **Fix:** `onKeyDown` for Escape; `role="alertdialog"`; focus management (`react-focus-lock` or manual).
- **Effort:** M

#### F61 [HIGH] Sidebar account-menu open state persists across navigation
- **Category:** UX
- **Location:** `apps/desktop/src/components/Sidebar.tsx:74-252`
- **Fix:** `useEffect(() => setOpen(false), [pathname])`.
- **Effort:** S

#### F62 [HIGH] Sidebar 5 s poll runs forever once mounted
- **Category:** Perf
- **Location:** `apps/desktop/src/components/Sidebar.tsx:91-95`
- **Fix:** Pause on `!navigator.onLine` or when window is hidden (`document.visibilityState`); increase steady-state interval.
- **Effort:** M

#### F63 [HIGH] OAuth button re-entry possible before busy state propagates
- **Category:** UX
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:67-80`
- **Fix:** Guard inside the callback: `if (busy || googleOauthBusy) return;`.
- **Effort:** S

#### F64 [HIGH] CloudSyncActivityIndicator hides during initial `null`
- **Category:** UI-State
- **Location:** `apps/desktop/src/components/CloudSyncActivityIndicator.tsx:8-45`
- **Fix:** Render a muted skeleton until `summary` resolves.
- **Effort:** M

#### F65 [HIGH] `useSyncStatus` polling not pause-aware (same family as F62)
- **Category:** Perf
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts`
- **Fix:** Bind interval to visibility / online state.
- **Effort:** M

#### F66 [MEDIUM] Devices remove uses `window.confirm`
- **Category:** A11y | UX
- **Location:** `apps/desktop/src/components/DevicesSettingsPanel.tsx:47-58`
- **Fix:** Themed modal matching AccountProfilePage; show errors instead of silent reload.
- **Effort:** M

#### F67 [MEDIUM] Sidebar and AccountProfile each fetch avatar independently
- **Category:** Perf
- **Location:** Sidebar `:106-131` + AccountProfilePage `:57-78`
- **Fix:** Shared `useProfileAvatar()` with cache + invalidation on update.
- **Effort:** M

#### F68 [MEDIUM] `useOnlineCloudSync` debounce can fire after unmount
- **Category:** React-Correctness
- **Location:** `apps/desktop/src/hooks/useOnlineCloudSync.ts:10-32`
- **Fix:** `cancelled` flag closed over by the timeout; re-check before `runSync()`.
- **Effort:** S

#### F69 [MEDIUM] No client-side email validation in sign-in / reset flows
- **Category:** UX
- **Location:** `SignInPage.tsx:305-312,388-396`; `AccountProfilePage.tsx:406-412`
- **Fix:** HTML5 `type="email"` + `:invalid` styling, or a small regex.
- **Effort:** S

#### F70 [MEDIUM] Reset-success copy drops the "check spam" hint
- **Category:** I18n | UX
- **Location:** `apps/desktop/src/pages/AccountProfilePage.tsx:437`
- **Fix:** Unify copy.
- **Effort:** S

#### F71 [MEDIUM] CloudSyncSettingsPanel has tangled poll/callback dep lists
- **Category:** React-Correctness
- **Location:** `apps/desktop/src/components/CloudSyncSettingsPanel.tsx:49-76`
- **Fix:** Extract `usePolling(fn, isActive, interval)` hook.
- **Effort:** M

#### F72 [LOW] Sidebar avatar `<img>` not lazy
- **Location:** `apps/desktop/src/components/Sidebar.tsx:180`
- **Fix:** `loading="lazy" decoding="async"`.
- **Effort:** S

#### F73 [LOW] FirstRunWizard test asserts only text presence
- **Location:** `apps/desktop/src/components/FirstRunWizard.test.tsx:38-62`
- **Fix:** Assert `onComplete` payload + field values.
- **Effort:** S

#### F74 [LOW] CloudSyncActivityIndicator uses `aria-live` without `role="status"`
- **Location:** `apps/desktop/src/components/CloudSyncActivityIndicator.tsx:24-30`
- **Fix:** Add `role="status"`.
- **Effort:** S

#### F75 [LOW] `formatLastSynced` can produce negative `ago` on clock skew
- **Location:** `apps/desktop/src/hooks/useSyncStatus.ts:118-125`
- **Fix:** `Math.max(0, Date.now() - unixMs)`.
- **Effort:** S

#### F76 [LOW] OAuth "Opening browser…" copy implies certainty
- **Location:** `apps/desktop/src/pages/SignInPage.tsx:266-278`
- **Fix:** "Opening secure sign-in window…" + a fallback hint.
- **Effort:** S

#### F77 [LOW] DevicesSettingsPanel renders all rows
- **Location:** `apps/desktop/src/components/DevicesSettingsPanel.tsx:90-170`
- **Fix:** `max-h` + scroll; virtualization only if user count grows.
- **Effort:** M

#### F78 [LOW] Settings tabs may lack `role="tab"` / `aria-selected`
- **Location:** `apps/desktop/src/pages/Settings.tsx:88-91`
- **Fix:** Verify the shared TabBar exposes proper ARIA; add if missing.
- **Effort:** S — *Needs verification*

#### F79 [LOW] DOB silently invalid on impossible dates (Feb 30)
- **Location:** `apps/desktop/src/pages/AccountProfilePage.tsx:121-132`
- **Fix:** Show "Invalid date" inline when parsed value is null.
- **Effort:** S

#### F80 [NIT] `convertFileSrc()` import is fine but lacks usage note
- **Location:** `apps/desktop/src/pages/AccountProfilePage.tsx:1,69`
- **Action:** None required.


### Section E — SQL, migrations, scripts, CI, env, docs

#### F81 [CRITICAL] Brief 0015 Phase 4 UI marked complete but UI-acceptance criteria not signed off
- **Category:** Brief-Gap
- **Location:** `briefs/0015-cloud-sync-document-model.md` §13–14 vs branch state
- **Problem:** The sidebar indicator, Settings panel, account dropdown status row, and first-pull banner ship code-wise, but brief §11 integration tests and §12 operator runbook line items appear unchecked.
- **Fix:** Sign off the acceptance checklist explicitly in the PR description (or in the brief), or carve a follow-up PR.
- **Effort:** L

#### F82 [CRITICAL] Turso cleanup migration missing
- **Category:** SQL-Migration
- **Location:** `docs/sql/turso-cleanup-0015.sql` (absent)
- **Problem:** Brief §5.8 / §13 Phase 5 requires a remote cleanup script to drop the now-obsolete per-row tables after migration. Without it, cloud DB carries dead weight indefinitely.
- **Fix:** Add `docs/sql/turso-cleanup-0015.sql` (gated DROPs for `transcript_segment`, `speaker`, `speaker_embedding`); document grace period in the migrations guide.
- **Effort:** S

#### F83 [HIGH] `turso-flush-replicated-tables.sql` is destructive without an operational guardrail
- **Category:** SQL-Migration
- **Location:** `docs/sql/turso-flush-replicated-tables.sql:1-45` + `scripts/turso_migrate.py`
- **Fix:** Loud header banner; `turso_migrate.py --require-confirmation=flush` prints the file digest and prompts before applying; tighten copy-paste paths in docs.
- **Effort:** M

#### F84 [HIGH] No Turso-side schema-version tracking
- **Category:** SQL-Migration
- **Location:** `docs/sql/turso-baseline-schema.sql` + `turso-migration-0016-user-preferences.sql`
- **Problem:** Operator can apply migrations out of order; no `_schema_version` table to detect drift.
- **Fix:** Add `_schema_version` table to baseline; `turso_migrate.py` records and validates remote version.
- **Effort:** M

#### F85 [HIGH] New Cargo deps lack justification / unused candidates
- **Category:** Deps
- **Location:** `apps/desktop/src-tauri/Cargo.toml:24,47-54`
- **Problem:** `libsql` (remote+rustls may double-pull TLS), `socket2 = "all features"`, `fs4` with no visible usage in diff, `flate2`, `dotenvy`, `urlencoding`. No inline comments.
- **Fix:** Inline comments per dep; `cargo tree -e features` to surface duplicates; remove anything unused.
- **Effort:** M

#### F86 [MEDIUM] `turso_migrate.py --dry-run` doesn't show statements
- **Category:** Scripts
- **Location:** `scripts/turso_migrate.py:183-186,318-325`
- **Fix:** In dry-run, parse and pretty-print statement counts + affected tables; never log the token.
- **Effort:** M

#### F87 [MEDIUM] `release.yml` actions on floating major tags
- **Category:** CI
- **Location:** `.github/workflows/release.yml:78,80,97`
- **Fix:** Pin actions by commit SHA; document runner versions; quarterly bump job.
- **Effort:** M

#### F88 [MEDIUM] `.env.example` load order claim — verify against `main.rs`
- **Category:** Env — *Needs verification*
- **Location:** `.env.example:1-3` + `apps/desktop/src-tauri/src/main.rs` env-load section
- **Fix:** Confirm the documented precedence (`root → apps/desktop → src-tauri`) matches `load_optional_dotenv_files()`; print which file won at startup.
- **Effort:** S

#### F89 [MEDIUM] Migration guide does not flag "baseline-vs-incremental" as mutually exclusive
- **Category:** Docs
- **Location:** `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1
- **Fix:** Add explicit callout: "Baseline is for empty Turso DBs only; existing remotes need incremental migrations."
- **Effort:** S

#### F90 [MEDIUM] `turso_migrate.py` token can leak via traceback paths
- **Category:** Scripts
- **Location:** `scripts/turso_migrate.py:198,205-207`
- **Fix:** Mask token in any logged auth header; redact in exception handlers.
- **Effort:** S

#### F91 [LOW] `start.cmd` continues even when MSVC + clang are both missing
- **Category:** Scripts
- **Location:** `scripts/start.cmd:25-32`
- **Fix:** Hard-fail with a clear message + doc link.
- **Effort:** S

#### F92 [LOW] `vitest.config.ts` added without the brief-required tests
- **Category:** Docs
- **Location:** `apps/desktop/vitest.config.ts` + brief §11
- **Fix:** Either follow with the missing tests in this PR or note them as follow-ups.
- **Effort:** S

#### F93 [NIT] Index whitespace inconsistency `user_preferences(user_id, updated_at)` vs `user_preferences (user_id, updated_at)`
- **Location:** Local 0024 vs Turso migration 0016 vs baseline `:262`
- **Fix:** Normalize to one style.
- **Effort:** S

#### F94 [NIT] Relative link depth in migrations README
- **Location:** `apps/desktop/src-tauri/src/db/migrations/README.md:5`
- **Fix:** Use absolute repo-root paths in markdown.
- **Effort:** S

#### F95 [NIT] Brief 0014 not annotated as superseded for transcript/summary/notes
- **Location:** `briefs/0014-cloud-sync-and-profiles.md`
- **Fix:** Add a note linking to brief 0015 at §B and §D.
- **Effort:** S

---

## Out of scope

Pre-existing issues unrelated to this diff (e.g., legacy `unwrap`s in untouched modules, older migration headers) — not catalogued here.

## What was checked but not flagged

- Document-codec / live-transcript-buffer / materialised-view modules exist on this branch (`db/document_codec.rs`, `db/transcript_document.rs`, `db/materialised_view.rs`, `live_transcript_buffer.rs`). An earlier finding ("Phase 1–3 missing") was a false positive from a docs-scoped agent that didn't have full code visibility and is omitted.
- Tauri command registration appears complete; no obvious unregistered command.
- TLS for libsql remote is enabled (commit `c5c9680`).

## Suggested fix order (for a follow-up pass)

1. **F57, F58** — frontend runaway polling. 30 minutes total. Ship immediately.
2. **F22, F23** — transaction atomicity in transcript document apply/clear.
3. **F2** — summary watermark `unwrap_or(0)` → `unwrap_or(created_at)`.
4. **F43** — sign-in user_id change handling (decide policy first).
5. **F4** — semaphore on push `spawn_blocking`.
6. **F1** — pull cursor atomicity.
7. **F60, F61, F62, F65** — UX/perf cluster in the auth-related UI.
8. **F11** — refresh token → keychain (decide as separate hardening track).
9. Remaining mediums batched per subsystem.
