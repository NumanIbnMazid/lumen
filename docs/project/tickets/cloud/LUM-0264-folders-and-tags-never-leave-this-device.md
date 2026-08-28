# LUM-0264 — Folders and tags never leave this device

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Issue:** #334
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
