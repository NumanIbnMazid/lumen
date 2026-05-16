# Implementation Plan: cloud sync (full feature pass)

**Scope slug:** cloud-sync
**Kind:** implementation plan
**Plan date:** 2026-05-17
**Revision:** r1
**Audit:** [cloud-sync-feature-audit-2026-05-17.md](../cloud-sync-feature-audit-2026-05-17.md) @ 2026-05-17
**Audit verdict:** *"Ship with follow-ups."* Engine is functional and event-driven; brief 0015 LWW guard is unimplemented (F1, F50), pull cursor can skip same-ms rows at `LIMIT` boundaries (F2), `encrypted_path` leaks to cloud (F3), most Turso push calls bypass `with_remote_timeout` (F4), batch ASR persistence omits the meeting bump + dual enqueue the streaming path performs (F6), and the user has almost no visibility / agency when sync sticks (F51, F54).
**Plan scope:** **All 61 findings** (F1–F61: 8 High · 29 Medium · 18 Low · 6 Nit). Structured as Phase 1 (work items 1–7 — ship-blocking engine + parity work) and Phase 2 (work items 8–12 — Phase-4 cutover, UX gaps, frontend hooks, standards sweeps).
**Plan authors:** Cursor agent (Opus 4.7), reviewed by Numan Ibn Mazid
**Supersedes:** _none_
**Superseded by:** _none yet_ — backfill when the next revision lands

---

## 1. Executive summary

Cloud sync is event-driven and functional on the happy path — `tokio::Notify` debounce, serialized ticks, per-table consecutive-failure tracking, materialised-view rebuild atomicity, PII-aware error clipping. But five classes of issue keep it from "safe to ship without follow-ups": (a) **cross-device conflict resolution is best-effort LWW** (`INSERT OR REPLACE` with no row-version guard) and the UI has no surface to even *see* a conflict, let alone recover (F1 + F50); (b) **pull cursors use strict `>` against `max(updated_at)` per batch** so rows sharing the same millisecond at a `LIMIT` boundary are permanently skipped (F2); (c) **path leaks plus a JSON-file token default** widen the PII/security surface beyond what brief 0014 §A.2/§E.5 specifies (F3, F7); (d) **remote calls bypass `with_remote_timeout` on the push fast-paths** so one hung TLS handshake wedges a whole tick (F4); (e) **batch ASR persistence diverges from the streaming path** — no `meeting.updated_at` bump, no secondary enqueue — so document and meeting versions drift in the cloud (F6). On the UX side: the always-mounted activity indicator strands on "Loading…" forever on persistent IPC failure (F51), the "Last sync error" pane is opaque text with no per-row retry (F54), there is no in-app sign-up (F52), and a single sync status string conflates Supabase, Turso, and network reachability (F53).

After the 12 work items in §5 the user sees: cross-device edits never silently overwrite (OCC + an explicit `conflict` state with restore action); the pull worker can never miss a same-ms row at a batch boundary; the cloud has no full-path `encrypted_path` and tokens default to the OS keychain; one hung remote call cannot wedge a whole tick; "Sync now" reports per-row failures with jump-to-meeting + retry; the activity indicator never strands; sign-in offers self-serve sign-up where the build allows it; status is split into auth/remote/queue dimensions; and the document model's Phase 4 cutover removes summary / private_note from per-row push. Residual risk: WI 8 (Phase-4 summary/notes document cutover) touches the most files and depends on the OCC pattern from WI 1; we ship WI 8 behind a `LUMEN_DOC_MODEL_PHASE4_ENABLED` flag and gate the Turso `DROP` migrations behind a 30-day grace window per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1.

## 2. Scope & out-of-scope

**In scope (clustered into 12 work items, see §5):**

- **WI 1 — Cross-device conflict resolution (engine + UI):** F1, F50.
- **WI 2 — Pull correctness sweep:** F2 (cursor), F10/F11 (auth-error recovery generalisation), F14 (failure accumulation).
- **WI 3 — Remote timeout coverage & cancellation semantics:** F4, F9.
- **WI 4 — Security & PII hardening:** F3 (`encrypted_path` basename), F7 (keychain default), F20 (`peek_sync_queue` gating), F31 (`parse_gotrue_error` body clamp), F32 (diagnostics URL via cache), F37 (diagnostics bundle PII), F41 (frontend path stripping), F57 (`remove_device` invoke arg-naming bug).
- **WI 5 — Sync engine correctness sweep:** F8 (`last_successful_sync_at` honesty), F15 (`trigger_cloud_sync_now` outcome), F16 (sign-in stamp errors), F17 (LZ1 backfill error aggregation), F18 (LZ1 segment `updated_at`), F19 (`sync_recent_push_error` map_err), F27 (runtime status narrow), F30 (`register_cloud_sync_emitter` poison), F33 (snapshot cleanup transactionality), F35 (`peek_sync_queue` ordering), F36 (batch speaker discovery).
- **WI 6 — Push performance + observability:** F12 (per-row + blob clone), F29 (token-refresh counter), F45 (`max_push_rounds_per_tick` doc), F46 (per-tick correlation id).
- **WI 7 — Batch ASR persistence parity & regression tests:** F6, F21, F22.
- **WI 8 — Document-model Phase 4 cutover** (summary + notes → documents): F13.
- **WI 9 — Sync status taxonomy + structured push-failure surface:** F34 (`sync_state` metadata), F53 (status enum split), F54 (per-row failure structured payload).
- **WI 10 — Frontend hooks rework:** F5 (`useSyncStatus` singleton), F23 (scoped busy flags), F24 (post-sign-in error surfaces), F25 (status fallback), F26 (online sync error pipe), F28 (test gaps), F38 (`pending_changes` precision), F48 ("Sync run complete." copy).
- **WI 11 — Cloud-sync UX gap closure:** F39 (accent contrast), F40 (`aria-live`), F42 (raw user id), F43 (email/password sanity), F49 (modal-vs-routed-page brief alignment), F51 (indicator stuck on Loading), F52 (in-app sign-up), F55 (pause-sync / metered mode), F56 (sign-out confirm + preview), F58 (captive-portal ping), F59 (forgot-password resend), F61 (signed-out banner outside Settings).
- **WI 12 — Standards & docs sweeps:** F44 (Mutex `unwrap()` sweep), F47 (`get_sync_status_summary` doc), F60 (last-pull surface).

**Out of scope (and why):**

- **Turso server-side behaviour** (replica lag, point-in-time recovery, fine-grained permissions migration) — vendor surface, separate operational track.
- **Supabase GoTrue internals** (provider config, Apple sign-in not exposed in desktop UI) — vendor surface; brief 0014 §11.1 already tracks the Apple deep-link question.
- **Audio encryption / playback path** — covered by `recording-feature-audit-2026-05-17.md`; this plan does not re-litigate.
- **Document model phase-1 cross-device sync** — overlap with `feat-0015-document-model-phase1-audit-2026-05-16.md`. The audit's F1 and F6 are deliberately in scope here because they are still open as of `main`; if the older plan re-opens them, the two plans deconflict via §13.4 of `07-IMPLEMENTATION_PLAN.md` (re-audit stales the older plan).
- **Voice-profile / speaker-matching sync** beyond the `sync_state` enqueue path already in scope.
- **Email password sign-up confirmation flow** (links sent by Supabase, mailbox provider issues, double-opt-in template wording) — server side; WI 11 only adds the in-app form.

## 3. Constraints & non-goals

**Hard constraints (no negotiation):**

- **Cross-device sync semantics.** Every persisted change must continue to flow through `sync_enqueue_row_push_conn`. An `updated_at` bump remains the cross-device "I changed" signal. Old clients on `main` must keep working until the schema additions in WI 9 ship — every new column is nullable with a sane default per `docs/guides/04-DATABASE_MIGRATIONS.md` §1 (additive-by-default).
- **Persisted-schema compatibility.** All schema deltas are forward-only and additive. No `DROP COLUMN`, no destructive rename. Turso `DROP TABLE` (WI 8 follow-up only) is gated behind the operator confirm prompt + 30-day grace window per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1.
- **Brief 0015 §4.3 vocabulary.** `row_version INTEGER NOT NULL DEFAULT 1` already exists on `transcript_document` (verified in `db/mod.rs` migration M21). WI 1's OCC reuses it. We do not invent a parallel `version` field.
- **Brief 0014 §A.2** — refresh tokens belong in the OS keychain (Stronghold or `keyring`). WI 4 flips the default; the resolved-decision question is captured in §11.1.
- **Brief 0014 §E.5** — `encrypted_path` is basename-only in the cloud. WI 4 implements + backfills.
- **Lumen theming.** Every UI change must work on `midnight`, `eclipse`, and `daybreak`. The new `conflict` status colour, the captive-portal banner, the pause-sync toggle, and the sign-out confirm modal all use `--lumen-*` tokens; no hardcoded dark-only colours.
- **Authorship.** No `Co-authored-by:`, no AI signature lines, no tool attribution in commit messages, PR bodies, or this plan (per `.cursor/rules/git-and-authorship.mdc`). Branch naming follows `feat/`, `fix/`, etc. prefixes; one logical change per commit.
- **Shipping policy.** All work lands via PRs against `main` with full CI green (per `.cursor/rules/shipping-and-tests.mdc`). Tests required for every WI — see §10 for the test plan.

**Non-goals:**

- We are **not redesigning** the per-row push schema for `meeting`, `recording`, `voice_*`, or `device` tables; brief 0015 §5.3 keeps them per-row.
- We are **not** switching libSQL drivers, not introducing per-row batch APIs that don't already exist in `libsql::Connection`, not replacing Hrana with raw HTTP.
- We are **not** building a CRDT. WI 1 implements LWW by `row_version` exactly as brief 0015 §4.3 specifies; multi-writer field-level merge is out of scope.
- We are **not** building a new test framework — `cargo test`, `vitest`, `pytest` cover what we need.
- We are **not** redesigning `useRecording` or other unrelated singletons; WI 10's `useSyncStatus` refactor uses the same `useSyncExternalStore` shape used by `useRecording`.

## 4. Architecture overview

```
┌──────────────────────────────────────────────────────────────────────────────┐
│  Frontend (Tauri WebView)                                                    │
│  ┌───────────────────────┐  ┌────────────────────────────────────────────┐  │
│  │  useSyncStatus        │  │  useOnlineCloudSync                        │  │
│  │  (singleton store     │  │  (ping-first + jittered backoff, WI 11)    │  │
│  │   via useSyncExternal │  │                                            │  │
│  │   Store — WI 10)      │  └────────────────────────────────────────────┘  │
│  └──────────┬────────────┘                                                  │
│             │                                                                │
│  ┌──────────┴─────────────────┐  ┌─────────────────────────────────────┐    │
│  │ CloudSyncSettingsPanel     │  │ CloudSyncActivityIndicator          │    │
│  │  + per-row failure list    │  │  + load-error fallback (WI 9, 11)   │    │
│  │  + pause-sync toggle       │  │  + signed_out pill (WI 11 / F61)    │    │
│  │  + sign-out confirm modal  │  └─────────────────────────────────────┘    │
│  └──────────┬─────────────────┘                                              │
│             │                                                                │
│  ┌──────────┴───────────────┐    ┌────────────────────────────────────┐     │
│  │ SignInPage               │    │ SessionDetail                      │     │
│  │  + self-serve sign-up    │    │  + per-meeting "conflict" badge    │     │
│  │  + forgot-pw resend      │    │    + Restore prior version action  │     │
│  │  (WI 11)                 │    │  (WI 1 — surfaces `sync_conflict`) │     │
│  └──────────────────────────┘    └────────────────────────────────────┘     │
└──────────────────────────────┬─────────────────────────────────────────────┘
                               │  invoke + Tauri events
┌──────────────────────────────┴─────────────────────────────────────────────┐
│  Rust host (Tauri)                                                          │
│  ┌─────────────────────────────────────────────────────────────────────┐    │
│  │ ipc/cloud_sync.rs                                                   │    │
│  │   trigger_cloud_sync_now  → returns SyncTickOutcome (WI 5 / F15)    │    │
│  │   get_sync_status_summary → SplitStatus { auth, remote, queue }     │    │
│  │                              (WI 9 / F53) + recentPushFailures[]    │    │
│  │   get_sync_pause_state / set_sync_pause_state (WI 11 / F55)         │    │
│  └────────┬─────────────────────────────┬─────────────────┬────────────┘    │
│           │                             │                 │                  │
│  ┌────────┴────────┐         ┌──────────┴───────┐ ┌──────┴─────────────┐    │
│  │ sync/push_tick  │         │ sync/pull_tick   │ │ sync/conflict.rs   │    │
│  │  + tick_id      │         │  + composite     │ │  (NEW — WI 1)      │    │
│  │    correlation  │         │    cursor (WI 2) │ │   reconcile_pull / │    │
│  │  + with_remote_ │         │  + general auth- │ │   record_conflict  │    │
│  │    timeout      │         │    error reconn  │ │                    │    │
│  │    everywhere   │         │  + per-table     │ │                    │    │
│  │    (WI 3 / F4)  │         │    failure list  │ │                    │    │
│  │  + outcome      │         │  + last_pulled_  │ │                    │    │
│  │    propagation  │         │    at (WI 12)    │ │                    │    │
│  │    (WI 5 / F15) │         │                  │ │                    │    │
│  └────────┬────────┘         └──────────┬───────┘ └────────┬───────────┘    │
│           │                             │                  │                 │
│  ┌────────┴─────────────────────────────┴──────────────────┴───────────┐    │
│  │ sync/turso.rs                                                       │    │
│  │   upsert_transcript_document_remote → OCC UPDATE … WHERE            │    │
│  │     row_version < ? (WI 1)                                          │    │
│  │   upsert_recording_remote → basename(encrypted_path) (WI 4 / F3)    │    │
│  │   all upsert_* / fetch_* wrapped in with_remote_timeout (WI 3)      │    │
│  │   is_turso_auth_error_message → 403 + Hrana samples (WI 2 / F11)    │    │
│  └─────────────────────────────────────────────────────────────────────┘    │
│                                                                              │
│  ┌─────────────────────────────────────────────────────────────────────┐    │
│  │ sync/supabase_auth.rs                                               │    │
│  │   default to keychain (WI 4 / F7) — secure_token_storage = true     │    │
│  │   parse_gotrue_error → clip body, redact password-shaped fields     │    │
│  │     (WI 4 / F31)                                                    │    │
│  └─────────────────────────────────────────────────────────────────────┘    │
│                                                                              │
│  ┌─────────────────────────────────────────────────────────────────────┐    │
│  │ DB (SQLite)                                                         │    │
│  │   sync_state(table_name, row_id, state, last_error, server_version, │    │
│  │              + pending_at, + attempts, + first_failed_at,           │    │
│  │              + display_title)            ← WI 9 / migration M25     │    │
│  │   sync_conflict(meeting_id, table_name, row_version, local_blob,    │    │
│  │                 remote_blob, observed_at)  ← WI 1 / migration M26   │    │
│  │   summary_document + private_notes_document     ← WI 8 / M27        │    │
│  │   sync_pull_cursor — composite key cursor       ← WI 2 / M28        │    │
│  └─────────────────────────────────────────────────────────────────────┘    │
└─────────────────────────────────────────────────────────────────────────────┘
```

Shape after the plan: push and pull both gain per-operation deadlines (no single hung TLS call wedges a tick), the transcript document uses brief 0015's OCC guard with a conflict-recording side channel, pull cursors carry a tie-breaker so `LIMIT` truncation can never permanently skip a row, the `sync_state` row carries enough metadata to render a per-row failure list, and the frontend consumes three independent health dimensions (auth / remote / queue) instead of one fused enum.

## 5. Work items

> Phase 1 lands first (WI 1–7). Phase 2 (WI 8–12) absorbs anything Phase 1 surfaces. Effort: S ≤ 1 day, M 1–3 days, L 1+ week. Findings reminders are abbreviated — full text in the audit.

### 5.1 WI 1 — Cross-device conflict resolution: engine OCC + UI surface (resolves: F1, F50)

- **Findings addressed:**
  - **F1** (High) — Transcript document push uses unguarded `INSERT OR REPLACE`; brief 0015 §4.3 specifies LWW via `row_version`.
  - **F50** (High) — No UI path for the user to see / restore conflicted edits.

- **Goal / desired end state:** Two devices editing the same meeting can no longer silently overwrite each other. The OCC pattern from brief 0015 §4.3 lands in `sync/turso.rs::upsert_transcript_document_remote`. When the guard rejects a push (`UPDATE` affected 0 rows), the engine pulls the remote document, records a `sync_conflict` row with both the local and remote document bytes, and surfaces a per-meeting "needs review" badge in the session list + a `Restore prior version` action.

- **Approach (chosen):** Use brief 0015 §4.3 verbatim:

  ```sql
  UPDATE transcript_document
     SET content = ?, content_size = ?, segment_count = ?,
         doc_schema = ?, row_version = ?, updated_at = ?, deleted_at = ?
   WHERE meeting_id = ? AND row_version < ?;
  ```

  The local writer increments `row_version` before push; the engine binds `local_version - 1` as the `WHERE` threshold. If `rows_affected == 0`, the engine pulls the remote document, persists a conflict row, and emits a `cloud-sync-conflict-detected { meeting_id }` Tauri event. The next pull tick reconciles by re-applying the user's edit on top of the remote document where the patch is structural (e.g. speaker rename — covered by `crate::sync::conflict::replay`); ASR-overwrite cases (batch enhance) are pure LWW with no replay needed.

  Conflict records intentionally store both blobs (gzipped) so the UI can show a diff and the user can choose. Storing the local blob — even briefly — is the cost of "no silent loss"; a sweeper purges resolved rows after 30 days.

- **Design details:**

  - **Data model changes (migration M26):**
    ```sql
    CREATE TABLE IF NOT EXISTS sync_conflict (
        id              INTEGER PRIMARY KEY AUTOINCREMENT,
        meeting_id      TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
        table_name      TEXT NOT NULL,                 -- 'transcript_document' for v1
        local_version   INTEGER NOT NULL,
        remote_version  INTEGER NOT NULL,
        local_blob      BLOB NOT NULL,                 -- gzipped local doc at push time
        remote_blob     BLOB NOT NULL,                 -- gzipped remote doc the OCC rejected toward
        observed_at     INTEGER NOT NULL,
        resolved_at     INTEGER,                       -- NULL until user picks a side
        resolution      TEXT                           -- 'local' | 'remote' | 'merged'
    );
    CREATE INDEX idx_sync_conflict_meeting
        ON sync_conflict(meeting_id, resolved_at);
    ```
    No Turso DDL — conflicts are device-local.

  - **API / IPC contract changes:**
    - New IPC `list_meeting_conflicts(meeting_id) -> Vec<ConflictRow>` (gated by `meeting_id` validation per `crate::ipc::validation`).
    - New IPC `resolve_meeting_conflict(conflict_id, resolution) -> Result<()>` — `'local' | 'remote' | 'merged'`. On `local` the engine bumps `row_version` and re-pushes; on `remote` the local row is overwritten and `sync_state` cleared; on `merged` the caller supplies the merged blob.
    - `SyncStatusSummary` gains `conflict_count: i64`.
    - `SyncUserStatus` adds variant `Conflict` (frontend handled in WI 9).

  - **Algorithm / data structure:**
    ```rust
    // sync/turso.rs
    pub async fn upsert_transcript_document_remote(
        conn: &libsql::Connection,
        row: &TranscriptDocumentPushRow,
    ) -> Result<UpsertOutcome, String> {
        let rows = with_remote_timeout("transcript_document UPDATE", conn.execute(
            "UPDATE transcript_document SET … WHERE meeting_id = ?1 AND row_version < ?2",
            (row.meeting_id.clone(), row.row_version, /* … */)
        )).await?;

        if rows == 0 {
            // Try INSERT for the first-time case (no row yet).
            let inserted = with_remote_timeout("transcript_document INSERT", conn.execute(
                "INSERT OR IGNORE INTO transcript_document (…) VALUES (…)",
                /* … */
            )).await?;
            if inserted == 0 {
                return Ok(UpsertOutcome::Conflict);   // remote is newer → reconcile
            }
        }
        Ok(UpsertOutcome::Applied)
    }
    ```
    Complexity unchanged (one or two remote calls per row). Memory cost grows only when `Conflict` is hit — the local blob is already in memory, the remote blob is fetched (≤30 KB gzipped for a 1h meeting per brief 0015 §5.4).

  - **Module boundaries:**
    - NEW: `sync/conflict.rs` (`replay`, `record_conflict`, `purge_old`).
    - UPDATED: `sync/turso.rs` (OCC), `sync/push_tick.rs` (consume `UpsertOutcome::Conflict`), `db/transcript_document.rs` (write paths bump `row_version`), `ipc/cloud_sync.rs` (new IPCs), `ipc/validation.rs` (new conflict-id validator).
    - NEW frontend: `apps/desktop/src/components/MeetingConflictBanner.tsx`, integrated into `pages/SessionDetail.tsx`; `apps/desktop/src/hooks/useMeetingConflicts.ts`.

  - **Invariants preserved or newly introduced:**
    - `row_version` is monotonic per `(meeting_id)` on the writing device.
    - A successful remote push implies `remote.row_version == local.row_version`.
    - Every conflict row references a meeting that still exists (`ON DELETE CASCADE`).
    - A meeting with `unresolved_conflicts > 0` cannot have its document overwritten by another local edit until the conflict is resolved (writer aborts with `DbError::ConflictPending`).

- **Failure modes & idempotency:**
  - Network drop during `UPDATE` retry → idempotent (`UPDATE` is content-based; same `(row_version, content)` is a no-op).
  - Local crash after `record_conflict` but before UI surface → the next `list_meeting_conflicts` IPC will still return it; nothing silently lost.
  - Two conflicts for the same meeting in flight → both rows persist; the UI shows them in chronological order.

- **Observability:**
  - `log::warn!("cloud sync conflict detected meeting={} local_v={} remote_v={}", …)`.
  - Counter `cloud_sync_conflicts_observed_total` exposed via `get_diagnostic_info`.
  - `SyncStatusSummary.conflict_count` propagates to the indicator pill (WI 9).

- **Test plan:**
  - Rust unit: OCC `UPDATE` with various `(local_version, remote_version)` matrices using `DbHandle::open_in_memory` + a mock `libsql::Connection` shim.
  - Rust integration: two-device simulation — push from A, pull on B, edit on B, edit on A, push from A (expect Applied), push from B (expect Conflict + conflict row recorded).
  - Vitest: `MeetingConflictBanner` renders for `conflict_count > 0`; resolve flow IPC mock asserts the right enum value.

- **Rollout:** Behind feature flag `LUMEN_CLOUD_SYNC_OCC_ENABLED` (env, default `true` on new installs, configurable to `false` for one release in case the OCC path needs to be backed out without a code revert). The conflict UI is always rendered when `conflict_count > 0` — flagging the engine but not the UI means the UI is dormant for users who keep the flag off.

- **Effort:** L (~ 1 week including UI + tests).

- **Risks & mitigations:**
  - **Risk:** OCC false-positive when the local clock jumps backwards → mitigated by relying on `row_version`, not `updated_at`.
  - **Risk:** `sync_conflict` blob storage grows unbounded → mitigated by the 30-day sweeper + `content_size` cap on local copies (max 5 MB local before refusing to record, surfacing as a hard error).

---

### 5.2 WI 2 — Pull correctness sweep: composite cursor + general auth-recovery + failure accumulation (resolves: F2, F10, F11, F14)

- **Findings addressed:**
  - **F2** (High) — Pull cursor uses strict `>` against `max(updated_at)` per batch; same-ms rows at `LIMIT` boundary can be permanently skipped.
  - **F10** (Medium) — Only `private_note` reconnects on auth-error mid-pull.
  - **F11** (Medium) — `is_turso_auth_error_message` heuristic omits 403 / forbidden wording.
  - **F14** (Medium) — `pull_once_after_ping` keeps only the last failing table name.

- **Goal / desired end state:** Pull is monotonic across `LIMIT` boundaries (no row ever skipped), every table reconnects on an auth-error pattern, and the IPC-returned diagnostic string lists every failing table in this tick.

- **Approach (chosen):** Promote each table's pull cursor from a single `INTEGER updated_at` to a composite `(updated_at, last_seen_id)` so `WHERE` becomes:

  ```sql
  WHERE  (updated_at > ?1)
     OR  (updated_at = ?1 AND id > ?2)
  ORDER BY updated_at, id
  LIMIT  ?3;
  ```

  The cursor stores both halves; after a batch the cursor advances to `(MAX(updated_at), MAX(id) WHERE updated_at = MAX)`. This is the standard "keyset pagination" pattern, terminates on the same fixed point as the strict-`>` version, and gracefully handles colliding timestamps.

  For auth recovery: extract `pull_step!` macro's reconnect branch into a `pull_table_with_auth_retry(table, fetch_fn)` helper that all tables call. Extend `is_turso_auth_error_message` to also match `"forbidden"`, `"status=403"`, and (after collecting real Hrana error samples — see §11.4) any Hrana-specific code prefixes.

  For failure accumulation: replace `last_err: Option<String>` with `errors: Vec<(table_name, String)>` and have `pull_once_after_ping` join them with `;` for the IPC response while still logging each individually.

- **Design details:**

  - **Data model changes (migration M28):**
    ```sql
    ALTER TABLE sync_pull_cursor ADD COLUMN last_seen_id TEXT NOT NULL DEFAULT '';
    -- (sync_pull_cursor already exists per brief 0014 D.2; per-table rows
    --  use table_name + user_id as logical key.)
    ```
    Backfill: `UPDATE sync_pull_cursor SET last_seen_id = ''` (idempotent, default covers it). Empty `last_seen_id` is treated as "no tie-break needed", behaviour identical to today on first run.

  - **API / IPC contract changes:** None at the IPC layer — `pull_once_after_ping` still returns the same `(rows_pulled, error_summary)` shape; the error summary just contains more table names now.

  - **Algorithm / data structure:**
    ```rust
    // sync/pull_tick.rs
    async fn pull_table_with_auth_retry<F, Fut, T>(
        table: &str, mut fetch: F,
    ) -> Result<T, String>
    where F: FnMut(&libsql::Connection) -> Fut,
          Fut: Future<Output = Result<T, String>> {
        let mut conn = open_or_get_remote_conn().await?;
        match fetch(&conn).await {
            Ok(v) => Ok(v),
            Err(e) if turso::is_turso_auth_error_message(&e) => {
                log::warn!("cloud sync pull {table}: auth error, reconnecting");
                supabase_auth::ensure_fresh_access_token().await
                    .map_err(|e| format!("token refresh: {e}"))?;
                conn = open_remote_conn_fresh().await?;
                fetch(&conn).await
            }
            Err(e) => Err(e),
        }
    }
    ```
    Complexity: same as before per table; one extra connection on auth-error.

  - **Module boundaries:** All changes inside `sync/pull_tick.rs` and `sync/turso.rs`. No frontend or IPC changes.

  - **Invariants preserved or newly introduced:**
    - **No row missed:** for every remote row with `updated_at >= cursor.updated_at`, after a finite number of pulls the row is either applied locally or refused by the cursor's `last_seen_id` only because it was already applied.
    - **Cursor monotonicity:** `(updated_at, last_seen_id)` increases lexicographically.

- **Failure modes & idempotency:** A pull that crashes mid-apply still has the cursor at the previous value (cursor advance happens inside the apply transaction). Idempotent on retry.

- **Observability:** New `cloud_sync_pull_failed_tables` gauge per tick; existing per-table log lines unchanged.

- **Test plan:**
  - Rust unit: cursor advance with duplicate timestamps + `LIMIT` truncation (fixture: 5 rows at `updated_at=1000`, `LIMIT=3` — first pull returns 3, second returns 2; before the fix only 3 returned).
  - Rust unit: `is_turso_auth_error_message` matches 401/403/"forbidden"/"invalid token"/real-sample fixture strings.
  - Rust integration: simulate JWT expiry mid-pull on the first table; assert all subsequent tables succeed via the auth-retry helper.

- **Rollout:** Pure code change; the migration is additive. No flag needed.

- **Effort:** M.

- **Risks & mitigations:**
  - **Risk:** `last_seen_id` column requires a stable lexicographic ordering of `id`; verified — every replicated table uses UUIDv4 strings.
  - **Risk:** Hrana error format drift over libsql upgrades — captured as §11.4 open question + a periodic-grep CI guard.

---

### 5.3 WI 3 — Remote timeout coverage & cancellation semantics (resolves: F4, F9)

- **Findings addressed:**
  - **F4** (High) — Most Turso push calls bypass `with_remote_timeout`.
  - **F9** (Medium) — Whole-tick `tokio::time::timeout` cancels in-flight work mid-push/pull with no documented contract.

- **Goal / desired end state:** Every `conn.execute(...)` / `conn.query(...)` in `sync/turso.rs` is wrapped in `with_remote_timeout`. The outer `tokio::time::timeout(75s, …)` wrapper in `push_tick.rs` is kept as a backstop but documented as "should never fire" and any actual firing is logged at `error` level with the specific operation that exceeded its inner deadline.

- **Approach (chosen):** Wrap. The existing `with_remote_timeout(label, fut)` helper at `sync/turso.rs:104-117` already does exactly what we need; the only work is calling it consistently. Every `upsert_*_remote` and `fetch_*_remote` function gets one wrap per remote call.

  For F9 specifically: the outer 75s `tokio::time::timeout` was added as a safety net when the inner deadline was missing. Once F4 is fixed it becomes redundant on the happy path but is still useful for genuine bugs. We keep it, log loudly when it fires, and add a comment crossreferencing F4.

- **Design details:**

  - **Algorithm:** Mechanical wrap. Example for `upsert_recording_remote`:
    ```rust
    pub async fn upsert_recording_remote(
        conn: &libsql::Connection,
        row: &RecordingPushRow,
    ) -> Result<(), String> {
        with_remote_timeout("recording upsert", conn.execute(
            "INSERT OR REPLACE INTO recording (…) VALUES (…)",
            (row.id.clone(), row.meeting_id.clone(), …),
        )).await?;
        Ok(())
    }
    ```
  - Per-operation deadline stays at `REMOTE_OP_TIMEOUT = 10s`. The outer tick wrap moves from 75s to 90s to give the wrap-around enough room for the worst-case fan-out without firing on healthy slow connections.

  - **Module boundaries:** All inside `sync/turso.rs`. Each function gains one or two `with_remote_timeout` calls; tests update to expect a `String` error matching `…: timed out after 10 s` instead of a generic libsql error.

  - **Invariants preserved:** No new ones. The existing "tick never holds the SQLite mutex across a remote call" invariant continues to hold because `spawn_blocking` brackets are unchanged.

- **Failure modes & idempotency:** A timeout aborts the future; libsql connections drop cleanly. The `sync_state` row remains in `in_flight` until the next tick's reclaim sweep (existing behaviour) — same as today.

- **Observability:** Each `with_remote_timeout` already logs the operation label; no new sites needed.

- **Test plan:**
  - Rust unit: pass a `pending_forever` future to `with_remote_timeout` and assert it errors with the expected label.
  - Manual: airplane-mode + click "Sync now" — every push/pull operation surfaces as a timeout within 10s, not 75s.

- **Rollout:** Pure code; no flag.

- **Effort:** S.

- **Risks & mitigations:**
  - **Risk:** Slow but legitimate connections (corporate VPN) start failing at 10s where they previously succeeded at 30s — mitigated by making `REMOTE_OP_TIMEOUT` env-configurable (`LUMEN_CLOUD_SYNC_REMOTE_OP_TIMEOUT_MS`, default 10000).

---

### 5.4 WI 4 — Security & PII hardening (resolves: F3, F7, F20, F31, F32, F37, F41, F57)

- **Findings addressed:**
  - **F3** (High) — Full `encrypted_path` is pushed to Turso.
  - **F7** (Medium) — Refresh token defaults to a JSON file, not OS keychain.
  - **F20** (Medium) — `peek_sync_queue` exposes primary keys to any IPC caller.
  - **F31** (Low) — `parse_gotrue_error` may echo raw auth body into errors/logs.
  - **F32** (Low) — Diagnostics reads cloud URL from env while UI uses cached config.
  - **F37** (Low) — Diagnostics bundle includes email + push error samples.
  - **F41** (Low) — Diagnostics may expose low-level paths/schemas in disclosure.
  - **F57** (Medium) — `remove_device` IPC arg is single-cased; likely silent no-op.

- **Goal / desired end state:** `encrypted_path` is basename-only in the cloud. Tokens live in the OS keychain by default. `peek_sync_queue` is gated to debug builds. GoTrue error bodies are clipped and password-shaped fields redacted. Diagnostics reads cloud URL from `CLOUD_SYNC_CONFIG`. Diagnostics bundle redacts paths and clips error samples. Frontend strips path patterns before render. `remove_device` accepts both naming conventions.

- **Approach (chosen):**

  - **F3 (basename only):** Strip in one place — `sync/turso.rs::upsert_recording_remote` calls `Path::new(&row.encrypted_path).file_name().and_then(|s| s.to_str()).unwrap_or("").to_string()` before binding. One-time backfill migration on the Turso side: `UPDATE recording SET encrypted_path = substr(encrypted_path, instr(encrypted_path, '/') + 1) WHERE encrypted_path LIKE '/%' OR encrypted_path LIKE 'C:\\%' OR encrypted_path LIKE '~/%';` — written as `docs/sql/turso-migration-NNNN-recording-path-basename.sql` per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.

  - **F7 (keychain default):** Flip `secure_token_storage` to default `true` on new installs. Existing installs that have a `supabase_refresh_token.json` file on disk: migrate the token into the keychain on next startup if write succeeds, then delete the file (with the migrate-then-delete guarded by an opt-out env `LUMEN_KEEP_LEGACY_TOKEN_FILE=1` for support cases). Update brief 0014 §A.2 + `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md` §7 to match shipped reality.

  - **F20 (peek gating):** Add capability gate — `peek_sync_queue` is exposed only when `cfg!(debug_assertions)` or env `LUMEN_DEV_DIAGNOSTICS=1`. Release builds still expose `sync_pending_count` (aggregate, no PK leak). Update `apps/desktop/src/components/CloudSyncSettingsPanel.tsx` tech-details disclosure to fall back gracefully when the call fails.

  - **F31 (GoTrue redaction):** In `sync/supabase_auth.rs::parse_gotrue_error`, replace the "first 200 chars of body" branch with a regex-based redactor that drops `"password"\s*:\s*"[^"]*"` and clips to 80 chars. Add tests fixturing common GoTrue error bodies.

  - **F32 (diagnostics URL via cache):** `ipc/diagnostics.rs::get_diagnostic_info` calls `crate::ipc::cloud_sync::cloud_sync_url_configured()` instead of `std::env::var`. Same source of truth, no race.

  - **F37 + F41 (diagnostics PII):** `sync_recent_push_error` and `pending_push_error_samples` go through a new `crate::observability::redact::redact_path_and_email` filter. Frontend `CloudSyncSettingsPanel.tsx` additionally pipes `lastTursoPingDiagnostic` and `recentPushError` through `redactPaths` from `userFacingError.ts` before render (belt-and-braces).

  - **F57 (`remove_device` invoke arg):** Add the camelCase alias in `DevicesSettingsPanel.tsx:53`:
    ```ts
    await invokeWithFeedback<void>('remove_device', { device_id: id, deviceId: id });
    ```
    Long-term: codify in `invokeWithFeedback` (auto-include both casings when a key contains `_`). The codify part is also tracked under §12 follow-ups.

- **Design details:**

  - **Module boundaries:** `sync/turso.rs` (F3), `sync/supabase_auth.rs` (F7, F31), `ipc/sync_queue.rs` (F20), `ipc/diagnostics.rs` (F32, F37), `apps/desktop/src/components/CloudSyncSettingsPanel.tsx` (F41), `apps/desktop/src/components/DevicesSettingsPanel.tsx` (F57). NEW: `docs/sql/turso-migration-NNNN-recording-path-basename.sql`.

  - **Invariants newly introduced:**
    - "No absolute path appears in any cloud table" (asserted at push time + checked by a periodic Rust integration test).
    - "Refresh tokens never written to a path under `~/.lumen/`" once F7 ships (asserted in startup smoke test by `assert!(!Path::new(token_file_path).exists())` after migration).

- **Failure modes & idempotency:** Token migration is one-shot, idempotent (file removed only after keychain write succeeds). Basename push is content-pure; safe to repeat.

- **Observability:** New `cloud_sync_path_leak_blocked_total` counter (any time basename stripping actually trimmed bytes — used in §10 acceptance to confirm legacy data is being healed); new `cloud_sync_token_migrated_to_keychain` boolean stamp on the diagnostic bundle.

- **Test plan:**
  - Rust unit: `upsert_recording_remote` with full path → asserts only basename is bound.
  - Rust unit: keychain migration from a temp file path → file deleted, keychain populated.
  - Rust unit: `parse_gotrue_error` redacts `password` fields; clips long bodies.
  - Vitest: `DevicesSettingsPanel` calls `remove_device` with both `device_id` and `deviceId` keys.
  - Manual: confirm `peek_sync_queue` IPC returns a permission-style error in release builds.

- **Rollout:**
  - F3 ships in the app + the basename backfill Turso migration; operators run the Turso migration per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.
  - F7 ships with the migration code in the same release; one release of "JSON file may still exist with legacy data" tolerated; full removal one release later.
  - F20 ships immediately (no migration).
  - F31, F32, F37, F41 ship immediately.
  - F57 ships immediately.

- **Effort:** M.

- **Risks & mitigations:**
  - **Risk:** Basename backfill on Turso can mis-strip if any path contains backslash on a macOS install — mitigated by emitting a smoke-check SQL (`SELECT count(*) FROM recording WHERE encrypted_path LIKE '%/%' OR encrypted_path LIKE '%\\%'`) before and after; rollback path is restoring a Turso backup (`docs/guides/04-DATABASE_MIGRATIONS.md` §1.2).
  - **Risk:** Keychain write fails on Linux without libsecret — fall back to legacy file with a warning log; document under `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md` §7.

---

### 5.5 WI 5 — Sync engine correctness sweep (resolves: F8, F15, F16, F17, F18, F19, F27, F30, F33, F35, F36)

- **Findings addressed:** 11 distinct correctness gaps clustered by "small fix, single seam":
  - **F8** (Medium) — `last_successful_sync_at` stamped while queue still has pending rows.
  - **F15** (Medium) — `trigger_cloud_sync_now` reports success even when tick fails.
  - **F16** (Medium) — Sign-in DB stamps / preference queue failures are swallowed.
  - **F17** (Medium) — LZ1 backfill ignores snapshot errors and still marks completion.
  - **F18** (Medium) — LZ1 backfill updates `transcript_segment` without bumping `updated_at`.
  - **F19** (Medium) — `sync_recent_push_error` DB error hidden in status summary.
  - **F27** (Medium) — Runtime sync `status` strings not narrowed; bogus enum reads as synced.
  - **F30** (Low) — `register_cloud_sync_emitter` silently skips on mutex poison / missing app.
  - **F33** (Low) — Empty `sync_transcript_document_snapshot` cleanup is two separate locked operations.
  - **F35** (Low) — `peek_sync_queue` ordering differs from push claim ordering.
  - **F36** (Low) — Batch persist runs speaker discovery with silently empty speakers on DB error.

- **Goal / desired end state:** Engine reports honest status, propagates errors at every layer that touches user-visible state, narrows runtime types, and never accidentally swallows a `DbError`.

- **Approach (chosen):** Per-finding diffs are small. I'll describe each as a one-paragraph design then group test work at the bottom.

  - **F8:** `record_successful_sync_now()` runs only when `push_ok && pull_ok && pending_after == 0 && !hit_round_cap`. Split a separate `record_remote_reachable_now()` for the reachable-but-queue-pending case to keep the diagnostic distinct.
  - **F15:** Switch `trigger_cloud_sync_now` to `run_cloud_sync_tick_bounded_with_outcome`, map `NeedsRetry` to `Err("Sync did not complete; will retry automatically")`; keep `Clean` as `Ok(())`. Updates the IPC return contract.
  - **F16:** In `ipc/supabase_auth.rs`, `spawn_blocking` failures propagate as `Err(format!("sign-in stamp failed: {e}"))` instead of `log::warn!`. Frontend handles the propagated error per WI 10.
  - **F17:** `db/long_text_backfill.rs` aggregates per-meeting errors into `Vec<(meeting_id, String)>`; only writes the `app_meta` completion flag if `errors.is_empty()`. On partial progress, records `lz1_backfill_partial_meetings` for retry.
  - **F18:** Add `, updated_at = ?2` to the `UPDATE transcript_segment` and bind `now_ms()`. Enqueue stays the same.
  - **F19:** `db.sync_recent_push_error()` returns `Result<Option<String>, DbError>`; the IPC `map_err`s to a generic "Could not read sync diagnostics" string while logging the underlying error.
  - **F27:** Add a runtime type guard in `apps/desktop/src/hooks/useSyncStatus.ts`:
    ```ts
    const KNOWN_STATUSES = new Set(['synced','syncing','pending','offline','signed_out','disabled','conflict'] as const);
    if (!KNOWN_STATUSES.has(s.status)) {
      log.warn(`unknown sync status ${s.status}`);
      return { headline: 'Sync status unavailable', tone: 'warn', detail: null };
    }
    ```
  - **F30:** Replace `self.app.lock().unwrap()` with `crate::sync_util::safe_lock(&self.app)`; missing app logged at `warn` once per process.
  - **F33:** Wrap the two `DELETE` statements in `sync_transcript_document_snapshot` in a single short transaction (`conn.execute("BEGIN")`, both DELETEs, `COMMIT`).
  - **F35:** `peek_sync_queue` reuses `SYNC_STATE_CLAIM_ORDER_BY` for pending rows; appends `clean` rows at the end. Doc-comment explains.
  - **F36:** `batch_transcript_persist.rs::ensure_speakers` propagates `Err` from `db.get_speakers` instead of `if let Ok(rows)` (line 95-117 in the audit citation).

- **Design details:**

  - **Module boundaries:** `sync/push_tick.rs` (F8, F15), `ipc/cloud_sync.rs` (F19, F15), `ipc/supabase_auth.rs` (F16), `db/long_text_backfill.rs` (F17, F18), `apps/desktop/src/hooks/useSyncStatus.ts` (F27), `sync/mod.rs` (F30), `db/transcript_document.rs` (F33), `db/mod.rs` + `ipc/sync_queue.rs` (F35), `batch_transcript_persist.rs` (F36).

  - **Invariants newly introduced:** `last_successful_sync_at` ⇒ `pending_changes == 0` at the moment it was stamped; (F8).

- **Failure modes & idempotency:** All changes are local-only and idempotent on retry.

- **Observability:** New counters: `cloud_sync_pending_at_success_block` (F8), `lz1_backfill_partial_meetings_count` (F17).

- **Test plan:**
  - Rust unit: `record_successful_sync_now()` no-op when `pending > 0`.
  - Rust unit: `trigger_cloud_sync_now` returns `Err` for `NeedsRetry` outcome.
  - Rust unit: LZ1 backfill leaves `app_meta` unset on snapshot error; retries on next run.
  - Rust unit: `sync_transcript_document_snapshot` cleanup atomicity (interrupt between the two DELETEs → still consistent).
  - Vitest: `useSyncStatus` falls back to "Sync status unavailable" on bogus status.

- **Rollout:** All ship together; no flag. F15 changes IPC contract — minor breaking change documented in the release note.

- **Effort:** M (sum of small diffs; each is S).

- **Risks & mitigations:**
  - **Risk:** F15's contract change surprises a third-party invoker — mitigated by the change-log entry + audit-side note (no third-party callers in tree today).

---

### 5.6 WI 6 — Push performance + observability (resolves: F12, F29, F45, F46)

- **Findings addressed:**
  - **F12** (Medium) — Push path is N× round-trips and clones large blobs per row.
  - **F29** (Low) — Token-refresh failures only `log::warn`, no diagnostic counter.
  - **F45** (Nit) — Stale doc: `max_push_rounds_per_tick` says default 40, actual is 10.
  - **F46** (Nit) — No correlation ID across ping/push/pull within one tick.

- **Goal / desired end state:** Document blobs are shared via `Arc<[u8]>` instead of cloned per push; per-tick `tick_id` hex correlates every log line and every diagnostic counter; token-refresh failures bump a counter exposed in `DiagnosticInfo`.

- **Approach (chosen):** F12 — change `TranscriptDocumentPushRow.content` from `Vec<u8>` to `Arc<[u8]>`. libsql's `Value::Blob` takes a `Vec<u8>` so we still do one clone at the boundary, but no per-row clone in the build-row + dispatch fan-out. For batching: libsql does not expose a multi-row `INSERT … VALUES (…), (…)` for blobs cleanly; defer that to a future plan. F46 — generate `let tick_id = format!("{:x}", rand::random::<u32>())` at tick start and thread it through `log` macros via a helper `macro_rules! tick_log { ($tick:expr, $($arg:tt)*) => { log::info!("cloud sync [tick={}] {}", $tick, format_args!($($arg)*)) } }`.

- **Design details:**

  - **Module boundaries:** `sync/mod.rs` (push-row types), `sync/turso.rs` (bind sites), `sync/push_tick.rs` + `pull_tick.rs` (tick_id), `sync/supabase_auth.rs` (refresh counter), `ipc/diagnostics.rs` (expose counter).

- **Observability:** Every log line in a tick now starts `cloud sync [tick=abc12345]`. The diagnostic bundle gains `tokenRefreshFailureCount`.

- **Test plan:**
  - Rust unit: `TranscriptDocumentPushRow::clone()` does not deep-copy `content` (asserts `Arc::ptr_eq`).
  - Rust unit: `tick_log!` formats correctly.

- **Rollout:** Pure code; no flag.

- **Effort:** S.

- **Risks & mitigations:**
  - **Risk:** `Arc<[u8]>` requires careful FFI/serde boundaries — only used inside the push pipeline, never serialised over IPC, mitigated.

---

### 5.7 WI 7 — Batch ASR persistence parity & regression tests (resolves: F6, F21, F22)

- **Findings addressed:**
  - **F6** (High) — Batch transcript persistence omits meeting `updated_at` bump + dual enqueue.
  - **F21** (Medium) — Missing automated tests for enqueue ↔ document ↔ queue semantics.
  - **F22** (Medium) — No tests for pull cursor monotonicity, duplicate timestamps, or push round-trip.

- **Goal / desired end state:** Batch ASR persistence calls the same DB function as the streaming path (or `clear_and_apply…` is wrapped to behave identically). Rust integration tests pin the document↔relational hash, cursor monotonicity, and OCC conflict round-trip.

- **Approach (chosen):** Refactor `db::transcript_document::clear_and_apply_transcript_document_with_rebuild` to delegate to `apply_transcript_document_with_rebuild_inner` after first doing the clear; both functions take a `&mut Transaction` and run inside one transaction. This guarantees the `meeting.updated_at` bump + secondary enqueue happen exactly once in batch ASR persist.

  Then add three test modules:
  - `db/transcript_document.rs#tests::batch_apply_bumps_meeting_updated_at` — calls `clear_and_apply…` and asserts `meeting.updated_at` advanced and both `transcript_document` + `meeting` rows are in `sync_state` with `pending_push`.
  - `db/transcript_document.rs#tests::doc_relational_hash_invariant` — after a rebuild, the SHA-256 of `(content_size, segment_count, MAX(updated_at))` matches across the document and relational view.
  - `sync/pull_tick.rs#tests::cursor_advances_through_duplicate_timestamps` — fixture with 5 rows at `updated_at=1000`, `LIMIT=3`, asserts second pull picks up rows 4 + 5.
  - `sync/turso.rs#tests::occ_rejects_stale_row_version` — mock libsql shim returns `rows_affected=0` on OCC `UPDATE`; assert `UpsertOutcome::Conflict` returned.

- **Design details:**

  - **Module boundaries:** `db/transcript_document.rs` (refactor), `db/mod.rs::clear_and_apply…` (now thin shim), `sync/pull_tick.rs` (tests), `sync/turso.rs` (tests).

- **Failure modes & idempotency:** No new runtime behaviour beyond F6's fix; tests pin existing behaviour.

- **Observability:** None new.

- **Test plan:** see Approach.

- **Rollout:** Pure code; no flag.

- **Effort:** M.

- **Risks & mitigations:**
  - **Risk:** Mock libsql shim is non-trivial — mitigated by using the existing `crate::test_support::FakeLibsql` if it exists, otherwise a minimal trait-object wrapper around `libsql::Connection::execute`. (§11.5 open question.)

---

### 5.8 WI 8 — Document-model Phase 4 cutover: summary + private_notes (resolves: F13)

- **Findings addressed:** **F13** (Medium) — Per-row push for summary/recap/notes; brief 0015 Phase 4 target is one `summary_document` / `private_notes_document` row per meeting.

- **Goal / desired end state:** `SyncPushTable` enum loses `Summary`, `SummarySection`, `SummaryActionItem`, `SummaryTimestamp`, `PrivateNote`; gains `SummaryDocument` and `PrivateNotesDocument`. Push count per meeting drops from ~20 rows to 2.

- **Approach (chosen):** Mirror the transcript-document cutover from brief 0015 Phase 1–3 for the two remaining document kinds:

  - Schema (M27, local + Turso baseline + `turso-migration-NNNN-summary-private-notes-documents.sql`): `summary_document(meeting_id PK, content BLOB, content_size, section_count, doc_schema, row_version, user_id, updated_at, deleted_at, created_at)` and same shape for `private_notes_document`.
  - Local writers in `db::summary_document` + `db::private_notes_document` (new modules) wrap edits: write document → rebuild materialised view (the existing `summary*` and `private_note` tables) inside one transaction → enqueue ONE `sync_state` row for the document.
  - `sync/turso.rs::upsert_summary_document_remote` + `upsert_private_notes_document_remote` use the OCC pattern from WI 1.
  - Cutover migration M27 backfills `summary_document` and `private_notes_document` from existing per-row tables on first launch (one-shot).
  - Turso `DROP TABLE` of the per-row tables deferred to a follow-up release with the 30-day grace window per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1.

- **Design details:**

  - **Data model:** Mirrors `transcript_document` (brief 0015 §5.1). Same indexes (`user_id, updated_at`).
  - **API / IPC contract:** None changed — IPCs `get_summary`, `get_recap_sections`, etc. continue to read from the relational view as today.
  - **Algorithm:** Identical to transcript document — `apply_summary_document_with_rebuild_inner` rebuilds `summary`, `summary_section`, `summary_action_item`, `summary_timestamp` rows from the JSON doc inside a transaction.
  - **Module boundaries:** NEW `db/summary_document.rs`, `db/private_notes_document.rs`; UPDATED `db/materialised_view.rs`, `sync/mod.rs`, `sync/turso.rs`, `sync/push_tick.rs`, `sync/pull_tick.rs`. Migration `0027_summary_private_notes_documents.sql`.

  - **Invariants preserved:** Same as brief 0015 §5.2 — relational tables never appear in `sync_state` after v22 ⇒ after v27, summary tables join that contract.

- **Failure modes & idempotency:** Backfill is idempotent (`INSERT … ON CONFLICT DO NOTHING`). Crash mid-backfill: next launch resumes from where it stopped (per-meeting marker in `app_meta`).

- **Observability:** New counters `summary_document_pushed_total`, `private_notes_document_pushed_total`; existing per-row push counters retained until Phase 4 ships everywhere (then can be removed in WI 12 follow-up).

- **Test plan:**
  - Rust integration: edit a recap section locally → assert single `sync_state` row, single push, single Turso row.
  - Rust integration: backfill from a fixture DB with 1000 meetings × 5 summary sections each → assert ~1000 document rows produced, materialised view content-equivalent to source.
  - Vitest: `SessionDetail` recap editor unchanged (smoke test).

- **Rollout:** Behind feature flag `LUMEN_DOC_MODEL_PHASE4_ENABLED` (default `false` for one release while we verify Turso DDL is rolled out everywhere; default `true` thereafter). Operators run the Turso migration before flipping the flag globally. Turso `DROP TABLE` of `summary*` and `private_note` is a separate follow-up release per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1.

- **Effort:** L (~ 5–7 days; lots of mechanical mirroring of brief 0015 phases).

- **Risks & mitigations:**
  - **Risk:** Backfill is slow on libraries with thousands of meetings — mitigated by chunked progress (100 meetings per batch) + on-screen progress in Settings.
  - **Risk:** Inconsistent Turso DDL across operator-managed remotes — mitigated by `_schema_version` check (already exists per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1) before flipping the flag.

---

### 5.9 WI 9 — Sync status taxonomy: auth/remote/queue split + structured push-failure surface (resolves: F34, F53, F54)

- **Findings addressed:**
  - **F34** (Low) — `sync_state` has no `pending_at` / FIFO metadata.
  - **F53** (Medium) — Single sync status conflates Supabase / Turso / network.
  - **F54** (Medium) — "Last sync error" pane is opaque; no jump-to-meeting, retry, dismiss.

- **Goal / desired end state:** `SyncStatusSummary` exposes three independent dimensions (`authHealth`, `remoteHealth`, `queueHealth`) plus a derived top-line. `sync_state` gains enqueue metadata (`pending_at`, `attempts`, `first_failed_at`, `display_title`). The Settings panel renders a list of stuck rows with `Retry` and `Open session` buttons.

- **Approach (chosen):**

  - **F34 (schema, M25):**
    ```sql
    ALTER TABLE sync_state ADD COLUMN pending_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE sync_state ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE sync_state ADD COLUMN first_failed_at INTEGER;
    ALTER TABLE sync_state ADD COLUMN display_title TEXT;
    CREATE INDEX IF NOT EXISTS idx_sync_state_pending_at
        ON sync_state(state, pending_at);
    UPDATE sync_state SET pending_at = (strftime('%s','now')*1000)
        WHERE pending_at = 0 AND state = 'pending_push';
    ```
    `display_title` is populated at enqueue time by `sync_enqueue_row_push_conn` (e.g. for `transcript_document`, looks up `meeting.title`).

  - **F53 (split status):** `SyncStatusSummary` shape becomes:
    ```rust
    pub struct SyncStatusSummary {
        pub status: SyncUserStatus,              // top-line, derived
        pub auth_health: AuthHealth,             // SignedIn | RefreshFailing | SignedOut | Disabled
        pub remote_health: RemoteHealth,         // Reachable | PingFailed | Disabled
        pub queue_health: QueueHealth,           // Clean | Pending(n) | Conflict(n) | ErrorReadingQueue
        pub pending_changes: i64,
        pub last_pushed_at_unix_ms: Option<i64>,
        pub last_pulled_at_unix_ms: Option<i64>, // new — feeds F60
        pub recent_push_failures: Vec<RecentPushFailure>,    // new — feeds F54
        pub conflict_count: i64,                 // populated by WI 1
        pub signed_in: bool,
        pub user_email: Option<String>,
        pub message: Option<String>,
    }

    pub struct RecentPushFailure {
        pub table_name: String,
        pub row_id: String,                      // raw (debug) — UI hides it
        pub display_title: Option<String>,       // user-facing
        pub last_error_clipped: String,          // already redacted
        pub attempts: i64,
        pub first_failed_at_unix_ms: i64,
    }
    ```

  - **F54 (UI):** `CloudSyncSettingsPanel.tsx` renders `recent_push_failures` as a list with two buttons per row:
    - `Retry` calls a new IPC `retry_sync_row(table_name, row_id)` that re-enqueues (sets `state='pending_push'`, `last_error=NULL`) and triggers a tick.
    - `Open session` navigates to `/session/${meeting_id}` when `table_name in {'meeting','recording','transcript_document','summary_document','private_notes_document'}`.

- **Design details:**

  - **API / IPC contract changes:** Backwards-compatible additions; `SyncStatusSummary` gains fields. New IPC `retry_sync_row`. Old clients that read only `status` / `pending_changes` keep working.

  - **Algorithm:** `recent_push_failures` query selects up to 10 rows from `sync_state` where `state='pending_push' AND last_error IS NOT NULL ORDER BY first_failed_at DESC`. Cheap with the new `idx_sync_state_pending_at`.

  - **Module boundaries:** `db/mod.rs` (schema + `sync_recent_push_failures()` query), `sync/mod.rs` (types), `ipc/cloud_sync.rs` (expanded summary + new IPC), `apps/desktop/src/lib/diagnosticsTypes.ts` (TS types), `apps/desktop/src/hooks/useSyncStatus.ts` (consume new fields), `apps/desktop/src/components/CloudSyncSettingsPanel.tsx` (failure list UI).

  - **Invariants newly introduced:** `display_title` is best-effort; if the parent row was deleted, `display_title` may be NULL and the UI falls back to `<row_id-snippet>`.

- **Failure modes & idempotency:** All additive. Retry IPC is idempotent (`UPDATE` against state, no duplicate row created).

- **Observability:** Existing counters retained; `cloud_sync_retry_row_called_total` added.

- **Test plan:**
  - Rust unit: schema migration backfills `pending_at` correctly.
  - Rust unit: `sync_recent_push_failures()` returns rows ordered by `first_failed_at DESC`.
  - Vitest: Settings panel renders failure list, retry button calls IPC.

- **Rollout:** Schema is additive (safe). Frontend reads new fields if present; falls back gracefully if missing (defensive coding).

- **Effort:** M.

- **Risks & mitigations:**
  - **Risk:** `display_title` lookup at enqueue time slows the live recording path (`sync_enqueue_row_push_conn` is called on every segment commit) — mitigated by making the title lookup lazy: store `NULL` at enqueue, populate on first failure (rare path).

---

### 5.10 WI 10 — Frontend hooks rework: singleton `useSyncStatus` + scoped busy + error pipes (resolves: F5, F23, F24, F25, F26, F28, F38, F48)

- **Findings addressed:**
  - **F5** (High) — `useSyncStatus` polls per consumer; IPC chatter scales with mounts.
  - **F23** (Medium) — `busy` flag mislabels "Sync now" while sign-out in flight.
  - **F24** (Medium) — Post-sign-in `trigger_cloud_sync_now` failures silently dropped.
  - **F25** (Medium) — `get_sync_status_summary` failures collapse to perpetual "Loading…".
  - **F26** (Medium) — Background online sync errors swallowed entirely.
  - **F28** (Medium) — Sign-in / cloud panel tests omit high-risk flows.
  - **F38** (Low) — `pending_changes` JS-side precision risk.
  - **F48** (Nit) — "Sync run complete." copy is optimistic.

- **Goal / desired end state:** One poll per process; scoped busy flags; every IPC failure path reaches `recordClientError` + a user-visible message; the "Loading…" fallback resolves after N consecutive failures; Vitest covers the high-risk auth + sync flows.

- **Approach (chosen):**

  - **F5 (singleton):** Refactor `useSyncStatus` to use `useSyncExternalStore` against a module-level singleton store (pattern matches `apps/desktop/src/hooks/useRecording.ts`). One `setTimeout` loop, many subscribers, one `setSnap` per tick.
  - **F23 (scoped busy):** Replace single `busy` with `syncBusy` + `authBusy` in `CloudSyncSettingsPanel`; button captions derive from the action invoked.
  - **F24:** `SignInPage` replaces `.catch(() => {})` with `.catch((e) => recordClientError(`post-sign-in sync: ${e}`))` and a non-blocking toast.
  - **F25:** After 5 consecutive `get_sync_status_summary` failures, store sets `snap` to `{ status: 'unavailable', message: 'Sync status unavailable — open Settings' }`. Polling continues with backoff (5s → 30s → 60s).
  - **F26:** `useOnlineCloudSync` pipes errors through `recordClientError` and adds a tiny `cloud-sync-online-tick-failed` event the indicator can consume.
  - **F28:** Add Vitest cases for Google OAuth path, password-reset success/failure, sign-out → immediate re-sign-in, `trigger_cloud_sync_now` rejecting after login, all status states.
  - **F38:** Backend caps `pending_changes` to `i64::min(count, 10_000_000)`; frontend displays `10M+` when capped.
  - **F48:** `setLastAction('Sync run complete.')` only fires when polled summary advances to `status === 'synced'` within 5s of the trigger; otherwise `setLastAction('Sync requested. Will retry if it didn\'t complete.')`.

- **Design details:**

  - **Module boundaries:** `apps/desktop/src/hooks/useSyncStatus.ts` (singleton refactor), `apps/desktop/src/hooks/useOnlineCloudSync.ts` (error pipe), `apps/desktop/src/components/CloudSyncSettingsPanel.tsx` (scoped busy + improved copy), `apps/desktop/src/pages/SignInPage.tsx` (error pipe), `apps/desktop/src/pages/SignInPage.test.tsx` + `CloudSyncSettingsPanel.test.tsx` (tests).

- **Failure modes & idempotency:** Singleton store cleans up on `lastSubscriberRemoved`; idempotent re-subscription.

- **Observability:** Same plus `recordClientError` calls.

- **Test plan:** see Approach (F28).

- **Rollout:** Pure frontend; no flag.

- **Effort:** M.

- **Risks & mitigations:**
  - **Risk:** Singleton store leaks across hot-reload — verified working in `useRecording`; same pattern.

---

### 5.11 WI 11 — Cloud-sync UX gap closure (resolves: F39, F40, F42, F43, F49, F51, F52, F55, F56, F58, F59, F61)

- **Findings addressed:** 12 UX / product-gap findings, see audit.

- **Goal / desired end state:** Sign-in offers self-serve sign-up where enabled; users have a `Pause sync` toggle for metered networks; the activity indicator never strands on `Loading…`; sign-out confirms with a preview of consequences; forgot-password offers resend + open-mail; captive-portal failures back off cleanly; signed-out state shows a tiny pill outside Settings.

- **Approach (chosen):** One PR per group:

  - **F52 (sign-up):** Add `LUMEN_ALLOW_SELF_SIGNUP` env flag (default `false`). When set, `SignInPage` shows a `Create account` link that opens an in-app sign-up form invoking new IPC `supabase_sign_up(email, password)`. Otherwise shows the existing "You need an active account from your organization." copy (revised to mention `Get an invite`).
  - **F51 (indicator):** When `useSyncStatus` falls back to "Sync status unavailable" (WI 10), the indicator pill renders a muted "Sync status unavailable — open Settings" with a refresh icon linking to Settings.
  - **F61 (signed-out pill):** Replace the existing `if (signed_out) return null` early-out with a tiny `Cloud paused` pill linking to `/sign-in`, neutral-toned (`--lumen-text-muted`).
  - **F55 (pause sync):** New Settings toggle persisted via `Settings` table; backend gates `push_tick` and `pull_tick` at the source (`if cloud_sync_paused() { return SyncTickOutcome::Paused; }`).
  - **F56 (sign-out confirm):** Modal showing pending changes count and "Cloud sync will pause until you sign back in." Pattern reused from `AccountProfilePage.tsx`'s reset modal.
  - **F58 (captive portal):** `useOnlineCloudSync` runs a backend `ping_remote` probe before firing `trigger_cloud_sync_now`; backoff with jitter (500ms → 8s cap) on consecutive ping failures.
  - **F59 (forgot password):** Keep the disclosure open after success; show "Sent to <email>" with a 30s `Resend` countdown button and a "Use a different email" link that re-focuses the email field.
  - **F39 (accent contrast):** Verify `text-white` on accent gradient against WCAG on `daybreak`; switch to `--lumen-accent-text-on` (NEW token, added to all three themes per `.cursor/rules/lumen-theming.mdc`) if any state fails AA.
  - **F40 (`aria-live`):** Add `aria-live="polite"` + `aria-relevant="additions text"` to the Settings cloud-sync headline.
  - **F42 (raw user id):** Hide behind a disclosure (`<details>Show account id</details>`) on `SignInPage`.
  - **F43 (email/password sanity):** Trim email + password on submit; disable submit on whitespace-only password.
  - **F49 (brief language):** Update `docs/audits/cloud-sync-feature-audit-2026-05-17.md` cross-reference once, and brief 0014 §A.1 (or whichever section calls it a modal).

- **Design details:**

  - **API / IPC contract:** New IPCs `supabase_sign_up`, `get_sync_pause_state`, `set_sync_pause_state`. Validate inputs per `crate::ipc::validation`.
  - **Algorithm / data structure:** Pause state stored in `Settings.cloud_sync_paused` (new bool column, default `false`). Token `aria-live` etc. are straightforward DOM additions.
  - **Module boundaries:** `apps/desktop/src/pages/SignInPage.tsx`, `apps/desktop/src/components/CloudSyncSettingsPanel.tsx`, `apps/desktop/src/components/CloudSyncActivityIndicator.tsx`, `apps/desktop/src/hooks/useOnlineCloudSync.ts`, `apps/desktop/src-tauri/src/ipc/supabase_auth.rs` (sign-up), `apps/desktop/src-tauri/src/ipc/cloud_sync.rs` (pause IPC), `apps/desktop/src-tauri/src/sync/{push_tick,pull_tick}.rs` (pause gate), `apps/desktop/src/themes.css` (new accent-text-on token if needed), brief 0014.

- **Invariants newly introduced:** Pause persists across restarts; `push_tick` returns `Paused` without contacting Turso.

- **Failure modes & idempotency:** Pause toggle is idempotent. Sign-up IPC inherits Supabase's idempotency (duplicate email returns 422).

- **Observability:** `cloud_sync_paused_by_user` boolean in diagnostic bundle.

- **Test plan:**
  - Vitest: pause toggle persists across reload.
  - Vitest: sign-up form validates email + password.
  - Vitest: forgot-password resend countdown re-enables after 30s.
  - Manual: theme matrix (midnight / eclipse / daybreak) on every new surface — sign-up form, pause toggle, confirm modal, signed-out pill.

- **Rollout:**
  - Sign-up gated by `LUMEN_ALLOW_SELF_SIGNUP` (default `false`); operators flip per deployment.
  - Pause toggle and other UX additions ship immediately.

- **Effort:** L (~ 5 days; lots of small surfaces).

- **Risks & mitigations:**
  - **Risk:** Sign-up enables abuse for installs that don't expect public sign-up — mitigated by env flag default `false`.
  - **Risk:** Theme contrast regressions — mitigated by §10 acceptance step requiring manual three-theme check.

---

### 5.12 WI 12 — Standards & docs sweeps (resolves: F44, F47, F60)

- **Findings addressed:**
  - **F44** (Low) — Mutex `unwrap()` on poison across DB sync helpers.
  - **F47** (Nit) — Module doc contradicts `get_sync_status_summary` behaviour.
  - **F60** (Low) — Push success ≠ pull success — only one "last sync" timestamp surfaced.

- **Goal / desired end state:** Every `self.conn.lock().unwrap()` in `db/transcript_document.rs`, `db/long_text_backfill.rs`, and `db/mod.rs` cloud-sync helpers uses `crate::sync_util::safe_lock` and maps poison to `DbError`. Doc comments match shipped behaviour. The Settings technical-details disclosure surfaces `lastPushedAt` and `lastPulledAt` separately.

- **Approach (chosen):** Mechanical sweep for F44. Doc fix for F47. New `last_pulled_at_unix_ms: Option<i64>` in `SyncStatusSummary` (already added in WI 9 schema design) stamped from `pull_tick.rs` on successful pull round.

- **Module boundaries:** `db/transcript_document.rs`, `db/long_text_backfill.rs`, `db/mod.rs` (cloud sync seams only — out-of-scope tables stay unchanged), `ipc/cloud_sync.rs` (doc-comment), `sync/pull_tick.rs` (stamp `last_pulled_at`), `CloudSyncSettingsPanel.tsx` (render both timestamps).

- **Test plan:**
  - Rust unit: poison handler returns `DbError::Poisoned` instead of panicking.
  - Vitest: Settings tech-details disclosure shows both timestamps.

- **Rollout:** Pure code; no flag.

- **Effort:** S.

---

## 6. Alternatives considered

| Cluster | Option A (chosen) | Option B (rejected) | Why A |
|---|---|---|---|
| WI 1 conflict storage | Persist both blobs in `sync_conflict` until user resolves | Persist only the remote blob; reconstruct local from Git-style patches | Patches require canonical doc encoding; blobs are cheap (≤30 KB gzipped); the user wants to see exactly what they had |
| WI 2 cursor | `(updated_at, last_seen_id)` composite | Switch to `>=` + per-row dedupe set | Composite needs zero per-row memory; dedupe set grows linearly with batch size and complicates resume after crash |
| WI 4 token storage | Tauri Stronghold by default | `keyring` crate by default | Brief 0014 §A.2 says Stronghold; §11.2 of the brief flagged the trade but the Tauri-blessed path won't surprise reviewers |
| WI 8 cutover ordering | Ship code + Turso DDL together, `DROP` after 30 days | Ship `DROP` and code together | `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1 mandates grace; one device on an older build would break |
| WI 9 status enum | Three-dimension split (`auth`/`remote`/`queue`) | Promote each to its own IPC | Keeping one IPC keeps the polling pattern unchanged; three nested fields are cheap to add |
| WI 11 sign-up | Env-flagged in-app form invoking Supabase `signUp` | Open browser to web sign-up | In-app keeps the user in flow; the env flag controls whether sign-up is even available |

## 7. Cross-cutting concerns

- **Logging & PII redaction.** All new log lines use the `tick_log!` helper from WI 6 with `[tick=…]` prefix. Any error string that may include a meeting id or user input goes through `crate::observability::redact::redact_pii` first.
- **Feature flags / kill switches.**
  - `LUMEN_CLOUD_SYNC_OCC_ENABLED` (default `true` after WI 1 lands) — wraps the OCC path; back-out flips to old `INSERT OR REPLACE`.
  - `LUMEN_DOC_MODEL_PHASE4_ENABLED` (default `false` for one release; then `true`) — gates WI 8.
  - `LUMEN_ALLOW_SELF_SIGNUP` (default `false`) — gates WI 11 sign-up.
  - `LUMEN_CLOUD_SYNC_REMOTE_OP_TIMEOUT_MS` (default `10000`) — operator override for WI 3.
  - `LUMEN_KEEP_LEGACY_TOKEN_FILE` (default unset) — opt-out from WI 4 keychain migration.
- **Telemetry / metrics.** New counters: `cloud_sync_conflicts_observed_total`, `cloud_sync_pending_at_success_block`, `lz1_backfill_partial_meetings_count`, `cloud_sync_path_leak_blocked_total`, `cloud_sync_retry_row_called_total`, `cloud_sync_paused_by_user`, `token_refresh_failure_count`. All surfaced in `DiagnosticInfo`.
- **Backwards compatibility.** Every IPC contract change is additive. Frontend defensive-codes missing fields. Schema is additive. Turso `DROP TABLE` deferred to a follow-up release per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1.
- **Security.** WI 4 closes the major path-leak + token-on-disk gaps. WI 1's conflict blobs are local-only. New IPCs in WI 1, 9, 11 all run inputs through `crate::ipc::validation`.
- **Performance budgets.** Push hot-path: no new allocations per row beyond the existing `Arc<[u8]>` blob (WI 6). `get_sync_status_summary` stays under 1ms p95 (indexed queries only). Pull cursor query gains one index column comparison — within noise.
- **Accessibility / theming.** WI 11 surfaces (sign-up, pause toggle, confirm modal, signed-out pill, captive-portal banner, forgot-password resend) all use `--lumen-*` tokens; manual three-theme verification required (§10).
- **i18n.** No new user-visible strings should land hardcoded if the existing UI already ships an i18n layer (it does not as of `main`; this plan continues the current English-only practice and flags it under §12).

## 8. Sequencing & dependencies

```
Phase 1 (engine + ship-blocking):
  WI 3 (timeouts) ────────────────┐
                                  ├─▶ WI 7 (parity + tests)
  WI 2 (pull cursor + auth) ──────┤
                                  │
  WI 4 (security/PII) ────────────┤      ┌─▶ WI 1 (OCC + conflict UI)
                                  │      │
  WI 5 (engine correctness) ──────┼──────┤
                                  │      │
  WI 6 (push perf + observe) ─────┘      └─▶ WI 8 (Phase 4 cutover, gated)

Phase 2 (UX + frontend + sweeps):
  WI 9 (status taxonomy + structured failures)
                                  │
                                  ├─▶ WI 10 (frontend hooks rework)
                                  │      │
                                  │      └─▶ WI 11 (UX gap closure)
                                  │
                                  └─▶ WI 12 (standards sweeps + last_pulled_at surface)
```

**Critical path:** WI 3 → WI 1 → WI 8. Everything else can be parallelised after Phase 1 starts.

**Candidate landing order (one PR per WI unless noted):**

| Order | WI | Title | Findings | Size |
|---|---|---|---|---|
| 1 | WI 3 | Remote timeout coverage | F4, F9 | S |
| 2 | WI 2 | Pull cursor + auth recovery + failure list | F2, F10, F11, F14 | M |
| 3 | WI 5 | Engine correctness sweep | F8, F15–F19, F27, F30, F33, F35, F36 | M (split into 2 PRs if reviewer prefers) |
| 4 | WI 6 | Push perf + tick_id correlation | F12, F29, F45, F46 | S |
| 5 | WI 4 | Security & PII hardening | F3, F7, F20, F31, F32, F37, F41, F57 | M |
| 6 | WI 7 | Batch ASR parity + regression tests | F6, F21, F22 | M |
| 7 | WI 1 | OCC + conflict UI | F1, F50 | L (split into engine + UI PRs) |
| 8 | WI 9 | Status taxonomy + structured failures | F34, F53, F54 | M |
| 9 | WI 10 | Frontend hooks rework | F5, F23, F24, F25, F26, F28, F38, F48 | M |
| 10 | WI 8 | Phase 4 cutover | F13 | L (split into schema + cutover PRs) |
| 11 | WI 11 | UX gap closure | F39, F40, F42, F43, F49, F51, F52, F55, F56, F58, F59, F61 | L (split into 3 PRs: auth surfaces, pause/sign-out, polish) |
| 12 | WI 12 | Standards sweeps + last_pulled_at | F44, F47, F60 | S |

Total: ~16–18 PRs over ~3–4 weeks of focused work.

## 9. Migration & rollback

| Change | Forward | Verification | Rollback |
|---|---|---|---|
| M25 `sync_state` add `pending_at`, `attempts`, `first_failed_at`, `display_title` + index (WI 9) | `ALTER TABLE` additive; backfill `pending_at` with current ms | `SELECT count(*) FROM sync_state WHERE pending_at = 0` should be 0 for `pending_push` rows | Drop the index; columns remain (SQLite cannot drop column) — no app-side impact |
| M26 `sync_conflict` table (WI 1) | `CREATE TABLE IF NOT EXISTS` | `SELECT name FROM sqlite_schema WHERE name='sync_conflict'` | Drop table; engine continues with old `INSERT OR REPLACE` if `LUMEN_CLOUD_SYNC_OCC_ENABLED=0` |
| M27 `summary_document` + `private_notes_document` (WI 8) + Turso DDL | Local migration + `turso-migration-0027-summary-private-notes-documents.sql`; backfill from per-row tables in chunks | `SELECT count(*) FROM summary_document` matches distinct meeting count with summaries | Flip `LUMEN_DOC_MODEL_PHASE4_ENABLED=0`; per-row push resumes; document tables remain orphan (read-safe) |
| M28 `sync_pull_cursor.last_seen_id` (WI 2) | `ALTER TABLE … ADD COLUMN … DEFAULT ''` | `SELECT count(*) FROM sync_pull_cursor WHERE last_seen_id IS NULL` should be 0 | Column harmless if unread; cursor degrades to strict-`>` if WI 2 code reverted |
| Turso `recording.encrypted_path` basename backfill (WI 4) | `turso-migration-NNNN-recording-path-basename.sql`; operator confirm gate | `SELECT count(*) FROM recording WHERE encrypted_path LIKE '/%' OR encrypted_path LIKE 'C:\\%'` should be 0 | Restore Turso backup; revert app to pre-WI-4 |
| Keychain token migration (WI 4) | One-shot on startup; legacy JSON file removed after keychain write | Diagnostic bundle: `tokenStorage: "keychain"` | `LUMEN_KEEP_LEGACY_TOKEN_FILE=1` retains the JSON file (skip migration) |

**Not rollback-safe:** Turso baseline DDL after WI 8 + 30-day grace (`DROP TABLE` of per-row summary tables). Once dropped, the only path back is a Turso snapshot restore + downgrade.

## 10. Acceptance criteria

- [ ] **F1 / F50** — Two devices race-edit the same meeting; the second push records a `sync_conflict` row; `SessionDetail` shows "Conflicting edits" banner; `Restore prior version` action resolves it.
- [ ] **F2** — Fixture: 5 rows at `updated_at=1000`, `LIMIT=3`; second pull returns rows 4 + 5 (regression test in `sync/pull_tick.rs`).
- [ ] **F3** — `SELECT count(*) FROM recording WHERE encrypted_path LIKE '%/%' OR encrypted_path LIKE '%\\%'` on Turso returns 0 after migration; new pushes contain basename only.
- [ ] **F4 / F9** — Airplane-mode test: every push/pull surfaces as a timeout within 10s ± jitter; outer 75s wrap never fires.
- [ ] **F5** — Open Settings + SessionDetail + sidebar simultaneously; `get_sync_status_summary` IPC count per 10s is 4 (one per cadence), not 12.
- [ ] **F6 / F21 / F22** — `clear_and_apply_transcript_document_with_rebuild` bumps `meeting.updated_at` and enqueues both `meeting` + `transcript_document`. Pinned by Rust tests.
- [ ] **F7** — On a fresh install, `~/.lumen/supabase_refresh_token.json` does not exist; keychain holds the token (verified by `tokenStorage: "keychain"` in diagnostic bundle).
- [ ] **F13** — After WI 8 lands and the flag is on, push count per recap edit drops from ~1 per section to 1 per meeting (`summary_document`).
- [ ] **F15** — `trigger_cloud_sync_now` returns `Err` when the tick fails; Settings panel shows the failure inline.
- [ ] **F25 / F51** — Persistent IPC failure: indicator pill switches to "Sync status unavailable" within 30s; Settings shows the same.
- [ ] **F52** — With `LUMEN_ALLOW_SELF_SIGNUP=1`, sign-in page shows `Create account` link; sign-up flow ends with the user signed in.
- [ ] **F53** — `SyncStatusSummary` carries `auth_health`, `remote_health`, `queue_health` independently; "What's working" card renders in Settings.
- [ ] **F54** — Pending row with `last_error` set: Settings shows it with `Retry` + `Open session` buttons.
- [ ] **F55** — `Pause sync` toggle in Settings; engine returns `Paused` outcome and pings nothing while paused.
- [ ] **F57** — `Remove from list` button removes the row (Rust log shows `remove_device` called).
- [ ] **F61** — Signed-out state: tiny "Cloud paused" pill in indicator slot links to `/sign-in`.
- [ ] **All themes** — Every new surface visually verified on `midnight`, `eclipse`, `daybreak`.
- [ ] **Tests** — `cargo test --workspace`, `vitest --run`, sidecar `pytest -q` all green.
- [ ] **Audit closure** — Every finding F1–F61 cited in either a closed PR's description or `§12 Follow-ups` (with a one-line reason for deferral).

## 11. Open questions

1. **Stronghold vs `keyring` crate** (WI 4, F7). Brief 0014 §11.2 left this open. Pick Stronghold (Tauri-blessed) unless review surfaces a deal-breaker. Resolved before WI 4 kickoff. *Plan changes if `keyring` is picked:* the migration step lives in `crate::sync::supabase_auth::migrate_to_keyring` instead of `migrate_to_stronghold`.
2. **`LUMEN_DOC_MODEL_PHASE4_ENABLED` default** (WI 8). Ship `false` first then flip, or ship `true` immediately and rely on the OCC fallback in `LUMEN_CLOUD_SYNC_OCC_ENABLED=1`? Recommendation: ship `false` for one release.
3. **Conflict UI placement** (WI 1). Should the conflict banner live inside `SessionDetail` only, or also as a notification in the sidebar? Resolved during WI 1 design review; defaulting to in-page until we observe how often it fires.
4. **Real Hrana auth-error strings** (WI 2, F11). Need to confirm libsql's actual error-string shape for 403; current heuristic was inferred from 401 only. Resolution: capture real samples in a Rust integration test against a token with revoked permissions.
5. **`FakeLibsql` test shim** (WI 7). Does one exist in the test_support module or do we need to create one? Resolved before WI 7 kickoff.
6. **In-app sign-up email-verification UX** (WI 11, F52). Supabase sends a confirmation email; what does our UI show between submit and confirm? Recommendation: "Check your inbox to confirm" landing page with a `Resend` button (mirror WI 11's forgot-password resend).

## 12. Follow-ups (post-plan, post-merge)

- **Turso `DROP TABLE` for per-row summary/private_note** — separate release ≥30 days after WI 8 ships; covered by `docs/sql/turso-cleanup-NNNN.sql` per `docs/guides/04-DATABASE_MIGRATIONS.md` §5.1.1.
- **Multi-row blob batching** — F12 only does `Arc<[u8]>`; a future libsql release may expose multi-row blob bind which would cut push round-trips further.
- **i18n** — Hardcoded strings in WI 11's new surfaces follow current English-only practice; flagged for the eventual i18n pass.
- **Codify dual-casing in `invokeWithFeedback`** — F57 fixes one site by hand; a future PR could auto-include both casings whenever a key contains `_`. Discussed under WI 4.
- **Sign-out wipe-local-DB toggle** — brief 0014 §11.3 noted this as a future Settings toggle; intentionally not in scope here.
- **CRDT or per-field merge** — explicitly non-goal per brief 0015 §3; revisit only if conflict frequency from F50 telemetry exceeds 0.1% of edits.
- **Operator runbook update** — `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md` §7 (token storage) updated as part of WI 4; the rest of the runbook stays.

---

## Change log

_(Reserved for in-flight divergence per `docs/guides/07-IMPLEMENTATION_PLAN.md` §13.5. Empty at plan submission.)_
