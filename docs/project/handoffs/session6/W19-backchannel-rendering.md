# W19 — Backchannel rendering (LUM-0161 candidate 3) — ux-reviewer

**Status:** IN PROGRESS (started 2026-07-29)
**Role:** ux-reviewer. Scoping only, no shipped change.
**Brief:** LUM-0161 candidate 3 — "stop rendering a backchannel as a standalone
attributed row". Ruling says candidate 1 (abstention) is the default but costs
+67 / +56 Unknown lines. Candidate 3 may dissolve the trade-off. Measure it.

## Constraints carried in
- Do NOT infer speaker from neighbours (0–16% correct, categorically rejected).
- Report (a) rows repaired, (b) rows attributed, (c) fraction CORRECT — in that order.
- Rendering change only. Underlying row + text must stay persisted/exportable/searchable.
- `--lumen-text-muted` already fails 4.5:1 in all four themes (3.00–3.82:1).
  `--lumen-text-secondary` passes (4.96–9.63:1). Do not propose muted text unmeasured.
- Denominators to reproduce as instrument validation: 73/190 (38.4%) and 88/191 (46.1%)
  Unknown grouped lines.

## Log

### Step 0 — read the ticket
Read `docs/project/tickets/desktop-quality/LUM-0161-*.md` in full. Key facts:
- shipped rule `live_transcript_buffer.rs::local_speaker_evidence:797-814`,
  predicate `overlap > 0`, greatest-overlap, ties→newest.
- AMI truth: 0% @≤250ms (n=9 attributed), 18.6% @≤600ms, 20.7% @≤1200ms,
  control ≥2000ms = 91.1%.
- owner meetings: 129 / 105 degenerate ≤250 ms rows attributed; 78% / 69%
  canonical backchannel text; 95 + 66 = 161 point at a NAMED voice_library identity.
- abstention cost: Unknown grouped lines 73→140 (+67), 88→144 (+56).

Next: build the grouping instrument against `transcript.ts::groupIntoSentences`.

### Step 1 — INSTRUMENT VALIDATED (gate passed)

Built `<scratch>/w19/` as a vitest project that **imports the real production
functions** (`groupIntoSentences`, `buildSpeakerNameMap`, `stableSpeakerOrder`,
`speakerCaptionName`) via a `@desktop/*` alias — a replica cannot drift from
production because there is no replica.

```
a6ee2513: segments=1002 lines=190 unknown=73 (38.4%)
0e2e0bee: segments=459  lines=191 unknown=88 (46.1%)
```

Both published denominators reproduced **exactly**. Instrument:
`<scratch>/w19/{instrument.ts,vitest.w19.config.ts,s1_validate.test.ts}`.

### Step 2 — THE POPULATION IS NOT WHAT THE TICKET ASSUMES

Candidate 3 is worded "stop rendering a backchannel as a **standalone
attributed row**". Measured, that population barely exists:

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| degenerate ≤250 ms attributed rows | 129 | 105 |
| …**merged into a multi-segment line** (not their own line) | **122 (94.6%)** | **95 (90.5%)** |
| …standalone (own line) | 7 | 10 |
| lines carrying a **real person's name** that contain ≥1 degenerate row | **60 / 190** | **46 / 191** |
| (named lines in total) | 108 | 101 |

**Reframing, and it is the most important thing I found:** the wrong name is
almost never *on* a backchannel row. `groupIntoSentences` (`transcript.ts:161`)
concatenates same-speaker adjacent finals, so the mis-attributed `yeah`
disappears **inside a named person's paragraph**. **55.6% and 45.5% of all
named lines are contaminated this way.**

Consequence for the brief's menu of rendering options: **"merge the backchannel
into the adjacent line" is already the shipped behaviour, and it is the
falsehood mechanism.** It must be rejected, not chosen — it is strictly worse
than a standalone wrong row, because a standalone wrong row is at least
inspectable and correctable, while an absorbed one is invisible.

### Step 3 — candidate 3 only has teeth AFTER abstention

Removing the speaker id (candidate 1) *detaches* those rows into their own
NULL-speaker lines: 190→282 and 191→272 lines, Unknown 73→140 and 88→144.
Only then is there a standalone micro-row for candidate 3 to demote.
So candidate 3 is a **complement to** candidate 1, never a replacement.

### Step 4 — the backchannel definition, and why the obvious one is wrong

**Rejected: a semantic backchannel classifier.** Structurally, `yeah.` and
a one-word product noun from the owner's meeting are the *same object* — 1 word, ≤10 letters, terminal punctuation,
60 ms stamp. No duration/token/punctuation rule can separate them, and a word
list will not survive `auto` language detection. Measured, a per-meeting
recurrence gate ("the same normalised micro-type recurs ≥3× in this meeting")
DOES separate them (`yeah` ×63 vs that noun ×2) — but it is **unusable**:

- it is meeting-global state, so it is **not derivable in the Pulse webview**,
  which is a separate JS realm holding only a rolling caption window;
- it flips retroactively — the 3rd `yeah` crossing K=3 would demote the 1st and
  2nd lines the user already read. Retro-demotion on a live surface is the exact
  motion failure this product cannot afford;
- and it costs the whole benefit: with the gate, Unknown labelled lines land at
  **87 and 76**, i.e. WORSE than today's 73 on `a6ee2513`.

**Adopted instead: an "unattributable micro-utterance" predicate.** The
rendering never needs to know whether a word is semantically empty. It needs to
know the row is (i) too small to deserve a speaker-attributed block and (ii)
something the engine could not attribute anyway. Pure function of one grouped
line — no meeting state, no neighbour inspection, no realm coupling:

```
demote(line, label) :=
     label === UNKNOWN_SPEAKER_LABEL          // never demote a line we can name
  && line.isComplete                          // terminal punctuation: a whole
                                              //   utterance, not a chopped turn opening
  && words(line.text).length  <= 3            // \p{L}\p{N} tokens
  && alnumChars(line.text)    <= 12           // CJK-safe size, no whitespace assumption
  && (line.endMs - line.startMs) <= 1200      // wall-clock
  && !endsAsQuestion(line.text)               // [?？;؟] — a question always keeps its slot
```

`isComplete` is the load-bearing signal against turn-openings: the vendor
splits a real turn mid-sentence, so a chopped opening has **no** terminal
punctuation and cannot fire.

**False-positive rates, measured**

| test | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| fires on **long, correctly-attributed lines** (≥2000 ms, named) | **0 / 94** | **0 / 86** |
| fires on **≥2000 ms segments** (the 91.1% control class) | **0 / 212** | **0 / 134** |
| fires on 250–2000 ms segments | 10 / 577 | 10 / 137 |
| disagrees with an English backchannel lexicon | 13 / 82 (**15.9%**) | 24 / 95 (**25.3%**) |

The lexicon-disagreement rate is the honest upper bound and I am reporting it as
the FP rate, but its **severity is bounded by construction**: the predicate only
ever fires on lines that are *already* `Unknown speaker`, so a false positive
can never remove an attribution — only visual prominence. Inspecting the
disagreements, most are ASR shards with no standalone meaning (`to.`, `the.`,
`are.`, `a.`, `he.`, `being.`); a minority are real short content
(`Hold on.`, `Postman.`, `Successfully.`). All of them keep their full text,
timestamp, seek target and correction affordance.

### Step 5 — FOUR-WORLD ACCOUNTING (the answer to the brief)

W2 = demote only. W3 = abstention + demote. "labelled" = blocks that still print
a speaker slot. Height is a CSS-derived estimate (header 20 px + 23.25 px/visual
line + 11.2 px padding vs 20 px/visual line + 6.4 px), wrap at 78 chars.

**`a6ee2513`** (36.2 min)

| world | blocks | labelled | **UNKNOWN labelled** | named | demoted | est. px |
|---|---:|---:|---:|---:|---:|---:|
| W0 today | 190 | 190 | **73** | 108 | 0 | 18 599 (0%) |
| W1 abstention (ruled) | 282 | 282 | **140 (+67)** | 132 | 0 | 23 260 (+25.1%) |
| W2 demote only | 190 | 161 | **44 (−29)** | 108 | 29 | 17 786 (−4.4%) |
| **W3 abstention + demote** | 282 | 200 | **58 (−15 vs today, −82 vs W1)** | 132 | 82 | 20 960 (+12.7%) |

**`0e2e0bee`** (19.7 min)

| world | blocks | labelled | **UNKNOWN labelled** | named | demoted | est. px |
|---|---:|---:|---:|---:|---:|---:|
| W0 today | 191 | 191 | **88** | 101 | 0 | 13 353 (0%) |
| W1 abstention (ruled) | 272 | 272 | **144 (+56)** | 126 | 0 | 17 298 (+29.5%) |
| W2 demote only | 191 | 142 | **39 (−49)** | 101 | 49 | 11 978 (−10.3%) |
| **W3 abstention + demote** | 272 | 177 | **49 (−39 vs today, −95 vs W1)** | 126 | 95 | 14 633 (+9.6%) |

**Mandatory order, for W3:**
- **(a) rows repaired: 0.** This is a rendering change plus an abstention. No row
  gains a correct name.
- **(b) rows attributed: −129 / −105** (95 and 66 of them named). Identical to
  W1 — demotion withdraws nothing extra.
- **(c) fraction CORRECT of what is withdrawn: 0% at ≤250 ms (0/9, AMI word
  truth), 7.5–18.6% at wider cut-offs.**
- Presentation, reported separately and never as a correctness claim:
  **lines printing a real person's name that contain ≥1 degenerate row:
  60→0 and 46→0** (that removal is abstention's doing, not demotion's);
  **UNKNOWN labelled lines 73→58 and 88→49.**

**Verdict on the brief's question: YES — W3 beats plain abstention on the Unknown
count by 82 and 95 lines, and beats TODAY by 15 and 39.** It is the only
option measured that improves correctness and the owner's headline complaint
at once. Demotion alone (W2) contributes −29 / −49 of that; abstention costs
+67 / +56; the sum is negative in both meetings.

**But:** demotion alone (W2) removes **0** wrongly-named lines, because 94.6% /
90.5% of the mis-attributed rows are absorbed inside a named paragraph, not
standalone. **Candidate 3 does not replace candidate 1. It pays for it.**

### Step 6 — THE PROPOSED RENDERING (concrete, file:line)

Name: **aside row**. The line keeps its position, its timestamp, its full text
and its correction affordance; it loses the speaker slot and the block layout.

**6.1 Predicate — `apps/desktop/src/lib/transcript.ts`, new export beside
`isAutoHealedSentence` (`transcript.ts:56-61`), reusing the module's own
`SENTENCE_END` (`transcript.ts:18`).**

```ts
export const ASIDE_MAX_WORDS = 3;
export const ASIDE_MAX_CHARS = 12;   // \p{L}\p{N} only — CJK-safe
export const ASIDE_MAX_MS    = 1200;

/** `isSettled` = the line can no longer grow, i.e. index < sentences.length - 1. */
export function isUnattributedAside(
  sentence: Sentence, speakerName: string, isSettled: boolean
): boolean
```

`isSettled` matters: `appendSegmentsToSentences` (`transcript.ts:92-147`) only
ever mutates the **last** sentence, so any earlier line is immutable and its
classification is monotone. Gating on it makes demotion **flicker-free by
construction** — a live `yeah.` that later grows into a real turn was never
demoted, because it was still the tail. Cost: one row of latency.

**6.2 Row — `apps/desktop/src/components/TranscriptSentenceRow.tsx`.**
New `demoted?: boolean` prop, added to the memo comparator (`:224-247`).
When true:
- keep `timeEl` (`:118-129`); drop `SpeakerAvatar`/`SpeakerVoiceTag` (`:169-184`),
  drop `speakerControl` (`:85-100`), drop the colon (`:210-212`);
- put a **compact** `TranscriptSpeakerCorrectionBadge` in the freed slot —
  `TranscriptSpeakerAssignMenu.tsx:28-59` already carries
  `aria-label={`${currentLabel}. Change speaker`}`; add a `compact` prop that
  renders a 12 px glyph instead of the label text and leaves the aria-label
  untouched. Pad to a **24×24 px** hit target (WCAG 2.5.8);
- add `<span className="sr-only">Speaker not identified.</span>` so the
  information a sighted reader takes from the *absent* slot is spoken;
- `<p>` (`:217-219`) keeps the text, class `lumen-transcript-turn-text--aside`,
  laid out inline with the meta row.

The `<article>` and its list index are unchanged, so
`sentenceIndexAtRecapJump` (`transcript.ts:318`) and the
`#lumen-evidence-<startMs>` links built in `SessionAssistant.tsx:77-88` still
resolve to the same row.

**6.3 Call sites**
- `LiveTranscript.tsx:1223` already computes `const isLatest = idx === sentences.length - 1`.
  Add `demoted: !isLatest && isUnattributedAside(s, speakerName, true)` to
  `rowProps` (`:1264-1292`).
- `LiveTranscriptCaptionCore.tsx:146-171` — `defaultRenderRow` already receives
  `globalIndex` (`LiveTranscriptLiveBody.tsx:20,44`). **This is the Pulse path.**
  Realm-safe with no broadcast: the predicate is a pure function of the sentence,
  its own resolved label, and its index in the *same input list* both realms
  derive from. Nothing module-level, nothing to keep in sync.
- `LiveTranscriptPartialTail.tsx:121` — pass `demoted={false}` explicitly. (The
  predicate cannot fire on an in-flight partial anyway: `isComplete` is false.)

**6.4 CSS — `apps/desktop/src/index.css`, beside `.lumen-transcript-turn-text`
(`:811-814`)**

```css
.lumen-transcript-turn--aside { padding: 0.2rem 0; }
.lumen-transcript-turn--aside .lumen-transcript-turn-meta { min-height: 0; }
.lumen-transcript-turn--aside .lumen-transcript-time { color: var(--lumen-text-secondary); }
.lumen-transcript-turn-text--aside {
  display: inline; margin: 0; font-size: 0.8125rem; font-style: italic;
  color: var(--lumen-text-secondary);
}
```

**6.5 Renderings I rejected, with the reason**
- **Merge into the adjacent line.** This is *already the shipped behaviour* and
  it is the falsehood mechanism (§2). It would also renumber `sentences[]` and
  change line time windows, so recap/assistant citations would land on the wrong
  row.
- **Gutter chip hung off a neighbouring turn.** Renders speaker-by-adjacency —
  the exact inference the ticket categorically rejects, drawn in pixels.
- **Drop the row.** Violates "do not lose data".

**6.6 Downstream surfaces — verified, all unaffected by the rendering change**
- **Copy/export**: `export.rs:100` (txt), `:125` (srt), `:147` (md), `:182`
  (json) format from `TranscriptSegmentRow` + `speaker_map` with their own
  grouping; `speaker_label` (`export.rs:335-341`) maps NULL → `"Speaker"`.
  No React state is read. A demoted row exports exactly as today.
- **Recap prompt**: `post_meeting.rs:73-96` `transcript_lines_from_rows` →
  `coalesce_db_transcript` + `recap_safe_speaker_labels`, NULL →
  `"Unidentified speaker"`. Independent of rendering.
- **Assistant evidence**: time-keyed (`SessionAssistant.tsx:87`), resolved by
  `sentenceIndexAtRecapJump`. Unaffected because the row keeps its index/time.
- ⚠️ **Candidate 1 alone does change export and recap, and the ticket has not
  priced it.** `format_transcript_txt` starts a new labelled block whenever the
  label changes, so every abstained backchannel **splits a speaker's block in
  the exported .txt/.md**. Same fragmentation reaches the recap prompt through
  `coalesce_db_transcript`. Worth a line in LUM-0161's Risks.

### Step 7 — ACCESSIBILITY, MEASURED (not eyeballed)

Backdrop modelled as the real stack — `--lumen-bg-deep` → `app-canvas`
(`--lumen-canvas-fill`) → glass card (`--lumen-glass-fill` + `--lumen-glass-sheen`),
worst of {plain, brightest aura point}. Instrument
`<scratch>/w19/{contrast.mjs,contrast2.mjs}`. It reproduces the two known
anchors (muted fails everywhere, secondary passes everywhere), so it is
corroborated.

| token | midnight | eclipse | daybreak | aurora | verdict |
|---|---:|---:|---:|---:|---|
| `--lumen-text-primary` | 12.97 | 14.68 | 14.26 | 11.31 | pass |
| **`--lumen-text-secondary`** (proposed) | **6.36** | **8.54** | **5.00** | **5.58** | **pass 4/4** |
| `--lumen-text-tertiary` | 3.66 | 5.05 | 3.98 | 3.40 | **fails 3/4** |
| `--lumen-text-muted` | 3.66 | 3.74 | 3.02 | 3.22 | **fails 4/4** |
| text-primary @ 70 % opacity | 7.10 | 7.84 | 5.43 | 6.37 | pass |
| `--lumen-hover-surface` fill vs glass (non-text 3:1) | 1.26 | 1.27 | 1.14 | 1.27 | **fails 4/4** |
| min ink alpha to reach 3:1 | 0.34 | 0.33 | 0.46 | 0.37 | — |

Decisions that follow:
- de-emphasis is **structural + size**, never a contrast reduction. Body and
  timestamp of an aside row use `--lumen-text-secondary` (5.00–8.54:1).
- `--lumen-text-muted` and `--lumen-text-tertiary` are both ruled out as the
  mechanism, numerically.
- a background-fill chip is not viable as a marker: `--lumen-hover-surface`
  reaches 1.14–1.27:1 against the glass, and 3:1 needs an ink alpha of
  0.33–0.46, far outside any surface token in the system.

**Two adjacent a11y defects found while measuring (not part of this proposal,
worth their own ticket):**
1. `.lumen-transcript-time` (`index.css:822-833`) is `--lumen-text-muted` —
   **3.02–3.74:1, fails 4.5:1 in all four themes**, and it is the label of the
   seek control.
2. `--lumen-transcript-partial-text` is `--lumen-text-tertiary`
   (`themes.css:275,427,760`) / `--lumen-text-muted` (`themes.css:596`) →
   **3.40 / 3.02 / 3.66 fail; only eclipse passes at 5.05**. That is the
   in-flight caption — the single most-read text on the live surface.
3. The live transcript has **no `aria-live` region at all**, so nothing about a
   new row or a speaker heal is announced. The aside row does not regress this;
   it is already at zero.

### Step 8 — SENSITIVITY (does the conclusion survive the verifier's range?)

`W12-REFUTE`'s self-correction downgrades the withdrawal set from a fixed 129/105
to a **range** (~174–234 rows / ~101–161 named pooled), and says the 0% premise
is not established. My correctness figures inherit whatever that settles. My
*rendering* figures do not — they are pure counts over the owner's real persisted
rows. Swept anyway:

**Unknown labelled lines under abstention+demote, by abstention cut-off**

| abstain cut | `a6` withdrawn | `a6` W1 | `a6` **W3** | vs today | `0e` withdrawn | `0e` W1 | `0e` **W3** | vs today |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| ≤250 ms (ruled) | 129 | 140 | **58** | **−15** | 105 | 144 | **49** | **−39** |
| ≤400 ms | 131 | 140 | **59** | **−14** | 110 | 143 | **53** | **−35** |
| ≤600 ms | 137 | 134 | **61** | **−12** | 119 | 137 | **57** | **−31** |
| ≤1200 ms | 164 | 128 | 75 | +2 | 139 | 136 | **66** | **−22** |

W3 beats **W1 by 53–95 lines at every cut-off**, and beats **today** at every
cut-off except the most aggressive one on `a6ee2513` (+2). The conclusion is not
threshold-tuned.

**Detector threshold sweep** (abstention fixed at ≤250 ms). FP on long,
correctly-attributed named lines is **0 at every setting**:

| words / chars / ms | `a6` demoted | `a6` UNKNOWN | `0e` demoted | `0e` UNKNOWN | FP-long-named |
|---|---:|---:|---:|---:|---:|
| 2 / 8 / 800 | 64 | 76 | 80 | 64 | 0 |
| **3 / 12 / 1200 (chosen)** | **82** | **58** | **95** | **49** | **0** |
| 3 / 16 / 1200 | 85 | 55 | 100 | 44 | 0 |
| 4 / 20 / 1500 | 92 | 48 | 106 | 38 | 0 |

The chosen setting is deliberately mid-range, not the one that minimises the
Unknown count.

### GATES

- `npx vitest run --project desktop` → **`Tests  965 passed | 1 skipped (966)`**,
  109 files passed, 1 skipped. Unchanged.
- `npx tsc --noEmit` in `apps/desktop` → clean (no output).
- `npx biome check` → **n/a: no repo source file was written.** Everything I
  built lives in `<scratch>/w19/`. The only repo files touched are this handoff
  and the append to `agent-findings-2026-07-28.md`.
- No git state-changing command run. `~/.lumen/` never opened.

### VERDICT

**Candidate 3 is real, and it is the only measured option that improves
correctness and the owner's headline complaint at the same time — but only as a
COMPANION to candidate 1, never as a substitute.**

1. Ship candidate 1 (abstention) **and** candidate 3 (aside rendering)
   **together, as one change**. Separately, candidate 1 makes the Unknown count
   visibly worse (+67 / +56) and candidate 3 removes zero wrong names.
2. Together: **(a) rows repaired 0; (b) rows attributed −129 / −105 (95 / 66
   named); (c) fraction CORRECT of what is withdrawn 0% at ≤250 ms (0/9 AMI),
   7.5–18.6% wider** — and, reported separately as presentation, not correctness:
   Unknown labelled lines **73→58** and **88→49**, i.e. **better than today**,
   and **82 / 95 lines better than the ruled abstention baseline**.
3. **Reject "merge inline" outright.** It is the shipped behaviour, it is the
   falsehood mechanism, and it breaks citation indices.
4. Still bound by the ruling's condition (1): **validate by native replay.** My
   instrument is a static re-grouping of persisted rows through the real
   production functions — it proves the *rendering* arithmetic, not the pipeline.
