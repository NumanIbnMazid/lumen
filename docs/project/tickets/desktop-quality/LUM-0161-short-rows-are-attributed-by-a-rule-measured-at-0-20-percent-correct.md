# LUM-0161 — Short transcript rows are attributed by a rule measured at 13–23% correct

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1 — confirmed by adversarial review (explicitly **not** P0; see "Severity" below)
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #202
**Landed:**
**Related:** LUM-0103, LUM-0146, LUM-0154, LUM-0068; `docs/project/handoffs/session6/W12-degenerate-attribution.md` §2b/§3, `docs/project/handoffs/session6/W12-REFUTE.md`, `docs/project/handoffs/session5/W8-subfloor-turns.md` §6c

## Problem

Session 5 **categorically rejected** a proposed speaker fix — "infer a short row's speaker
from the dominant nearby acoustic owner" — because it scored **0–16% correct** against AMI
word-level timing truth against an **87.5–93.8%** control. The recorded reasoning: short
utterances are backchannels produced by *listeners*, so the speaker holding the floor is
systematically the wrong answer. It would have removed 19 and 34 "Unknown speaker" lines
while putting the wrong name on roughly 9 of every 10 lines it "recovered".

**Session 6 found that rule is already shipped, on the live path.**

`live_transcript_buffer.rs::local_speaker_evidence:797-814` attributes a row by taking the
**greatest-overlap** entry from the local acoustic timeline, with the predicate
**`overlap > 0`** and ties resolved to the newest. A 60 ms row needs **1 ms** of
intersection with a kept ≥1.2 s acoustic run to inherit that run's speaker. Because a kept
pyannote run is single-speaker **by construction**, a listener's backchannel landing inside
one inherits **the floor holder — the one person who did not say it.**

Nobody had ever scored the shipped rule on this class of row. (The mechanism is shared with the
rejected candidate; the **rule** is not the same one — see the review box.)

> ### ✅ ADVERSARIAL REVIEW COMPLETE — this is the form the finding survives in
>
> The verifier did **not** refute the finding. It **corrected its force in four places** and
> found a further defect. **Quote only this box.**
>
> > Lumen's shipped live attribution rule for short rows — `local_speaker_evidence`
> > (`live_transcript_buffer.rs:797-814`; greatest-overlap kept run, predicate `overlap > 0`,
> > ties to newest) — attributes **234** degenerate ≤250 ms rows across the owner's two
> > meetings, **161** of them to a **named** `voice_library` identity, and **69–78%** of those
> > rows are canonical backchannels. Measured against AMI word-level truth **on the duration
> > band those rows actually occupy** (250–1200 ms true acoustic extent, established by three
> > independent estimators) and **at the query offset production actually uses** (the stamp
> > leads the audio by ~100 ms), the rule is **13–23% correct**, against **86–91%** for turns
> > ≥2 s. Excluding the **~26%** of rows that sit inside one speaker's own continuing turn —
> > where the rule is plausibly right — leaves **~174 rows and ~101 named attributions**
> > exposed. The rule shares its failure *mechanism* with the candidate W8 §6c categorically
> > rejected, but **it is not the same rule.**
>
> **Four things are DROPPED and must never be re-quoted:**
> 1. **"0%".** Wilson 95% CI on 0/9 is [0.0, 29.9]. The *count* is robust — 0-correct at
>    ≤250 ms reproduces in W8 §6c (0/31, a different rule) and in a δ-sweep (0/20) — but the
>    point estimate is over-precise, and the banded data (250–400 ms at 11.5%, 400–600 ms at
>    33.3%) do not establish ≤250 ms as a distinct floor.
> 2. **"≤250 ms" as the population.** REFUTED. Three independent estimators — acoustic burst
>    measurement, a robustness sweep, and a text-length regression calibrated on the owner's
>    own rows — put the true acoustic extent at **250–1200 ms, median ~600–700 ms**, with only
>    3–21% at ≤250 ms.
> 3. **"91.1% control".** It is **91.0%** own-span, and **85.6%** at the honest 60 ms window.
> 4. **"the shipped lookup IS the rule W8 §6c rejected".** W8 rejected *window-dominant owner
>    over ±500–2500 ms*; the shipped rule is *max-overlap over the row's own 60 ms*. They
>    converge because timeline entries are ≥1.2 s kept runs, so a 60 ms probe inside one
>    returns that run's owner anyway — **same failure mechanism, different rule.**
>
> **Two attacks failed and strengthen the finding.** Window width is near-irrelevant
> (60/150/300 ms within noise in every band), so "this is about window width, not the rule" is
> dead; the driver is **turn duration with a step at ~1200 ms = `MIN_EMBED_SAMPLES`**, which is
> the mechanism showing itself. And the lexicon is **~100% specific**: whole-row backchannel
> matches are **0/749 and 0/230** among ≥1200 ms rows, so essentially every lexicon hit in the
> transcript is a degenerate row.
>
> **A worse mechanism surfaced: the stamp LEADS the audio** by 80–115 ms median (p90 ≈ +300 ms)
> where normal rows sit at +0/+10 ms through the same filter. So the production query window
> `[stamp, stamp+60]` **usually contains none of the utterance's own audio** — it samples the
> timeline *before* the text it is labelling. At that faithful offset the matched band falls
> from 23.3% to **13.3–15.6%**.
>
> **⚠ THE ONE MEASUREMENT NOBODY HAS — and it is the weakest load-bearing claim.** Every
> correctness number here, in W12 and in the refutation, is computed on the **replay's sparse,
> non-overlapping kept-run timeline**. Production's timeline carries **+135% / +77% more
> context windows**, and they **overlap** — contradicting the in-tree comment that they are
> "deliberately non-overlapping" (see LUM-0163). A denser self-overlapping timeline changes
> both the attribution rate (more rows clear `overlap > 0`) and the tie-break. **Neither the
> author nor the verifier measured the rule on a production-faithful timeline.** That is the
> measurement that settles the magnitude, and it needs a native replay, not a script.
>
> `handoffs/session6/W12-REFUTE.md` is authoritative over `W12-degenerate-attribution.md` §3
> wherever they differ.

### Measured — ⚠ SUPERSEDED FIRST PASS, kept for provenance only

**Every figure in this section is corrected by the review box above. Do not quote from here.**
It is retained because the corrections are only legible against what they corrected.

Exact port of `local_speaker_evidence`, applied to the production-equivalent local timeline
(kept runs clustered at 0.45, mapped to truth by max shared time), queried at
`[onset, onset+60]`, scored against **AMI word-level** truth regenerated by
`scripts/transcription-qa/build-ami-speaker-truth.mjs`, pooled over ES2002a + ES2004a +
TS3004a:

| population | n | attributed | abstained | **CORRECT** |
| --- | ---: | ---: | ---: | ---: |
| short turns ≤250 ms (the degenerate class) | 50 | 9 | 41 | **0.0% (0/9)** |
| short turns ≤600 ms | 277 | 59 | 218 | **18.6% (11/48)** |
| short turns ≤1200 ms | 426 | 82 | 344 | **20.7% (17/65)** |
| — of ≤1200 ms, interjections (a *different* speaker within 1.5 s before) | 272 | 56 | 216 | **10.7% (6/50)** |
| — of ≤1200 ms, isolated (no neighbour within 1.5 s) | 148 | 25 | 123 | 44.0% (11/14) |
| **CONTROL** turns ≥2000 ms, own span | 324 | 258 | 66 | **91.1%** |

Stable across all three word-truth turn-gap conventions (250 / 500 / 1000 ms) — the figures
move by ≤0.4 points. **But the population is wrong** (these rows' true acoustic extent is
250–1200 ms, not ≤250 ms) and **the query offset is too generous** (production's stamp leads
the audio by ~100 ms). Corrected result: **13–23%**.

### The exposure is larger than "161 rows" — it is contaminated NAMED LINES

The user reads grouped lines, and the mis-attributed row is usually invisible inside one:

| | `a6ee2513` | `0e2e0bee` |
| --- | ---: | ---: |
| degenerate attributed rows that are **merged into a multi-segment line** | **122 / 129 (94.6%)** | **95 / 105 (90.5%)** |
| …standalone on their own line | 7 | 10 |
| **lines printing a REAL PERSON'S NAME that contain ≥1 mis-attributed row** | **60 / 190** | **46 / 191** |
| named lines in total | 108 | 101 |
| **share of named lines contaminated** | **55.6%** | **45.5%** |

**Roughly half of every named line in the owner's transcripts contains at least one row the
engine attributed by a rule that is 13–23% correct.** Abstention takes both counts to **0**.
This is the number to lead with, not the row count — a row is invisible to the user, a line is
what he reads.

### Exposure on the owner's two real meetings (tier-1 composition)

| | `a6ee2513` | `0e2e0bee` |
| --- | ---: | ---: |
| degenerate ≤250 ms rows attributed by this lookup | **129** | **105** |
| …whose text is a canonical backchannel (`yeah` / `mm-hmm` / `okay` / `yep` / …) | 101 (78%) | 72 (69%) |
| …that are complete short utterances (sentence-final punctuation) | 128/129 | 105/105 |
| …assigned the same speaker as the preceding ≥1.2 s row (floor-holder copy) | 69 (53.5%) | 36 (34.3%) |
| **…pointing at a NAMED `voice_library` identity** | **95** | **66** |

Top texts: `yeah`×45, `mm-hmm`×20, `okay`×19 / `yep`×26, `okay`×22, `yeah`×11.

**161 rows across two meetings put a real, named colleague's name on a short utterance via a
rule that AMI word truth scores at ~23% on the matching duration band.**

**The owner-side counts above were independently re-verified — every one.** But one inferential
step in them was **partially refuted** and the ticket must not overstate it. A "floor-holder
sandwich" test (nearest ≥1200 ms attributed row within 1.5 s on each side) finds:

| pattern | `a6ee2513` | `0e2e0bee` |
| --- | ---: | ---: |
| sandwiched between the **same** long speaker on both sides, and that speaker was assigned — the floor holder's own filler, so the rule is plausibly **RIGHT** | **37 (28.7%)** | **23 (21.9%)** |
| sandwiched between the same long speaker but a *different* speaker assigned | 0 | 0 |
| between two **different** long speakers — a turn boundary, so likely an interjection | 17 (13.2%) | 5 (4.8%) |
| only one long neighbour within 1.5 s | 59 (45.7%) | 49 (46.7%) |
| isolated, no long row within 1.5 s | 16 (12.4%) | 28 (26.7%) |

So **22–29% of these rows sit inside one speaker's own continuing turn** — a floor holder
saying "yeah" or "okay" mid-turn — and for those the rule is plausibly correct. A listener can
still backchannel into a 300 ms gap, so this is not decisive, but it **caps the error rate at
~71–78%, not ~90%**. Any claim that abstention "removes ~90% wrong names" is **not supported**.

### Why this outranks the "Unknown speaker" complaint it sits next to

LUM-0154 is about lines the product admits it cannot attribute. This is about lines the
product attributes **confidently and wrongly**, with a real person's name, and the user has
no signal that they are different from the correct ones. Per the standing product rule —
*prefer the failure that is loud over the one that is silent* — a wrong name is worse than
"Unknown", because it silently corrupts the transcript and propagates into the recap and the
assistant, where it is quoted as fact.

## Goals

- Establish whether the shipped rule's error rate on short rows is real, and at what force.
- Make a **decided** product call on the "wrong name vs Unknown" axis, with numbers, rather
  than leaving the current behaviour as an unexamined default.
- Whatever is chosen, make the low-confidence case **visible** rather than silent.

## Non-goals

- Reducing the on-screen "Unknown speaker" count. That is LUM-0154, and the honest remedy
  here moves it in the **wrong** direction (see Risks).
- Overlap separation (LUM-0068) and sub-floor padding (LUM-0103) — both already measured and
  rejected on cost/benefit.
- Any change to the ≥1.2 s attribution path, which the control scores at 91.1%.

## User stories

- As a meeting owner, I want a name on a line to mean the product is confident, so that I can
  trust the transcript I forward to other people.
- As a person named in someone else's transcript, I want not to be quoted saying things I did
  not say.
- As a power user correcting speakers, I want the lines most likely to be wrong to be the ones
  the UI draws my attention to.

## Scope

### In scope

- Scoring the shipped `local_speaker_evidence` predicate on short rows against timing truth.
- The three candidate responses below, evaluated against each other.

### Out of scope

- Shipping any of them on the strength of a static simulation. See Verification.

## RULING (product owner, 2026-07-29) — abstention is the correct default; prepare it, do not ship it yet

**Rationale, recorded so it does not have to be re-argued:** a transcript is used for recall
and accountability. A wrong *name* on an utterance is an **active falsehood about an
identifiable person**; "Unknown speaker" is merely an absence. Those are not symmetric, and
0% correct is not a close call. The owner's complaint is real, but it is a complaint about a
*symptom* — he sees Unknown lines and infers the system failed. He has not been told that the
alternative currently in place is silently putting words in his colleagues' mouths.

**Four conditions bind this ruling. It is not a licence to ship.**

1. **Validate by native replay, never by the static simulation.** The instruments behind the
   numbers above are a greedy replica, and this path is adjacent to the one that regressed
   WER 0.0253 → 0.0823.
2. **Price the cost honestly and keep it visible.** Unknown lines **73 → 140 (+67)** and
   **88 → 144 (+56)**. This makes the owner's stated complaint *visibly worse*. It must be
   stated plainly in this ticket and in every report, and **never buried under "correctness
   improved"**.
3. **Investigate the third option before treating this as binary** (see below). "Wrong name
   vs Unknown" may be a **false dichotomy created by the row-per-final rendering.**
4. **Stays unshipped** until (1) and (3) report.

**This ruling was taken before the adversarial verifier reported.** It is therefore itself
provisional: if `W12-REFUTE.md` invalidates the AMI-to-Soniox population transfer, the ruling
is void and this ticket closes. Re-score the ruling against that verdict before acting.

## Implementation plan

**No code change is proposed yet, deliberately.** Three candidates:

1. **Abstain below a duration floor** (**the ruled default**) —
   `live_transcript_buffer.rs:797-814`: refuse to attribute when the row's own span is below
   a threshold and the only evidence is inherited overlap. Most truthful; **makes the visible
   Unknown count worse.**
2. **Tighten the predicate** — replace `overlap > 0` with a coverage requirement. The
   stricter `unambiguous_local_speaker_at:820`, already used at finalize, demands agreement
   **and** ≥50% coverage. Partial; needs its own score before it counts as an option.
3. **Demote unattributable micro-utterances out of the speaker-attributed block layout.**
   **MEASURED — this is now the recommended shape, and candidate 1 should not ship without it.**

   | world | UNKNOWN labelled lines, `a6ee2513` | `0e2e0bee` |
   | --- | ---: | ---: |
   | today | 73 | 88 |
   | 1 alone (abstention) | **140 (+67)** | **144 (+56)** |
   | 3 alone (demotion) | 44 (−29) | 39 (−49) |
   | **1 + 3 together** | **58 (−15 vs today, −82 vs 1 alone)** | **49 (−39, −95)** |

   Measured through the **real** `groupIntoSentences` / `buildSpeakerNameMap` /
   `speakerCaptionName` functions — imported, not replicated, so the instrument cannot drift —
   and validated by reproducing the published 73/190 and 88/191 denominators **exactly** before
   anything else was computed.

   **⚠ "Merge the backchannel into the adjacent line" — one of the options originally listed
   here — is ALREADY the shipped behaviour, and it IS the falsehood mechanism.** REJECT it.
   `groupIntoSentences` (`transcript.ts:161`) concatenates same-speaker adjacent finals, so
   **94.6% / 90.5%** of the mis-attributed rows are **not standalone** — the wrong `yeah`
   vanishes *inside a named person's paragraph*. An absorbed falsehood is strictly worse than a
   standalone wrong row, which is at least inspectable and correctable.

   **Demotion cannot replace abstention: on its own it removes ZERO wrongly-named lines**, for
   exactly that reason. It does not substitute for candidate 1 — **it pays for it.**

   The predicate is a **pure function of one grouped line** — no meeting state, no neighbour
   inspection, no cross-realm coupling (which matters because the Pulse window is a separate JS
   realm holding only a rolling caption window):

   ```
   demote(line, label) :=
        label === UNKNOWN_SPEAKER_LABEL      // never demote a line we can name
     && line.isComplete                      // terminal punctuation — a whole utterance,
                                             //   not a chopped turn opening
     && words(line.text).length  <= 3        // \p{L}\p{N} tokens
     && alnumChars(line.text)    <= 12       // CJK-safe, no whitespace assumption
     && (line.endMs - line.startMs) <= 1200
     && !endsAsQuestion(line.text)           // [?？;؟] — a question always keeps its slot
   ```

   `isComplete` is the load-bearing signal against turn-openings: the vendor splits a real turn
   mid-sentence, so a chopped opening has no terminal punctuation and cannot fire.

   **A semantic backchannel classifier was tried and REJECTED**: structurally `yeah.` and
   `Cyberlink.` are the same object (1 word, ≤10 letters, terminal punctuation, 60 ms stamp),
   and a word list will not survive `auto` language detection. A per-meeting recurrence gate
   *does* separate them but is unusable — it is meeting-global so it cannot be derived in the
   Pulse realm, it **flips retroactively** (the 3rd `yeah` would demote the 1st and 2nd lines
   the user already read, which is the exact motion failure a live surface cannot afford), and
   it costs the whole benefit (Unknown lands at 87 and 76 — worse than today's 73).

   **False positives, measured:** fires on **0/94** and **0/86** long correctly-attributed named
   lines, and **0/212** and **0/134** of the ≥2000 ms control class. Against an English
   backchannel lexicon it disagrees 15.9% / 25.3% — reported as the honest upper bound, but
   **its severity is bounded by construction**: the predicate only ever fires on lines that are
   *already* `Unknown speaker`, so a false positive can never remove an attribution, only
   visual prominence. Most disagreements are ASR shards with no standalone meaning (`to.`,
   `the.`, `a.`); a minority are real short content (`Hold on.`, `Postman.`). **All of them keep
   their full text, timestamp, seek target and correction affordance.**

### Candidate 3's rendering, concrete (from the UX scoping pass)

**Aside row** — keeps its position, timestamp, full text and correction affordance; loses only
the speaker slot and the block layout.

- **Predicate**: new export in `apps/desktop/src/lib/transcript.ts` beside `isAutoHealedSentence`
  (`:56-61`), reusing `SENTENCE_END` (`:18`). **Gate it on `isSettled` = `index < sentences.length - 1`.**
  Because `appendSegmentsToSentences` (`:92-147`) only ever mutates the **last** sentence, this
  makes demotion **monotone and flicker-free by construction**, at a cost of one row of latency —
  no line the user has already read can change under them.
- **Row**: `TranscriptSentenceRow.tsx` — add `demoted` to the memo comparator (`:224-247`); keep
  `timeEl` (`:118-129`); drop the avatar/voice-tag (`:169-184`), the speaker control (`:85-100`)
  and the colon (`:210-212`); put a **compact** `TranscriptSpeakerCorrectionBadge`
  (`TranscriptSpeakerAssignMenu.tsx:28-59`, `aria-label` unchanged, padded to a 24×24 hit target)
  in the freed slot; add `<span className="sr-only">Speaker not identified.</span>`; render the
  `<p>` (`:217-219`) inline.
- **Call sites**: `LiveTranscript.tsx:1223` (`isLatest` already computed) → `rowProps`
  (`:1264-1292`); `LiveTranscriptCaptionCore.tsx:146-171` — **the Pulse path**, which already
  receives `globalIndex` (`LiveTranscriptLiveBody.tsx:20,44`), so it is **realm-safe with no
  broadcast**; `LiveTranscriptPartialTail.tsx:121` passes `demoted={false}`.
- **CSS**: new `.lumen-transcript-turn--aside` rules beside `index.css:811-814`.
- **De-emphasis must be structural and size-based, never a contrast reduction.** Measured against
  the real backdrop: `--lumen-text-secondary` **5.00–8.54:1 passes all four themes**;
  `--lumen-text-tertiary` fails 3 of 4; `--lumen-text-muted` fails 4 of 4; a fill-based chip is
  not viable (`--lumen-hover-surface` is 1.14–1.27:1 and 3:1 would need ink alpha 0.33–0.46,
  outside every surface token).
- **Downstream verified inert**: export (`export.rs:100/125/147/182`, `speaker_label:335-341`),
  recap (`post_meeting.rs:73-96`) and assistant citations (`SessionAssistant.tsx:87`, time-keyed)
  all read segments, not React state. **No data is lost, hidden from export, or made
  unsearchable.**
- **Robustness**: candidate 1+3 beats abstention alone by 53–95 lines at **every** abstention
  cut-off from 250–1200 ms, and beats *today* at every cut-off except the most aggressive on
  `a6ee2513` (+2). False positives on long named lines stay **0** across four detector settings.
  The chosen setting is deliberately mid-range, **not** the one that minimises the Unknown count.
- **A further reason to reject "merge inline"**: it would renumber `sentences[]` and break
  `sentenceIndexAtRecapJump` citation targets.

## Data model / migrations

None. `speaker_update_reason` is already persisted (`db/transcript_document.rs:230`) and is a
direct read-out of which rule attributed each row, which is what made this measurable at all.

## Accepted correction to the cause partition (supersedes any earlier replay-based split)

The replay under-counts production. `embedding_worker.rs:685-689` records **exactly** the
pyannote sub-turn, so a timeline entry equals a kept run — but `live_transcript_buffer.rs:1151-1171`
*also* enqueues a job for every vendor final ≥ `MIN_EMBED_TURN_MS` (1_200, `:247`), which
`embedding_worker.rs:584-590` turns into `[final.end − 4000, final.end]` via
`local_context_start_ms(e, c) = e − c` with `advance` defaulting to 4_000 ms (`:256`) —
**off-grid and overlapping**. `activate_audio_clock_contexts()` is called at
`embedding_worker.rs:445`, so in production the flag is true and the **else-if branch is the
live one** — this was verified, not assumed. (Citations corrected by the verifier: the source
document cites `:1086` and `:687-691`; the real sites are `:1151-1171` and `:685-689`.)
Production's
segmentation windows are therefore a **superset** of the replay's, so every replay-derived
sub-floor / overlap / silence count is an **upper bound** on "the engine had nothing", and
`speaker_update_reason` is strictly better evidence than the replay.

Restated on that basis, for the degenerate ≤250 ms NULL rows:

| | `a6ee2513` | `0e2e0bee` | both | audible |
| --- | ---: | ---: | ---: | ---: |
| **P1** production HAD an owner; `speaker_id` lost at the write (**LUM-0146**, fixed in tree) | 14 | 19 | **33** | **19** |
| **P2** production had **no** owner at any repair opportunity | 56 | 55 | **111** | **54** |

**There is no third bucket, and there is no "the engine had a kept run and failed to look it
up" defect** — the shipped lookup is already maximally permissive at `overlap > 0`. The 5 rows
previously read as a lookup miss are knife-edge window noise (replay overlap of
16/16/19/60/60 ms, always at a run boundary).

## Acceptance criteria

- [ ] The 0–20% figure is either confirmed or refuted by an independent adversarial pass,
      with the correct force stated (n=9 at ≤250 ms is small; the ≤600/≤1200 ms buckets carry
      the weight).
- [ ] It is established whether an AMI ≤250 ms truth turn and a Soniox **decoder-burst** row
      are the same kind of object. **If they are not, the transfer of the AMI score to the
      owner's rows is invalid and this ticket's headline is wrong.**
- [ ] The control is shown to be fair — a ≥2000 ms turn scored on a 60 ms window must also be
      measured, to prove the gap is the rule and not the query-window width.
- [ ] A decision is recorded on the "wrong name vs Unknown" axis with the numbers attached.
- [ ] Whatever ships is validated by **native replay**, not by a static re-grouping.

## Verification

- [ ] Report, in this order and never (b) without (c): **(a) rows repaired, (b) rows
      attributed, (c) fraction CORRECT** against timing truth. This rule exists because a
      −39% line count was 0–16% correct.
- [ ] `cargo test` in `apps/desktop/src-tauri`, read from the `test result:` line.
- [ ] Native replay through the real pipeline, then WER — a duration-threshold "smoothing"
      change on an adjacent path was unit-test green and regressed WER **0.0253 → 0.0823**.
      See the warning comment beside `smooth_speechmatics_boundary_blips`.

## Risks / edge cases

- **⚠ Abstention alone fragments the EXPORT and the RECAP, and that was not priced.**
  `format_transcript_txt` (`export.rs:100`; also `:125` srt, `:147` md, `:182` json) starts a
  new labelled block whenever the speaker label changes, so **every abstained backchannel
  splits a speaker's block in the exported .txt/.md**. The same fragmentation reaches the recap
  prompt via `post_meeting.rs:73-96` `transcript_lines_from_rows` → `coalesce_db_transcript`.
  Demotion does **not** have this problem — export reads `TranscriptSegmentRow` + `speaker_map`
  with its own grouping and no React state, so a demoted row exports exactly as today, and the
  assistant's evidence path is time-keyed (`SessionAssistant.tsx:87`) so the row keeps its index
  and timestamp. **This is another reason not to ship candidate 1 alone.**

- **The honest fix makes the headline metric worse.** Simulated abstention on degenerate rows:
  **(a) rows repaired 0; (b) rows attributed −129 / −105** (95 and 66 of them named);
  **(c) fraction correct of what is withdrawn: 0% at ≤250 ms, 7.5–18.6% at wider cut-offs.**
  On-screen "Unknown speaker" lines go **73 → 140 (+67)** and **88 → 144 (+56)**, i.e. 38.4% →
  49.6% and 46.1% → 52.9%. Anyone measuring this ticket by the Unknown count will read a
  correct fix as a regression.
- **Adjacent to a known regression.** The path is next to the one that regressed WER 3×.
- **`voice_library` contamination.** 161 of the affected rows point at *enrolled* identities.
  If correction-learning or cluster promotion consumes these rows, a wrong attribution can
  feed back into the voice library. **Not investigated — flagged, not asserted.**

## Severity — P1, confirmed by adversarial review. Explicitly NOT P0.

The verifier's recommendation, adopted: **P1, not P0.** It is real, the code path is verified,
the owner-side counts are exact, and 13–23% against 86–91% is bad. But: it is **not** 0%; the
exposure is **~174 rows / ~101 named**, not 234/161; **there is no measured owner-side error
rate and none can exist** without speaker truth for his audio; **nothing is lost or
irreversible**; and the only candidate remedy costs **+38 to +67 Unknown lines**, making the
owner's original complaint visibly worse.

P0 implies drop-everything. What this needs is a **decision backed by the one missing
measurement** — the rule scored on a production-faithful timeline (see LUM-0163, which is both
the confound and the reason that measurement is not available today).

## Evidence tiers — what each number is worth

- Every **correctness** figure is **tier 2** (AMI labelled corpus with word-level timing truth).
- Every **owner-side** figure is **tier 1** but is a *count or composition*, never a correctness
  measurement — his meetings have no speaker truth.
- §3c of the source document combines them **explicitly as a compound**. It must never be
  restated as a measured owner-side error rate.

## Notes / updates

- 2026-07-29 — Filed by the orchestrator from W12's §3. Nothing committed; status stays
  In Progress per LUM-0147 (a status claim needs a merged SHA). An adversarial verifier was
  dispatched at the same time as this ticket was written, specifically to attack the
  AMI-to-Soniox population transfer, the n=9 headline, the query-window emulation, and the
  fairness of the control; its verdict lands in `handoffs/session6/W12-REFUTE.md` and **this
  ticket must be re-scored against it before anyone acts.**

---

## W22 (session 7) — the LUM-0163 confound is measured; NOT shipped; the correctness gate is still unmet

**Nothing was implemented for this ticket. Abstention + demotion are NOT applied.** Decision 0003's
own precondition — a validated AMI→Soniox population transfer — remains unmet, and shipping on an
unvalidated transfer is the failure this ticket has already made four times.

### What the native replay settled

LUM-0163 was fixed first (see that ticket) and both worlds were replayed on the owner's real audio
through the production seam. Two results bear directly here:

1. **The exposure counts are the right order of magnitude.** The set of rows the `overlap > 0`
   predicate can name differs between the sparse replay timeline and the true production timeline by
   only **2.0%** (`a6ee2513`, 882→900 of 1002) and **3.0%** (`0e2e0bee`, 333→347 of 459). The
   objection that "every correctness number was computed on a sparse timeline while production's is
   denser" is therefore **real but small at the population level** — it does not overturn the 234-row
   / 161-named exposure figures.
2. **The tie-break objection is confirmed and is NOT resolved.** The designed grid is **0.0%**
   self-overlapping; production is **83.3% / 66.9%**. So "ties to newest" is load-bearing in
   production and effectively never fires in the replay. **Which cluster wins a contested row can
   therefore differ between the replay and production even when both name it, and this was not
   measured** — it requires online clustering, which the subfloor probe does not perform. This is now
   the ticket's sharpest open methodological gap.

   After the LUM-0163 fix production collapses onto the grid, so this gap closes *by construction*
   for future measurements — but only for measurements taken after that fix lands.

### Why (c) fraction CORRECT still cannot be reported

There is **no ground truth for the owner's two meetings**, and none can be made on this machine:
`whisper`, `whisperx` and `mfa` are absent and Python has no `torch`/`torchaudio`/`whisperx`/
`onnxruntime`. Every correctness figure in this ticket is measured on **AMI**, not on the owner's
rows. Reporting rows-attributed without fraction-correct is exactly what this ticket forbids.

**Recorded so nobody re-derives it:** the AMI numbers are **not** contaminated by the superseded
segment-layer truth. I suspected they were — `build-ami-speaker-truth.mjs`'s header warns that
"every attribution number measured against the segment layer inherits that bias", and the bias it
describes (short interjections inside a longer block) is this ticket's exact case. It is false:
`w12/s3_score_lookup.mjs:38` loads `ami-*.word-truth.json` and `w8/score-ami.mjs:45` loads
`ami-*.turn-truth.json`. Both are word-derived. **Do not use this as a reason to hold.**

### The cheapest thing that would unblock this ticket

**An owner listening pass over a random sample of 60 of the ~234 degenerate rows.** The owner was
present at both meetings. At p≈0.2, n=60 gives a Wilson 95% CI of roughly ±11 points — enough to
separate the 13–23% hypothesis from the 86–91% control cleanly. This is owner-gated and is by a wide
margin the fastest route to a decision. The alternative is installing WhisperX/MFA and producing
word-level speaker truth for the two WAVs, which would additionally settle **"backchannel ⇒ a
listener said it"** — still **NOT ESTABLISHED**, and deliberately not attacked here because the only
available test was the one the record already marks partly circular.

Stays **In Progress**: nothing committed, nothing shipped.
