# W25 — adversarial verification of the session-7 summary findings

Read-only adversarial pass over W21 (static audit, F1–F10) and W20 (runtime on the
owner's real meetings). **No source file was edited by this agent.** Read-only git only.

**HEAD at start: `46ae469`** (owner committed the six-session backlog at 10:20; W21's
header still says `28e5da4`, which is stale but does not change any cited line — see
§Verified below). `~/.lumen` baseline re-checked: `find ~/.lumen -newermt '2026-07-29
09:00:00' -type f` empty at start.

Evidence tiers used below, strongest first: **real owner DB (isolated copy)** >
labelled corpus > native replay > unit tests > static reading.

---

## Attack 2 (run first, because F1 stands or falls on it) — is
## `validate_builtin_recap_output` really the sole call site of the five guards?

**Method.** Independent workspace-wide grep per helper, `--include=*.rs *.ts *.tsx
*.mjs`, excluding `target/` and `node_modules/`.

```
markdown_units_have_evidence     :865 (def)   :950 (call)          -> 1 call site
unit_ends_with_recap_citation    :834 (def)   :903, :978 (calls)   -> 2 call sites
valid_recap_citation             :809 (def)   :840 (call)          -> 1 call site
safe_empty_evidence_statement    :843 (def)   :903, :978 (calls)   -> 2 call sites
validate_builtin_recap_output    :907 (def)   :1223 (call)         -> 1 call site
```

`:903` is inside `markdown_units_have_evidence` (`:865`–), and `:950`/`:978` are both
inside `validate_builtin_recap_output` (`:907`–`:996`). So the entire helper cluster is
reachable **only** through `validate_builtin_recap_output`, whose single call site
`:1223` is guarded by `if let Some(contract)`.

There is **no** second call site anywhere in the workspace — not in `apps/api`, not in
TS. **F1's "none of them" survives this attack. The attack failed; the finding is
strengthened.**

---

## Attack 1 — is `custom:` the real id prefix in production?

**Production writers of the prefix (TS, the only place selections are minted):**
- `apps/desktop/src/lib/summaryTemplateCatalog.ts:1159` — `id: \`custom:${t.id.trim()}\``
- `apps/desktop/src/components/SummaryTemplateManagerModal.tsx:607` —
  `onApplyTemplate(\`custom:${selected.id}\`)`

Readers agree: `SessionRecapTab.tsx:583`, `RecordingInputControls.tsx:304,438`,
`summaryTemplateCatalog.ts:470`, and on the Rust side `recap_summary.rs:110,135,248`,
`assemblyai_gateway_recap.rs:172,318`, `post_meeting.rs:137`, `settings.rs:1118`.

**Verdict: `custom:` is the real production prefix. F1's premise is correct.**

---

## THE REAL POPULATION — owner's DB, isolated read-only copy

Copied `lumen.db`(+wal/shm) to scratchpad; opened `file:...?mode=ro`. Source re-verified
untouched after every query (`find ~/.lumen -newermt '2026-07-29 09:00:00'` empty).

**`summary.template` over all 181 persisted summaries:**

| template | rows | live |
|---|---|---|
| `meeting` | 167 | 166 |
| `smart_recap` | 12 | 12 |
| `custom:<redacted-template-id>` | **2** | **1** |

`sanitize_recap_template_id("meeting")` → `"smart_recap"` (`db/mod.rs:1269`), which **is** a
manifest key. So the modal path (167/181 = 92.3 %) resolves to a present contract and
**runs every guard**. F1 does not touch it.

**All 181 rows: `output_language = 'en'`, `provider = assemblyai_llm_gateway`,
`model = gpt-5.2`.** F3 and F4 (the multilingual findings) therefore have **zero observed
incidence** in the owner's entire history.

### Trap for W20: `summary_section.content` is LZ1-compressed

Section 0 of the custom recap has `LENGTH(content) = 1872` but the value begins
`LZ1:eJxlVs1u20YQ...`. Any word-count, citation-regex, or evidence analysis run over
`summary_section.content` **in raw SQL is measuring compressed bytes** and is invalid.
W20's Step 1 note ("Zero `LZ1:` rows in either meeting") was about `transcript_segment`
and does **not** transfer to `summary_section`. Flagging before it produces a number.

---

## F1 — CONFIRMED IN MECHANISM, SEVERITY FORCE-CORRECTED: CRITICAL → MEDIUM

**Mechanism: confirmed, and the sole-call-site attack failed (see Attack 2 above).**
The guards genuinely do not run for `custom:` ids. Not disputed.

**Severity: refuted as CRITICAL.** Three independent measurements:

1. **Frequency.** 2 of 181 summaries ever generated with a custom template = **1.1 %**
   (Wilson 95 % CI **[0.3 %, 3.9 %]**). One is soft-deleted; **1 live**. The last custom
   recap was generated **2026-06-09** — none in the ~7 weeks since.
2. **W21's own runtime falsification test, run against the real custom recap.** W21 asked:
   "if the resulting `summary_action_items` rows contain any string with no trailing
   `[MM:SS…]`, or any `key_timestamps.time_s` beyond the meeting length, the guards are
   confirmed off." I ran it. The tested meeting's extent: `MAX(end_ms)` = 3 729 900 ms →
   `source_max_s` = **3730** (per `assemblyai_gateway_recap.rs:313-316`, `ceil()` then `max`).
   - **8/8 action items carry a well-formed, in-range citation.** Formats include
     multi-range lists, e.g. `[03:35-04:32, 15:09-17:30]` → `valid_recap_citation` splits on
     `,` then `-`, yields [215,272] and [909,1050], all ≤ 3730, `saw_stamp` true → **passes**.
     The largest, `[61:31-61:46]` → [3691, 3706] ≤ 3730 → **passes**.
   - **6/6 key timestamps in range** (max 3672.0 ≤ 3730) and all labels non-empty.
   - So the only real custom-template recap in existence **would have passed** the action-item
     citation guard and the key-timestamp range guard had they run.
   - `0/8` action items violating → Wilson 95 % CI **[0.0 %, 32.4 %]**. n is far too small to
     bound the true violation rate. This is **not** evidence that custom recaps are safe; it is
     evidence that the predicted harm did not appear in the one instance available.
3. **What the user feels.** On the owner's data: nothing, so far. The finding is a real
   latent hole on a path used ~1 % of the time.

**Corrected statement.** F1's *mechanism* is exactly as W21 describes and the fix is worth
making. Its *rating* fails this project's standing rule ("severity is what the user feels").
A guard bypassed on a path carrying 1.1 % of summaries, whose single real output violates
none of the bypassed guards, is **MEDIUM**, not CRITICAL. The CRITICAL framing transfers a
severity from the mechanism to a population it was not measured on — the exact failure mode
this project has retracted twelve times.

---

## F5 — CONFIRMED. It is a genuinely separate hop, NOT a stale re-report.

This was the assignment's highest-prior stale-report candidate. It is not stale. Decisive
evidence, `cloud/api_client.rs` at HEAD `46ae469`, **four lines apart**:

```rust
:675  pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
:676      proxy_llm("recap", meeting_id, messages).map(|completion| completion.content)
:677  }
:679  pub fn proxy_chat(meeting_id: &str, messages: &[(&str, &str)]) -> Result<ProxyCompletion, String> {
:680      proxy_llm("chat", meeting_id, messages)
:681  }
```

Session 6's W14 fix landed on **`proxy_llm`** (now returns `ProxyCompletion`) and on the
**chat** consumer. `proxy_chat` passes the struct through intact. `proxy_recap` is a
**different function** that calls the fixed `proxy_llm` and then throws `finish_reason` away
in the `.map`. The record's "fixed end to end" applies to the chat hop only.

Corroborating:
- `grep -c finish_reason apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` → **0**.
  The entire recap module has zero occurrences of the field.
- Direct (non-managed) path: `ChatRespChoice { message: ChatMsgBody }` (`:123-126`) has no
  `finish_reason` field, so serde drops it silently. Two independent losses, as W21 says.
- The server **does** send it for recap: `/recap` routes through the shared `proxyAi`
  (`apps/api/src/app.ts:1101`), which emits `finishReason` at `:2819`.
- The irony is on the record: `ProxyCompletion`'s own doc comment (`api_client.rs:495-505`)
  explains that dropping `finish_reason` made the managed path report a length cut-off as an
  unactionable grounding failure, and cites **LUM-0166**. `proxy_recap` sits 170 lines below
  that comment doing precisely that.

**Verdict: CONFIRMED, HIGH is fair.** Not a re-report; the sibling function was missed.

---

## F3 and F4 — CONFIRMED IN CAUSE, but W21's grouping is WRONG:
## they fail in OPPOSITE directions and must not be stated as one class.

W21 calls F4 "same class as F3". Same *cause* (an English string literal in a product with a
user-selectable output language), **opposite user harm**. The report must say which.

**F3 — `safe_empty_evidence_statement` FAILS CLOSED.** It is the *escape hatch*: the only way
a bullet may lack a citation. Non-match → the unit needs a citation → it has none →
`markdown_units_have_evidence` (`:902-904`) returns `false` → `validate_builtin_recap_output`
returns `Err` → repair → hard fail. **A Bengali user gets no recap at all.** Loud, visible,
self-reporting. W21 describes the mechanism correctly but leads with the *second-order*
fabrication-pressure effect; the *first-order* effect is denial of service.

**F4 — `validate_recap_identity_certainty` FAILS OPEN.** It *rejects* titles containing
`unidentified speaker`/`unknown speaker` (`:1002-1015`). A translated marker does not match →
no error → **the bad recap is accepted and persisted.** Silent, invisible, and the more
dangerous of the two.

**Additional finding W21 missed — F3 fails closed only where the contract exists.**
`validate_recap_identity_certainty` is called at `:1211`, **outside** the `if let Some(contract)`
guard, so F4 applies to custom templates too. `markdown_units_have_evidence` is inside it, so
**F3 does not fire for custom templates at all**. The intersection F1 ∩ F3 is therefore
*fail-open*, not fail-closed: a Bengali **custom-template** recap with an untranslatable
abstention line is accepted silently. That combination is the only genuinely
CRITICAL-shaped cell in this matrix, and neither F1 nor F3 states it.

**Mitigation W21 did not weigh (against F3/F4 both).** The prompts refer to both markers as
backticked English literals — `system_role.md:60` "Use \`Not discussed\` only when…" and
`json_contract.md:5-11` "labels beginning with \`Unidentified speaker\` are uncertainty
markers … Never copy these labels into \`title\`". Backticked tokens are frequently emitted
verbatim rather than translated. Whether gpt-5.2 translates them under
`language_instruction` ("Write recap prose (titles, bullets, action items, timestamp labels)
in the language identified by ISO-639 code `bn`. Preserve proper nouns.") is a **runtime
question that neither W21 nor I measured**.

**Incidence: zero.** All 181 of the owner's summaries are `output_language = 'en'`.

**Verdict: F3 CONFIRMED as fail-closed (DoS), rate unmeasured, 0 observed.
F4 CONFIRMED as fail-open, rate unmeasured, 0 observed. HIGH is not supportable on
observed harm; both are MEDIUM pending one non-English run.** The specific cell that
deserves escalation is F1 ∩ F3 ∩ F4 on a non-English custom template.

---

## F10 — CONFIRMED, and now backed by real data (W21 had static reading only)

W21 claims the section-anchor branch (`:957-975`) is unreachable because
`normalize_anchor_time_s` (`:768-807`) clamps/nulls its inputs at `:1173-1186`, before
`GatewayRecapOut` is built (`:1204-1210`) and validated (`:1223`). That is a **code-order
proof**, not an inference, and it holds.

**I measured the consequence in the owner's DB.** `normalize_anchor_time_s` landed in
`5462ccf` (2026-07-20). Splitting all persisted sections on that date, comparing against each
meeting's own `CEIL(MAX(end_ms)/1000)`:

| era | kind | sections | anchor > max | end > max | reversed |
|---|---|---|---|---|---|
| BEFORE normalizer | builtin | 835 | 17 | **40** | 0 |
| BEFORE normalizer | custom | 2 | 1 | 1 | 1 |
| AFTER normalizer | builtin | **55** | **0** | **0** | **0** |

40/835 = **4.8 %** of pre-normalizer builtin sections carried an out-of-range `end_time_s`
and were persisted anyway. After the normalizer: **0/55** (Wilson 95 % CI **[0.0 %, 6.5 %]** —
consistent with a real fix but n=55 cannot prove a zero rate).

**Caveat I must state.** This split does not by itself distinguish "the normalizer clamps
them" from "the validator rejects them", because a rejected recap leaves no row. The
*code-order* argument is what separates them, and it favours the normalizer: normalisation at
`:1173` provably precedes construction at `:1204` and validation at `:1223`, so the validator
cannot observe an unnormalised value. **F10 CONFIRMED.**

**Consequence for F1 that W21 did not draw.** Because normalisation runs in the parser for
*all* templates, the anchor clamp protects custom templates too. So one of the failures F1
attributes to the missing contract — out-of-range section anchors — is **already prevented by
a different mechanism**. F1's harm surface is smaller than stated. (The `key_timestamps`
range check at `:985-994` is *not* normalised and remains genuinely off for custom.)

---

## THE MOST CONSEQUENTIAL RESULT — the guards are measurably load-bearing,
## and that is a BETTER argument for F1 than the one W21 made

I first measured violation rates by template kind and got an **inverted** result: the
*unguarded* custom path looked cleaner than the *guarded* builtin path.

| kind | action items | uncited | key timestamps | over max |
|---|---|---|---|---|
| builtin | 402 | **20 (5.0 %)** | 755 | **11 (1.5 %)** |
| custom | 8 | **0** | 6 | **0** |

**I did not report that, because it is era-confounded.** `validate_builtin_recap_output`
landed in `473c071` (2026-07-19). Both custom recaps were generated 2026-06-09 — *before the
validator existed*. So the comparison was "pre-validator custom vs all-era builtin". Splitting
on the validator date:

| era | kind | action items | uncited | key timestamps | over max |
|---|---|---|---|---|---|
| BEFORE validator | builtin | 365 | **20 (5.5 %)** | 698 | **11 (1.6 %)** |
| BEFORE validator | custom | 8 | 0 | 6 | 0 |
| AFTER validator | builtin | **37** | **0** | **57** | **0** |
| AFTER validator | custom | — | — | — | — (none exist) |

**Two conclusions, and they point in opposite directions from W21's framing.**

1. **The guards demonstrably work.** Uncited action items 20/365 (5.5 %) → **0/37**;
   out-of-range key timestamps 11/698 (1.6 %) → **0/57**. Combined with the anchor result
   (40/835 → 0/55), three independent violation classes went to zero when the 2026-07-19/20
   work landed. `n` after is small — 0/37 has Wilson 95 % CI **[0.0 %, 9.4 %]**, 0/57 has
   **[0.0 %, 6.3 %]** — so "zero rate" is not proven, but the direction is consistent across
   three independent measures.
2. **F1 is NOT TESTABLE on this data.** Every custom-template recap in existence predates the
   validator. There is therefore **no guarded-vs-unguarded comparison available at all**, and
   the DB neither confirms nor refutes that missing guards degrade custom output.

**The corrected argument for fixing F1 — quantified, which W21's was not.** W21 says a custom
recap "*may* carry uncited bullets … key timestamps at t = 90 000 s". That is unquantified and
unmeasured. The honest version: **the guards prevented violations occurring at a measured
5.5 % (action items) and 1.6 % (key timestamps) in the pre-guard era. Turning them off for
custom templates is expected to restore roughly those rates on that path.** That is a real
expected harm with a number attached, and it is a stronger case for the fix than W21 made.

---

## The one guard with no backstop — sharpening F1's list from 5 to 4

F1 lists five guards as skipped. One of them is **already covered by a different mechanism**:

- **Section anchor range check** — `normalize_anchor_time_s` runs in the *parser* (`:1173-1186`)
  for **all** templates, clamping out-of-range and swapping reversed values before validation.
  Custom templates get this protection. (This is F10's mechanism, and it is why F1's
  "key timestamps at t = 90 000 s" example is wrong for *anchors*.)

The remaining four are genuinely unbacked for custom, and one is *completely* unprotected:

- **Key-timestamp range check** (`:985-994`) — `key_timestamps_mapped` is a **bare
  passthrough**: `.map(|t| (t.label, t.time_s))` (`:1199-1202`). No clamp, no filter, no
  normalisation anywhere. Contrast the anchors twenty lines above, which are normalised. This
  is the single guard in F1's list with **no second mechanism of any kind**, and it is the one
  F1 should lead with.
- per-bullet citation (`markdown_units_have_evidence`), action-item citation, per-section word
  maximum — all genuinely off, no backstop.

---

## Remaining verdicts

**F2 — CONFIRMED as stated, and W21 was appropriately careful.**
Attack 6 run: `scripts/transcription-qa/score-native-recap.mjs` is referenced by **nothing but
its own test** (`score-native-recap.test.mjs:4`). It is a standalone CLI requiring a
hand-authored `--expectations <fixture.json>`; `rangesOverlap` (`:59`, `:129-132`) checks a
citation range against a **human-labelled expected range**, not against transcript text. So it
is not a span-support check either, and it cannot run on arbitrary user data.
**"No runtime check exists" is correct — this is not "a check exists but is bypassed".**
W21 explicitly declined to attribute the 0 % AMI result to this mechanism; that restraint is
right and I did not find a reason to overturn it.

**F6 — CONFIRMED.** `markdown_content_from_value` (`:24-43`): `Object` lacking
`content`/`text`/`body` → `.unwrap_or_default()` → `""`; `Null` → `""`; `Array` elements that
reduce to empty are `.filter`ed away. All three are silent. `deserialize_section_markdown`
(`:45-51`) is the registered custom deserializer, so it is first and only to see the value —
W21's falsification test holds. Frequency unmeasured (needs raw-response logging). MEDIUM is
right; the MEDIUM/HIGH hedge should collapse to MEDIUM absent a rate.

**F7 — CONFIRMED IN DIRECTION, ONE PREMISE FORCE-CORRECTED.**
W21 writes that the owner's meeting "is nowhere near" the 100 000-char threshold. True of the
*one* meeting W20 is studying, but W21 generalised it. **Two of the owner's real meetings
cross it:**

| meeting | segments | approx prompt chars |
|---|---|---|
| `e8bd124e` Savance Mobile Discussion | 8 475 | **151 277** |
| `ec2595bf` Sentrana 06/26 | 5 808 | **104 299** |

Both were summarised successfully (5 sections; 3 and 4 action items). **The chunked +
reconciled path is exercised on real owner data — it is not hypothetical.**
- F7 problem 2 (reconciliation exceeding the budget) stays **theoretical**: at ~2 chunks the
  reconciliation input is two recap JSONs, far under 100 000 chars. It would take ~25+ chunks
  (a multi-hour meeting) to matter. Not reachable here.
- F7 problem 3 (per-chunk word maxima are whole-meeting maxima) is **live on those two
  meetings**. The 151 k-char meeting yielded only 3 action items; I note that as an
  observation, **not** a claim — I did not measure what a single-pass recap of the same
  transcript would have produced, so I cannot attribute it to chunking.

**F8 — CONFIRMED, all three files verified dead.** Workspace-wide grep (`.rs`/`.ts`/`.tsx`/
`.json`, excluding `target/` and `node_modules/`):
- `retry_empty_extra` — **0 hits** outside the file itself.
- `custom_template_intro` — **0 hits** outside the file itself.
- `language_instruction` — hits exist but every one is the **Rust function**
  `recap_prompt.rs:114`, never the `.md`. The `include_str!` list does not include it.
W21 stated this distinction correctly. The prompts directory contains 3 files that are not in
any prompt — a real auditing hazard, exactly as described.

**F9 — NOT TESTABLE on available data, and W21 says so itself.** The asymmetry is real and I
verified it (`format_builtin_template_contract` returns `None` for `custom:` at
`recap_summary.rs:134-137`; the `"custom"` arm at `:327-330` uses `custom_hint` only and never
appends a contract). Whether a model *fills* an unsupported heading is a runtime question.
**What would settle it:** one custom template containing a heading the meeting demonstrably
does not cover, run against a real meeting, checking whether that section comes back non-empty.
No custom recap has been generated since 2026-06-09, so the DB cannot answer it.

**F10 — CONFIRMED** (see the measured table above; code-order proof at `:1173` → `:1204` →
`:1223`).

---

## W20's claims

**W20 Step 0/1 (isolation, ground truth, segment counts, speaker distribution)** — not
independently re-derived; W20's method (isolated copy, md5 recorded, full env quartet) is sound
and its segment counts match the record. **No dispute.**

**W20 Step 1a — "No cost telemetry exists on recap generation … per-recap cost is not
observable in production at all." → REFUTED, and it directly contradicts W21.**

This is the one place the two instruments disagree, and **W21 is right**.

- W20's *desktop* mechanism is correct: `assemblyai_gateway_recap.rs` contains **0** occurrences
  of `usage`/`prompt_tokens`/`completion_tokens`, and `proxy_recap` returns a bare `String`.
- But the conclusion is scoped to the wrong system. The **server records it per call, twice**:
  `deps.store.recordUsageEvents(...)` (`apps/api/src/app.ts:2795`) and
  `finishApiCall(..., inTokens, outTokens, estCostUsd: costUsd, ...)` (`:2797-2810`), with
  `costUsd` computed at `:2766`. `/recap` routes through this same `proxyAi` handler (`:1101`).
- The server even **sends it to the desktop**: `usage: { inTokens, outTokens }` (`:2814`),
  three lines above `finishReason` (`:2819`).

**Corrected statement:** per-recap cost is not observable **on the desktop**; it is recorded
server-side per call and is **queryable in `apps/api` today**. W20's version, if believed,
would kill W21's F5 measurement — which W21 correctly calls "the cheapest measurement in this
report", needing no desktop build. **W20 must restate this before it reaches the board.**

---

## Worse defect found — `parse_proxy_completion` silently drops `usage` for BOTH paths

`cloud/api_client.rs:565-590` reads exactly two fields from the control-plane response:
`content` and `finishReason`. **`usage` is not read at all.** `ProxyCompletion` (`:506-511`)
has no field for it.

The doc comment immediately above (`:565-570`) is meticulous about `finishReason` — it
explains that the key is matched exactly and *deliberately not* also accepted as
`finish_reason`, because "a tolerant reader would have silently kept passing `None` if the
server renamed the field, which is the exact failure this fix exists to end."

The session-6 fix reasoned carefully about one field of that envelope and did not notice the
sibling field in the same object. Consequence: **the desktop cannot attribute cost to a
meeting for any managed LLM call — chat or recap — even though the server sends the numbers in
every single response.** This is the general form of F5: `proxy_recap` drops `finish_reason`,
and `parse_proxy_completion` drops `usage` one layer below it, for everything.

Severity: **MEDIUM.** No user-visible incorrectness; it is a missing-observability defect, and
the authoritative record exists server-side. But it is the *same class* as F5 and should be
fixed in the same change, or the next audit will re-find it.

---

## Attacks that FAILED, and therefore strengthen the findings

1. **F1's sole-call-site claim.** Five helpers grepped independently, whole workspace incl.
   `apps/api` and TS. No second call site. **F1's "none of them" is exactly right.**
2. **F1's `custom:` premise.** Traced from the TS writers (`summaryTemplateCatalog.ts:1159`,
   `SummaryTemplateManagerModal.tsx:607`) through settings to `recap_summary.rs:110`. The
   prefix is real and consistent. **No production writer emits a different prefix.**
3. **Is the custom path dead code / flag-gated?** No. **No feature flag anywhere.** The owner
   has **4 live personal templates** (`8c14571b` Technical Product Meeting Copy, `f1481ef7`
   Project Management Meeting - Enosis, `70b8aa5c` Ashraf bhai Coaching Template, `dcbeb074`
   Savance Temporary Template) and has generated 2 recaps from them. **F1 is not a defect on
   dead code.**
4. **Is F5 a stale re-report of session 6's fix?** No — `proxy_recap` and `proxy_chat` sit four
   lines apart and only one was fixed. **Genuinely separate hop.**
5. **F2 — does the offline QA scorer count as an existing check?** No; it is fixture-dependent
   and product-unreferenced.
6. **Could a *builtin* id be routed through the no-contract branch?** I chased this hard,
   because it would be worse than F1 claims. `assemblyai_gateway_recap.rs:318` warns for
   exactly that case, which proves the authors thought it reachable. **It is not, for any
   shipped alias:** every id in `recap_builtin_template_id`'s match arms
   (`recap_summary.rs:251-270`) resolves through `sanitize_recap_template_id`
   (`db/mod.rs:1262-1283`) to one of the manifest's 16 keys — I checked all of them, including
   `weekly_sync`→`team_sync` and `meeting`→`smart_recap`. **W21's open ambiguity (7) is
   resolved: not reachable. W21 was right to flag it and right to be unsure.**

---

## What I could NOT measure

1. **Whether a model translates the `Not discussed` / `Unidentified speaker` markers under a
   non-English `summary_output_language`.** This is the hinge for F3 and F4 and it needs one
   LLM run. All 181 of the owner's summaries are `en`, so his data cannot answer it.
2. **F1 at runtime.** No custom recap has been generated since the guards existed. The
   guarded-vs-unguarded comparison does not exist in the data.
3. **F2's actual rate** — whether recap claims are span-supported. Nobody has measured recap
   *precision*, on any data, ever. This remains the single biggest unmeasured thing about the
   feature and I could not close it.
4. **F6's frequency** — needs raw gateway responses logged.
5. Whether chunking degraded the two chunked meetings — I would need a single-pass recap of the
   same transcript to compare against.

## Severity table — corrected

| finding | W21 | W25 corrected | basis |
|---|---|---|---|
| F1 | CRITICAL / ticket P0 | **MEDIUM–HIGH, not P0** | 1.1 % of summaries (CI [0.3, 3.9]); 0 realized violations; expected harm ~5.5 % uncited actions if generated today |
| F2 | CRITICAL | **CRITICAL — sustained** | no runtime check anywhere; rate unmeasured, and W21 says so |
| F3 | HIGH | **MEDIUM** (fail-CLOSED = DoS) | 0 observed; direction corrected |
| F4 | HIGH | **MEDIUM** (fail-OPEN = silent) | 0 observed; direction corrected; opposite harm to F3 |
| F5 | HIGH | **HIGH — sustained** | genuinely separate hop, live at HEAD |
| F6 | MED/HIGH | **MEDIUM** | no rate |
| F7 | MEDIUM | **MEDIUM** — reachability corrected | 2 real meetings cross the threshold |
| F8 | MEDIUM | **LOW–MEDIUM** | verified dead; hazard is latent only |
| F9 | HIGH | **NOT TESTABLE** | needs one run |
| F10 | MEDIUM | **CONFIRMED** + measured | 40/835 → 0/55 |
| — | — | **F1∩F3∩F4 non-English custom = fail-open** | unstated by anyone; the genuinely critical cell |
