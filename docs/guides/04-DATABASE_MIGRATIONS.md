# Database migrations — policy & system (Lumen)

This guide defines how schema changes are shipped **without losing user data**, for both stores the desktop app uses:

| Store | Role | Version tracking |
|--------|------|------------------|
| **Local SQLite** | Primary library on disk (`DbHandle`) | `PRAGMA user_version` + ordered migration list |
| **Turso (libSQL)** | Optional cloud replica for sync | Manual apply of `docs/sql/*.sql` (baseline + numbered migrations) |

The approach is intentionally close to **Django-style** practice: **forward-only** migrations, **additive-first** schema changes, explicit handling of destructive steps, and **backups** instead of magic “down” migrations.

---

## 1. Principles (non-negotiable)

1. **Never rewrite history**  
   Do not edit SQL or Rust that has already shipped in a release users may have applied. If something was wrong, ship a **new** migration that fixes data or schema.

2. **Forward-only**  
   There is no `down.sql`. Rollback in production means **restore a backup** of the SQLite file (or Turso snapshot / point-in-time if you use Turso backups), then run the older app build.

3. **Additive by default**  
   Prefer `CREATE TABLE IF NOT EXISTS`, new nullable columns, new tables, and new indexes. Avoid `DROP TABLE` / `DELETE` in migrations unless there is a documented data-migration plan and tests.

4. **SQLite constraints**  
   SQLite cannot `DROP COLUMN` in older versions; many renames require **“expand–contract”**: add new column → backfill → switch readers → later migration drops old column (or leave unused). Plan for one or more releases.

5. **Idempotent DDL where possible**  
   Use `IF NOT EXISTS` / `IF EXISTS` so a partially applied migration or a manual re-run does not brick the DB. Data migrations should be safe to run twice (e.g. `UPDATE … WHERE new_col IS NULL`).

6. **Test every migration path**  
   At minimum: fresh DB (all migrations from zero), and a regression test or documented manual check for “upgrade from N−1 to N”. Use `DbHandle::open_in_memory` / temp files in `cargo test`.

7. **Two stores = two tracks**  
   If a table is **replicated to Turso**, you must ship **both** a local migration and a Turso DDL change (see §5). Missing Turso DDL causes push/pull failures, not silent data loss on the device.

---

## 2. Local SQLite — how it works today

### 2.1 Version number

- `PRAGMA user_version` is an integer SQLite persists in the file header.
- On open, `DbHandle` runs `MIGRATIONS[i]` for every `i >= user_version` (0-based index), then sets `user_version = i + 1` after each step.
- After all migrations run, **`user_version == MIGRATIONS.len()`** (for a healthy DB that started empty or caught up).

So: **migration file / comment “v24”** ↔ **array index 23** ↔ **`user_version` 24 after this step completes**.

### 2.2 Where code lives

- **Orchestrator:** `apps/desktop/src-tauri/src/db/mod.rs` — `MIGRATIONS` slice, `SCHEMA` for brand-new files, and `ensure_*` “heal” functions for restores / half-migrated states.
- **New SQL on disk (from v24 onward):** `apps/desktop/src-tauri/src/db/migrations/sql/NNNN_description.sql`, included with:

  ```rust
  const M24_USER_PREFERENCES: &str = include_str!("migrations/sql/0024_user_preferences.sql");
  ```

  Older steps remain inline strings in `mod.rs` for historical continuity; **do not** mass-move them unless you have a dedicated refactor PR.

### 2.3 Adding a local migration (checklist)

1. Bump the chain: append **one** entry to `MIGRATIONS` in `db/mod.rs` (or `include_str!` a new file under `db/migrations/sql/`).
2. Write SQL that is **safe on existing data** (additive / backfill, no blind wipes).
3. If new columns are referenced from Rust, ensure `SCHEMA` for **fresh installs** matches (and `ensure_*` heals gaps for odd restores).
4. Add or extend **`cargo test`** covering open + migrate (see existing `overlapping_schema_migration_tests`).
5. If the table participates in **cloud sync**, follow §5 for Turso.

### 2.4 Heal paths (`ensure_*`)

Some installs skip versions or restore files with wrong `user_version`. Functions like `ensure_cloud_sync_schema` and `ensure_transcript_document_schema` run **after** the migration loop to repair known gaps. Use them sparingly and document them in the migration PR.

---

## 3. Data safety & “no data loss”

Migrations should **not** delete user content as a side effect of upgrading. When you must remove data:

- Prefer **soft delete** (`deleted_at`) patterns already used in the app.
- If you must shrink or rewrite: write explicit `INSERT INTO … SELECT` data migrations, add tests, and document in the PR.

**Before risky changes in development:** copy `~/.lumen/` (or your configured data dir). **For beta users:** communicate breaking migrations in release notes.

---

## 4. Expand–contract (SQLite-friendly refactors)

Example pattern over **two** releases:

1. **Release A:** Add `meetings.title_v2`; backfill from `title`; app reads `title_v2` with fallback to `title`.
2. **Release B:** (Optional) Stop writing `title`; later migration drops `title` only if empty / redundant — or leave column unused.

Never rename-in-place in one step if any in-the-wild SQLite cannot express it.

---

## 5. Turso (cloud) migrations

Turso does **not** read `user_version` from the desktop app. You ship SQL separately:

**Operator shortcut:** from the repo root, after `LUMEN_CLOUD_SYNC_URL` + `LUMEN_CLOUD_SYNC_AUTH_TOKEN` are in `.env`, run `./scripts/turso-migrate.sh` (see `scripts/turso_migrate.py` for flags). Uses the Turso HTTP pipeline so it does not require interactive `turso auth login`.

| Artifact | Use |
|----------|-----|
| `docs/sql/turso-baseline-schema.sql` | New empty remote DBs (CI, greenfield). |
| `docs/sql/turso-migration-NNNN-*.sql` | Alter **existing** remotes in order. |
| `docs/sql/turso-flush-replicated-tables.sql` | **Destructive** — wipes replicated tables only for disaster reset / dev. Never run against production user data without understanding the blast radius. |

### 5.1 Policy

> **!!! Baseline vs incremental migrations**
>
> `turso-baseline-schema.sql` is for **empty Turso databases only**. It
> accumulates the full DDL up to the current version.
>
> For an **existing Turso database** that was previously seeded from an older
> baseline, apply the incremental `turso-migration-NNNN-*.sql` files in
> numeric order instead. Mixing baseline + incremental on the same DB will
> error (CREATE TABLE conflicts) or, worse, silently leave the DB in a
> half-migrated state.
>
> The `_schema_version` table (added by this branch) tracks applied
> versions; run `python3 scripts/turso_migrate.py --check` to inspect.

- **Baseline** accumulates the full DDL for new DBs; keep it consistent with what the **latest** app expects to `INSERT` / `SELECT`.
- **Incremental** files are for operators upgrading an old Turso URL: apply migrations **in numeric order** after reading each file’s header comment.
- Replicated tables must stay **compatible** with the Rust `upsert_*` / `fetch_*` helpers in `sync/turso.rs`.

### 5.1.1 Destructive operations (`flush` and `cleanup`)

Two SQL files under `docs/sql/` perform `DROP TABLE` and need extra care:

| File | Purpose | Safety |
|------|---------|--------|
| `turso-flush-replicated-tables.sql` | Reset a remote to empty (dev / disaster recovery). | **Destructive.** Run only against non-production DBs or after a Turso backup. |
| `turso-cleanup-0015.sql` | Drop legacy per-row tables (`transcript_segment`, `speaker`, `speaker_embedding`) that brief 0015 replaced with `transcript_document`. | **Run only after a grace period (30 days recommended) once every device in the tenant is on a 0015-or-newer build.** Verify no recent `INSERT` traffic on those tables (Turso dashboard SQL editor) before applying. |

Both files trigger the operator-confirmation prompt in `scripts/turso_migrate.py`
(the script matches `*flush*` and `*cleanup*` filenames). Run them explicitly, for example:

```bash
python3 scripts/turso_migrate.py docs/sql/turso-cleanup-0015.sql \
  --require-confirmation I_UNDERSTAND_DROP_LEGACY_TRANSCRIPT_TABLES
```

### 5.2 Pairing with local `user_version`

When you add a replicated table or column:

1. Land **local** migration first (or same PR).
2. Land **Turso** baseline + new `turso-migration-NNNN-*.sql` if any long-lived remote might predate the change.
3. Update [`docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`](./03-CLOUD_SYNC_SUPABASE_AND_TURSO.md) if operators need new shell steps.

---

## 6. Naming conventions

| Area | Convention |
|------|------------|
| Local SQL file (new) | `apps/desktop/src-tauri/src/db/migrations/sql/NNNN_snake_case.sql` — `NNNN` matches post-apply `user_version` for that step. |
| Turso incremental | `docs/sql/turso-migration-NNNN-short-slug.sql` |
| PR title | `feat(db): …` / `fix(db): …` with a clear migration note in the body |

---

## 7. What this is *not*

- **Not** Django `migrate` CLI against Postgres — SQLite is embedded; migrations run at app boot.
- **Not** automatic Turso migration — operators (or your deploy script) apply `docs/sql` to the remote when you change the cloud schema.
- **Not** a reason to run `turso-flush` on user libraries; that **drops** replicated cloud rows (local can repush, but it is still data-damaging for multi-device history if misunderstood).

---

## 8. Quick reference — files

| Topic | Location |
|-------|----------|
| Local migration list & open logic | `apps/desktop/src-tauri/src/db/mod.rs` |
| New local SQL fragments | `apps/desktop/src-tauri/src/db/migrations/sql/` |
| Turso DDL | `docs/sql/turso-baseline-schema.sql`, `docs/sql/turso-migration-*.sql` |
| Cloud sync behaviour | [`03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`](./03-CLOUD_SYNC_SUPABASE_AND_TURSO.md) |

---

## 9. Review gate (suggested)

Before merge, the PR author should confirm:

- [ ] Migration is forward-only and idempotent-safe where practical.  
- [ ] No unintended `DELETE` / `DROP` on user tables.  
- [ ] `cargo test` includes or updates DB open / migration coverage.  
- [ ] If Turso-affected: baseline and/or incremental SQL updated; guide cross-links updated.  
- [ ] Release note line for anything operators must run manually on Turso.

This keeps Lumen’s migration story predictable: **same as mature apps — versioned, append-only, backup-based rollback, and tested upgrades.**
