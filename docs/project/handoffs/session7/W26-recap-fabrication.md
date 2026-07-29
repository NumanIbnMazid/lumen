# W26 — recap fabrication measured on the owner's real corpus

Read-only. **No source file was edited by this agent.** Read-only git only. `~/.lumen`
was opened by me exactly twice (one `md5`, one `ls`); original md5 verified
`f65fdb9dc12c6d2c53f83c46745e8231` at start and unchanged.

This closes W25's open item 3: *"whether recap claims are span-supported. Nobody has
measured recap precision, on any data, ever."*

---

## 0. Setup, and the isolation caveat I must state first

Working copy: `scratchpad/iso-root/lumen.db`. Row counts match W25 exactly
(**181 summaries**, 899 sections, 426 action items, 773 timestamps, 334 meetings,
95 187 transcript segments).

**Caveat — the copy is missing the WAL.** Live `~/.lumen` carries `lumen.db-wal`
(3 048 832 bytes, mtime 13:11); the copy has `lumen.db` + `lumen.db-shm` and **no
`-wal`**. The copy's header bytes 18/19 are `01 01` (rollback-journal), so it reads as
a self-consistent non-WAL database — SQLite is not silently ignoring a journal.
Bounding what this could hide: the copy contains **zero** rows dated 2026-07-29 in
`meeting`, `transcript_segment`, or `summary`; its newest summary and newest meeting
are both the owner-named `a6ee2513` "AI Assistant Demo Review" (2026-07-28). Both
owner-named meetings are present. **All numbers below are for the population through
2026-07-28.** I did not read the WAL (it is inside `~/.lumen`); if a recap was
generated on 2026-07-29 it is outside every denominator here.

---

## 1. FABRICATION — the headline

### The instrument, and why no LLM run was needed

`summary_section.transcript_context` is the persisted round-trip of the model's own
`transcript_evidence` field. Verified in both directions:

- `assemblyai_gateway_recap.rs:1155` `let ev = s.transcript_evidence.and_then(...)` → `:1194` `transcript_context: ev`
- `assemblyai_gateway_recap.rs:399` re-emits `"transcript_evidence": section.transcript_context`

and `prompts/summarize/json_contract.md` defines it as:

> `"transcript_evidence": string | null — 1–3 short verbatim quotes supporting the section"`

**That makes fabrication decidable offline with no judgment call about "what counts as
a claim".** The model asserted a string is *a verbatim quote from this meeting*. Either
it occurs in that meeting's transcript or it does not.

The transcript the model saw is exactly `transcript_segment.text`: `post_meeting.rs:73-97`
rewrites only the **speaker label**; `turn.text` passes through untouched.

### Controls (run before any rate was believed)

| control | result |
|---|---|
| Positive — verbatim spans lifted out of the transcript, in-segment | **135/135 matched STRICT** |
| Positive — spans deliberately straddling a segment boundary | **20/20 matched STRICT** |
| Negative — real quotes tested against a *different* meeting | **0/111 spuriously matched** |

### The confound that would have killed this finding — tested and dead

If the transcript had been re-run or edited after summarization, low match rates would
be an artifact rather than a model failure. Both directions checked over all 176
quote-bearing summaries:

- segments newer than their summary (+60 s): **0/176**
- segments `updated_at` after their summary: **0/176**

The transcript I match against is the transcript the model was given.

### Denominator and sampling method

**Not a sample — the complete population.** Every non-empty `transcript_context` cell
in the database: **735 sections → 1 688 extracted quote-claims**, across **176
summaries / 174 meetings**, all of which have transcript segments present. Excluded and
counted separately: 7 model abstentions ("No explicit decisions documented in the
transcript"), 105 fragments under 3 tokens. Zero of these cells are LZ1-compressed
(W25's trap applies to `content`, 17/899 rows, which I decoded via
`db/long_text_codec.rs`).

### The result, three conventions side by side

| convention | definition | rate | 95% Wilson CI |
|---|---|---|---|
| **A — not verbatim** | some fragment is not a contiguous token match | 406/1688 = **24.1 %** | [22.1, 26.1] |
| **B — substantially unsupported** | < 80 % of quote tokens covered | 235/1688 = **13.9 %** | [12.4, 15.7] |
| **C — no support at all** | < 20 % of quote tokens covered | 94/1688 = **5.6 %** | [4.6, 6.8] |

By quote length, because short fragments are where extraction noise lives:

| band | n | C (no support) | 95% CI |
|---|---|---|---|
| ≥ 3 tokens (all) | 1688 | 5.6 % | [4.6, 6.8] |
| ≥ 5 tokens | 1437 | **2.6 %** | [1.9, 3.6] |
| ≥ 8 tokens | 1015 | **1.3 %** | [0.8, 2.2] |

Clustered by meeting (avoids pseudo-replication from meetings contributing many quotes):
mean per-meeting C rate **5.3 %**, median **0 %**, and **43/172 meetings** carry ≥ 1
unsupported quote.

### Which number is defensible, and which is not

I built the extractor three times. Each time I inspected the failures before reporting,
and each time found defects **in my own instrument**, not the model's output:

| version | fix applied | A (not verbatim) | C (no support) |
|---|---|---|---|
| v1 | — | 76.2 % | 6.5 % |
| v2 | strip `[MM:SS]` citations; split multi-quote lines; classify abstentions out | 32.7 % | 5.6 % |
| v3 | stop treating `'` as a quote delimiter (it shattered "haven't", "don't", "it's") | **24.1 %** | **5.6 %** |

**C is robust (6.5 → 5.6 → 5.6). A is extraction-sensitive (76.2 → 32.7 → 24.1).**
So the headline is C, and A must be quoted only with its convention attached. Had I
reported v1, I would have published a 76 % fabrication rate that was three-quarters my
own regex.

### What this does and does not establish

**Establishes:** on the owner's entire real corpus, **1.3 % of substantial (≥ 8 token)
strings the product presented as verbatim meeting quotes have essentially no
counterpart in that meeting** (CI [0.8, 2.2]); and **24.1 % of all "verbatim quotes"
are not verbatim**.

**Does not establish:** that the *body* of the recap is factually wrong at that rate.
Inspecting the C-tail, the dominant failure is **paraphrase presented as quotation** —
e.g. `"We will keep the interface open-ended; no forced combo box"`,
`"Provider strategy: Azure Foundry preferred; Gemini not supported"`. These read as
summary prose, not speech. The meeting may well have covered the topic; what is
demonstrably false is the *verbatim* claim. Judging whether the underlying assertion is
true needs a human reading the transcript, which I did not do at scale.

**The confound I did not control:** quote-field fidelity is a proxy for body-claim
fidelity, and I have not shown the two correlate. A model could quote sloppily while
summarizing accurately, or the reverse.

---

## 2. DECISIONS — I could not measure this, and here is why

Proxy: for each bullet in a section titled `*decision*` (178 sections, 374 bullets,
331 with a parseable citation), test whether the cited ±20 s window contains commitment
language (`we'll`, `let's`, `agreed`, `decided`, `approved`, `going to`, …).

| | rate |
|---|---|
| cited window contains commitment language | 228/331 = **68.9 %** [63.7, 73.6] |
| **same test at a random window (null control)** | 191/331 = **57.7 %** |

**The null control kills the metric.** Commitment language appears in 57.7 % of
*randomly chosen* windows of the same size, because "we'll", "let's" and "going to" are
ubiquitous in ordinary speech. An 11-point separation cannot distinguish a real
commitment from restated discussion. **The 31.1 % of decision bullets whose cited span
lacks commitment language is not a defect rate and must not be quoted as one.**

**What would settle it:** ~100 decision bullets hand-labelled by the owner as
commitment vs restated discussion, on his own meetings. Nothing offline substitutes.
I state this as unmeasured rather than publishing the flattering 68.9 %.

---

## 3. ACTION ITEMS

Population: 410 action items on meetings with transcripts.

| measure | value |
|---|---|
| carry a parseable `[MM:SS]` citation | 390/410 = **95.1 %** |
| have a parseable owner phrase ("X to \<verb\>") | 189/390 = **48.5 %** of cited |
| **owner is an opaque diarization token only** (`S1`, `S3`, `S9`, `S4/S1`) | **25/189 = 13.2 %** [9.1, 18.8] |
| owner is opaque token + human name (`S4 (Cormac)`) | 4/189 = 2.1 % |

Real examples shipped to the owner:

```
S1 to ping S4/Cormac to add "top five plan" input. [19:47-19:59]
S9 to add GitLab as a line item in the competitor spreadsheet ... [24:08-24:35]
S3 to run the proposed one-word team name ("enrichment") by David DeSanto. [03:32-04:20]
S7 to relay decision to management to keep Tamsin and proceed with offloading ... [30:51-31:24]
```

**These are not names.** Every `S<n>` matches a real `speaker.label` row in that same
meeting with `name = NULL` and `match_source = 'unknown'`. The JSON contract explicitly
forbids this — *"Never copy these labels into `title` … never describe them as named
participants"* — and `validate_recap_identity_certainty`
(`assemblyai_gateway_recap.rs:1002-1015`) only rejects the substrings
`unidentified speaker` / `unknown speaker`, **and only in the title**. `S1` matches
neither term and is not in a title, so it passes every guard in the product.

**Mechanism — two candidates I could not separate offline.** `recap_safe_speaker_labels`
(`post_meeting.rs:34-56`) never emits `S1`; it emits the name or `Unidentified speaker N`.
So either (a) the raw label leaks — `resolve_speaker_names_for_recap`
(`post_meeting.rs:730`, the production path) ends in
`.unwrap_or_else(|| ln.speaker_label.clone())`, which passes an unmapped label straight
through — or (b) the model abbreviated `Unidentified speaker 4` to `S4`. I cannot
distinguish them, because the anonymous ordinal is assigned in the same order as the
labels, so ordinal 4 and label `S4` coincide. **What would settle it:** log the actual
prompt transcript for one meeting and grep it for `S4`. The *user-visible harm is
identical either way*, so the ticket does not depend on resolving this.

### Owner-attribution correctness — an upper bound only

For the 160 human-named owners checkable against their cited window, the owner's name
is **not spoken or addressed in the cited ±20 s window in 54/160 = 33.8 %** [26.9, 41.4].

**This is an upper bound, not a mis-attribution rate,** and I could not decompose it as
the brief asked. It conflates:
1. genuinely wrong owner, and
2. owner correctly inferred from *who was speaking* (a name need not be uttered).

Separating them requires knowing who spoke, and **1 571 of 1 754 speaker rows have
`name = NULL`; only 36 of 179 summarised meetings have any named speaker at all**. The
ground truth does not exist in the owner's data.

The LUM-0161 confound the brief asked about **is present but minor**: of the 54, only
**9** sit in a window dominated by short rows (≥50 % of rows ≤3 content words). So bad
short-row speaker labels explain at most ~17 % of the unsupported attributions; the rest
are not explained by LUM-0161. (My first attempt at this measurement returned n=14/390
and I nearly reported it — that denominator was an artifact of matching against the
empty `speaker.name` column, not a finding about the model.)

---

## 4. KEY TIMESTAMPS — do they point where they claim?

n = 761 `summary_timestamp` rows on live summaries. Test: fraction of the label's
content words present in the transcript ±30 s of `time_s`, **each paired with a null
control** — the same label scored at 5 random times in the same meeting.

| measure | value |
|---|---|
| mean label-word overlap **at the cited time** | **47.6 %** |
| mean overlap at a **random** time (null control) | **20.5 %** |
| cited beats random | 536/761 = **70.4 %** [67.1, 73.6] |
| **zero** label-word overlap at the cited time | 117/761 = **15.4 %** [13.0, 18.1] |
| no better than random | 225/761 = **29.6 %** [26.4, 32.9] |
| out of range (> meeting duration) | 11/761 = **1.4 %** |

**Verdict: key timestamps are genuinely informative — 2.3× the null.** This is the one
place the recap pipeline measurably works, and it should be reported as such. The
failure tail is nonetheless real: **15.4 % of jump-to-moment controls land somewhere
with no lexical relationship to their own label.**

The 11 out-of-range rows are consistent with W25's finding that `key_timestamps` is a
bare passthrough (`:1199-1202`) with no clamp — unlike section anchors, which are
normalised.

---

## 5. CUSTOM TEMPLATE PATH — the brief's hypothesis is REFUTED on this data

The brief predicted: *"if fabrication is concentrated anywhere it should be here."*

**It is not.** The 2 custom recaps (both on meeting `9031e43c`, both 2026-06-09, one
soft-deleted) contribute 12 quote-claims:

| convention | custom | builtin |
|---|---|---|
| A — not verbatim | **0/12 = 0 %** [0, 24.2] | 24.2 % |
| B — substantially unsupported | **0/12 = 0 %** | 14.0 % |
| C — no support at all | **0/12 = 0 %** | 5.6 % |

Every quote in both custom recaps is verbatim. Combined with W25's finding that 8/8 of
their action items carry well-formed in-range citations, **the only two custom-template
recaps in existence would have passed the guards that F1 says are switched off.**

**This is a signal, not a rate.** n = 12 quotes from 2 recaps on 1 meeting; the CI
[0, 24.2] cannot exclude a rate as bad as the builtin path. And both predate the
validator (2026-07-19), so as W25 established, **no guarded-vs-unguarded comparison
exists in this data.** F1 remains untested at runtime. But the specific claim that
fabrication is *concentrated* on the custom path has no support in the owner's data,
and the 0/12 runs in the opposite direction.

---

## 6. LANGUAGE — confirmed, and the question cannot be answered here

`SELECT output_language, COUNT(*) FROM summary GROUP BY 1` → **`en`, 181.** All 181,
provider `assemblyai_llm_gateway`, model `gpt-5.2`.

W25 is correct. The F3/F4 hinge — whether a model translates the `Not discussed` /
`Unidentified speaker` markers under a non-English output language — **cannot be
answered from the owner's data at any sample size**, because the exposure is zero. It
needs one deliberate non-English run. I did not invent a result.

(One incidental observation: two quote cells contain Bengali text — `অ্যাগাস্ট ৩` — in
recaps whose `output_language` is `en`. That is mixed-language *meeting content*, not a
translated marker, and does not bear on F3/F4.)

---

## 7. COST + LATENCY per recap

**Desktop: not observable, confirmed.** I enumerated every column of every table in the
local schema for `token|cost|usd|usage|latency|elapsed`. The only hits are
`meeting.duration_ms` and `recording.duration_ms` — both audio lengths, neither a recap
cost or latency. There is **no per-recap cost, token count, latency, or generation
timestamp-pair anywhere in the local database.** `summary.created_at` is a single
instant, so even wall-clock recap latency cannot be reconstructed offline.

**Server: recorded, per W25, and I could not reach it.** W25 refuted W20 correctly —
`apps/api/src/app.ts:2795` (`recordUsageEvents`), `:2797-2810` (`finishApiCall` with
`estCostUsd`), cost computed at `:2766`, and `usage: { inTokens, outTokens }` sent back
at `:2814`. **What is missing:** that is the live control plane. Querying it needs
credentials and a deployed database this agent has no access to, and it is owner-gated
(cost/billing). **This is the one requested measurement I could not make.**

Corroborating W25's "worse defect": `parse_proxy_completion`
(`cloud/api_client.rs:565-590`) reads only `content` and `finishReason` — `usage` is
sent by the server on every response and never read. So even the numbers already
crossing the wire are discarded before they could be persisted.

Also confirmed live: **`summary.fallback_notice` is non-NULL on 0 of 181 rows.** W21's
F11 stands exactly as written — the provenance channel exists end to end and has never
been written.

---

## 8. NEW FINDING — the owner's most recent recap lost 100 % of its evidence

`a6ee2513` "AI Assistant Demo Review" (the meeting the owner named; 1 002 segments,
36.2 min, 33 232 transcript chars) — summary `0a48085b`, 2026-07-28 14:47, the newest
recap in the database:

| position | title | content len | transcript_context | anchor_time_s |
|---|---|---|---|---|
| 0 | At a glance | 553 | **NULL** | **NULL** |
| 1 | Decisions | **0** | **NULL** | **NULL** |
| 2 | Actions | 324 | **NULL** | **NULL** |
| 3 | Risks & open questions | 431 | **NULL** | **NULL** |
| 4 | Discussion | 438 | **NULL** | **NULL** |

Its neighbours are not like this. The other six recaps from 2026-07-25→28 — including
`5540676d` on the other named meeting, `0e2e0bee` "Sentrana - 07/28" — have **0/5**
sections missing quotes and **0/5** missing anchors.

**Consequences, all user-visible:** every section loses its jump-to-audio control; the
Decisions section is empty; nothing distinguishes this from a clean recap because
`fallback_notice` is NULL.

**Not explained by chunking:** 33 232 chars is well under the 100 000-char threshold
(`assemblyai_gateway_recap.rs:364`), so this was a single-pass recap.

**Not a systemic regression** — the monthly trend (2026-05: 0 %, 2026-06: 0.8 %,
2026-07: 25.3 % of sections lacking quotes) is dominated by a cluster of 2026-07-16
`meeting`-template recaps, not by a step change. `0a48085b` is a single-summary total
loss. **n = 1: report as a signal, not a rate.** It is the exact shape W21's F6 predicts
(silent content loss through `markdown_content_from_value`), but F6 explains an empty
`content`, not a NULL `transcript_context` **and** NULL anchors together, so I am not
attributing it to F6. **What would settle it:** the raw gateway response for that recap,
which is not logged (F6's open item).

---

## Summary table

| # | question | answer | confidence |
|---|---|---|---|
| 1 | fabrication rate | **1.3 %** [0.8, 2.2] of ≥8-token quotes have no transcript support; **24.1 %** [22.1, 26.1] of "verbatim" quotes are not verbatim | high — full population, controls pass, confound tested |
| 2 | decisions real? | **unmeasured** — lexical proxy is 68.9 % vs 57.7 % null; no discriminative power | n/a |
| 3 | action items | **13.2 %** [9.1, 18.8] owned by opaque tokens (`S1`/`S9`); attribution error ≤ 33.8 %, undecomposable | high / upper-bound only |
| 4 | timestamps | **work** — 47.6 % vs 20.5 % null; but **15.4 %** [13.0, 18.1] have zero overlap | high |
| 5 | custom path | **0/12** unsupported — brief's hypothesis refuted on this data | signal only, n=2 recaps |
| 6 | language | 181/181 `en`; question unanswerable from owner data | certain |
| 7 | cost/latency | absent from desktop entirely; server-side, owner-gated, **not measured** | certain |

## What I could NOT measure, and what would settle each

1. **Whether recap *body claims* (not quote fields) are true.** Needs human labelling of
   ~100 bullets against the transcript. My quote metric is a proxy whose correlation to
   body-claim truth is itself unmeasured.
2. **Decision quality.** Needs owner-labelled commitment-vs-discussion ground truth.
3. **Action-item owner correctness.** Needs speaker names; 1 571/1 754 speaker rows are
   unnamed, so the ground truth does not exist in his data.
4. **Per-recap cost/latency.** Needs the live control plane (owner-gated).
5. **F3/F4 non-English behaviour.** Zero exposure in the corpus; needs one deliberate run.
6. **Why `0a48085b` lost all evidence.** Needs raw gateway response logging.
7. **Anything committed to the WAL after 2026-07-28.**

## Tickets I would file

**LUM-0171 — HIGH — action items are attributed to opaque diarization tokens
(`S1`, `S9`) and no guard catches it.** 13.2 % [9.1, 18.8] of owned action items on the
owner's real corpus. Directly violates `json_contract.md`'s "never describe them as
named participants". `validate_recap_identity_certainty` checks only
`unidentified speaker`/`unknown speaker`, and only in the title. Fix has two parts:
extend the marker guard to bare label shapes (`^[A-Z]\d{1,3}$`) and apply it to
`action_items`, not just `title`. Severity HIGH because it is measured, frequent, and
user-visible in the most action-bearing surface of the product.

**LUM-0172 — MEDIUM — a recap can persist with every section's evidence and anchor
NULL, and nothing records that it is degraded.** `0a48085b` on the owner's newest
meeting. n=1, hence MEDIUM not HIGH. This is the concrete case that makes W21's F11
(`fallback_notice` never written) worth fixing: the artefact is degraded, the meeting is
unrepeatable, and the product retains no signal that anything happened.

**LUM-0173 — MEDIUM — `transcript_evidence` is contractually "verbatim" and is
paraphrase 24.1 % of the time.** Either enforce it (cheap: substring check against the
transcript at parse time — the transcript is in scope at `post_meeting.rs`) or restate
the contract as "supporting excerpt". Today the field's name asserts a property nothing
checks, and W21's F2 notes it is the one persisted hook usable for offline grounding
audits — which my own measurement depends on. MEDIUM: no evidence of user harm yet, but
it silently degrades the only auditing surface the product has.

**Not re-filed:** LUM-0167/0168/0169/0170/0140 per the brief.

## Reproduce

Scripts (scratchpad, not committed): `score-quotes3.mjs` (quote fabrication + Wilson
CIs), `control.mjs` (positive/negative controls + coverage histogram),
`measure-rest.mjs` (timestamps, decisions with null controls),
`measure-actions.mjs` (action-item owners). All read-only against the isolated copy.
