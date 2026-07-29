# W27 — Is the owner's `manual_*` corpus ground truth for LUM-0161?

Agent: W27 (ground-truth assessment). Read-only git. No source edited. No commit.
Owner data never touched — all reads from the isolated copy
`…/scratchpad/iso-root/lumen.db` (`file:…?mode=ro`).

## VERDICT: NO. It is not ground truth, and it cannot score LUM-0161.

The claim under test — "3,686 manually corrected short rows, a tier-1 ground-truth
source nobody has used" — **does not survive contact with the writers.** There are
**zero row-level human judgments** in this corpus. Four independent reasons kill it,
each individually sufficient. LUM-0161 remains gated exactly where W22 left it.

---

## 1. What each `manual_*` reason means mechanically

Every count below is distinct human **actions**, recovered by grouping on
`speaker_updated_at`: each writer stamps one `now_ms()` / one SQL `now` across every
row it touches, so rows sharing a timestamp came from one click.

| reason | rows | short | **distinct human actions** | rows per action | what the human actually did |
| --- | ---: | ---: | ---: | ---: | --- |
| `manual_live` | 3755 | 3350 | **82** | 45.8 (max **954**) | **Typed a display name on a cluster.** Does not touch `speaker_id`. |
| `manual_meeting_speaker_reassign` | 294 | 257 | **5** | 58.8 (max **257**) | Merged a whole cluster into another / onto a voice profile. |
| `manual_sentence_assign_new_name` | 31 | 30 | **3** | 10.3 (min 4) | Assigned a selected **line range** to a new name. |
| `manual_sentence_assign` | 27 | 25 | **3** | 9.0 (min 7) | Assigned a selected **line range** to an existing speaker. |
| **total** | **4107** | **3662** | **93** | | |

### `manual_live` — a cluster rename, and it never writes a speaker

`live_transcript_buffer.rs:2204`, in `apply_speaker_name_if_in_buffer`, calls
`touch_segments_for_speaker(speaker_id, now_ms(), "manual_live")`. That function
(`live_transcript_buffer.rs:1728`) is:

```rust
fn touch_segments_for_speaker(&self, speaker_id: &str, now: i64, reason: &str) {
    let mut segments = self.segments.write().expect("segments lock poisoned");
    for row in segments.iter_mut() {
        if row.speaker_id.as_deref() == Some(speaker_id) {
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some(reason.to_string());
        }
    }
}
```

**It selects rows *by* `speaker_id` and it never assigns `speaker_id`.** It writes two
metadata fields. The human supplied a display *string* for a cluster the engine had
already built; the engine's row→cluster assignment is untouched and unreviewed.

Confirmed in the data: across all **82** `manual_live` actions, the number of distinct
`speaker_id` values per action is **min 1, max 1** — the exact signature of
`WHERE speaker_id = X`. A campaign of per-row judgments cannot produce a perfect 1:1
action↔cluster mapping.

### `manual_meeting_speaker_reassign` — whole-cluster merge

`ipc/pipeline.rs:1241` (`reassign_meeting_speaker_impl`, `REASON` const) →
`apply_live_and_disk_speaker_merge`, backed by `merge_meeting_speaker_into_target`
("Reassign every segment from one meeting speaker to another"). The human judged one
proposition — "cluster S1 is Bob". One of the five actions restamped **257 rows (234
short)**. The rows inherited; they were not inspected.

### `manual_sentence_assign*` — a *range*, over rows the user cannot see individually

Both go through `apply_sentence_speaker_range_only` → `db.assign_speaker_for_range`
(`db/mod.rs:8394`):

```sql
UPDATE transcript_segment SET speaker_id=?1, speaker_updated_at=?2, speaker_update_reason=?3
 WHERE meeting_id=?4 AND NOT (end_ms < ?5 OR start_ms > ?6)
```

Two things follow. First, the predicate is **`overlap > 0`** — the *same* lenient
predicate LUM-0161 is about, so a range sweeps in any row that merely touches its
boundary. Second, what the user selected was an on-screen **line**, and per Decision
0003 a line is `groupIntoSentences` output — same-speaker adjacent finals concatenated
(`transcript.ts:161`). One visible line spans many rows, and *which* rows it spans is
decided by the engine's own `speaker_id`. The user affirms a line; the engine chose the
line's membership.

**No `manual_sentence_assign*` action touched fewer than 4 rows.**

---

## 2. Genuine ROW-LEVEL human judgments: **0**

Of 93 actions, **6** touched exactly one row (5 `manual_live`, 1
`manual_meeting_speaker_reassign`). All six are *cluster-scoped operations that happened
to hit a cluster holding one row* — the human still judged a cluster. Zero
`manual_sentence_assign*` actions touched a single row.

**The population that can score a row-attribution rule is empty.**

### Provenance note on "3,686"

3350 + 257 + 30 + 25 = **3,662** short `manual_*` segments. The reported 3,686 is
**3,662 + 24**, where 24 is the `speaker` table's `match_source='manual'` count — i.e.
segments added to speakers, a units error. The headline number never described a
coherent set of rows.

---

## 3. Validity: **circular for 91.5% of the corpus, floor-by-construction for the rest**

**The `manual_live` half is strictly circular.** Its label *is* the engine's own
`speaker_id`, byte for byte — the manual action provably never wrote that column. A
scorer comparing the engine's short-row assignment to this label compares the engine to
itself. It returns agreement up to replay nondeterminism; the quantity measured is
**replay stability, not correctness.** That is 3,350 of 3,662 short rows (91.5%).

This is precisely the failure the assignment warned about: a rule measured at 13–23%
correct would score ~100% here, and the number would be meaningless.

**The genuinely repaired rows have the opposite defect.** The 58 short
`manual_sentence_assign*` rows *did* get a new `speaker_id` — because the engine was
wrong there. Scoring the engine on a set selected for engine-wrongness returns ~0% by
construction. It is a floor, not an estimate.

So the two available labels are **selected on the outcome being measured, in opposite
directions** — one pinned at 100%, one at 0%. Neither brackets the truth.

**Provenance is also destroyed.** `transcript_segment` carries exactly one
`speaker_update_reason` and last-writer-wins; there is no history or audit table (the
only candidate, `export_log`, is unrelated). The manual stamp **overwrote** whichever
reason recorded the original assignment, so it is not even possible to tell which manual
rows the LUM-0161 rule (`local_first_window`) ever touched versus vendor diarization
(`speechmatics_live`).

---

## 4. Sampling bias: neither base rate nor error rate is recoverable

A correction is evidence about a row the user **looked at**. The denominator — rows
inspected — is never recorded. So:

- **Base rate of mis-attribution: not recoverable.** No denominator.
- **Error rate of the rule: not recoverable.** Same reason, and the sample is selected
  on the dependent variable.
- **Recoverable:** only `P(true speaker | the user noticed and repaired it)` — a
  conditional on an unobserved, non-random selection. It answers no question LUM-0161 asks.

Two biases point the same way, *against* LUM-0161's population:

1. **The target rows are structurally invisible.** Decision 0003 measured that
   **94.6% / 90.5%** of mis-attributed short rows are **absorbed** into a named person's
   paragraph by `groupIntoSentences`. A user cannot notice, let alone repair, a wrong
   `yeah` that renders inside someone else's block. Short backchannels are the *least*
   likely rows to enter a correction corpus.
2. **The stamp tracks clock time, not correctness.** Coverage of `manual_live` within a
   cluster ranges from **0.7% to 100%** (e.g. 32/3321 rows = 1.0%; 954/954 = 100%). That
   spread is explained by *when in the session the name was typed* — rename early and few
   rows exist to stamp; rename late and all do. It carries no information about whether
   any row was right.

Corroborating the "this was never an identity claim" reading: **62 of the 82**
`manual_live` speakers still carry `match_source='unknown'`; only 20 are `manual`. The
rename path never calls `set_speaker_match_source`, unlike the line-correction path
(`pipeline.rs:875`).

---

## 5. It gets worse: the corpus does not intersect LUM-0161's population **at all**

LUM-0161 and Decision 0003 are scoped to the owner's two meetings. In the isolated copy:

| meeting | total rows | `manual_*` rows |
| --- | ---: | ---: |
| `a6ee2513-55b…` | 1002 | **0** |
| `0e2e0bee-a78…` | 459 | **0** |

(Row counts match W22's table exactly, confirming these are the right meetings.)

**Zero of 4,107 manual rows fall in either meeting.** Even if every validity objection
above were waived, this corpus could not score the ticket's own population. The 234-short-row
`manual_meeting_speaker_reassign` action is in `ec2595bf…`, an unrelated meeting; its
coincidental match with LUM-0161's "~234 degenerate rows" is exactly that — coincidence.

---

## 6. Bottom line and the cheapest remaining path

**LUM-0161 is still gated.** Decision 0003 condition 3 — "nobody has scored this rule on
a production-faithful timeline" — is unmet, and this asset does not meet it. Nothing here
changes the CURRENT TRUTH figures; 13–23% / 86–91% remain AMI-only.

**W22's owner listening pass is still the right call, and this strengthens it.** Two
refinements are now mandatory rather than optional:

1. **Instrument at the ROW, not the line.** The whole failure above is a granularity
   error: every existing affordance operates on clusters or grouped lines. A listening
   pass driven through the product UI would reproduce it exactly — and would also write
   `manual_sentence_assign` stamps into the owner's real DB, which is forbidden. The pass
   must be **out of band**: present individual rows with their own audio, collect labels
   into a standalone file. Never through the app.
2. **Do not substitute WhisperX/pyannote for the listening pass.** The engine's segmenter
   is **pyannote-segmentation-3.0** (`speaker_engine/segmentation.rs::PyannoteSegmenter`,
   used by `embedding_worker.rs:512`, `der_eval.rs`, `subfloor_probe.rs:167`). WhisperX's
   diarization is pyannote-based too. Decision 0003's mechanism is that *"a kept pyannote
   run is single-speaker by construction"*, so a pyannote-derived truth would **swallow the
   same interjections** and score the rule correct for the same reason the rule is wrong —
   a milder but real repeat of the circularity documented above. `der_eval.rs:391` already
   notes pyannote's flattened turns miss brief interjection speakers. Forced alignment is
   not just heavier than the listening pass; for *this specific* failure mode it is a
   weaker instrument.

Sizing is unchanged and still adequate: **n=60** of the ~234 degenerate rows gives a Wilson
95% CI of roughly **±11 points** at p≈0.2, which cleanly separates 13–23% from 86–91%.

The pass is **owner-gated** — it needs the owner, who was in both meetings, not another
agent. That remains the single highest-value measurement in this area.

---

## What I did not do

- Did not score anything. There is nothing valid to score; producing a number here would
  have been the false unblock this assignment was written to prevent.
- Did not run the Rust suite — I edited no source, so there is no result to report.
- Did not verify the two `manual_*` reasons present in code but absent from the data
  (`manual_sentence_reset`, `manual_sentence_assign_voice_profile`, both 0 rows) beyond
  confirming they write through the same `assign_speaker_for_range` range path.
