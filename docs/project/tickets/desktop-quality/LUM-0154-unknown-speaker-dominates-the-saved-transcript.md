# LUM-0154 — "Unknown speaker" is 38–46% of the saved transcript, and the display cannot fix it

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-29  
**Updated:** 2026-07-29  
**Issue:** #195
**Related:** LUM-0103, LUM-0128, LUM-0129, LUM-0134, LUM-0146

## Problem

The owner's verbatim complaint is *"a lot transcription lines getting Unknown
Speaker"*. Every figure recorded for this defect so far has been a **segment**
count. The user does not read segments — `LiveTranscript` renders **grouped
sentences** (`lib/transcript.ts::groupIntoSentences`, called at
`LiveTranscript.tsx:319-337`), and grouping is speaker-keyed, so it merges
*attributed* rows ~7:1 while merging *unknown* rows only ~2:1. The on-screen
defect is therefore ~2.7× larger than the record says.

Measured through the real render path (`groupIntoSentences` +
`useSpeakers.buildSpeakerNameMap` + `speakerDisplay.speakerCaptionName`) on the
owner's two real meetings:

| meeting | on-screen lines | lines reading "Unknown speaker" | % | seconds |
| --- | ---: | ---: | ---: | ---: |
| `a6ee2513` AI Assistant Demo Review | 190 | **73** | **38.42%** | 96.3 |
| `0e2e0bee` Sentrana 07/28 | 191 | **88** | **46.07%** | 87.2 |

Nearly half the visible lines of the standup read "Unknown speaker". Quote
38.4% / 46.1% for the user-visible defect; **14.3% / 32.2% is a segment-level
figure and understates it** (both are correct measurements of different
quantities).

Composition — and the reason this is not a UI ticket:

| meeting | unknown lines | from `speaker_id IS NULL` | from a `provisional` cluster |
| --- | ---: | ---: | ---: |
| `a6ee2513` | 73 | **53 (73%)** | 20 (27%) |
| `0e2e0bee` | 88 | **64 (73%)** | 24 (27%) |

**73% of the lines carry no speaker id at all.** No display policy can reach
them. They are the sub-1.2 s backchannels ("Okay.", "Mm-hmm.", "Yeah.") that
`segmentation.rs::push_turn` **discards** below `MIN_TURN_SAMPLES = 19_200`, so
they are never embedded and can never acquire an identity.

## Goals

- Record the true, user-visible size of the defect and a reproducible harness
  for it.
- Stop the saved transcript being *less* legible than the live one.
- Route the remaining 73% to the layer that can actually fix it.

## Non-goals

- Numbering provisional clusters as `Speaker N` — tested and **rejected**, see
  below.
- Guessing a speaker from temporal neighbours — tested and **rejected**.
- Lowering `MIN_TURN_SAMPLES` or the match floor without a DER measurement
  (LUM-0103 owns that, and the standing rule applies).

## Scope

### In scope

- `hooks/useSpeakers.ts`, `hooks/useVoiceTags.ts`, `components/LiveTranscript.tsx`,
  `lib/speakerDisplay.ts` and their tests.
- A tier-1 harness fixture under `lib/__fixtures__/`.

### Out of scope

- `speaker_engine/`, `live_transcript_buffer.rs`, `segmentation.rs` — the actual
  remedy lives there and belongs to LUM-0103.
- `pages/SessionDetail.tsx` and `SpeakerManagementPanel.tsx`.

## Implementation plan

**Shipped here (display, honest, partial).** Restore the LUM-0134 voice tag on
the saved-transcript path. `LiveTranscript.tsx` passed
`voiceTag={transcriptVoiceTag(...)}` on the *live* caption path only; the
playback/post-meeting branch built `rowProps` **without a `voiceTag` field at
all**, so `TranscriptSentenceRow.tsx:83` rendered `markerVoiceTag = null` and
every "Unknown speaker" line lost its only differentiator the moment the meeting
ended. Also removed the tag budget post-meeting
(`useVoiceTags.voiceTagBudgetForSurface`): the persisted `speaker` table already
holds exactly 20 rows per meeting against a budget of 20 — LUM-0146 raises that
to ~53 — so the resolver returned `'?'` for precisely the rows the marker
exists to separate. **The live budget is unchanged**, so the TS3004a
`Voice A`–`Voice BC` live observation on the board is untouched.

**Rejected — `Speaker N` for evidence-bearing provisional clusters** (the
hypothesis recorded in the session-4 findings). Decisive on the owner's own
data, no acoustics needed: both meetings have **4 real speakers**, and the
visible label set already covers all of them — `a6ee2513` has **4 of 4 named**
(Everett, Ariful, Numan, Zawad, all `voice_library`); `0e2e0bee` has 3 named
plus `A15` (`match_source='unknown'`, already rendered "Speaker 4"). Every one
of the 14 + 16 provisional clusters is therefore necessarily a **fragment of an
already-visible speaker**, so numbering one can only split a real person across
two visible labels. Corroborated by size: the largest provisional cluster holds
**6.3 s** of speech against **80.2 s** for the briefest real participant, every
provisional cluster's neighbours are exclusively the named speakers, and the AMI
finding already in the handoff says all extra clusters were fragments.

Threshold sweep, every convention side by side (unknown lines / distinct labels
the user would see):

| policy | `a6ee2513` | labels | `0e2e0bee` | labels |
| --- | ---: | ---: | ---: | ---: |
| today | 73 / 190 | 7 | 88 / 191 | 5 |
| promote ALL provisional | 53 | **21** | 64 | **21** |
| ≥ 600 ms | 56 | 18 | 75 | 14 |
| ≥ 1200 ms (engine embed floor) | 60 | 16 | 78 | 12 |
| ≥ 2000 ms | 64 | 12 | 82 | 9 |
| ≥ 3000 ms | 67 | 10 | 83 | 8 |
| ≥ 5000 ms | 71 | 8 | 88 | 5 |

The only settings that move the count meaningfully show **21 speaker labels in a
4-person meeting**. There is no threshold on this data that buys a meaningful
drop without inventing participants. Once LUM-0146 lands the persisted table
holds ~53 clusters, so an unthresholded promotion would show ~50 labels.

**Rejected — neighbour back-fill.** Unknown lines bracketed by the *same*
non-unknown label on both sides: 15 of 73 and 18 of 88 (≤20%). Narrowing to the
only sub-case with real syntactic evidence (previous line grammatically
incomplete AND gap ≤ 300 ms — a genuinely split turn) leaves **3 lines** and
**0 lines**. Rejected: the payoff is ~2% of lines; a false attribution puts words
in a named person's mouth and propagates into the recap/LLM pipeline, which is
worse than "Unknown"; most of the bracketed set are backchannels, typically
produced by a *listener*, so the naive rule is probably wrong more often than
right; and it cannot be validated at tier 1. Precedent:
`smooth_speechmatics_boundary_blips` was unit-green and had to be reverted after
native replay regressed WER 0.0253 → 0.0823.

**Rejected — merge fragment clusters that are the same voice.** Impossible
offline: the only embedding tables are `voice_profile`,
`voice_profile_identifier`, `voice_profile_negative_embedding` (enrolled
profiles). No per-meeting cluster centroid is persisted, and schema-v3 carries
one `speaker_id` per row and nothing below it.

**Rejected — merge consecutive unknown lines.** Would give 73 → 54 and 88 → 61,
but concatenates possibly-different people's words into one paragraph and
destroys per-line correctability (`SpeakerQuickPicker scope='line'` works on a
`[startMs,endMs]` range).

**The actual remedy is engine-side and is NOT in this ticket**: 73% of the
population is sub-floor rows that `push_turn` discards. That is LUM-0103.

## Acceptance criteria

- [x] The user-visible figure is measured through the real render path, not a
      SQL proxy, and is reproducible: 73/190 (96.3 s) and 88/191 (87.2 s).
- [x] The recorded `Speaker N` hypothesis is tested against the owner's real
      data and its label cost measured (7 → 21 and 5 → 21 labels).
- [x] Every "Unknown speaker" line in the saved transcript that owns a cluster
      carries a stable, groupable per-cluster marker — measured **20 of 73**
      (`a6ee2513`) and **24 of 88** (`0e2e0bee`), i.e. the whole provisional
      subset. `voiceTagForSpeaker` returns null for a NULL id, so the remaining
      53 and 64 lines stay wholly undifferentiated. **This is a partial fix.**
- [x] No named / manual / `voice_library` identity is demoted to the sentinel
      (asserted over both real meetings).
- [x] `meeting_visible_speaker_count_sql` (`db/mod.rs:890-906`) is unaffected —
      the non-provisional projection is byte-identical (6 and 4 rows).
- [x] No real speaker is split across two visible labels under the shipped
      policy.
- [ ] **The on-screen "Unknown speaker" line count drops.** NOT MET, and not
      achievable from the display — see Problem. 73 and 88 before, **73 and 88
      after**. Owned by LUM-0103.
- [ ] Verified in the running app with the owner's meetings open (the marker is
      unit- and fixture-verified only; no live app run was performed).

## Verification

- [x] Tier 1 — the owner's real `speaker` and `transcript_segment` rows for both
      meetings, copied read-only
      (`sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup …"`; owner DB mtime
      verified unchanged), replayed through the production functions in
      `lib/ownerMeetingUnknownSpeaker.test.ts` (13 tests). The fixture is a
      privacy-safe projection: real timings, real speaker topology, real
      `match_source`, real `created_at`; text replaced by a filler string of the
      same length and same sentence-final punctuation, names replaced by
      positional placeholders.
- [x] Cross-check: an independent Python replica of `groupIntoSentences` +
      `speakerCaptionName` produced identical counts to the TypeScript harness.
- [x] `npx vitest run` in `apps/desktop` → **`Tests  960 passed | 1 skipped (961)`**,
      **0 failed**, across `Test Files  108 passed | 1 skipped (109)`. (An earlier
      run in this session showed one failure in
      `SessionRecapTab.interaction.test.tsx` — another agent's in-flight work,
      causation excluded because `SessionRecapTab.tsx` imports none of the modules
      changed here; it is green again.)
- [x] `npx tsc --noEmit` in `apps/desktop` → clean. Repo-wide `pnpm typecheck`
      fails only in `apps/api/src/providers/llm.ts` (`finishReason` /
      `exactOptionalPropertyTypes`), another agent's in-flight work.
- [ ] Not attempted: native replay of the owner's decrypted audio through the
      speaker engine. It would settle the clustering question but not any
      display question, and every clustering lever is outside this ticket's
      scope.

## Risks / edge cases

- Post-meeting the tag alphabet is unbounded, so a pathological meeting with
  >26 persisted clusters shows two-letter tags (`AA`, `AB`). `voiceTagLabel` is
  explicitly spreadsheet-style for this reason, and the alternative it replaces
  was `'?'` for every row — strictly less informative.
- The marker only appears on rows whose label is the shared sentinel
  (`TranscriptSentenceRow.tsx:83`), so named rows cannot be affected.

## Notes / updates

- 2026-07-29 — **LUM-0146 must NOT be closed as "owner-visible fixed."** It is a
  genuine data-integrity fix (33 and 36 rows recovered, carrying 80.6% and 82.4%
  of all null-speaker audio) but the user-visible "Unknown speaker" population is
  **identical before and after** it, because `provisional` and `NULL` render the
  same string. Confirmed again here at line level.
- 2026-07-29 — The 27% provisional subset and the 73% NULL subset are different
  defects with different owners. Do not let a single "Unknown speaker" number
  hide that split again.
- 2026-07-29 — Not measurable offline (do not re-attempt without new
  instrumentation): which real person each provisional fragment belongs to; the
  per-turn acoustic timeline; and — after LUM-0146 lands — which cluster each
  recovered row rejoins, which is what would decide whether any cluster crosses a
  participant threshold.

## 2026-07-29 — the engine-side remedy was measured; it is not where the count is

W2 handed this to the engine ("these lines are sub-1.2 s backchannels that
`segmentation.rs::push_turn` discards"). That was measured directly by
instrumenting the acoustic timeline (`speaker_engine/subfloor_probe.rs`, new)
and replaying both real meetings through the exact production seam. Full
evidence: `docs/project/handoffs/session5/W8-subfloor-turns.md`; ticket-level
detail in LUM-0103.

**The `MIN_TURN_SAMPLES` floor accounts for 15% / 27% of the no-`speaker_id`
lines, not the majority.** The composition is:

| cause | `a6ee2513` (53) | `0e2e0bee` (64) | owner |
| --- | ---: | ---: | --- |
| a kept acoustic run existed; row still NULL | 21 (40%) | 16 (25%) | **LUM-0146** |
| sub-floor discard | 8 (15%) | 17 (27%) | LUM-0103 — measured, fix not worth its risk |
| overlap (popcount ≥ 2) | 9 (17%) | 4 (6%) | LUM-0068 |
| pyannote silence | 15 (28%) | 27 (42%) | **degenerate vendor timestamps** |

**The single largest population is degenerate vendor timestamps:** 70/97 and
74/94 NULL rows are ≤250 ms finals, and **37/73 and 57/88 of the "Unknown
speaker" lines are made entirely of such rows**.

> ### ⚠ CORRECTED 2026-07-29 (session 6) — the paragraph that used to sit here was wrong
>
> It read: *"…whose audio at the persisted timestamp is silent (median RMS
> ≈0.0005, below the embedder's own gate) … For those, **'Unknown speaker' is
> the correct rendering** — the words are real, the timestamps are not, and no
> acoustic method can name the speaker."* **Do not re-quote that.**
>
> The ≈0.0005 median came from the **15 and 27 lines already bucketed as
> pyannote-silence**, and was then generalised to the **70 and 74** row-level
> population — a set 4.7× and 2.7× larger. Re-measured tier-1 against the
> owner's own audio, with the clock re-derived from acoustic energy alone
> (+20 ms / −40 ms, i.e. 0 within one 60 ms decoder frame), the 48 kHz source
> cross-checked against the 16 kHz conversion (identical to 4 dp), and the result
> held across five span conventions, a −60→−30 dBFS sweep, peak-amplitude
> instead of RMS, and ±120 ms of clock offset:
>
> | | `a6ee2513` | `0e2e0bee` | both |
> | --- | ---: | ---: | ---: |
> | degenerate ≤250 ms NULL rows | 70 | 74 | 144 |
> | below the 0.0018 embedder gate (silent) | 26 (37%) | 45 (61%) | **71 (49%)** |
> | **over audible audio at their own timestamp** | 44 (63%) | 29 (39%) | **73 (51%)** |
>
> (strictest own-span convention; the `[s, e+60]` convention gives 83/144 audible.)
>
> **But the opposite overstatement is equally wrong.** Against a null model of
> 20 000 random windows of the same duration mix from the same recording, these
> rows are **23 and 35 points enriched for silence**, with median energy **3× and
> 70× below** a random window (random audible 86.6% / 74.3%; inside a normal
> attributed row 90.9% / 94.8%; degenerate NULL 62.9% / 39.2%).
>
> **Correct form of the claim:** the population is strongly enriched for silence
> but is **not majority-silent**; roughly half sits over audible but unusually
> quiet audio, and **the two meetings disagree (63% vs 39% audible) and must
> never be averaged silently.** Neither "Unknown is correct" nor "these are
> recoverable" may be asserted of the population as a whole.
>
> Evidence: `handoffs/session6/W12-degenerate-attribution.md` §1, and the
> orchestrator's re-derivation + amendment in `handoffs/agent-findings-2026-07-28.md`
> under **SESSION 6**.

**Do not accept a fix that lowers the count by inference.** Widening the
acoustic query around a degenerate final removes 19 and 34 lines (−26% / −39%)
and is **0–16% correct** against AMI truth (control 87.5–93.8%), because short
utterances are backchannels produced by listeners rather than by the speaker
holding the floor. The best *safe* engine remedy (pad the sub-floor turn, embed,
attach at ≥0.60 — 87–95% correct at tier 2) is worth **1 and 2 lines** of 73 and
88.

So W2's shipped conclusion stands and is now quantified: **the on-screen count
cannot be honestly reduced from the display layer, and it cannot be honestly
reduced by more than a couple of lines from the acoustic engine either.**

### 2026-07-29 (session 6): both remaining "levers" are now measured, and neither is large

The two levers previously named were LUM-0146 and *upstream timestamp repair*.

**Timestamp repair as specified is a no-op — do not build it.** The specified
remedy was "use LUM-0130's per-word timings to widen the row's span to its own
words' extent". Row `[start_ms, end_ms]` **already equals** `[min(word.start),
max(word.end)]` on **1002/1002** and **459/459** rows; the widening gain is
`p10/p50/p90/max = 0/0/0/0 ms` and it moves **zero** rows. Row span and word
extent are the same quantity by construction (`soniox.rs:1188-1193` and
`:957-975` read the same fields). The degenerate stamp is the **vendor's**:
Soniox stamps on a 60 ms decoder-frame grid and a degenerate row is a decoder
*burst* — the first token gets a real 60 ms frame and every later token is
zero-length pinned to that boundary (6.5% and 13.0% of all tokens are
zero-length; `"Visitor management."`, 19 characters, is stamped 60 ms = 317 cps
against ~12–16 cps human speech). **Side effect worth its own ticket:**
`TranscriptLexicalEvidenceJson.start_ms/end_ms`
(`db/transcript_document.rs:223-226`), documented as retained "for local
calibration and claim-span verification", are **decoder emission frames, not
acoustic word alignment** — any consumer treating them as word alignment is
reading a different quantity.

**How a degenerate row is attributed at all** (the mechanism was previously
unknown): never by embedding — a ≤250 ms row is always below
`MIN_TURN_SAMPLES`. It is attributed **exclusively** by interval lookup against
a *kept* acoustic run in `live_transcript_buffer.rs`
(`local_speaker_evidence:797-814`, predicate `overlap > 0`, so 1 ms of
intersection suffices) or by two-sided textual adjacency at stop
(`finalize_adjacent_unattributed_fragments:1440`). Confirmed in the owner's own
persisted `speaker_update_reason`: 129 + 11 + 3 and 105 + 9 + 0, and **0 from
embedding the row itself, which is impossible.**

**Cause partition of the audible degenerate NULL rows (73 of them):**

| cause | share | reachable by a lookup fix? |
| --- | ---: | --- |
| engine had an owner, id lost at the write (**LUM-0146**) | 19/73 (26%) | already fixed in tree |
| engine had an owner, lookup/ordering miss | 5/73 (7%) | yes, but tiny |
| sub-floor run only (<1.2 s) | 26/73 (36%) | **no** |
| overlap run (popcount ≥ 2) | 20/73 (27%) | **no** |
| silence / none | 3/73 (4%) | no |

**The whole "engine already had an owner" family touches at most ~19% of the
on-screen Unknown lines in either meeting, and roughly three quarters of that is
LUM-0146 — a persistence bug already fixed in the working tree.** The largest
audible causes are overlap (`a6ee2513`) and sub-floor (`0e2e0bee`), neither of
which any lookup can repair. **There is no large remaining lever here**, and the
honest position is that this ticket's count will not drop materially further
without solving overlap separation (LUM-0068, SepFormer oracle already rejected
as too slow) or the vendor's degenerate stamping itself.

Evidence: `handoffs/session6/W12-degenerate-attribution.md` §2,
`handoffs/session5/W10-degenerate-timestamps.md`.
