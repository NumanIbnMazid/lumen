# LUM-0221 — ElevenLabs rows with no speaker are rendered as somebody

**Status:** In Review
**Landed:** commit 13dee29a79cc271460695cb0e40c3cd2bf8cda77
**Issue:** #283
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-12
**Updated:** 2026-09-26
**Related:** LUM-0206 (a new speaker's opening words stay unknown — same short-evidence-window
family), LUM-0161 (short rows can inherit the wrong acoustic speaker), LUM-0103 (sparse-observation
speaker over-detection — reading (b) below sits under this), LUM-0154 (unknown-speaker dominates the
saved transcript — the opposite-looking symptom this ticket's evidence contradicts: these rows are not
piling up as Unknown, they are vanishing into someone else)

## Problem

Measured directly on `.qa-fixtures/live-sequence/elevenlabs-meeting-rows.json` and
`elevenlabs-meeting-speakers.json` — the capture the row-truth (`meetingRowTruth.test.ts`) and
caption-quality (`meetingCaptionQuality.test.ts`) scorers both read:

- **501 frames**, **6,031 row-renders** total.
- **2,433 of those row-renders carry a null `speaker_id`** (verified by direct count against the
  capture file, not only the figure already recorded in commit `fab9aa4`'s message, which matches).
- **Every roster entry** in `elevenlabs-meeting-speakers.json` — all 4 — is at `match_source:
  "unknown"`. Not one is `provisional`.

Yet **none** of those 2,433 null-speaker rows survives rendering as "Unknown speaker." They inherit a
neighbouring row's identity instead — the same shape as the already-documented row-truth failure at
84.0–84.4 s, where words belonging to one participant render as "Speaker 1" under a cluster whose
own majority is a different participant. `speakerCaptionName`
(`apps/desktop/src/lib/speakerDisplay.ts:300`) returns an explicit unattributed label for a bare null
speaker id passed to it directly, so whatever assigns these 2,433 rows a name is happening upstream of
that function, in how finals get grouped into rows before a label is ever chosen.

This is corroborated by the existing `meetingCaptionQuality.test.ts:588`
(`'has a capture that can express an unpromoted speaker'`) capability guard, which **fails red for
ElevenLabs on this same capture** — `no frame in this capture carries a provisional cluster, so the
dwell test below cannot see the promotion gate at all`. The dwell test the guard protects
(`does not leave a row reading "Unknown speaker"`) currently reports 0 ms of Unknown-speaker dwell for
ElevenLabs, and that pass is vacuous: with zero provisional clusters ever appearing, there is nothing
for the dwell measurement to see, so "untested" and "no defect" render identically from outside the
guard.

## User impact

A reader trusts the name on a transcript row. If a row whose words genuinely have no attributed
speaker instead renders under a real participant's name or number, that reader believes something a
different person said belongs to somebody else — a wrong attribution, not merely a missing one, and it
propagates into anything that reads the row's speaker label (paragraph grouping, recap, search,
citations).

## Two readings — not distinguished by anything measured so far

**(a) Instrumentation/fixture gap.** The registered ElevenLabs capture may simply be incapable of
expressing an unpromoted speaker — zero provisional clusters appear across all 501 frames regardless of
what the engine actually does internally. If so, the capability guard is correctly refusing to let the
vacuous 0 ms dwell pass count as evidence, but the capture itself needs to be regenerated or replaced
before any scorer reading it can measure this vendor's real behaviour at all.

**(b) Genuine under-clustering.** ElevenLabs' engine output may really collapse distinct people into
fewer, larger clusters than exist in the room, so short or sparse turns never mint their own
provisional cluster in the first place — consistent with LUM-0103 (sparse-observation speaker
over-detection) and the general pattern in LUM-0161 (short rows inheriting the wrong acoustic speaker).
Under this reading, the missing provisional clusters are a symptom of real under-clustering, not an
artifact of how the capture was taken.

Nothing measured so far distinguishes these. Both are consistent with every number above.

**This ticket intentionally does not propose a fix.** It states the evidence and the two readings so
the next step is deciding which one holds, not guessing at a repair for the wrong cause.

## Scope

### In scope

- Determining which of the two readings above explains the capture (or that both contribute).
- Making the capability guard measurable for ElevenLabs — i.e., getting at least one frame in the
  registered ElevenLabs capture (or a replacement) to carry a provisional cluster, whatever that
  requires once the reading above is known.
- Confirming, once a mechanism is known, whether a null-speaker row's identity is being assigned by
  row-grouping logic (`apps/desktop/src/lib/transcriptTurns.ts`) rather than by
  `speakerCaptionName`/`buildSpeakerNameMap` directly.

### Out of scope

- Any fix to the row-grouping, clustering, or promotion-gate logic — this ticket is diagnosis only;
  a repair belongs in a follow-up ticket once the reading is settled.
- Speechmatics and Soniox — this ticket is scoped to the ElevenLabs-specific absence of any provisional
  cluster in the capture; the general "wrong name over words" / "absorbed interjection" row-truth
  failure categories on the other two vendors are already tracked in this run's diagnosis and are not
  duplicated here.

## Implementation plan (diagnostic — no fix proposed)

1. Re-run the ElevenLabs meeting capture procedure (the one that produced `elevenlabs-meeting-rows.json`
   / `elevenlabs-meeting-speakers.json`) against a fixture with a known, labelled speaker count and
   short/sparse turns, and check whether ElevenLabs ever mints a provisional cluster under any condition
   — or whether the capture format is structurally unable to record one.
2. Cross-reference against Speechmatics/Soniox captures on directly comparable audio (this run's own
   diagnosis already shows both carrying provisional clusters and the caption-quality dwell defect live
   on the same fixture family). If ElevenLabs alone never produces a provisional cluster on audio where
   the other two vendors do, that weighs toward reading (a). If ElevenLabs also fails to separate
   speakers the other two vendors separate, that weighs toward reading (b).
3. Trace a null-`speaker_id` final from ingestion through to its rendered row —
   `apps/desktop/src/lib/transcriptTurns.ts` (row grouping/opening), `meetingRowTruth.test.ts`'s
   row-truth-vs-cluster-truth construction (`rowWords` counts every final in a row, `clusterWords`
   counts only finals carrying that cluster id) — to confirm exactly which step assigns the row a
   neighbour's identity instead of the explicit "unattributed" label `speakerCaptionName` already
   returns for a bare null id.
4. Record the finding. Only then scope a fix in a follow-up ticket.

## Acceptance criteria

- [ ] No row with no attributed speaker renders under a named or numbered speaker label ("Speaker N" or
  a real name) — it either renders an explicit unattributed/unknown label, or its words are folded into
  a turn whose finals it genuinely belongs to (not merely the nearest row).
- [ ] The registered ElevenLabs meeting capture (or a refreshed one) contains at least one frame with a
  provisional cluster, so `meetingCaptionQuality.test.ts`'s `'has a capture that can express an
  unpromoted speaker'` guard passes and the dwell test below it becomes a live measurement for
  ElevenLabs instead of a vacuous pass.
- [ ] Which of the two readings above explains the capture is determined and recorded, with evidence,
  before a repair is scoped.

## Verification

- `pnpm --filter @lumen/desktop test -- --run meetingCaptionQuality`
- `pnpm --filter @lumen/desktop test -- --run meetingRowTruth`
- A freshly captured or re-scored `.qa-fixtures/live-sequence/elevenlabs-meeting-*` pair, read the same
  way this ticket's evidence was measured.

## Risks / edge cases

A repair aimed only at "never show a wrong name" (for example, always falling back to an explicit
unattributed label whenever a row's evidence is thin) could satisfy the letter of the first acceptance
criterion while leaving reading (a) or (b) — whichever is actually true — unaddressed, and could make
ElevenLabs meetings look worse (more visibly "Unknown speaker") than Speechmatics/Soniox for reasons
that have nothing to do with the underlying defect. Whoever scopes the follow-up fix should confirm
which reading holds first.

## Owner review / decision

Needed: which reading holds (or both), and whether refreshing or replacing the registered ElevenLabs
capture fixture belongs in the eventual fix ticket or a separate fixture-registry ticket.

## Notes / updates

- 2026-08-12 — Filed from direct measurement of the registered capture files plus the existing
  `meetingCaptionQuality.test.ts` capability guard, which independently confirms the capture carries
  zero provisional clusters. Two readings recorded, neither picked.
- 2026-08-12 — Capability discovery: this is a diagnosis-only ticket: no fix is proposed, so no
  implementation skill was selected. Once the reading is determined, the follow-up fix ticket should
  re-run capability discovery against the repair it actually needs.

## 2026-08-12 — the under-clustering reading now has evidence

The ticket recorded two readings and deliberately picked neither: an instrumentation gap, or genuine
under-clustering. The free capture-replay lane (`b188600`) measured it.

Replaying each vendor's already-captured finals through today's engine, on the same registered AMI
slice, which has **four** participants:

| vendor | finals recovered | speakers produced |
| --- | --- | --- |
| speechmatics | 264 | **4** |
| soniox | 59 | **4** |
| elevenlabs | 32 | **3** |

Same audio, same engine, same clip. Speechmatics and Soniox both resolve four people; ElevenLabs
resolves three. That is **under-clustering**, and it is not an instrumentation gap — the instrument
is identical across all three rows of that table.

Note also the finals column: 264 / 59 / 32 from the same two minutes. ElevenLabs commits roughly an
eighth as many finals as Speechmatics, so the engine gets far fewer, longer segments to attribute,
which is a plausible mechanism for collapsing two participants into one.

Reproduce in about five seconds, no vendor key and no network:

```bash
LUMEN_MEETING_CAPTURE_VENDOR=elevenlabs \
LUMEN_MEETING_CAPTURE_SOURCE_ROWS="$PWD/.qa-fixtures/live-sequence/elevenlabs-meeting-rows.json" \
LUMEN_MEETING_CAPTURE_OUT_DIR=/tmp/out \
cargo nextest run --manifest-path apps/desktop/src-tauri/Cargo.toml \
  --run-ignored all -E 'test(meeting_evidence_capture_replay)' --no-capture
```

## Board sync — 2026-09-26

In Review: the live redesign (LUM-0287, PR #427, commit 13dee29a) replaces the mechanism this ticket describes. Needs one re-measurement on the new path (and, for LUM-0265, the owner's confirmation that the accepted regression is resolved) before Done. The ticket's own diagnosis already found the cause is under-clustering (ElevenLabs collapsing 4 real speakers into 3); the row-anchored pass (landed for saved, extended to live by the pending redesign) fixes exactly that by embedding each row's own audio instead of trusting the vendor's collapsed clusters
