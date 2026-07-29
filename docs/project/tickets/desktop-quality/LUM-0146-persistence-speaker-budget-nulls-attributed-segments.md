# LUM-0146 — The persistence speaker budget nulls segments that were already attributed live

**Status:** Todo  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-28  
**Updated:** 2026-07-28  
**Related:** LUM-0103, LUM-0118, LUM-0124, LUM-0134

## Problem

A segment that the live engine **successfully attributed** loses its speaker when
the transcript document is persisted, because its cluster did not survive a UI
display budget. The user watches a line appear with the right name during the
meeting and finds it as "Unknown speaker" afterwards.

`db/transcript_document.rs:520-525`:

```rust
visible_speaker_ids.contains(&canonical).then_some(canonical)
```

Any segment whose cluster missed the budget from
`snapshot_speakers_for_ui_limited(effective_live_speaker_budget())` (`:462`,
budget clamped `2..=20` at `:62-64`, eviction at
`live_transcript_buffer.rs:1525-1565`) is written as NULL. Both of the owner's
real meetings persisted **exactly 20** speakers while the engine had created
**93 and 62** clusters, so the cap was binding in both.

The file's own comment at `transcript_document.rs:464-467` warns that discarding a
speaker while keeping its words "manufactured permanent null/`Identifying…`
transcript rows". The budget path re-creates precisely that.

### Measured on the owner's two real meetings

Null rows split cleanly on a fingerprint: **an evicted segment keeps its
`speaker_update_reason` but loses its `speaker_id`.** Control: zero attributed
rows have `reason IS NULL`, so the fingerprint is clean.

| population | AI Demo Review | Sentrana | verdict |
| --- | --- | --- | --- |
| never attributed (`reason IS NULL`), median 60 ms / 1 word — "Yeah.", "Mm-hmm." | 64 rows / 7.7 s | 58 rows / 5.3 s | correct behaviour, surfaced badly |
| attributed live as `local_first_window`, then **stripped at persistence** | **33 rows / 32.0 s** | **36 rows / 24.9 s** | **genuine regression — this ticket** |
| provisional (has a cluster, renders Unknown) | 46 rows / 27.4 s | 54 rows / 23.0 s | attribution failure — LUM-0103 |

The stripped rows carry **80% / 82% of all null audio**. This is the part the
owner actually experienced as a bug, because it contradicts what he saw live.

### What the user sees

`speaker_id IS NULL` → "Unknown speaker" (`speakerDisplay.ts:120`).
`match_source='provisional'` → **also** "Unknown speaker"
(`speakerDisplay.ts:105`, `useSpeakers.ts:146`; post-meeting via the dangling-id
fallback at `speakerDisplay.ts:124`). `match_source='unknown'` → "Speaker N".

So provisional is hidden from the **rail**, not from the **transcript**. The
user-visible unattributed population is NULL + provisional: **143/1002 rows
(14.3%)** in the Demo meeting and **148/459 (32.2%)** in Sentrana.

## Goals

- A segment attributed live keeps its speaker after persistence.
- The saved transcript never contradicts what the user watched.

## Non-goals

- Changing the UI speaker rail budget, which is a legitimate display concern.
- Lowering `MIN_TURN_SAMPLES` or the match floor — see LUM-0103.

## Scope

### In scope

- `db/transcript_document.rs:520-525` and the eviction at
  `live_transcript_buffer.rs:1525-1565`.
- A post-meeting recognition sweep for surviving anonymous clusters.
- Review-mode affordance to name an Unknown row.

### Out of scope

- Backchannel rows that were never embeddable (LUM-0103).

## Implementation plan

- Keep any cluster owning ≥1 segment. The budget is a **rail** concern, not a
  transcript concern — or, if a cap must remain, re-point evicted clusters to one
  per-meeting bucket rather than NULL.
- **Post-meeting recognition sweep**, hooked alongside
  `finalize_adjacent_unattributed_fragments` (`db/mod.rs:5616`): pool each
  surviving anonymous cluster's embeddings and re-test against the library once,
  when latency is free. Retro-labelling machinery already exists
  (`apply_acoustic_recognition` → `merge_inner(..., "acoustic_relabel_heal", ...)`,
  `mod.rs:1032`; `live_transcript_buffer.rs:1702-1706`) and fired 19× in the Demo
  meeting but only 1× in Sentrana. The gap is that it **only ever fires live**.
- Review-mode affordance: `enableLineSpeakerCorrection` defaults false
  (`LiveTranscript.tsx:189`) and is passed only by the Echo/Transcript tab
  (`SessionDetail.tsx:869`); the Playback tab renders an inert span.
  `useVoiceTags.ts:78` returns null for a NULL id and post-meeting `rowProps` omit
  `voiceTag` entirely (`LiveTranscript.tsx:1253-1275`), so every Unknown row in
  review is visually identical and unfixable.

## Acceptance criteria

- [ ] No segment carrying a `speaker_update_reason` persists with a NULL
      `speaker_id`.
- [ ] Re-persisting the owner's two real meetings recovers 33 and 36 rows.
- [ ] The live view and the saved transcript agree on every attributed row.
- [ ] An Unknown row in review mode can be named.
- [ ] No regression in durable speaker count or false-merge safety.

## Verification

- [ ] Re-run against the owner's two real meetings and diff the null population
      against the numbers in the table above. Real-data replay, not unit tests —
      a prior speaker fix in this codebase was unit-test green and regressed WER
      0.0253 → 0.0823 under native replay.
- [ ] Confirm the `reason IS NULL` control still holds after the change.

## Risks / edge cases

- Removing the persistence cap could inflate the speaker rail; keep the rail
  budget and change only what is written to the transcript.
- The post-meeting sweep must not re-open false merges; it is precision-sensitive
  and needs the LUM-0074 DER gate.

## Notes / updates

- 2026-07-28 — Found while triaging the owner's "many Unknown Speaker lines"
  report from two real meetings. Discriminating variable between the two meetings
  is **conversational turn structure**, not anything about the voice library:
  Sentrana is a rapid-fire standup (median final span 1200 ms, 46.8% of rows ≤3
  words, 4.4 speaker changes/min, 53% single-observation match verdicts) and the
  Demo is a long-turn walkthrough (1800 ms, 25.6%, 2.4/min, 24%). That half is a
  LUM-0103 recurrence, not this ticket.
- 2026-07-28 — **Retracted mid-investigation, recorded so it is not repeated:** a
  first pass filtered the rotated log by time-of-day only and concluded "Sentrana
  restarted 3× mid-meeting, library shrank 23→16". Those lines belong to Sentrana
  **07/21**. Corrected: on 07/28 both meetings had exactly one engine init, 23
  voices seeded, floor 0.55 (single-obs 0.60), cadence 4000 ms, identity source
  LOCAL.
- 2026-07-28 — Ruled out with evidence rather than assumption: meeting length
  (Sentrana is half as long and worse — anti-correlated); enrollment (both seeded
  23); vendor/language/build (both `live_soniox`, 100% `en`, same day); and
  caption lag (Demo median 56.5 s vs Sentrana 4.9 s — strongly *anti*-correlated,
  so the LUM-0090 latency defect is **not** the driver of null attribution).
- 2026-07-28 — Not observable offline: per-turn embeddings and the acoustic
  timeline (schema-v3 carries one `speaker_id` per row and nothing below it);
  cluster→human mapping; true crosstalk (both documents show 0 overlapping segment
  pairs, but that is Soniox serialising a token stream, not evidence of no
  overlap). NULL segments' `lexical_evidence` carries degenerate 60 ms spans, so
  the persisted duration understates them — the "short" claim is directionally
  safe but its magnitude is not measurable from the document.
