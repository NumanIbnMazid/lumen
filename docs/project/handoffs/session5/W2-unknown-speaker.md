
---

# W2 — "a lot transcription lines getting Unknown Speaker" (session 5)

Agent: `speaker-identity-engineer`. Owner DB copied **read-only**
(`sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup <scratch>/lumen-copy.db"`);
mtime verified unchanged before and after (`1785256387`, 66 162 688 bytes). All
queries ran against the copy. No git state-changing command was run.

## 0. HEADLINE — the complaint is ~2.7x bigger than the record says

The prior round measured the unattributed population at the **segment** level
(`143/1002 = 14.27%` and `148/459 = 32.24%`). That is not what the user sees.
`LiveTranscript` renders **grouped sentences**, not segments
(`lib/transcript.ts::groupIntoSentences`, called at `LiveTranscript.tsx:319-337`),
and grouping is speaker-keyed: it merges *attributed* rows ~7:1 but *unknown* rows
only ~2:1, because an unknown row is almost always isolated between two attributed
turns.

Measured through the real render path (`groupIntoSentences` +
`useSpeakers` map + `speakerDisplay.ts::speakerCaptionName`):

| meeting | on-screen lines | lines reading **"Unknown speaker"** | % of lines | seconds |
|---|---:|---:|---:|---:|
| `a6ee2513` AI Demo | 190 | **73** | **38.42%** | 96.3 |
| `0e2e0bee` Sentrana | 191 | **88** | **46.07%** | 87.2 |

**Nearly half the visible lines of the Sentrana meeting read "Unknown speaker".**
Quote 38.4% / 46.1% for the user-visible defect; 14.3% / 32.2% is a segment-level
figure and understates it. (Both are correct measurements of different quantities.)

Composition of those lines:

| meeting | unknown lines | from `speaker_id IS NULL` | from a `provisional` cluster |
|---|---:|---:|---:|
| `a6ee2513` | 73 | **53 (73%)** | 20 (27%) |
| `0e2e0bee` | 88 | **64 (73%)** | 24 (27%) |

So **73% of the owner's "Unknown speaker" lines carry no speaker id at all** and are
untouchable by any display-side policy. Only 27% are the provisional population the
recorded hypothesis targets.

## 1. The recorded hypothesis is REJECTED on tier-1 evidence

Hypothesis under test (from `agent-findings-2026-07-28.md`): *post-meeting, render
provisional-but-evidence-bearing clusters as `Speaker N`.*

**Decisive argument, from the owner's own data, no acoustics needed.** Both meetings
have **4 real speakers** (given). The visible label set already covers all of them:

- `a6ee2513`: **4 of 4** real speakers are named — Everett (`A1`), Ariful (`A3`),
  Numan (`A27`), Zawad (`A44`), all `match_source='voice_library'`.
- `0e2e0bee`: 3 named — Abheek (`A8`), Imran (`A7`), Numan (`A4`) — **plus** `A15`
  (`match_source='unknown'`, already rendered "Speaker 4"). 4 visible voices.

Therefore **every one of the 14 + 16 provisional clusters is necessarily a fragment
of an already-visible speaker** (or noise). Promoting any of them to `Speaker N`
splits a real speaker across two visible labels — the exact regression the brief
calls "worse than Unknown". This is not inference from cluster counts; it follows
from *real speakers = visible labels*.

Corroborating profile (line-level, computed over the real rows):

| meeting | cohort | speech per cluster | temporal span |
|---|---|---|---|
| `a6ee2513` | named participants | 80.2 – 894.1 s | 3.7 – 99.5% of meeting |
| `a6ee2513` | provisional clusters | **0.8 – 6.3 s** | mostly 0.1 – 0.2% |
| `0e2e0bee` | named participants | 1.9 – 452.5 s | 0.2 – 97.8% |
| `0e2e0bee` | provisional clusters | **0.5 – 5.9 s** | mostly 0.1 – 0.4% |

The largest provisional cluster in either meeting holds **6.3 s** of speech; the
briefest *real* participant (Zawad) holds **80.2 s**. Every provisional cluster's
immediate neighbours are the named speakers (`Everett`, `Ariful` / `Abheek`,
`Imran`) — consistent with the corpus finding already in the handoff that on AMI
"the engine mapped exactly 4 clusters onto the 4 real speakers; 12-16 extra clusters
are fragments."

**Threshold sweep** (reported for every convention, per method rule 3). `unknown
lines / total lines` and the distinct-label count the user would see:

| policy | `a6ee2513` unknown lines | distinct labels | `0e2e0bee` unknown lines | distinct labels |
|---|---:|---:|---:|---:|
| today (hide all provisional) | 73 / 190 | 7 | 88 / 191 | 5 |
| promote ALL provisional | 53 / 190 | **21** | 64 / 191 | **21** |
| promote ≥ 600 ms | 56 / 190 | 18 | 75 / 191 | 14 |
| promote ≥ 1200 ms (engine embed floor) | 60 / 190 | 16 | 78 / 191 | 12 |
| promote ≥ 2000 ms | 64 / 190 | 12 | 82 / 191 | 9 |
| promote ≥ 3000 ms | 67 / 190 | 10 | 83 / 191 | 8 |
| promote ≥ 5000 ms | 71 / 190 | 8 | 88 / 191 | 5 |

Read the two columns together: the only settings that move the count meaningfully
(−27%) are the ones that show **21 speaker labels in a 4-person meeting**. At the
engine's own 1.2 s embed floor the count falls just 17.8% / 11.4% while still adding
9 and 7 phantom participants. **There is no threshold on this data that buys a
meaningful drop without inventing participants.** Note also that once LUM-0146 lands
on new recordings the persisted `speaker` table holds ~53 and ~56 clusters instead of
20, so an unthresholded promotion would show ~50 labels.

## 2. Alternatives considered and rejected — with the measurement that killed each

**(a) Merge fragment clusters that are the same voice.** *Impossible offline.*
The only embedding tables are `voice_profile`, `voice_profile_identifier`,
`voice_profile_negative_embedding` — enrolled profiles only. No per-meeting cluster
centroid is persisted anywhere, and the persisted schema-v3 segment carries exactly
one `speaker_id` and nothing below it. Would need new instrumentation in
`speaker_engine/`.

**(b) Back-fill a row from its temporal neighbours when the same speaker brackets
it.** *Measured and rejected.* Unknown lines with the **same** non-unknown label on
both sides: **15 (26.5 s) of 73** in `a6ee2513`, **18 (11.5 s) of 88** in
`0e2e0bee` — at most 20% of the population. Narrowing to the only sub-case with real
syntactic evidence (previous line grammatically incomplete AND gap ≤ 300 ms, i.e. a
genuinely split turn) leaves **3 lines** in `a6ee2513` and **0** in `0e2e0bee`.
Rejected because: (i) the payoff is ~2% of lines; (ii) a false attribution puts words
in a named person's mouth and propagates into the recap/LLM pipeline, which is
strictly worse than "Unknown"; (iii) the majority of the bracketed set are
backchannels ("Okay.", "Mm-hmm.", "Yeah.") which are typically produced by a
*listener*, so the naive rule is probably wrong more often than right; (iv) project
precedent — the duration-threshold `smooth_speechmatics_boundary_blips` fix was
unit-green and had to be reverted after native replay regressed WER 0.0253 → 0.0823.
(v) It cannot be validated at tier 1 (no timing truth for the owner's meetings).

**(c) Merge consecutive unknown lines into one line.** Would give 73 → 54 and
88 → 61. *Rejected*: it concatenates possibly-different people's words into one
paragraph and destroys per-line correctability (`SpeakerQuickPicker scope='line'`
works on a `[startMs,endMs]` range).

**(d) The rows are duplicate/degenerate vendor artifacts.** *Falsified.* Zero unknown
lines are time-contained inside a neighbour and **zero** overlap a neighbour at all —
the transcript is strictly sequential. Median gap to the previous line is 540 ms
(`a6ee2513`) / 1380 ms (`0e2e0bee`). They are genuine interjections. (21 and 35 of
them carry a degenerate ≤60 ms Soniox stamp, but they sit in real gaps.)

**(e) Raise / remove the post-meeting voice-tag budget.** Kept — see §3. Does **not**
change the "Unknown speaker" count.

## 3. What I found that IS a real defect in my ownership

**LUM-0134's voice tag is silently absent from the saved transcript.**
`LiveTranscript.tsx` passes `voiceTag={liveCaptionVoiceTag(...)}` on the *live*
caption path (`:1043`, `:1200`), but the playback / post-meeting branch builds
`rowProps` (`:1263-1281`) **without a `voiceTag` field at all**.
`TranscriptSentenceRow.tsx:83` therefore renders `markerVoiceTag = null` for every
row. Consequence: once the meeting ends, the 73 and 88 "Unknown speaker" lines lose
the only differentiator the design provides and become completely undifferentiated —
the user cannot tell whether they are one person or twenty, and cannot group them.

Secondary: on the live path the budget is `voiceTagBudget = maxSpeakers` (20,
`LiveTranscript.tsx:1022-1024`). Post-meeting the eligible set is the terminal
persisted set and no flicker is possible, so the budget is pure starvation there
(`useVoiceTags.ts:97` returns `'?'`).

## 4. VERDICT (state plainly)

**The on-screen "Unknown speaker" line count cannot be honestly reduced from the
display layer.** 73% of the population has no speaker id at all, and 100% of the
remaining 27% belongs to clusters that are provably fragments of speakers the user
can already see. Any change that moves the number either invents participants
(§1) or invents attributions (§2b).

**The remedy is engine-side, not UI-side**: these lines are sub-1.2 s backchannels
that `segmentation.rs::push_turn` **discards** below `MIN_TURN_SAMPLES = 19_200`, so
they are never embedded and can never acquire an identity. That is LUM-0103 /
`MIN_TURN_SAMPLES`, and the handoff's standing rule applies — do not lower the floor
without a DER measurement.


## 5. SHIPPED (W2, session 5) — and exactly what it does and does not do

**Defect fixed: the LUM-0134 voice tag was silently absent from the saved
transcript.** `components/LiveTranscript.tsx` passed
`voiceTag={…}` on the live caption path only; the playback / post-meeting branch
built `rowProps` **without a `voiceTag` field at all**, so
`TranscriptSentenceRow.tsx:83` computed `markerVoiceTag = null` for every row.
Once a meeting ended, all 73 / 88 "Unknown speaker" lines became completely
undifferentiated — the user could not tell one unpromoted voice from another,
and could not group them.

Second defect: the tag budget. `voiceTagBudget` was `maxSpeakers` (20)
unconditionally. The owner's persisted `speaker` table holds **exactly 20** rows
per meeting, so post-meeting the resolver had no free slot and returned `'?'`
(`useVoiceTags.ts:97`) for precisely the rows the marker exists to separate.
LUM-0146 raises that table to ~53, making it worse. Now expressed as
`voiceTagBudgetForSurface({ isLiveCapture, configuredMaxSpeakers })`:
**live is unchanged** (so the board's TS3004a `Voice A`–`Voice BC` live
observation is untouched); a finished meeting is unbudgeted because its speaker
set is terminal and nothing can flicker.

Also extracted `buildSpeakerNameMap` out of `useSpeakers`'s `useMemo` (behaviour
identical) so the tier-1 harness replays the owner's rows through the **actual**
production function rather than a copy of it.

### Measured effect, tier 1, per meeting

| meeting | on-screen lines | "Unknown speaker" lines BEFORE | AFTER | seconds before → after |
|---|---:|---:|---:|---|
| `a6ee2513` | 190 | **73** | **73** | 96.3 → 96.3 |
| `0e2e0bee` | 191 | **88** | **88** | 87.2 → 87.2 |

**The count does not move. Say this plainly to the owner.** The shipped change is
not a relabelling and was never going to move it. What it moves is column (a):

| meeting | (a) lines that gain a stable, groupable, correctable marker | (b) lines that merely kept the sentinel |
|---|---:|---:|
| `a6ee2513` | **20** (the whole provisional subset) | 53 (NULL id — nothing to key a marker on) |
| `0e2e0bee` | **24** (the whole provisional subset) | 64 |

Distinct visible labels are **unchanged**: 7 and 5. No real speaker is split
across two labels — asserted in the harness. `meeting_visible_speaker_count_sql`
is unaffected (the non-provisional projection is byte-identical, 6 and 4 rows).
No named / manual / `voice_library` identity can reach the sentinel — asserted
over every row of both real meetings.

## 6. Evidence and gates (read from summary lines, never exit codes)

- **Tier 1** — `apps/desktop/src/lib/ownerMeetingUnknownSpeaker.test.ts`, 13
  tests, replaying the owner's real rows through `groupIntoSentences` +
  `buildSpeakerNameMap` + `speakerCaptionName` + `voiceTagForSpeaker`.
  Fixture `lib/__fixtures__/ownerMeetingSpeakerShape.json` is a privacy-safe
  projection: real timings, real speaker topology, real `match_source`, real
  `created_at`; transcript text replaced by filler of the same length and same
  sentence-final punctuation class (all `groupIntoSentences` reads); names
  replaced by positional placeholders. Asserted leak-free against every real
  first name.
- **Cross-check** — an independent Python replica of the grouping + label rules
  produced identical counts (190/73/96.3 and 191/88/87.2). Two implementations,
  same numbers.
- `npx vitest run` (apps/desktop) → **`Tests  960 passed | 1 skipped (961)`**, 0 failed,
  across `Test Files  108 passed | 1 skipped (109)`. An earlier run mid-task showed
  `1 failed` in `SessionRecapTab.interaction.test.tsx`; **causation excluded**
  (`SessionRecapTab.tsx` and its test are both in another agent's uncommitted
  working set, and that component imports none of `LiveTranscript`, `useSpeakers`,
  `useVoiceTags` or `speakerDisplay`), and it is green again.
- `npx tsc --noEmit` (apps/desktop) → clean. Repo-wide `pnpm typecheck` fails
  only at `apps/api/src/providers/llm.ts(167,9)` (`finishReason` vs
  `exactOptionalPropertyTypes`) — another agent's in-flight work; I touched
  nothing in `apps/api`.
- Owner DB never opened read-write; mtime `1785256387`, size `66162688`
  identical before and after.

## 7. What I could NOT verify, and what would settle it

- **No live app run.** The marker is fixture- and unit-verified only. Opening the
  owner's two meetings in a rebuilt binary and screenshotting the Transcript tab
  would settle it.
- **Whether any provisional fragment is acoustically the same voice as a named
  speaker.** Not observable offline — no per-meeting cluster centroid is
  persisted. Settled only by instrumenting `speaker_engine/` to dump per-turn
  embeddings, then measuring inter-cluster cosine against the named clusters.
  This is the measurement that would let fragments be *merged into* real
  speakers, which is the only change that both drops the count and increases
  truth.
- **Whether a neighbour back-fill would be right or wrong.** Needs timing truth
  the owner's meetings do not have. Settleable at tier 2: replay AMI (word-truth
  fixtures already exist at `.qa-fixtures/generated/ami-*.word-truth.json`)
  through the engine, take the rows it leaves unattributed, and measure how often
  "bracketed by the same speaker" names the true speaker. I did not do this — it
  needs a native replay harness outside this ticket's file ownership, and the
  measured payoff ceiling (3 and 0 lines under the strict predicate) does not
  justify it.
- **Post-LUM-0146 behaviour.** Which cluster each of the 33 / 36 recovered rows
  rejoins is unknowable offline (the ids are gone), so I cannot say whether any
  cluster would then cross a participant threshold. The harness is written so
  re-running it after LUM-0146 lands on real data answers this in one command.

### Note on the decrypted real audio offered mid-task

The orchestrator surfaced decrypted WAVs for both meetings during this task. I
did **not** use them, deliberately: every remaining lever is a *clustering*
change inside `speaker_engine/` / `live_transcript_buffer.rs`, which is outside
this ticket's file ownership, and the audio cannot supply speaker *truth* — only
a hand-labelled or externally-diarized reference could, and neither exists for
these meetings. The audio is the right input for the LUM-0103 engine work, and
the embedding-dump experiment in §7 is the one it unblocks.
