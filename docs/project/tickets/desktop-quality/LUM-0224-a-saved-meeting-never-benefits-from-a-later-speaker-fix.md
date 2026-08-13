# LUM-0224 — A saved meeting never benefits from a later speaker fix

**Status:** Todo
**Issue:** #286
**Track:** desktop-quality
**Priority:** P1
**Type:** feature
**Owner:** Unassigned
**Created:** 2026-08-13
**Updated:** 2026-08-13
**Related:** LUM-0223 (one relabel rule, not two — the defect whose fixes this gap hid),
LUM-0208 (correcting one speaker row relabels its neighbours), LUM-0211 (large meeting
histories stay fast — any re-derivation must not regress it)

## Problem

Every meeting already recorded is frozen. Where a row breaks and who owns it are written into
`transcript_segment` at capture time and nothing ever revisits them.

- `turn_key` and `speaker_id` are persisted per row at insert (`db/mod.rs:6768`).
- There is no `UPDATE` of `turn_key` anywhere in the tree. The only schema step is the
  `ADD COLUMN` at `db/mod.rs:2233`, which never backfills.
- Opening a meeting that is not currently recording skips the live buffer entirely
  (`ipc/transcription.rs:1063-1070`) and reads the stored rows.
- The renderer opens a new visible row exactly when the stored `turn_key` changes
  (`transcript.ts:84-96`) and takes the name from the stored column.
- The one function that could re-attribute has a single non-test caller: the live embedding
  worker (`speaker_engine/embedding_worker.rs:1500-1510`).

So a saved transcript is a historical record. Every speaker or boundary improvement shipped from
now on is invisible for every meeting recorded before it.

## Why this is worth a ticket rather than a note

This gap actively misled three rounds of debugging.

The owner reported a defect, fixes were landed, and the owner re-opened **the same saved
meeting** and reported the identical symptom. That was read as "the fix failed". It was not. The
meeting was recorded at 23:09:47; the fixes were written at 23:35 and first linked into a binary
at 23:45:48. Reopening it could only ever show the old result, and did.

Two further rounds were spent on engine changes justified by an observation that carried no
information about the engine. The interface offers no hint that what is on screen is frozen — it
looks like a live document with correctable speaker names, and per-line correction does work,
which reinforces the impression that everything else is live too.

## Scope

Pick one of two answers. They are both acceptable; silently doing neither is not.

**A. Re-derive on request (recommended).** A per-meeting action — "Re-run speaker
identification" — that replays the stored audio through the current engine and rewrites
`turn_key`, `speaker_id` and `speaker_update_reason` for that meeting.

Requirements if A is chosen:
- Manual corrections must survive. A row whose `speaker_update_reason` is a `manual_*` value is
  the reader's own decision and must never be overwritten by a re-run.
- The meeting's audio must still exist and be decryptable; state clearly what happens when it
  does not (an older meeting whose recording was cleaned up cannot be re-derived).
- It must be interruptible and must not block the interface on a long meeting.
- It must be idempotent: running it twice on an unchanged engine changes nothing.
- Progress and outcome must be visible, including "nothing changed".
- No regression to `LUM-0211` history performance.

**B. Say so.** If re-derivation is not built, the transcript surface must state that a saved
transcript reflects the engine at the time of recording. Cheap, honest, and it would have saved
three rounds of debugging.

### Out of scope

- Automatic re-derivation of every historical meeting on upgrade. Rewriting a reader's existing
  transcripts without asking is the wrong default, and on a large history it is expensive.
- Changing how live capture attributes speakers. That is LUM-0223.

## Acceptance criteria

If A:

1. A meeting recorded before a speaker fix, re-derived after it, shows the fixed result.
2. A row the reader corrected by hand keeps their correction across a re-derivation.
3. Re-running on an unchanged engine reports no changes and writes none.
4. A meeting whose audio is gone reports that plainly rather than failing silently or
   half-rewriting.
5. Cancelling midway leaves the transcript readable and internally consistent.

If B:

1. The transcript surface states the limitation where a reader will actually see it, and the
   live-desktop runbook records it.

## Verification plan

Hosted CI is billing-blocked, so evidence is recorded local runs per
`.rules/blocked-verification.mdc`. Beyond the usual gates, this one needs a real before/after:
re-derive an actual saved meeting and show the row and speaker columns changing, plus a manual
correction demonstrably surviving.

## Notes

The decision between A and B is the owner's. Recommendation is A: the owner has been correcting
speaker names by hand on saved meetings, which is exactly the workflow that assumes a saved
transcript is still improvable.
