# W31 — adversarial refutation of W26 (recap fabrication)

Read-only. **No source file edited. No git state-changing command run. `~/.lumen` never
opened** — all work against the isolated copy at `scratchpad/iso-root/lumen.db`.

Isolation re-verified independently: `PRAGMA integrity_check` = `ok`; `transcript_segment`
= **95 187** rows, matching ORCH-8's live-store count. Denominators are complete.

Scripts (scratchpad, not committed): `w31/indep.mjs`, `w31/negctl.mjs`, `w31/dupes.mjs`,
`w31/dupes2.mjs`, `w31/ts.mjs`, `w31/actions.mjs`, `w31/custom.mjs`, `w31/probe.mjs`.

---

## Verdict table

| # | W26 claim | verdict |
|---|---|---|
| 1 | 1.3 % ≥8-token no-support; 5.6 % all; 24.1 % not verbatim | **SUSTAINED as computed** — reproduced to the digit |
| 2 | "C is robust, A is extraction-sensitive" | **REFUTED** — C is not robust; it swings 0.4 %→5.2 % on one free parameter |
| 3 | Controls: 135/135, 20/20, 0/111 | **CORRECTED** — negative control never tested the headline metric; not reproducible; 50.7 % of paraphrases pass as "supported" |
| 4 | Confound dead: 0/176 segments newer | **SUSTAINED, one test vacuous** — right answer, wrong evidence |
| 5 | 13.2 % opaque tokens; every `S<n>` is a real unnamed label | **rate CORRECTED to 13.9 %; sub-claim REFUTED** (21/64 match no speaker row) |
| 6 | Timestamps work, 2.3× null | **SUSTAINED and strengthened** — 2.51× under a proper null; my attack failed |
| 7 | Decisions unmeasurable, abstain | **SUSTAINED, under-stated** — true separation is −1.7 pts, not +11 |
| 8 | Custom path 0/12, concentration refuted | **CORRECTED** — direction reverses under a different convention; fully confounded |
| 9 | `a6ee2513` lost 100 % of evidence, n=1 | **SUSTAINED with a correction** — n=1 for the combined shape, n=5 for evidence loss |
| — | Cost/latency not observable locally | **SUSTAINED** |

---

## 1. The headline numbers reproduce exactly — SUSTAINED

I rebuilt the population from scratch and got W26's numbers to the digit:

| quantity | W26 | W31 independent |
|---|---|---|
| quote-claims | 1 688 | **1 688** |
| A — not verbatim | 406 = 24.1 % | **406 = 24.1 %** |
| B — cov < 0.8 | 235 = 13.9 % | **235 = 13.9 %** |
| C — cov < 0.2 | 94 = 5.6 % | **94 = 5.6 %** |
| C, ≥5 tokens | 2.6 % | **2.6 %** |
| C, ≥8 tokens | 1.3 % | **1.3 %** |

### Premises I attacked and could not break

**Is `transcript_context` a post-hoc lookup (which would make the metric circular)?** No.
`assemblyai_gateway_recap.rs:1155` reads the model's own `transcript_evidence`;
`:1194` stores it. `prompts/summarize/json_contract.md:23` defines it as
*"1–3 short verbatim quotes"*. There is no lookup path: every other reference to
`transcript_context` in the tree is persistence, sync, or re-emission. **SUSTAINED.**

**Is `transcript_segment.text` really what the model saw?** Effectively yes, and the
residual error is in W26's favour. The prompt is built by
`transcript_lines_to_timestamped_transcript` (`ipc/recap_summary.rs:227-244`) — no
truncation, text passes through `.trim()`. Before that, `coalesce_model_transcript`
(`model_transcript.rs:32-70`) merges same-speaker fragments **joined with a single
space**, which is exactly W26's haystack construction. Chunking is at 100 000 chars
(`assemblyai_gateway_recap.rs:364`); matching a chunked meeting's quotes against the
whole transcript is *more* permissive, so it under-counts. W26's naive segment join also
allows a quote to match across a **speaker boundary**, which reality does not — again
under-counting. **SUSTAINED, conservative.**

**Soft-deleted rows.** `get_transcript_segments` (`db/mod.rs:6546`) has **no
`deleted_at` filter**, so the model would have seen soft-deleted segments that W26's
haystack excludes. This would have inflated fabrication — except there are **0** such
rows in the entire database. The filter is a no-op. **Attack failed.**

### The next extraction defect — found, and immaterial

The task asked for the defect after v3. It exists. v3's fix was to stop treating `'` as
a quote delimiter; that broke the cells where the model emitted its quotes as a
bracketed array of single-quoted strings:

```
[ 'Probably vulnerability management. (01:13-01:16)', 'we replaced one of our scanners with SemGrip (00:24-00:28)' ]
```

`stripCitations` (`/\[[^\]\n]*\]/g`) then **deletes the entire cell**, and the empty
remnant falls into the excluded "under 3 tokens" bucket. **11 real quote-claims are
silently dropped from the denominator.** A second, smaller defect: 11 lines contain
exactly one quoted span embedded in prose, and W26 keeps the whole line including the
prose (`"our entire roadmap is completely public" and GA timing discuss points appear in
the transcript`).

I built variant **X1** (quoted-span-preferred extraction; strip only time-shaped
brackets). It recovers those claims — and moves nothing:

| | W26 v3 | X1 |
|---|---|---|
| claims | 1 688 | 1 705 |
| A | 24.1 % | 23.9 %-equivalent |
| C | **5.6 %** | **5.6 %** |
| C ≥8 tok | 1.3 % | 1.2 % |

**The extraction attack failed.** W26's numbers are not an artifact of its extractor.

Other hazards checked and cleared: 0 HTML entities, 0 non-breaking spaces, 0 literal
`\n`, only 2 non-NFC cells (both sides are NFKC-normalised), smart quotes and em-dashes
already folded by the tokenizer.

---

## 2. "C is robust, A is extraction-sensitive" — REFUTED

This is the load-bearing methodological claim and it does not hold.

W26 tested robustness by varying the **extraction** stage (v1→v2→v3) and observed C sit
still at 6.5→5.6→5.6. It never varied the free parameter **inside** the metric.
`coverage()` credits a matched run only when it reaches `MIN_TOK`, hard-coded to 3.
That is a convention, not a measurement:

| MIN_TOK | C (all 1 688) | C (≥8 tokens) |
|---|---|---|
| 2 | 1.5 % [1.1, 2.2] | **0.4 %** [0.2, 1.0] |
| **3 (W26)** | **5.6 %** [4.6, 6.8] | **1.3 %** [0.8, 2.2] |
| 4 | 14.0 % [12.5, 15.8] | **2.4 %** [1.6, 3.5] |
| 5 | 24.8 % [22.8, 26.9] | **5.2 %** [4.0, 6.8] |

Identical under X1 extraction, so this is the metric, not the extractor.

**The headline "1.3 % [0.8, 2.2]" is 0.4 % or 5.2 % under equally defensible neighbouring
settings — a 13× range that the published Wilson interval excludes entirely.** The
Wilson CI quantifies sampling error only; the dominant uncertainty here is
specification, and it is unreported.

This is the same failure the project already retracted once: *"a ceiling table was the
most favourable of five overlap conventions."* W26 avoided that trap on convention A
(it published all three and flagged A) and walked into it on the number it chose to
headline.

Convention A carries a second, undisclosed axis too — whether `…` splits a quote into
independently-matched fragments:

| A convention | rate |
|---|---|
| ellipsis-split, sub-3-token fragments dropped (W26) | 24.1 % |
| ellipsis-split, all fragments tested | 23.9 % |
| **no ellipsis split (whole quote contiguous)** | **38.3 %** |
| character-level containment, no split | 36.3 % |

---

## 3. Controls — CORRECTED. The negative control never tested the headline.

The positive controls (135/135, 20/20) are fine but weak: they prove the matcher finds
spans lifted verbatim out of the haystack, which is the easy case.

**The negative control tests convention A only.** `control.mjs:87` scores foreign-meeting
quotes with `longestRun(...) === t.length` — strict, i.e. A. The headline is C, and
**C was never negatively controlled at all.**

**It is also not reproducible.** Running W26's own design (first 40 meetings, pairs
`i`↔`i+1`, 3 quotes each) I get **2/113**, not 0/111. And the result is an artifact of
the arbitrary pairing:

| pairing | spurious strict matches |
|---|---|
| offset +1 (W26 ran this) | 2/113 = 1.8 % |
| offsets +3, +5, +7, +11, +19 | 0 % |
| offsets +2, +13, +17, +23 | 0.9–2.7 % |
| **nearest-duplicate meeting** | **188/511 = 36.8 %** |

### Harder negative controls, scored at the headline threshold

"Classified SUPPORTED" = `coverage ≥ 0.2`, i.e. **not** counted as fabrication.

| control (n≈1 301, quotes ≥6 tokens) | MIN_TOK=3 | interpretation |
|---|---|---|
| real quotes vs own meeting (positive reference) | 97.9 % supported | metric accepts the truth |
| N1 foreign meeting | 9.8 % supported | rejects the unrelated |
| **N3 word-shuffled genuine quote** | **9.0 % supported** | responds to contiguity, not just vocabulary — **my attack failed here** |
| **N4 paraphrase of a genuine quote** | **50.7 % supported** | **half of all paraphrases pass** |

**N4 is the finding.** W26 states the dominant failure mode is *"paraphrase presented as
quotation"* — and the metric it chose as the headline has roughly **50 % sensitivity to
exactly that mode.** C = 5.6 % is therefore a floor on a much narrower phenomenon
(near-total absence of any counterpart), not a measure of fabrication. Convention A,
which W26 demoted, is the one that actually tracks the stated failure mode.

N3 is worth recording as a *failed* attack: I expected coverage to be vocabulary
overlap in disguise, and it is not — shuffling a genuine quote destroys its score.

---

## 4. The confound — SUSTAINED, but one of the two tests has zero power

W26 reports two tests. One is real, one cannot fail.

- *"segments newer than their summary: 0/176"* — **valid.** I get 0 at **any** margin,
  not just +60 s.
- *"segments `updated_at` after their summary: 0/176"* — **vacuous.**
  `transcript_segment.updated_at` is **NULL on 95 187 of 95 187 rows**. The column is
  never written. The test could not have returned anything else.

I then made the same mistake and caught it: `row_version = 1` on all 95 187 rows looks
like proof of no updates, but `row_version = row_version + 1` is never applied to
`transcript_segment` either (only `voice_profile*` and one content table). Equally
vacuous.

**The valid argument is code-level.** `UPDATE transcript_segment SET text = ...` exists
exactly once (`db/mod.rs:2109`) and is `#[cfg(test)]`. Every production update touches
`speaker_id` or `user_id` only (`db/mod.rs:2899, 5881, 8383, 8404, 8462`). There is no
path that rewrites segment text. Additionally: 0 soft-deleted segments, 0
`manually_edited_at` on 899 sections.

Reverse direction W26 did not check: **1 summary** (`dbe08a0f`, meeting `13a9d9d8`) had
speaker rows relabelled after summarisation. Text is unaffected, so the quote metric is
untouched; it is a minor caveat for the attribution measurement only.

**Conclusion unchanged, evidence replaced.** Worth correcting because the next reader
will otherwise reuse a test that cannot fail.

---

## 5. Action items — rate CORRECTED upward, sub-claim REFUTED, mechanism partly DECIDED

**W26's sub-claim is false.** It states: *"Every `S<n>` matches a real `speaker.label`
row in that same meeting with `name = NULL`."* Checking all 64 distinct (item, token)
pairs:

| | count |
|---|---|
| matched a `speaker.label` with `name IS NULL` | 43 |
| matched a `speaker.label` that has a name | 0 |
| **no `speaker.label` of that name exists in the meeting** | **21 (33 %)** |

Meeting `ffef0064` has labels `L1`–`L19` and **no `S` labels at all**, yet ships
`S5: Add VS Code integration items ...`. Meeting `44a4d715` has `L1`–`L13` plus `S5`,
yet ships action items owned by `S1`, `S2`, `S3`.

**This decides the mechanism W26 called undecidable.** W26 offered (a) raw label leak via
`resolve_speaker_names_for_recap`'s `.unwrap_or_else(|| ln.speaker_label.clone())`
(`post_meeting.rs:730`), or (b) the model abbreviating `Unidentified speaker 4` → `S4`,
and said the two could not be separated because the anonymous ordinal and the label
coincide. **In L-labelled meetings they do not coincide** — there is no `S`-shaped label
to leak, so (a) is impossible and **(b) is proven present.** Both mechanisms may operate;
model invention is now established, not hypothetical. This matters for the fix: a guard
that validates output tokens *against the meeting's known labels* would miss 33 % of
cases. The guard must be on **label shape in the output**.

**The 13.2 % is measured with a regex that produces both its numerator and its
denominator.** Sampled "owner" strings the `^([^.;:\[]{2,60}?)\s+to\s+\p{L}+` regex
extracted include `"Add ticket 10530"`, `"Remind teams"`, and
`"Finish toggle ticket PRs today, test locally, and raise"` — not owners. And the
numerator misses every non-`to`-verb shape: `S2: Clean up conference page`,
`Imran/S1: Confirm integration tests`, `S7 (Andres): Reorder epic steps`. **28 action
items containing a bare `S<n>` are not counted.**

Regex-independent measurement — count any bare `S<n>` token anywhere in the item text:

| denominator | rate |
|---|---|
| all action items on transcript-bearing meetings | **57/410 = 13.9 % [10.9, 17.6]** |
| cited action items | 57/390 = 14.6 % [11.5, 18.5] |
| owner-parsed action items (W26's denominator) | 57/189 = 19.6 % [14.5, 25.8] |

**Corrected headline: 13.9 % [10.9, 17.6]**, on a denominator that does not depend on
the instrument. W26's 13.2 % is close by coincidence — its numerator undercounts by
more than half and its denominator is the smallest of the three.

`validate_recap_identity_certainty` (`assemblyai_gateway_recap.rs:998-1015`): **confirmed
exactly as W26 describes** — matches only `unidentified speaker` / `unknown speaker`,
only in `title` and `session_list_title`. `S1` passes. 0/410 action items contain either
marker string, so the guard is inert on this surface.

---

## 6. Key timestamps — SUSTAINED and strengthened. My attack failed.

I attacked the null baseline on the theory that uniform-random draws land in sparse
regions where a ±30 s window simply holds fewer words, making the 2.3× a density
artifact. **It is not.**

| measure | value |
|---|---|
| n | 761 (reproduces W26) |
| overlap at cited time | **47.6 %** (reproduces W26) |
| uniform-random null | 21.2 % → 2.24× |
| **within-meeting label permutation null** | **19.0 % → 2.51×** |
| density-matched random null | 24.3 % → 1.96× |
| content words, cited window | 69.2 |
| content words, random window | 69.1 → **ratio 1.00** |
| cited beats permuted cited | 530/759 = **69.8 %** [66.5, 73.0] |
| zero overlap at cited time | 117/761 = 15.4 % (reproduces W26) |

The permutation null is the correct one: it holds the exact set of cited windows fixed
and breaks only the label↔time pairing. It gives a **larger** separation than W26
reported. The density confound is dead on measurement, not assertion.

**W26's claim 6 stands as written and is if anything understated.**

---

## 7. Decisions — SUSTAINED; the abstention was correct and under-stated

| measure | value |
|---|---|
| commitment language at cited window | 228/331 = **68.9 %** (reproduces W26) |
| uniform-random null (20 draws) | 61.5 % (W26's single draw: 57.7 %) |
| **within-meeting permuted cited window** | **70.6 %** |

Under the proper null the cited windows contain commitment language **less** often than
other cited windows in the same meeting. The separation is **−1.7 points, not +11.**

W26 wrote *"an 11-point separation cannot distinguish a real commitment from restated
discussion."* The truth is stronger: there is **no separation at all**, and the 11 points
were themselves an artifact of drawing the null uniformly. Abstaining was right; the
stated reason understates how completely dead the proxy is. Nothing here should ever be
quoted as a defect rate.

---

## 8. Custom template — CORRECTED. The 0/12 is a convention artifact on a confounded sample.

0/12 reproduces under W26's convention. It does not survive contact with what the sample
actually is.

**All 12 custom quote-claims are Bengali**, from **one meeting** (`9031e43c`), on **one
date**, in **2 recaps** with 2 sections each. And they are structurally atypical:

| | cells | cells using ellipsis |
|---|---|---|
| custom | 4 | **4 = 100 %** |
| builtin | 731 | 195 = 26.7 % |

Every custom cell elides with `…`. W26's convention A splits on `…` and tests each
fragment separately — **the single convention most favourable to this sample's style.**
Under character-level containment the result reverses:

| convention | custom | builtin |
|---|---|---|
| A (ellipsis-split, W26) | **0/12 = 0 %** | 24.2 % |
| **character-level containment** | **9/12 = 75 %** [46.8, 91.1] | 36.0 % |

Template is perfectly collinear with meeting, language, date, and quote style — the
exact confound structure this project retracted a drain-time finding over. **No
comparison is possible.**

W26's weak conclusion survives: there is no evidence *for* concentration on the custom
path, both custom recaps predate the validator, and F1 remains untested at runtime. Its
stronger phrasing — *"the 0/12 runs in the opposite direction"* — is **not supportable**
and should be struck.

Incidental correction: W26 says *"two quote cells contain Bengali text."* It is **9
cells across 3 summaries and 2 meetings** (4 custom on `9031e43c`, 5 in `smart_recap`
`94be6626` on `4150985d`).

---

## 9. `a6ee2513` — SUSTAINED with a correction

Confirmed exactly:
- **Exactly 1** summary in 181 has every section with **both** `transcript_context` NULL
  and `anchor_time_s` NULL: `0a48085b`, `smart_recap`, 2026-07-28 14:47, live.
- Decisions section `LENGTH(content) = 0`.
- The 6 neighbouring recaps of 2026-07-25→28 are **0/5 on both** — W26 accurate.
- Not chunking: 33 232 chars < 100 000.
- `fallback_notice` NULL on **181/181**.

**Correction to the framing.** **5** summaries lost 100 % of their `transcript_context`
(`c772de2d`, `c8454764`, `59d3f05b`, `b184e609`, `0a48085b`). The first four kept
**every** anchor. So "lost 100 % of its evidence" is n=5; "lost evidence *and* anchors"
is n=1. W26's uniqueness claim is true only on the conjunction, which it should say.

**My own hypothesis, refuted.** I suspected `smart_recap` was a regressing template.
It is not: `smart_recap` NULL-context rate is **10.0 %** (6/60 sections) against
`meeting` at **18.9 %** (158/835). Recorded as a failed attack.

**New evidence W26 did not surface.** That summary still carries **6 key timestamps and
3 action items** — the model was emitting time data at the top level while emitting none
per section. And the guard that should have caught it cannot:

```rust
fn recap_has_supported_content(out: &GatewayRecapOut) -> bool {
    out.sections.iter().any(|section| !section.content.trim().is_empty())
        || out.action_items.iter().any(|item| !item.trim().is_empty())
        || out.key_timestamps.iter().any(|(label, _)| !label.trim().is_empty())
}
```

`assemblyai_gateway_recap.rs:264-273` — **no predicate on `transcript_context` or
`anchor_time_s` at all.** Four non-empty sections satisfy it on the first clause. This is
the code-level substance of LUM-0172 and is stronger than the n=1 anecdote.

**Cause still undetermined offline,** and W26's caution is right. A coherent single-shape
hypothesis exists: `markdown_content_from_value` (`:24-43`) returns `""` for a JSON
object lacking `content`/`text`/`body`, which at `:1157` becomes `None` — and the same
helper feeds section `content` via `deserialize_section_markdown`, which would explain
the zero-length Decisions; omitted `start_time_s`/`end_time_s` explain the NULL anchors.
Unverifiable without the raw gateway response, which is not logged.

---

## Cost / latency — SUSTAINED

Swept **all 33 tables** for `token|cost|usd|usage|latency|elapsed|duration|price|billing|
spend`. Only hits: `meeting.duration_ms`, `recording.duration_ms` — both audio lengths.
**No per-recap cost, token count, or latency exists locally.**

Server side confirmed as W25/W26 state: `apps/api/src/app.ts` computes
`llmCostUsd(result.inTokens, result.outTokens, ...)`, calls `recordUsageEvents`, calls
`finishApiCall` with `estCostUsd`, and returns `usage: { inTokens, outTokens }`.
`parse_proxy_completion` (`cloud/api_client.rs:571-590`) reads **only** `content` and
`finishReason` — `usage` crosses the wire on every response and is discarded.

**Nothing is queryable without the live control plane, which is owner-gated. Confirmed
unmeasurable here.**

---

## Pseudo-replication — a real but immaterial correction

The corpus is not 174 independent meetings. 12-gram shingle comparison (both sides
≥100 shingles, symmetric Jaccard ≥ 0.5) finds **14 multi-meeting content clusters**
covering 49 of 145 sizeable meetings — the same audio re-recorded, e.g. an 8-meeting
"Corporate Events GTM" cluster and a 6-meeting "Hester Prynne" cluster whose members
share identical opening transcripts.

**I over-claimed this on the first pass** (68-meeting cluster) — that was single-linkage
chaining through 2-shingle transcripts. Corrected: **174 meetings ≈ 139 distinct
contents.**

Effect on the headline: negligible.

| clustering unit | mean C rate | 95 % CI |
|---|---|---|
| quote-level (W26 headline) | 5.6 % | [4.6, 6.8] |
| by meeting (W26's own check) | 5.3 % | [3.4, 7.1] |
| **by distinct content** | **5.5 %** | **[3.4, 7.7]** |

The point estimate does not move and the interval widens by ~0.6 pt. **Attack failed;
recorded for the record.** It does matter for the negative control, where 49 meetings
have a near-duplicate available to be paired with.

---

## Attacks I attempted that FAILED

Recorded because a finding that survives a serious attack is worth more than one never
attacked.

1. **Extraction defect after v3** — found two real ones (bracketed single-quoted arrays
   destroyed by `stripCitations`; single quoted span kept with its surrounding prose).
   Fixing both moves C by 0.0 pt.
2. **Circularity** — `transcript_context` is genuinely the model's own field, not a lookup.
3. **Prompt fidelity** — no truncation; coalescing joins with a space exactly as the
   haystack does; chunking and cross-speaker permissiveness both bias toward
   *under*-counting.
4. **Soft-deleted segments hiding model-visible text** — 0 such rows exist.
5. **Unicode / entity / whitespace hazards** — 0 HTML entities, 0 NBSP, 2 non-NFC cells,
   all neutralised by NFKC on both sides.
6. **Timestamp density confound** — cited and random windows hold 69.2 vs 69.1 content
   words. Ratio 1.00. The 2.3× is real.
7. **Timestamp permutation null** — gives a *larger* separation (2.51×) than W26 claimed.
8. **Coverage is just vocabulary overlap** — no; shuffling a genuine quote's word order
   drops it to 9.0 % supported.
9. **`smart_recap` is a regressing template** — no; 10.0 % vs `meeting` 18.9 %.
10. **Content-level pseudo-replication inflates the headline** — real (174→139 units) but
    moves the point estimate by 0.2 pt.
11. **My own 68-meeting duplicate cluster** — self-refuted as single-linkage chaining.

---

## What is still unmeasured

Everything on W26's list stands, plus two additions:

1. **The specification uncertainty on C.** `MIN_TOK` was never justified. Settling it
   needs human labelling of ~100 quote-claims as verbatim / paraphrase / absent, which
   would also calibrate A. Until then C must be published with its MIN_TOK attached.
2. **Whether the model's `S<n>` tokens are invented or leaked, in the 43 meetings where
   an `S`-shaped label exists.** Decided only for the 21 where no such label exists.
   Settling the rest needs the prompt transcript logged for one meeting.

---

## Ticket assessment

**LUM-0171 — HIGH — correctly scoped, severity correct, numbers must change.**
Restate as **13.9 % [10.9, 17.6] of all action items** (57/410, regex-independent), not
13.2 % of a regex-defined subset. Two scope corrections to the fix: (i) it must catch the
colon and slash forms (`S2: ...`, `Imran/S1: ...`), which W26's own numerator missed 28
times; (ii) **it must be a shape guard on the output, not a cross-check against the
meeting's speaker labels** — 33 % of the tokens correspond to no label in that meeting,
so a validity check against known labels would silently pass them. Applying it to
`action_items` as well as `title` remains correct. HIGH is right: measured, frequent,
user-visible, and on the most action-bearing surface.

**LUM-0172 — MEDIUM — correctly scoped, severity correct, evidence is stronger than
stated.** Do not rest it on n=1. The durable defect is that
`recap_has_supported_content` has **no predicate on evidence or anchors**, so any recap
with one non-empty section persists as clean; and `fallback_notice` is NULL on 181/181,
so the degradation channel exists end to end and has never been written. n=5 summaries
lost all evidence, n=1 lost evidence and anchors together. MEDIUM is right.

**LUM-0173 — MEDIUM — correctly scoped, severity correct, but the framing needs two
fixes.** (i) "24.1 %" must never appear without its convention: the same corpus gives
23.9 %, 24.1 %, 36.3 %, or 38.3 % depending on ellipsis and matching conventions. State
it as *"between a quarter and a third, depending on whether `…` is honoured as an
elision marker."* (ii) The proposed fix is **not cheap.** A parse-time substring check
against the transcript is exactly my character-level instrument, and it would reject
**36 %** of quotes the product ships today — including every legitimately elided quote.
Enforcement therefore requires deciding elision policy first; renaming the field to
"supporting excerpt" is the genuinely cheap option and should be presented as the
default. MEDIUM is right — no demonstrated user harm, but it degrades the only offline
grounding-audit surface the product has.

**One addition I would file: the headline metric itself.** W26's C convention is ~50 %
insensitive to paraphrase, the failure mode it identifies as dominant. Any future recap
quality gate built on `coverage < 0.2` will report success while shipping paraphrase as
quotation. That belongs in LUM-0173's acceptance criteria.
