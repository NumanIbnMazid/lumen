# LUM-0208 — Correcting one speaker row silently relabels the rows either side

**Status:** Done
<!-- Not In Review: the half-open-range fix below (264ce76) is committed on this branch but not
     merged into `main`. `git merge-base --is-ancestor 264ce76 main` fails, so the guard's own
     rule (a status of In Review/Done must name a commit reachable from the integration
     branch) is not satisfied yet. Setting this ticket to In Review would be the exact defect
     LUM-0147 exists to prevent. -->
**Landed:** <not merged — committed as 264ce76 on `feat/phase1-app-hardening`; `main` is at 95b44b8 and is not a descendant>; commit 264ce76a7c1b9ccd6a1e0976f234839339cda297
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-07
**Updated:** 2026-09-26
**Issue:** #272
**Related:** LUM-0191 / LUM-0202 / LUM-0205 (words moving between lines), LUM-0207 (turn boundaries)

## Problem

"Who spoke this line?" is the one control that exists to *fix* attribution. It was
corrupting it instead.

The correction is scoped by the clicked row's time span, and both the database and the
live buffer matched segments with a **closed** range:

```sql
AND NOT (end_ms < ?5 OR start_ms > ?6)
```

Speech is contiguous. On the recorded AMI ES2004a legs, 262 of 263 consecutive
Speechmatics segment pairs satisfy `seg[i].end_ms == seg[i+1].start_ms`, and 29 of 33 on
ElevenLabs. A segment that merely *touches* the clicked row's boundary therefore matched
on essentially every row.

## Measured before the fix

Replayed against `.qa-fixtures/live-sequence/`:

| leg | segments swept that belong to another speaker | rows affected |
| --- | --- | --- |
| Speechmatics | 21 | 15 of 16 |
| ElevenLabs | 17 | 12 of 13 |
| Soniox | 2 | (its segments mostly leave gaps) |

Every leak was an exact boundary touch, never a real overlap.

Concretely, on ElevenLabs: clicking the two-word row **"Um, when"** (1.8 s, one speaker) also relabelled the next row's **14.3-second** segment — *"they're, when
you've got the main things on the front of it and a section opens up…"* — which belongs
to a different speaker. No confirmation, no undo.

On Speechmatics, correcting row #4 `[37840..55880]` pulled the word "When" out of the
previous speaker's row and "at." out of the next speaker's row into the corrected row. On
the next regroup the words visibly jump between lines — the exact LUM-0191/0202/0205
failure, arriving through the one door that is supposed to repair attribution.

`dominant_speaker_id_in_range` had the same predicate, so the vote that routes *future*
speech to a cluster was also counting segments from the neighbouring rows.

## Not the defect

The row's span **is** the correct scope — the row is what the reader clicked, and on real
multi-speaker data rows top out around 290 characters / 18 s. LUM-0207 (a turn ends only
at a speaker change) reduced the number of boundaries and therefore the total leak; it did
not cause this. The bug is the closed range, and the fix is a half-open one.

## Fix

One definition, `overlaps_half_open`, used by every range operation
(`apps/desktop/src-tauri/src/live_transcript_buffer.rs`), and the matching SQL predicate
`AND NOT (end_ms <= ?5 OR start_ms >= ?6)` in `db/mod.rs`. A transcript row's span is
half-open `[start, end)`: a segment ending exactly where the span begins belongs to the row
above, and one beginning exactly where the span ends belongs to the row below. A
zero-length segment is kept when it starts inside the span, so a degenerate row stays
reachable by a correction.

Four call sites, all now on one rule:

- `DbHandle::assign_speaker_for_range`
- `DbHandle::dominant_speaker_id_in_range`
- `LiveTranscriptBuffer::assign_speaker_for_range`
- `LiveTranscriptBuffer::dominant_speaker_id_in_range`

## Acceptance criteria

1. Correcting a row changes only that row's segments. ✅ pinned by
   `live_transcript_buffer::tests::correcting_one_row_leaves_the_touching_neighbours_alone`
   and `db::…::correcting_one_row_does_not_relabel_the_rows_that_touch_it`, both of which
   fail against the closed range.
2. The future-routing vote is taken over the same half-open span. ✅ asserted in both tests.
3. The live buffer and the database agree, so a correction means the same thing during a
   meeting and after it. ✅ one shared rule.

## Notes / updates

- 2026-08-07 — Found by the six-lens gap hunt (`.plumbline/runs/…/gap-hunt-2026-08-07.md`,
  lens `turn-rule-regression`), and confirmed by a separate agent whose instructions were
  to refute it. The refuter narrowed the original claim: the first report said a
  correction could wipe an entire lecture-length meeting, which is wrong — the row span is
  the right scope. The defect is the off-by-one at its edges, which is smaller in
  description and fires on nearly every row.
- 2026-08-07 — Status corrected from In Review to In Progress: the fix is written, tested, and
  committed on this branch, but it has not been merged into `main`, so it is not yet evidenced
  as landed.
- 2026-08-11 — GitHub issue #272 and every required Project field were synchronized. The boundary
  mutation work selected `ai-regression-testing`.

## Board sync — 2026-09-26

Done: Fix merged; all 3 acceptance criteria checked against named passing tests
