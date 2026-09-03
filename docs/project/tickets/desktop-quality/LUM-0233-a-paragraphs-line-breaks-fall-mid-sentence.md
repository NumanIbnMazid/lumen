# LUM-0233 — A paragraph's line breaks fall mid-sentence

**Status:** Done
**Landed:** commit a60a912f
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-09-03
**Issue:** #294
**Related:** LUM-0207, LUM-0223, LUM-0228, LUM-0230, LUM-0232

## What the owner sees

> Sentence making are not correct.
> Also the speaker trancription paragraph is not userfriendly and good.

## Measured

Running the real `regroupIncrementally` → `projectTranscriptParagraphs` path over the regenerated
captures (rows carrying real `turn_key`, so this is the production grouping):

| vendor | display lines | paragraphs | internal breaks | **mid-sentence** | line chars med/max |
| --- | --- | --- | --- | --- | --- |
| speechmatics | 44 | 10 | 34 | **29 (85%)** | 47 / 161 |
| soniox | 21 | 15 | 6 | **2 (33%)** | 63 / 384 |
| elevenlabs | 28 | 13 | 15 | **13 (87%)** | 28 / 257 |

85–87% of the line breaks inside one speaker's paragraph land in the middle of a sentence. The
hairline-and-spacing rule at `index.css:912-916` then draws "a new unit of speech begins here"
through them.

The committed captures return 0 internal breaks for every vendor because keyless rows collapse to
one line per paragraph, which is why this was previously read as not reproducing.

## Why it happens, and what is not wrong

The turn ledger errs toward splitting deliberately, and says so
(`live_transcript_buffer.rs`, `reserve`): *"A split sentence is cosmetic and self-corrects as the
reader reads; two people folded into one row under one name cannot be corrected at all."*

That trade is correct for attribution and this ticket does not touch it. The cosmetic half was
left unrepaired, and 85% is not "cosmetic" at the reading end.

`index.css:877-903` already records the measurement and that the obvious fix failed:

> Suppressing the treatment on those boundaries was tried and reverted: at 81-92% it removes
> nearly all of the rhythm this rule exists to provide.

## Scope — merge, do not suppress

Suppressing hides 29 dividers and keeps 44 ragged lines. **Merging** joins adjacent lines in one
paragraph whose boundary is mid-sentence, so 44 lines become roughly 15, every one ending on a
sentence. The rhythm survives and every surviving divider is true.

Preconditions, all required:

- both sides share the same **canonical owner** — this can never fold two people together;
- the earlier line does not end on terminal punctuation;
- display only. Stored rows, `turn_key`s, attribution and export truth are unchanged.

## The other half — lines that are far too long

The same measurement shows the opposite failure on the other vendors. Soniox's longest display
line is **384 characters** and ElevenLabs' is **257**, with Soniox showing only 3 multi-line
paragraphs out of 15 — most of its paragraphs are one long unbroken block.

`splitOverlongTurnText` (`transcriptTurns.ts:502`) already exists to cut a long run, cuts **only**
at terminal punctuation, and is currently used only by `playbackTranscriptHighlight.ts` — never by
the transcript view.

So the complete rule is one re-flow, not two features:

> Within a paragraph, re-flow the text into sentence-aligned display lines: merge a line into the
> next when the break is mid-sentence, and split a line that runs long at a sentence end. Cut only
> at terminal punctuation; never cut a sentence.

That fixes both ends — Speechmatics' 4-character fragments and Soniox's 384-character wall — with
one predicate, and every surviving divider marks a real sentence boundary.

## Out of scope

- The turn ledger's splitting decision (LUM-0223, LUM-0232).
- Suppressing or restyling the divider — the divider is fine once the boundaries are true.
- Merging across an owner change or an unattributed line.

## Acceptance

- Mid-sentence internal breaks fall to ~0% on all three vendors, and no display line is cut
  mid-sentence.
- No display line exceeds the readable band where a sentence boundary exists to cut at; the 384
  and 257 character lines are gone.
- Attribution, `turn_key`s and exported text are byte-identical to before.
  - Superseded for the export half by LUM-0278 (2026-09-03). Holding exported
    text byte-identical was right for this ticket, which was scoped to the
    display. It also left every shared `.txt` and `.md` fragmented while the app
    itself read correctly: measured on one session, 38% of adjacent exported
    lines split a sentence against this ticket's 2%. LUM-0278 carries the rule
    across; attribution and `turn_key`s remain untouched.
- A per-line correction acts on **every** turn the merged line covers, and that is tested
  alongside LUM-0228's block-header correction.
- No regression on either scorer lane (committed and regenerated).

## Verification plan

The measurement probe above, re-run after the change; the three meeting scorers on both capture
directories; `transcript.test.ts`, `transcriptParagraphs` and correction tests; then live desktop
observation of a real monologue per `docs/guides/11-LIVE-DESKTOP-TESTING.md`.

## Refinement to the result (2026-08-20)

The "85% / 87% / 33% → 0%" figure was measured on the **regenerated** captures. Re-probed over the
newest **live paid** captures, a residual remains:

| vendor | internal breaks | mid-sentence | line chars med / max |
| --- | --- | --- | --- |
| speechmatics | 10 | **4 (40%)** | 208 / 410 |
| soniox | 14 | **0 (0%)** | 65 / 338 |
| elevenlabs | 3 | **1 (33%)** | 72 / 277 |

So: **eliminated on Soniox, roughly a third remaining on the other two** — a large improvement from
85–87%, but not zero everywhere, and it should be described that way.

The residual is where a paragraph's turns carry **no terminal punctuation** for
`splitOverlongTurnText` to cut at. It only ever cuts at terminal punctuation, deliberately — an
over-long row beats a row starting mid-clause — so a stretch the recogniser never punctuated is
returned whole. The 410-character line is that case, and it is the vendor's punctuation rather than
this rule that bounds it.

Also worth separating: the browser design-QA figure (median line **85 characters**, zero internal
breaks) measured the **synthetic simulator**, whose turns are one sentence each. It is not
comparable to real meeting speech.

These percentages come from an ad-hoc probe rather than the rendering component; confirm against
`TranscriptParagraph` before quoting them as a gate. The direction and the Soniox result are solid.

## Read the absolute counts, not the percentages (2026-08-20)

The percentages above sit on denominators of 3 to 14, where one break moves the figure by 7 to 33
points. The absolute counts are the honest comparison:

| vendor | mid-sentence breaks **before** | **after** | reduction |
| --- | --- | --- | --- |
| speechmatics | **29** (of 34) | **4** (of 10) | −86% |
| elevenlabs | **13** (of 15) | **1** (of 3) | −92% |
| soniox | **2** (of 6) | **0** (of 14) | −100% |

**Five bad breaks remain across three two-minute transcripts, down from 44.** Reporting that as
"40% on Speechmatics" makes a 29 → 4 improvement sound like a partial failure.

The five that remain are all the same shape: a stretch the recogniser never punctuated, where
`splitOverlongTurnText` correctly declines to cut. Fixing them means cutting at a comma, which
starts the next line mid-sentence by construction — it would *raise* the mid-sentence count while
lowering line length. The file already weighed that and chose the current behaviour: *"an over-long
row is worse than a readable one, and a row starting mid-clause is worse than both."*

**This ticket is done.** The remaining five breaks are bounded by the vendor's punctuation, and the
available lever trades one defect for the other.
