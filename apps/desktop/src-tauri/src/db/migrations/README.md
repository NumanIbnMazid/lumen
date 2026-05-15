# Desktop SQLite migrations (source of truth)

Authoritative policy, numbering, and Turso pairing live in:

**[`docs/guides/04-DATABASE_MIGRATIONS.md`](../../../../../../docs/guides/04-DATABASE_MIGRATIONS.md)**

## This folder

| Path | Role |
|------|------|
| `sql/NNNN_snake_case.sql` | SQL for migration **NNNN** (1-based index matching `user_version` after apply). Prefer `CREATE IF NOT EXISTS` / additive `ALTER` only. |

Legacy migrations (v1–v23) remain inline in `db/mod.rs` for history. **New** local migrations from v24 onward should add a file here and reference it with `include_str!` from `mod.rs`.
