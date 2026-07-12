# Design doc: cloud sync + data platform, redesigned from scratch (LUM-0058)

**Status:** Reviewed — DONE_WITH_CONCERNS (see review report at end of doc)
**Author:** autopilot (senior-architect + migration-architect + gdpr-dsgvo-expert skills applied)
**Date:** 2026-07-12
**Supersedes:** LUM-0033 (absorbed), the "Option A/B/C" scoping note in
`docs/project/redesign/desktop-sync-integration-design.md` (resolved below — Option B, formalized)
**Inputs:** `docs/audits/cloud-sync-feature-audit-2026-05-17.md` (61 findings, F1/F2/F3/F4/F50 are
load-bearing here), LUM-0057 (E2E voiceprint sync, rides this design), LUM-0025 (parallel `/sync/*`
Postgres endpoint), `apps/desktop/src-tauri/src/sync/{mod,turso,push_tick,pull_tick}.rs`

## Problem recap

Today: two data planes (Turso/libSQL for meeting content; Postgres for billing/control), per-table
cursor push/pull, upsert-only (no tombstones — deletes can resurrect from a stale device), document-
level LWW with **no OCC guard at all** on transcript push (F1: plain `INSERT OR REPLACE`), a pull
cursor that can permanently skip rows sharing a millisecond at a `LIMIT` boundary (F2), full local
file paths leaking to the cloud (F3), and zero conflict-resolution UI (F50) — a clobbered edit is
invisible to the user forever. A second, unused Postgres OCC sync path exists for speaker corrections
(LUM-0025) that would double-write the same rows if wired naively.

## Correction — the audit is stale on F1/F2/F50; scope is narrower than it looks

**A verification pass against current `main` (2026-07-12) found that F1, F2, and F50 are already
fixed — but only for one table each, on branch work that post-dates the 2026-05-17 audit
(`feat/cloud-sync-v2`, commits `56eb81c`, `3133269`, `f8d18eb`, merged `f18f4f3`).** This materially
changes the shape of this design: the hard, risky parts — the guarded-write primitive, the conflict
ledger schema, and the conflict-resolution UI — are already built and running in production. **The
remaining work is extending a proven pattern to 10 more tables, not inventing one from zero.**

- **OCC guard exists, `transcript_document`-only.** `upsert_transcript_document_remote`
  (`turso.rs:555-654`) does a real guarded `UPDATE ... WHERE row_version < ?`, gated behind
  `occ_enabled()`, returning `UpsertOutcome::Conflict` on a zero-row update. Every other push
  function (`meeting`, `voice_profile`, `voice_profile_identifier`, `recording`, `summary` family,
  `private_note`, `session_chat_message`, `user_preferences`, `summary_custom_template`) is still an
  unconditional `INSERT OR REPLACE` / unconditional `ON CONFLICT DO UPDATE` — F1 stands for those 10.
- **Conflict ledger + UI exist, `transcript_document`-only.** `sync_conflict` (generic schema, has a
  `table_name` column) is written only by `record_transcript_conflict` (`conflict.rs:170-245`), which
  hardcodes `table_name = 'transcript_document'`. The UI is real and shipped —
  `SyncConflictResolveDialog.tsx`, `SyncConflictsBanner.tsx`, `SyncConflictBulkActions.tsx`,
  `CloudSyncConflictsSection.tsx`, `useUnresolvedSyncConflicts.ts`, IPC
  `list_unresolved_sync_conflicts` — but no other table can ever populate `sync_conflict`, so no other
  table's conflicts can ever appear in that UI. F50 stands for those 10.
- **Composite cursor exists, `meeting`-only.** `fetch_meetings_changed_since_remote`
  (`turso.rs:1065-1072`) already does `WHERE (updated_at > ?1 OR (updated_at = ?1 AND id > ?2)) ORDER
  BY updated_at, id` — collision-safe. Every other fetch function takes a `_since_last_id` parameter
  that is **prefixed with underscore and never used** — dead parameter, still plain `WHERE updated_at
  > ?1 LIMIT N`. F2 stands for those 11.
- **Tombstones already propagate** (`deleted_at` synced via upsert) for every content table except
  `device` (which uses `removed_at`) — this doc's original Decision 3 draft proposed adding a column
  that mostly already exists; corrected below. The real gap is a **remote purge job**: the only
  Turso-side hard-delete is best-effort, fired opportunistically from the local 30-day Trash-empty
  flow (`turso.rs:1758-1874`) — a device that never empties its own trash (or stays offline) leaves
  tombstoned rows in Turso forever. No standalone retention/purge job exists.
- **Existing implicit precedent for delete-vs-conflict:** `auto_resolve_conflicts_for_deleted_meetings`
  (`conflict.rs:276-287`) already auto-resolves any pending `sync_conflict` the moment its parent
  meeting is soft-deleted — i.e., **delete already wins over an unresolved edit conflict today**, for
  the one table that has conflicts at all. Decision 3's open question about delete-vs-edit precedence
  is answered by this existing behavior, not invented fresh (see below).

**Consequence for this design:** Decisions 1 and 4 (data-plane split; phased/flag-gated approach)
stand as originally reasoned. Decisions 2 and 3 are revised below to *generalize the existing
`transcript_document`/`meeting` pattern to the other 10 tables* rather than build a new mechanism.
This is also a materially safer plan than the original draft — every primitive being scaled up already
has a production track record on the highest-risk table (`transcript_document`, largest blobs) and the
highest-cardinality table (`meeting`), rather than shipping OCC/conflict-UI/composite-cursor for the
first time on a redesign.

## Decision 1 — one data plane vs two

**Decision: keep two planes, redraw the boundary cleanly. Do not migrate content sync to Postgres.**

| | One plane (all Postgres) | Two planes (Turso content + Postgres control) — chosen |
|---|---|---|
| Offline-first | Requires building embedded-replica/local-cache machinery Turso already provides natively (libSQL local replica + sync) | Already have it; desktop reads/writes a local SQLite file with zero latency, sync is a background concern |
| Migration risk | Full data-move of every meeting/transcript row for every user; the ticket's own non-goal ("no big-bang migration") is violated by construction | Zero data movement — existing Turso rows keep their home; only the sync *protocol* changes |
| Control-plane fit | Billing/entitlements/webhooks already need strict relational integrity + transactional webhook idempotency (LUM-0006) — Postgres is correct there regardless | Unchanged — already correct |
| Blast radius of getting it wrong | Every user's content sync breaks at once during cutover | Each table migrates independently behind its own flag (Decision 4) |

The prior interim call in `desktop-sync-integration-design.md` ("Option B: clean two-plane
boundary") was directionally right and is now the committed decision, not a placeholder. Concretely:

- **Turso/libSQL — content plane.** `meeting`, `transcript_document`, `speaker` (per-meeting),
  `voice_profile` + `voice_profile_identifier` (cross-meeting identity; embeddings stay local per
  LUM-0055's invariant until LUM-0057's ciphertext rows exist), `private_note`, `summary` family,
  `recording` metadata. Offline-first, per-device local replica, background push/pull.
- **Postgres — control plane.** Entitlements, usage/billing, vendor routing, Paddle webhooks, and
  now **the wrapped Library Master Key + KDF params for LUM-0057** (`user_key`, one row per user —
  this is small, rarely-written, auth-gated data, exactly Postgres's shape, not a sync-replicated
  content table).
- **LUM-0057's ciphertext voiceprint rows join the Turso content plane**, not Postgres. They are
  per-record, per-device-synced, offline-readable blobs — the same shape as every other content
  table, just opaque. Putting them in Postgres would mean building a second sync protocol for one
  table; putting them in Turso means they inherit every fix in this doc for free (tombstones, OCC,
  conflict ledger, purge). The server is zero-knowledge either way — Turso rows are ciphertext, full
  stop.
- **LUM-0025's `/sync/*` Postgres OCC endpoints are confirmed dead for desktop** (they would double-
  write `voice_profile` against a different conflict model than Turso's). Repurpose as the mobile/web
  cross-client path when one exists with no Turso replica (Option B, already decided); until then,
  leave unwired and note it in the endpoint's module doc so nobody wires it by accident.

**Rejected: CRDT-based merge.** Lumen's content model is single-owner-per-account (one user's devices,
not multi-party real-time collaboration) — CRDTs solve a problem we don't have (concurrent multi-user
edits to the same field) at the cost of a bespoke merge library, harder debugging, and unbounded
tombstone growth. Field-level LWW + a conflict ledger (Decision 2) gets the same safety with tech
already in the codebase (`revision`/`row_version` OCC exists in three places already: LUM-0025's
`/sync/*`, the billing control plane, and half-implemented in `turso.rs`).

## Decision 2 — conflict model

**Generalize the existing `transcript_document`/`meeting` primitives to the remaining 10 tables. No
new mechanism, no CRDT.**

### The cursor fix (replaces F2, for the 11 tables that still have it)

`meeting`'s composite cursor (`turso.rs:1065-1072`, `WHERE (updated_at > ?1 OR (updated_at = ?1 AND id
> ?2)) ORDER BY updated_at, id`) is the target shape — collision-safe, no clock-skew failure mode,
already proven on the highest-cardinality table. The fix for the other 11 fetch functions is
mechanical and low-risk precisely because the pattern is field-tested: thread the already-declared-
but-unused `_since_last_id` parameter into each `WHERE` clause and `ORDER BY`, matching `meeting`'s
shape exactly. `pull_tick.rs:410-424`'s `advance_cursor` already supports composite tracking end-to-
end for `meeting` — the other tables' pull loops need to call it the same way `meeting`'s does, not a
new cursor-tracking mechanism. (`sync_seq`/monotonic-sequence cursors, this doc's original proposal,
are rejected as unnecessary — the composite `(updated_at, id)` cursor already fixes the collision case
without a schema migration, and it's already shipped and tested on `meeting`.)

### The write-conflict fix (replaces F1, F50, for the 10 tables that still lack it)

`transcript_document`'s pattern (`turso.rs:555-654` guarded push + `conflict.rs`'s
`classify_pull_merge`/`record_transcript_conflict`) generalizes directly:

1. **Guarded push, per table:** `row_version` already exists project-wide (added incrementally,
   e.g. `session_chat_message` via a dedicated migration) or is trivial to add where missing. Change
   each of the 10 remaining `upsert_*_remote` functions from unconditional upsert to `UPDATE ... WHERE
   row_version < ?` behind the same `occ_enabled()` flag pattern, falling back to `INSERT OR IGNORE`
   for new rows — copy `upsert_transcript_document_remote`'s shape exactly.
2. **Field-level vs. whole-row merge stays a per-table judgment call, using the existing
   `classify_pull_merge` pure function as-is** (`conflict.rs:338-367` — already compares
   `(row_version, updated_at)` with a content-equality tie-break, already unit-tested for every branch).
   For genuinely independent fields (e.g. `speaker.speaker_label` vs. a different speaker's label in
   the same meeting — different rows already, no merge needed) `classify_pull_merge` handles it as
   separate row conflicts. No new field-level merge machinery is needed — the existing row-level
   primitive is sufficient because Lumen's conflict-prone content (renames, notes) is already
   normalized into narrow rows, not wide documents, except `transcript_document` itself (which already
   has the conflict ledger).
3. **`sync_conflict` gets conflicts from the other 10 tables** by removing `record_transcript_conflict`'s
   hardcoded `table_name = 'transcript_document'` and `auto_resolve_unresolved_transcript_conflicts_conn`'s
   same hardcode, generalizing both to take `table_name` as a parameter — the schema already supports
   it (`table_name` column exists, unused for anything but transcript today). The existing UI
   (`SyncConflictsBanner`, `SyncConflictResolveDialog`, etc.) already renders off `sync_conflict` rows
   generically where it can (verify field-by-field during implementation; the dialog may currently
   assume transcript-shaped blobs and need a per-table renderer).
4. Retry the push with the now-current `row_version`, same as today's `transcript_document` path.

This is the "expand-contract" pattern the migration-architect skill's reference recommends — but here
the "expand" step is smaller than a from-scratch design implies, because the target shape already
exists and is running in production for the two tables that mattered most to prove it on first.

## Decision 3 — tombstones + deletion (GDPR Art. 17)

**Tombstones already propagate for every content table except `device`. The real gap is a missing
remote purge job — build that. Delete-beats-conflict is already the shipped behavior — keep it, don't
invent a new precedence rule. Crypto-shred satisfies Art. 17 for biometric content without a
cross-device race.**

- **No new tombstone column needed.** `deleted_at` (or `removed_at` for `device`) already syncs via
  upsert for every content table (confirmed 2026-07-12 against current `main`). LUM-0057's stated
  blocker — "upsert-only sync resurrecting deleted voiceprints from another device" — is therefore not
  a missing-tombstone problem, it's the **F1 OCC gap wearing a delete-shaped costume**: a stale device
  can push a non-deleted row *over* a newer `deleted_at`-set row because the write is unconditional.
  Decision 2's OCC-guard generalization fixes this for free once `voice_profile`/
  `voice_profile_identifier` get the guarded push — no separate delete-specific fix required.
- **Purge policy (the actual gap):** the only Turso-side hard-delete today is best-effort, fired from
  the local 30-day Trash-empty flow (`turso.rs:1758-1874`) — a device that never empties its own trash,
  or stays offline past that point, leaves tombstoned rows in Turso indefinitely. Add a standalone
  remote purge job using **LUM-0065's existing per-device `last_seen_at` heartbeat** as the safety
  gate: hard-delete a Turso tombstone once every device with a heartbeat newer than
  `tombstone.created_at - 30d` has a `last_seen_at` newer than the tombstone itself, OR unconditionally
  after a **90-day TTL fallback** for abandoned/never-returning devices (bounds storage growth without
  waiting forever on a device that's gone for good).
- **Delete-vs-concurrent-edit precedence: keep the existing behavior, don't add a new rule.**
  `auto_resolve_conflicts_for_deleted_meetings` (`conflict.rs:276-287`) already auto-resolves any
  pending conflict the instant its meeting is soft-deleted — delete already wins over an unresolved
  edit today, for the one table with conflicts. This doc's original draft proposed inventing a new
  "tombstone beats edit" precedence rule; that rule already exists and is shipped, so the correct
  action is to **carry the same auto-resolve call through to the other 10 tables' conflict rows** once
  they exist (Decision 2, step 3), not design a new precedence semantics. This is also consistent with
  Lumen's Trash UX: a soft-deleted meeting has a 30-day restore window, so "delete wins the conflict"
  does not mean "the edit is unrecoverable" — restoring from Trash within the window recovers the
  meeting; whether the pre-delete or the conflicting edit's content is what gets restored is a UI
  question for the conflict-badge/restore-banner integration (implementation-ticket-level detail, not
  an open architecture question).
- **Account deletion is not gated on cross-device propagation at all.** On account delete: (a) revoke
  the Supabase session immediately (no device can pull further), (b) hard-delete all Turso content
  rows for the user immediately — GDPR erasure at the controller (us) does not require waiting for
  every replica to converge first, it requires the controller's copy gone within the Art. 12(3)
  one-month window (Lumen already does this same-request, well inside the deadline), (c) any local
  device cache the user still holds is the user's own copy on their own hardware, outside our
  controller obligation once the account and our-side data are gone.
- **Crypto-shred for LUM-0057 voiceprints:** destroying the wrapped Library Master Key
  (`user_key.wrapped_library_key`, Postgres control plane) makes every ciphertext voiceprint row
  permanently unrecoverable in one atomic operation — this is the standard "crypto-shredding" pattern
  accepted as functionally equivalent to erasure for irrecoverable ciphertext (no cross-device race
  because the *key* is destroyed once, centrally, not the distributed ciphertext rows). Follow with a
  best-effort background purge of the now-inert ciphertext blobs within 30 days for storage hygiene
  and defense-in-depth — belt-and-suspenders, not a legal requirement once the key is gone.
- Feeds LUM-0041's DPIA directly: tombstones + crypto-shred together are the concrete mechanism behind
  "no server-side hard-erasure exists yet" finding from that review.

## Decision 4 — phased, flag-gated, rollback-safe migration

**Scale two proven patterns (`meeting`'s composite cursor, `transcript_document`'s OCC+conflict-ledger)
out to the other tables, one table at a time.** No schema-wide migration, no dual-write step — the
target column shapes (`row_version`, `deleted_at`) already exist; this is a code-path migration, not a
data migration, which is a smaller and safer expand-contract than the original from-scratch draft.

| Phase | Change | Flag | Rollback |
|---|---|---|---|
| **1. Add `row_version` where missing** | Additive Turso migration for any table that doesn't already carry `row_version` (most do). No behavior change — pushes remain unconditional until phase 3. | none (schema-only) | Column simply unused pre-cutover |
| **2. Composite cursor per table** | Thread the already-declared `_since_last_id` parameter into each of the 11 remaining fetch functions, copying `fetch_meetings_changed_since_remote`'s shape; wire `pull_tick.rs`'s existing composite `advance_cursor` the same way `meeting`'s pull loop does. Order: `speaker`/`voice_profile`/`voice_profile_identifier` first (smallest blast radius, no large blobs), then `private_note`, then `summary` family, then `session_chat_message`/`user_preferences`/`recording`. | `LUMEN_SYNC_COMPOSITE_CURSOR` (per-table) | Flip back to the old `_since_last_id`-ignoring call; that code path is untouched |
| **3. OCC guard per table** | Copy `upsert_transcript_document_remote`'s guarded-`UPDATE`-with-`INSERT OR IGNORE`-fallback shape into each remaining `upsert_*_remote`, same per-table order as phase 2. Conflicts start landing in `sync_conflict` (still hardcoded to `transcript_document` until phase 4). | `LUMEN_SYNC_OCC_GUARD` (per-table) | Flip off → falls back to unconditional upsert, today's behavior (regression, not a crash) |
| **4. Generalize the conflict ledger** | Parameterize `record_transcript_conflict` / `auto_resolve_unresolved_transcript_conflicts_conn` on `table_name` instead of hardcoding `transcript_document`; each phase-3'd table starts writing real `sync_conflict` rows on OCC rejection. | none (follows phase 3's flag) | Revert the hardcode; phase-3'd tables' conflicts just don't get ledgered (degrades to silent LWW, today's `sync_conflict`-less behavior for those tables) |
| **5. Conflict UI per-table rendering** | Verify/extend `SyncConflictResolveDialog` etc. to render non-transcript conflict shapes (e.g. a `voice_profile` rename conflict is a name diff, not a blob diff) — audit during implementation whether the existing components are already generic enough. | none (pure UI) | Feature-hide the new table's badge; transcript conflicts unaffected |
| **6. Remote tombstone purge job** | New background job (Decision 3): heartbeat-gated hard-delete of Turso tombstones, 90-day TTL fallback. Independent of phases 1-5 — can ship anytime since it only touches already-tombstoned rows. | `LUMEN_SYNC_TOMBSTONE_PURGE` | Disable job; tombstones just accumulate (safe, storage-cost-only regression to today) |
| **7. LUM-0057 ride-along** | Voiceprint ciphertext rows join the content plane using the now-fully-generalized pipeline (composite cursor, OCC guard, conflict ledger, tombstones) from day one — no legacy path to migrate for a table that doesn't exist yet. New `user_key` Postgres table backs the wrapped-key control-plane half. | Gated separately behind LUM-0057's own region/consent flags | N/A — net-new table |
| **8. Contract** | After all 12 tables are on composite-cursor + OCC-guard and soaked (recommend 30 days stable), remove the dead `_since_last_id`-ignoring code and any remaining unconditional-upsert fallback paths. | none (cleanup) | Only phase needing an explicit go/no-go rather than a pure flag-flip — the code being deleted is the rollback path for phases 2-3 |

Table migration order for phases 2-3 (smallest blast radius → largest): `speaker` (no direct sync
table, covered via `voice_profile`) → `voice_profile` / `voice_profile_identifier` → `private_note` →
`summary` family → `session_chat_message` / `user_preferences` / `recording`. `meeting` and
`transcript_document` are excluded from phases 2-3 — they're already done; this phase table is scoped
to the 10 tables that still need the pattern applied.

## Two-device correctness, deletion-propagation, offline-reconnect — test specification

(Satisfies LUM-0058 acceptance criterion 2. Implementation tickets below own writing these; specified
here so /plan-eng-review can check the design accounts for them.)

1. **Two-device concurrent edit, same field, on a phase-3'd table** (e.g. both devices rename the
   same speaker while offline — mirrors the existing `transcript_document` conflict test, applied to
   `voice_profile`): device A pushes first and wins by `row_version`; device B's push hits the OCC
   guard, pulls A's version, `classify_pull_merge` returns `Conflict`, writes to `sync_conflict` with
   `table_name = 'voice_profile'`, retries. Assert: exactly one display name survives, the other is
   recoverable from the ledger and rendered by the (now-generalized) conflict UI.
2. **Two-device concurrent edit, different rows** (A renames speaker 1, B renames speaker 2 in the
   same meeting): both push independently, no conflict — `speaker`/`voice_profile` are already
   row-granular, so this requires no new merge logic, just confirms row-level OCC doesn't over-trigger.
3. **Delete-resurrection regression** (the bug LUM-0057 flagged as a hard blocker): device A deletes a
   voice profile while offline; device B, unaware, renames it and pushes first (bumping `row_version`
   without deleting). Device A reconnects and pushes its tombstone at a stale `row_version`. Assert:
   with phase 3's OCC guard in place, A's stale push is rejected and rebased (not blindly applied) —
   this is the regression test proving the OCC-guard generalization (not a new tombstone mechanism) is
   what fixes LUM-0057's blocker, per the Decision 3 correction above.
4. **Offline reconnect after long partition:** device offline for 10+ days accumulates local writes
   past several composite-cursor batches on the server; reconnect must replay the full pull backlog via
   `(updated_at, id)` pagination without gaps (the F2 regression test, generalized from `meeting`'s
   existing test coverage to each phase-2'd table) — fixture deliberately clusters writes at a `LIMIT`
   boundary sharing a timestamp.
5. **Cross-device tombstone purge safety:** a tombstone must never hard-purge while a known device's
   `last_seen_at` predates the tombstone (would resurrect on that device's next pull) — assert purge
   is blocked until every active device has a heartbeat newer than the tombstone.
6. **Account-delete crypto-shred:** after account deletion, assert the wrapped LMK row is gone from
   Postgres and every previously-valid ciphertext voiceprint row fails AEAD decrypt (proves erasure
   without needing to prove every replica purged).

## Implementation tickets split from this design

Each ≤1-3 days, filed as LUM-0081 through LUM-0086 (see `docs/project/tickets/`), sequenced per the
phase table above — scoped as *extend the existing `meeting`/`transcript_document` pattern*, not build
from zero. LUM-0057 (voiceprint sync) rides phase 7 and stays a separate ticket, still legally gated
behind consent/region flags per its own doc — this design doc does not unblock that gate, it only makes
the pipe LUM-0057 will use correct.

## Open questions for /plan-eng-review — resolved during review

1. ~~Tombstone-beats-edit-on-conflict precedence~~ — **resolved, not actually open.** Verification
   against current `main` found `auto_resolve_conflicts_for_deleted_meetings` already implements
   delete-wins-over-conflict in production. No new rule needed; phase 4 just carries the existing call
   through to the other tables. See the "Correction" section and Decision 3 above.
2. **90-day tombstone TTL fallback and 30-day cutover-soak window** (revised down from an initial
   60-90 day proposal once the migration shrank from a data migration to a code-path migration — less
   novel surface area to soak) are reasonable defaults matching Lumen's existing 30-day local Trash
   retention (same order of magnitude, already user-familiar). Proceed with these; revisit only if the
   purge job (phase 6) shows real-world tombstone volume growing faster than expected once it's live.
3. **Phase 8 (contract/cleanup) go/no-go gate is sufficient as scoped** — it's deleting dead code paths
   (the `_since_last_id`-ignoring cursor calls, unconditional-upsert fallbacks) that are already
   dormant once their flags are on, not deleting live functionality. Standard PR review is adequate;
   no additional sign-off beyond the normal 30-day soak-then-cleanup cadence.

## GSTACK REVIEW REPORT

**Mode:** Autonomous eng-manager review (owner away, per CLAUDE.md "decide, don't pause" — role-switch
review applied via `plan-eng-review`'s cognitive-pattern checklist rather than the interactive
AskUserQuestion flow, which requires a live human and is not available in this autopilot session).

| Check | Status | Notes |
|---|---|---|
| Step 0 — scope/search/complexity | PASS | Design doc, zero files changed; complexity gate (8+ files / 2+ new services) doesn't apply pre-implementation. Search-before-building applied: verified current `main` state before finalizing (found F1/F2/F50 already fixed for 2 of 12 tables) rather than trusting the stale audit — this is the single most consequential check in this review and materially shrank the plan. |
| Architecture (Decision 1) | PASS | Two-plane split reasoned against one-plane alternative with an explicit table; "boring by default" and "incremental over revolutionary" patterns satisfied — zero data movement, reuses Turso's existing offline-replica machinery instead of rebuilding it in Postgres. |
| Architecture (Decision 2) | PASS, revised during review | Original draft proposed new `sync_seq`/field-merge machinery from scratch. Corrected to generalize the already-shipped, already-tested `transcript_document`/`meeting` primitives instead — smaller diff, lower risk, "essential vs accidental complexity" (Brooks) satisfied by deleting the CRDT option and the redundant `sync_seq` proposal once the composite `(updated_at, id)` cursor was found already proven in production. |
| Deletion / GDPR (Decision 3) | PASS, revised during review | Original draft proposed a net-new tombstone column; corrected once `deleted_at` was found already syncing for 11/12 tables. Real gap (remote purge job) is unchanged and still scoped. Delete-vs-conflict precedence question resolved by discovering the shipped `auto_resolve_conflicts_for_deleted_meetings` behavior rather than inventing a new rule — "systems over heroes": followed the existing convention instead of a bespoke one. |
| Migration (Decision 4) | PASS | Expand-contract, per-table flags, explicit rollback column on every phase, blast-radius-ordered table sequence, single go/no-go gate isolated to the one truly-hard-to-reverse step (phase 8). Matches "reversibility preference" and "two-week smell test" (each phase ships as a small, independently-flaggable PR). |
| Tests | PASS | 6 test scenarios specified, each tied to a named regression (F2, LUM-0057's blocker, GDPR erasure) rather than generic coverage; test 3 rewritten during review to assert the OCC-guard mechanism rather than a nonexistent new tombstone-precedence mechanism. |
| Open questions | RESOLVED | All 3 resolved inline during this review (delete-precedence was a non-issue once verified; TTL/soak defaults confirmed reasonable; phase-8 gate confirmed sufficient) — see the "resolved during review" section above. |

**Concerns carried forward (DONE_WITH_CONCERNS, not blocking):**
- Conflict-UI genericness (phase 5) is marked "verify during implementation" rather than confirmed — the
  existing dialog components were built assuming transcript-shaped blobs and may need real (not just
  planned) per-table rendering work; flagged as an implementation-ticket risk, not a design flaw.
- This review was conducted by the same agent that wrote the doc, without a second independent
  reviewer — appropriate given the owner-away autonomous context and CLAUDE.md's explicit instruction
  to decide rather than pause, but worth a lightweight owner skim before phase 3 (OCC guard) ships,
  since OCC-guard bugs are the highest-blast-radius failure mode in this design (silent data loss on a
  guard that's subtly wrong is worse than the unconditional-upsert status quo it replaces).

**VERDICT: DONE_WITH_CONCERNS — approved to split into implementation tickets.**

**UNRESOLVED DECISIONS:**
- Whether phase 3 (OCC guard rollout) needs an owner skim before the first non-`transcript_document`
  table ships, given the silent-data-loss blast radius of a subtly-wrong guard. Recommend yes, flagged
  as a note on the first implementation ticket rather than a hold on filing tickets.
