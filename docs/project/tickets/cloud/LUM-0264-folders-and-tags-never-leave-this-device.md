# LUM-0264 — Folders and tags never leave this device

**Status:** In Review
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-09-14
**Issue:** #334
**Landed:** c7390fbfd79446b20f32eba7221f4fa852eec95f
**Related:** LUM-0258, LUM-0261

## What happens

LUM-0258 and LUM-0261 added `folder`, `tag`, `meeting_tag` and two `meeting` columns
(`folder_id`, `calendar_attendees`) to the local database. **None of them sync.** File a meeting on
one machine and the second machine shows it unfiled, with the tag gone and the invite's roster
missing.

This is a defect I introduced: the tables were added without touching the sync layer at all.

## The audit

29 local tables against 16 remote. Fourteen are local-only, and most are correctly so:

| local-only table | correct? | why |
| --- | --- | --- |
| `app_meta`, `sync_state`, `sync_pull_cursor`, `sync_conflict`, `locally_purged_meeting` | yes | sync machinery and local bookkeeping; syncing them would be circular |
| `transcript_segment` | yes | a materialised view of `transcript_document`, which does sync |
| `speaker` | yes | derived per meeting from the transcript document |
| `export_log` | yes | a local audit trail of what this device exported |
| `voice_profile_negative_embedding`, `voiceprint_sync_consent`, `voiceprint_wipe_outbox` | yes | voiceprint privacy machinery, deliberately device-local |
| **`folder`, `tag`, `meeting_tag`** | **no** | user data that belongs on every device |

And on `meeting`, the remote table is missing `folder_id` and `calendar_attendees`.

## The work, per table

This sync engine is not generic. Each table has a hand-written
`<table>_row_for_cloud_push` reading explicit columns, an upsert in `push_tick.rs`, an apply in
`pull_tick.rs`, a `SyncPushTable` variant, a priority, and remote DDL in `turso_bootstrap.rs`.
`SyncPushTable` is referenced 66 times in `db/mod.rs` alone. So each new table is six touch points,
not a registry entry.

## The ordering constraint that makes a partial fix worse than none

`meeting.folder_id` is a reference to a `folder` row. Syncing the column **before** the table gives
the other device a meeting pointing at a folder that does not exist there — a dangling reference
that is harder to diagnose than the missing feature. Likewise `meeting_tag` is meaningless without
`tag`.

So: `folder` and `tag` first, then `meeting_tag`, then the two `meeting` columns. Not the other way
round, and not one without the others.

`calendar_attendees` is the exception — it is a JSON array of names with no foreign key, so it can
travel with the meeting row independently.

## Why this is filed rather than fixed now

Sync is the one area where a half-finished change is worse than no change: an incompletely wired
table does not fail loudly, it diverges quietly across devices, and the damage is discovered later
in someone's real library. This needed more room than was left in the session that found it, and
guessing at six touch points across three files is how divergence gets shipped.

## Evidence required

Two devices — or two data roots against the same account — showing a folder, a tag and a tagged
meeting created on one and appearing on the other, then a delete on one propagating. Plus a
conflict case: the same meeting filed into different folders on both devices, resolving to one
answer rather than flapping.


## Update — 2026-08-29: implemented, on a branch stacked on LUM-0269

All five things travel now: `folder`, `tag`, `meeting_tag`, and the two
`meeting` columns.

### The schema change this needed first

`meeting_tag` shipped as a pure join with no sync columns, and untagging was a
`DELETE`. A deleted row is indistinguishable from one that never existed, so
the removal could never reach the other device — it would keep the tag
forever. The join now carries `user_id`, `updated_at`, `deleted_at`,
`origin_device_id` and `row_version`; removal writes a tombstone; re-attaching
clears it and bumps the version; and every read filters on it. The migration is
additive, so an existing library keeps every tag it has.

The queue keys rows by a single string and this table's key is a pair, so it is
encoded `<meeting_id>|<tag_id>`. Both halves are UUIDs, which is what makes `|`
safe as the separator; a delimiter that could appear inside an id is how a tag
ends up on the wrong meeting.

### The ordering constraint, enforced rather than assumed

`folder` and `tag` are claimed before `meeting`, which carries `folder_id`, and
`meeting_tag` after it. Lexicographic order would give `folder`, `meeting`,
`meeting_tag`, `tag` — pushing a join before the tag it names. There is a test
asserting that exact sequence.

Two guards on the receiving side, so a partial arrival cannot leave a dangling
reference:

- a pulled `meeting` adopts `folder_id` only when that folder exists locally,
  and stays unfiled otherwise;
- a pulled `meeting_tag` is skipped unless both ends are present.

Neither loses anything. The remote keeps the row, the parent pull runs first,
and the next tick completes it.

### What the repository's own guard caught

`every_meeting_scoped_remote_table_is_covered_by_the_subtree_delete` failed:
permanently deleting a meeting was not taking its remote tag links with it.
That is exactly the silent divergence this ticket was filed about, and the test
found it before a second device did.

### Verification

`cargo nextest run` — **1567 passed, 48 skipped.** Thirteen new tests cover the
composite queue key, the tombstone, re-attach, the delete cascade,
enqueue-on-write for every path, both dangling-reference guards,
last-write-wins, and the claim order.

### Still not done

The evidence this ticket asks for — two data roots against one account showing
a folder, a tag and a tagged meeting appear on the second device, then a delete
propagate, plus a conflicting filing resolving rather than flapping — has
**not** been run. It needs a real account, which is not reachable from here.
Everything above is unit and integration level.


## Update — 2026-09-09: repair lost updates and incomplete parent pulls

PR #347 remains In Progress. Filing, unfiling, attendee edits and their push
queue entries now commit together, with a strictly increasing meeting change
time even if the clock moves backwards. Folder, tag and join pulls resume by
both timestamp and ID, so a page of 100 equal timestamps cannot hide later rows.
Missing parents are fetched by ID within the child page limit. A failed or
missing live parent keeps the child cursor unchanged for retry; an explicit
local meeting purge remains authoritative.

The sign-in migration stamps and queues legacy organisation rows only when
references do not identify another account and adoption would not collide with
an existing account-owned name. Ambiguous rows remain local and unclaimed;
no automatic relationship merge or guessed ownership is performed.

Verification: 31 focused Rust tests passed, including in-memory libsql pull
integration tests with 205 equal-timestamp rows, second-page parents, failed
parent reads, local purges, atomic queue rollback and account-scoped backfill.
Restoring the original three meeting mutation methods makes the atomic rollback
and monotonic watermark regressions fail. Default Clippy still fails on four
unchanged files in this branch's older base: calendar, speaker engine,
Speechmatics and vocabulary. Full clean-commit parity and the two-data-root live
account walk remain integration gates.

Capabilities: the existing Rust test runner and an isolated implementation
worktree were selected for deterministic database and pull-path evidence.
Independent review and release verification are owned by the parent run under
LUM-0291; no native surface or real-account validation is claimed here.

## Update — 2026-09-14: reviewed convergence repair, integration pending

Independent review accepted the recovered PR #347 repair. Folder/tag name
collisions preserve both physical records and relationships with deterministic
local display names. Account-scoped remote receipts discover accepted changes
independently of client clocks, including older offline arrivals and calendar-only
backfills. Filing advances its own clock and cannot promote stale title, calendar
or duration values over newer metadata. Backfill preserves original edit times.
These changes supersede the timestamp-only discovery and generic meeting-clock
behavior described in the historical notes above.

The author ran 1,591 native package tests with 48 existing skips; independent
review ran 47 focused database/sync tests, including actual filing controls and
backfill after a consumed cursor. Formatting and Clippy passed, with unchanged
warning paths. The reviewed source is being integrated onto current main after
PR #345. Exact clean-commit parity and real two-data-root cloud acceptance remain
pending. Older clients using unconditional replacement do not gain the new
selective filing policy merely from receipt triggers.

Capabilities: bounded implementation and independent reviewer roles were used
for distinct source and regression evidence. Integration preserves repaired
transcript encryption from PR #345; no native process or private data is used.

Integration verification: the candidate based on current main passed 204
focused Rust organisation, sync and transcript-protection tests. Historical
PR #345 changes were excluded from the effective PR #347 patch; current main
transcript protections and their tests were retained. Independent integration
review, exact clean-commit parity and real two-device cloud QA remain pending.

## Landed — 2026-09-14

PR #347 squash-merged as commit `c7390fbfd79446b20f32eba7221f4fa852eec95f`.
Its tree exactly equals independently reviewed candidate commit
`cc5c2be471380d373eb5ea27cfbc975602bb8230`, which passed full clean-commit
local parity: 2,651 TypeScript tests passed/84 skipped and 1,676 Rust tests
passed/51 skipped. All applicable workflow gates passed. Hosted run 34778057417
failed all 12 jobs before any steps because of billing; owner-authorized fallback
and the full report are recorded in the PR, with hosted rerun tracked in #390.

Status is In Review while real two-data-root account QA remains outstanding.
No successful native/cloud two-device walkthrough or universal sync guarantee
is claimed.
