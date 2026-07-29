# 0003 — A wrong speaker name outranks an "Unknown speaker" line

**Date:** 2026-07-29
**Status:** Accepted, with conditions. Not yet implemented; nothing shipped.
**Deciders:** product owner / orchestrator (session 6)
**Related:** LUM-0161, LUM-0154, LUM-0103, LUM-0146, LUM-0068;
`docs/project/handoffs/session6/W12-degenerate-attribution.md` §3,
`docs/project/handoffs/session5/W8-subfloor-turns.md` §6c

## Context

Lumen attributes each transcript row to a speaker. For **short** rows the shipped rule
(`live_transcript_buffer.rs::local_speaker_evidence:797-814`) inherits the speaker of
whatever kept acoustic run overlaps the row, with the predicate `overlap > 0` — one
millisecond of intersection is sufficient.

A kept pyannote run is **single-speaker by construction**. So when a listener backchannels
inside someone else's turn, the segmenter never separates them and the row inherits the
**floor holder** — precisely the one person who did not say it.

Measured against AMI word-level timing truth **after adversarial review**, on the duration band
these rows actually occupy (250–1200 ms true acoustic extent, established by three independent
estimators) and at the query offset production actually uses: the shipped rule is **13–23%
correct**, against **86–91%** for turns ≥2 s. On the owner's own two meetings it fires on **234**
rows, **161** of them attributed to a named person from the voice library, 69–78% canonical
backchannels. Excluding the ~26% that sit inside one speaker's own continuing turn — where the
rule is plausibly right — leaves **~174 rows and ~101 named attributions** exposed.

**Do not quote the first version of this measurement.** It said "0.0% correct at ≤250 ms (0/9)",
and four things in it were corrected: the Wilson 95% CI on 0/9 is [0.0, 29.9] so the point
estimate was over-precise; the **population transfer was invalid** (only 3–21% of these rows have
a true acoustic extent ≤250 ms; the median is ~600–700 ms); the control is 91.0% own-span and
**85.6%** at the honest 60 ms window; and the shipped rule is **not** literally the rule W8 §6c
rejected — same failure mechanism, different rule.

Two attacks failed and strengthened the finding: window width is near-irrelevant (60/150/300 ms
within noise), so the driver is **turn duration with a step at ~1200 ms — exactly
`MIN_EMBED_SAMPLES`**, which is the mechanism showing itself; and the backchannel lexicon is
**~100% specific** to this class (0/749 and 0/230 whole-row matches among ≥1200 ms rows). A worse
mechanism also surfaced: **the stamp leads the audio** by 80–115 ms median where normal rows sit
at +0/+10 ms, so the production query window usually contains **none of the utterance's own
audio**.

The same failure **mechanism** was already rejected in session 5 when proposed as a *fix*
(0–16% correct vs an 87.5–93.8% control). Note the precise form: W8 §6c rejected *window-dominant
owner over ±500–2500 ms*, while the shipped rule is *max-overlap over the row's own 60 ms*. They
are **different rules that converge**, because timeline entries are ≥1.2 s kept runs so a 60 ms
probe inside one returns that run's owner anyway. "The rejected rule is what shipped" is a
rhetorically stronger sentence than the evidence supports; the defensible one is that the
mechanism and the signature are the same.

## The decision

**When the system cannot attribute a line with reasonable confidence, it must say so rather
than guess. "Unknown speaker" is preferred over a name that is probably wrong.**

**Amended 2026-07-29, same day:** ship that abstention **together with** demoting the resulting
unattributable micro-utterances out of the speaker-attributed block layout. Measured, the pair
*reduces* on-screen Unknown lines below today's while removing every contaminated named line —
so the trade-off this decision was framed around is avoidable. See condition 4.

## Why

A transcript is used for **recall and accountability**. A wrong *name* on an utterance is an
**active falsehood about an identifiable person**; "Unknown speaker" is merely an absence.
Those are not symmetric harms, and a rule that is wrong roughly three times in four is not a
close call.

The wrong name is also the **silent** failure of the two, and this product's standing rule is
to prefer the failure that is loud. An Unknown line announces its own uncertainty and invites
correction. A wrong name looks exactly like a right one, and it **propagates** — into the
recap, and into the assistant, where it is quoted back as fact.

The owner's loudest complaint is the volume of "Unknown speaker" lines, and this decision
makes that number **worse**. That is accepted deliberately: his complaint is about a
*symptom*. He sees Unknown lines and infers the system failed. He has not been told that the
alternative currently in place is silently putting words in his colleagues' mouths.

## Conditions

This decision authorises **preparation**, not shipping.

1. **Native replay, not static simulation.** The numbers behind it come from a greedy replica.
   This path is adjacent to the one where a duration-threshold change was unit-test green and
   regressed WER **0.0253 → 0.0823**.
2. **The cost stays visible.** Blanket abstention gives **(a) 0 rows repaired, (b) −129 / −105
   rows attributed, (c) 13–23% of what is withdrawn was correct** — so roughly 20–30 and 15–25
   of the withdrawn names were right. That is a real loss, not a rounding error. It takes
   on-screen Unknown lines **73 → 140 (+67)** and **88 → 144 (+56)**.
   **A sandwich-aware variant is strictly better and should be the first thing measured:**
   keeping the rows that sit between the *same* long speaker on both sides — where the rule is
   plausibly right — cuts the cost to **+38 / +34** while still withdrawing ~174 rows and ~101
   named attributions. Both halves must be stated plainly wherever this is reported, and
   **never buried under "correctness improved"**.
3. **The one missing measurement must exist first.** Every correctness figure above is computed
   on the replay's *sparse, non-overlapping* kept-run timeline. Production's timeline carries
   **+135% / +77% more context windows, and they overlap** (LUM-0163) — which changes both the
   attribution rate and the tie-break. **Nobody has scored this rule on a production-faithful
   timeline.** LUM-0163 is both the confound and the blocker; sequence it first.
4. **The dichotomy WAS challenged, and it dissolved. Ship abstention TOGETHER WITH demotion,
   not alone.** Measured through the **real** `groupIntoSentences` / `speakerCaptionName`
   functions (imported, not replicated, so the instrument cannot drift), reproducing the
   published 73/190 and 88/191 denominators exactly:

   | world | UNKNOWN labelled lines, `a6ee2513` | `0e2e0bee` |
   | --- | ---: | ---: |
   | today | 73 | 88 |
   | abstention alone (as originally ruled) | **140 (+67)** | **144 (+56)** |
   | demotion alone | 44 (−29) | 39 (−49) |
   | **abstention + demotion** | **58 (−15 vs today, −82 vs abstention alone)** | **49 (−39, −95)** |

   **Abstention + demotion is the only option measured that improves correctness *and* the
   owner's headline complaint at the same time.** The stated cost of this decision — "+67 / +56
   Unknown lines" — **is avoidable**, and the ruling should not be implemented without the
   second half.

   Two findings make this non-obvious and both must be carried:
   - **"Merge the backchannel into the adjacent line" is ALREADY the shipped behaviour, and it
     is the falsehood mechanism.** `groupIntoSentences` (`transcript.ts:161`) concatenates
     same-speaker adjacent finals, so **94.6% / 90.5%** of the mis-attributed rows are **not
     standalone** — the wrong `yeah` disappears *inside a named person's paragraph*. That
     option must be **rejected**, not chosen: an absorbed falsehood is strictly worse than a
     standalone wrong row, which is at least inspectable and correctable.
   - **The real exposure is therefore larger than "161 rows".** **60 of 190** and **46 of 191**
     on-screen lines that print a **real person's name** contain at least one mis-attributed
     row — **55.6% and 45.5% of all named lines are contaminated.** Abstention takes both to
     **0**.
   - **Demotion cannot replace abstention.** On its own it removes **zero** wrongly-named
     lines, precisely because the bad rows are absorbed rather than standalone. It does not
     substitute for candidate 1; **it pays for it.**
5. **The population objection was raised, tested, and upheld — the decision survives it.**
   An AMI ≤250 ms truth turn is a genuinely short utterance; a Soniox degenerate row is a
   possibly multi-word utterance collapsed onto a single 60 ms decoder frame. Those are **not**
   the same population, which is why the original 0% does not transfer. Re-scored on the band
   that does match (250–1200 ms), and at the offset production really uses, the rule is
   **13–23% correct**. The decision stands on 13–23%; it never needed 0%.

## What this decision does NOT say

- It does **not** authorise inferring a speaker from neighbouring rows. That is separately
  refuted at 0–16% correct and stays refuted.
- It does **not** apply to rows ≥2000 ms, where the same rule measures **91.0%** on their own
  span and **85.6%** at the honest 60 ms window. This is about the short-row regime only, and
  the boundary is not arbitrary — the data show a **step at ~1200 ms**, exactly
  `MIN_EMBED_SAMPLES`, which is where a turn starts earning its own kept run.
- It does **not** mean fewer names is always better. The goal is calibration: a name should
  mean the system is confident.

## Consequences

- LUM-0161 carries the work. LUM-0154's headline count will move in the wrong direction if
  this ships, and that must not be read as a regression.
- Any future attribution change must report **(a) rows repaired, (b) rows attributed,
  (c) fraction CORRECT** — in that order, never (b) without (c). This decision is the fourth
  time a plausible speaker change would have shipped on a count while being mostly wrong.
- **"Backchannel ⇒ a listener said it" is still NOT ESTABLISHED**, by either the author or the
  verifier. It is the other candidate for weakest link, and it is partly circular: the sandwich
  test splits 29/31 and both halves remain ambiguous. A native production-faithful replay with
  **forced alignment on the owner's audio** would settle this and the timeline confound at once,
  and is the single highest-value measurement left in this area.
- **A method rule earned here:** the first statement of this finding was "0% correct", from 9
  samples, on a population that turned out not to match. It was the *verifier* that caught both.
  Report a confidence interval with any rate built on fewer than ~30 observations, and prove the
  test population is the same object as the production population **before** transferring a
  corpus score to it.

## Supersedes / reverses

Nothing. This is the first time the trade-off has been stated explicitly; the current
behaviour is an **unexamined default**, not a prior decision.
