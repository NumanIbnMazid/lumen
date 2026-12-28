# LUM-0258 — A library with no way to file anything

**Status:** In Review
**Track:** desktop-quality
**Priority:** P2
**Type:** feature
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Landed:** commit 4839915b
**Issue:** #325
**Related:** LUM-0034

## What happens

Asked for as *"Add folders, Tags to sessions / meetings"*.

Nothing existed. The only grouping in the library is date buckets (Today / Yesterday / This week…),
and the filters are text, date range, language and sort. There is no way to say *these meetings
belong together*.

A `tag` and `meeting_tag` schema does exist on paper — in `packages/storage/migrations/`, a package
whose entire `src/index.ts` is four comment lines and `export {}`. Nothing imports it. It is a
design artifact from the original bootstrap, never built, and it has no folder concept at all.

## The constraint that shaped this

This database is **forward-only with a destructive upgrade**: `open_at` compares `PRAGMA
user_version` against `LUMEN_SCHEMA_VERSION`, and on any mismatch it backs the file up and
**recreates it from scratch**. Bumping the version to add a table would delete every local-only
library.

Two escape hatches make that unnecessary, and both are already how every post-v101 change arrived:

- `conn.execute_batch(SCHEMA)` runs on **every open**, and every statement in it is
  `CREATE TABLE IF NOT EXISTS` — so a new table materialises on an existing database with no
  version change and no data loss.
- A new **column** goes in the defensive `ALTER TABLE … ADD COLUMN` list, whose errors are ignored.

Both were needed here: `CREATE TABLE IF NOT EXISTS` does not alter a table that already exists, so
`meeting.folder_id` is in the `CREATE TABLE` for a new database *and* in the ALTER list for an old
one. The first version only had the ALTER, and the tests failed on a fresh database.

## Two shapes, deliberately

A meeting sits in **at most one folder**, the way a file sits in one directory — so the folder is a
column on the meeting. A meeting carries **any number of tags** — so tags are a join table.
Modelling folders as just another tag would have made "which folder is this in?" a question with no
single answer, and every consumer would have had to invent a tie-break.

## Decisions

- **Names are unique per library, case-insensitively.** `Client` and `client` being two different
  tags is a filing system that fights the person using it. Creating a name that already exists
  returns the existing row rather than failing, so typing a tag you have used before does the
  obvious thing instead of making the caller check first and race.
- **Deleting a folder does not delete its meetings.** They return to the unfiled library. Deleting a
  folder is a filing decision; deleting recordings is not.
- **`tag_meeting` takes a name, not an id**, and creates the tag if this is its first use — one call
  rather than create-then-attach, which has a race and makes every caller write the same three lines.

## Evidence

- Eight tests, including that re-running `SCHEMA` over a populated database leaves the library
  intact, which is the whole reason this avoided a version bump.
- An existing guard, `every_meeting_scoped_local_table_is_covered_by_the_hard_delete`, caught that
  `meeting_tag` was not in the hard-delete sweep — a deleted meeting would have left orphaned tag
  links. That is exactly what that test is for, and it earned its place.
- Rust suite 1500 passed / 0 failed.

## Not done yet

The UI, and the filter. Storage and IPC without either means the library still cannot be organised
from inside the product — the same "built but unreachable" shape this branch has now hit four times.
Both are next, in this ticket:

- Filtering `search_meetings_page` by folder and tag. Note its three generated statements already
  bind `?1`–`?10`; new binds must be appended so existing positions do not shift, and the tag filter
  must not drag the FTS branch into the no-query browse path, which exists precisely to avoid it.
- A folder picker and tag chips on the session list and detail.


## Verified on a real database, not just in memory

The claim that these tables materialise on an existing library without a schema-version bump was
originally proven only by re-running `SCHEMA` inside an in-memory test. It has now been checked
against a real one.

Native interactive lane, guarded replay (`LUMEN_TEST_REPLAY=1`) on a fresh disposable data root:

| check | result |
| --- | --- |
| `folder`, `tag`, `meeting_tag` created on a fresh on-disk database | all three present |
| `meeting.folder_id`, `meeting.calendar_attendees` | both present |
| the developer's own `~/.lumen/lumen.db` | mtime unchanged by the run |

That last row is the one that mattered: it proves the replay guard isolated the data root, which is
the control LUM-0162 added after three tests were found writing into a live meeting store.

**The interactive half of this lane was not run.** Screen-control access was denied at the approval
dialog. Per the runbook a denied permission is a result rather than an obstacle, so it is recorded
here and nothing was done to work around it. What is proven above is startup, schema and isolation;
buttons, recording lifecycle and post-meeting UI are not.
