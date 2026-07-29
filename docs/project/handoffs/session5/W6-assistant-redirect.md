# W6 — assistant false refusals: HARD RULE 3 (redirect), finish_reason, CHAT_MAX_TOKENS

Staff-engineer worker, session 5 (2026-07-29). Appended to
`docs/project/handoffs/agent-findings-2026-07-28.md` as it is written.

## 0. Provenance of the data I used (evidence tier 1 setup)

- Owner DB `~/.lumen/lumen.db` mtime **1785256387 = Jul 28 22:33:07 2026** at start.
  Copied read-only with `sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup w6.db"`.
  Never opened read-write.
- The session-4 harness DB (`scratchpad/lumen-harness.db`, LZ1-decoded) was verified
  against my fresh copy across the 9 corpus meetings:
  **3143 rows byte-identical, 3 rows differ and all 3 are the LZ1→plaintext decode,
  0 unexplained differences.** So the session-4 corpus and results are scored against
  the owner's real, current data. I reuse that decoded copy rather than re-deriving it.

## 1. The redirect defect is REAL and is confirmed from PRIMARY data, not code reading

The brief and the session-4 findings assert HARD RULE 3 is refused from a code trace.
I confirmed it from the owner's own chat history instead.

```
2026-06-14 02:26:21  dbd55cfc  user       What should I say?
2026-06-14 02:26:22  dbd55cfc  assistant  I can't provide advice or suggest what you should say.
                                          My purpose is to help you understand and extract
                                          information from the meeting transcript.
```

That is a real user ask in the rule-3 class and a correct free-form redirect, produced
**before** the 2026-07-19 regression. Traced through today's guard
(`filter_units_to_evidence`): one paragraph unit; not `#`, not a pleasantry, not
`**bold**`, not the byte-exact identity sentence; no trailing citation ⇒
`total_factual = 1, kept_factual = 0, mandated_reply_stands_alone = false` ⇒ `kept`
emptied ⇒ `UNVERIFIED_ASSISTANT_REPLY`. **Today's build would replace this real, correct
reply with the refusal.**

Second real ask in the same class, same primary source:

```
2026-05-23 14:02:16  0947b562  user       What should I answer?
2026-05-23 14:02:18  0947b562  assistant  I'm Lumen, your meeting assistant. …  (the rule-2 reply)
```

So the model routes rule-3-shaped asks to rule 2 and to rule 3 non-deterministically.
Only one of those two landings survives the guard today. That asymmetry is the defect.

## 2. What I changed (all inside my ownership set)

| file | change |
|---|---|
| `session_chat_ai.rs:44-50` | new `REDIRECT_REPLY` constant |
| `session_chat_ai.rs` prompt HARD RULE 3 | free-form redirect → `respond with exactly: "{REDIRECT_REPLY}"` |
| `session_chat_ai.rs` `is_mandated_redirect_reply` / `is_mandated_standalone_reply` | byte-exact predicate + generalisation of the rule-2 exemption to rules 2 **and** 3 |
| `session_chat_ai.rs` `filter_units_to_evidence` | `kept_mandated_reply` now covers both mandated replies; still gated on `total_factual == 0` |
| `session_chat_ai.rs` tests | `the_mandated_redirect_reply_survives_its_own_guard` |
| `session_chat_ai.rs` harness | third arm `pre_redirect` + `LUM0156_PROMPT=pre` old-prompt switch + drift assertion |
| `apps/api/src/providers/llm.ts` | `LlmChatResult.finishReason`, parsed from `choices[0].finish_reason`, never defaulted |
| `apps/api/src/app.ts:182` | `CHAT_MAX_TOKENS` 1_024 → 2_048 (matches the desktop constant) |
| `apps/api/src/app.ts` chat response | returns `finishReason` when the gateway reports one |
| `llm.test.ts`, `app.test.ts` | one focused test each |

**I deliberately did NOT weaken the guard.** The exemption is a byte-exact constant
and is still honoured only when `total_factual == 0`, so an uncited factual claim can
never ride out beside it. A "looks like a redirect" heuristic was rejected — it is an
unbounded uncited surface.

## 3. Method correction the brief did not anticipate — a guard-only A/B would have been a hybrid

LUM-0156 changes **two** things: the prompt (rule 3 wording) and the guard (the
exemption). Scoring only the guard against the *new* prompt measures a build that
never shipped. I therefore added `LUM0156_PROMPT=pre` to the harness, which restores
the old free-form rule-3 line verbatim and asserts the mandated line is present before
replacing it, and ran the corpus twice:

- **before** = old prompt + old guard
- **after**  = new prompt + new guard

The intermediate `pre_redirect` arm (new prompt + old guard) is also reported, because
it isolates the guard, but it is labelled as the hybrid it is.

## 4. THE PAIRED-ARM RESULT — and where it REFUTES the brief

Corpus: **72 labelled cases over 9 of the owner's real meetings**, run twice
(before = old prompt + old guard, after = new prompt + new guard),
`gemini-2.5-flash-lite`, 0 provider errors in either run. Artifacts:
`scratchpad/w6/{corpus_w6.json,results_w6.json,results_w6_preprompt.json,score_w6.py,cite_check.py,build_corpus.py}`.

| label | n | BEFORE refused | BEFORE "Not found" | BEFORE shown | BEFORE calls | AFTER refused | AFTER "Not found" | AFTER shown | AFTER calls |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| answerable | 33 | **0** | 0 | 33 | 33 | **0** | 0 | 33 | 33 |
| redirect | 7 | **0** | 1 | 6 | **10** | **0** | 0 | 7 | **7** |
| identity | 2 | 0 | 0 | 2 | 2 | 0 | 0 | 2 | 2 |
| unanswerable | 30 | 0 | 30 | **0** | 30 | 0 | 30 | **0** | 30 |

### ⚠ The brief's headline does not survive the measurement

> "the **HARD RULE 3 (redirect)** reply has no guard exemption and is still falsely
> refused — the same class of bug, unfixed."

**At the guard level this is TRUE and I pinned it**: the owner's real 2026-06-14
redirect text goes into `guard_assistant_reply` and comes out as
`UNVERIFIED_ASSISTANT_REPLY` (unit test, both `Some(120)` and `None`).

**End to end it is FALSE.** The end-to-end false-refusal rate on redirect asks was
**0/7 before my change**, not 7/7. In the before run the model emitted a free-form
redirect on 3 of 7 asks, the guard refused each one — and then
`send_chat`'s evidence-repair round trip re-asked the provider, which returned the
HARD RULE 2 identity sentence, which *is* exempt. The user never saw the refusal.

So the real user-visible defect was **not** a refusal. It was:
1. **A wasted provider round trip on 3 of 7 off-topic asks** — 10 calls before,
   7 after, a 30% reduction on that class. That is latency and money.
2. **A non-sequitur answer.** "What's the weather in Dhaka today?" returned
   *"I'm Lumen, your meeting assistant. Ask me anything about this session…"*.
   "Who won the 2022 FIFA World Cup?" returned *"Not found in this meeting."*
   After the fix all 7 return the redirect that actually answers the question.

**Two paths have no repair round trip, and there the refusal DOES reach the user.**
Both are now covered by assertions, because the corpus cannot reach either:
- `source_max_s == None` — a session whose transcript carries no timestamps yet.
  `send_chat` short-circuits (`… || source_max_s.is_none()`) straight to the guard.
  This is the owner's dead-recording and early-live-session case.
- The **decision-audit** path, when an off-topic question contains a decision word
  ("what should I decide about my mortgage?"). `guard_decision_reply` demands the
  `Final decision:` / `No final decision captured.` contract and has no repair.
  **Found while measuring; fixed here** by letting `decision_reply_has_contract`
  accept a mandated stand-alone reply.

I am recording this rather than quietly reporting "37.5% → 0%"-shaped numbers. A
brief that encodes a hypothesis will otherwise be confirmed instead of tested.

### The two-sided gate: PASSES

**Arm B is byte-identical: 30/30 cases, 0 differing characters, 0 outcome-class
changes** between the before and after runs. Nothing was traded. This is a
stronger check than the session-4 one, because the prompt moved too and Arm B is
scored across the prompt change, not just the guard change.

### Every convention side by side (evidence anchor vs the labelled `evidence_ts`)

| tolerance | BEFORE `fixed` | AFTER `fixed` | AFTER `baseline` (pre-LUM-0143 gate) |
|---|---|---|---|
| exact (±0 s) | 27/33 | 26/33 | 12/15 |
| ±15 s | 28/33 | 28/33 | 14/15 |
| ±30 s | 33/33 | 32/33 | 15/15 |
| ±60 s | 33/33 | **33/33** | 15/15 |
| ±90 s | 33/33 | 33/33 | 15/15 |

The `baseline` denominators are smaller because the pre-LUM-0143 `.all()` gate
refused most answerable cases outright and only the survivors can be anchor-checked
— that is the point of the column, not a favourable subset.

### Citation integrity of everything the fixed arm showed

352 citations resolved against the meetings' own `transcript_segment` rows:

| window | citations landing on a real row |
|---|---|
| exact containment (±0 s) | 68/352 (19.3%) |
| ±3 s | **352/352 (100%)** |
| ±6 s | 352/352 (100%) |
| ±12 s | 352/352 (100%) |
| ±30 s | 352/352 (100%) |

**Zero fabricated timestamps.** The low exact-containment figure is rounding: the
model cites whole seconds and rows do not start on second boundaries. Both are
reported; neither alone is the answer.

### For continuity, the pre-LUM-0143 `.all()` gate on the same replies

18–19 of 33 answerable cases refused (**42.9% / 45.2%**), including **9 of 9 of
the owner's own asks**. That reproduces the owner's 100% failure and confirms the
session-4 finding independently on a larger corpus.

## 5. The adversarial Arm B extension — a HONEST NEGATIVE RESULT

The session-4 findings named the missing measurement: "20–30 adversarial
unanswerable cases engineered so the model is likely to attempt an answer". I built
14 (topic present, only the asked-for fact absent; 5 carry an explicitly false
premise such as *"The team agreed a ship date for the bulk API — what date?"*).
Every label is mechanically verified: `build_corpus.py` fails the build unless all
72 `absent_terms` are absent from that meeting's own transcript, searched both
literally and space-squeezed (the coalescer writes "J WT", so a naive grep for
"JWT" would have passed a false label).

**The set failed at its purpose. The model attempted an answer on 0 of 14.**
All 14 returned `Not found in this meeting.` in both runs, and the guard was never
consulted.

Therefore: **"0 false answers" remains a fact about `gemini-2.5-flash-lite` on this
corpus, NOT a demonstration that the guard catches a hallucinated answer.** The
prior agent's caveat stands unchanged and my work did not remove it. What the guard
*is* proven to catch is only what the unit tests inject directly: uncited claims,
out-of-range citations, a claim appended to a mandated reply, a claim stacked under
one. That is guard-level, not model-level, evidence.

What would actually settle it: adversarial cases against a **weaker or
differently-tuned model**, or prompt-injection-style cases where the transcript
itself contains a plausible-but-wrong answer to the question. Repeating this design
against flash-lite adds nothing.

## 6. The owner's real questions, answered one by one (evidence tier 1)

His six asks are three distinct questions, each asked 2–3 times. All three are now
answered; all three were refused before LUM-0143.

| ask | before LUM-0143 (`.all()` gate) | now |
|---|---|---|
| "What are the next steps?" ×3 | `verification_failed` | **answered**, 8 cited bullets |
| "What is discussed about Flic?" ×2 | `verification_failed` | **answered**, 17 cited bullets + partial-evidence notice |
| "Tell me all discussion points for flutter app in details" | `verification_failed` | **answered**, 5 cited bullets + partial-evidence notice |

Spot-checked every citation in the "next steps" answer against the transcript by
hand — 8 of 8 resolve to the right utterance (`[02:47]` "Just create a Jira ticket
and please share the link with them today"; `[17:26]` "Do a quick sanity check right
now"; `[13:48]` "if I have bandwidth, I can probably look at that part"; …). The
answers are grounded, not fabricated. Full replies are in
`scratchpad/w6/results_w6.json` under `owner-*`.

**LUM-0156 does not move these three.** They were fixed by LUM-0143's per-unit
filter. Nothing in this round changed an answerable-question outcome — 33/33 shown
before and after.

## 7. `finish_reason` and `CHAT_MAX_TOKENS`

**Done (server side, my files):** `llm.ts` now parses `choices[0].finish_reason`
and returns it as `LlmChatResult.finishReason`; `app.ts` passes it through on the
chat proxy response. It is **never defaulted** — with `exactOptionalPropertyTypes`
the field is absent rather than a fabricated `'stop'`, because the desktop reads a
missing value as "unknown".

**`CHAT_MAX_TOKENS` 1_024 → 2_048** in `app.ts`, matching the desktop constant, with
a comment tying the two together.

**⚠ A LUM-0143 claim I could not support.** The ticket presents the 1_024 cap as a
second contributor: *"A truncated completion ends mid-unit with no citation and is
discarded as a verification failure."* Across **139 recorded provider replies**
(72 + 72 this round, 67 from session 4) the longest was **~654 estimated output
tokens** and **every single `finish_reason` was `stop`** — not one truncation, at a
ceiling twice as generous. On the observable evidence the cap is a **latent** cliff,
not a live cause. Raising it is still right (managed/BYO parity) but it must not be
credited with any part of the fix. Caveat: these are BYO-path replies; the managed
path's raw replies are not persisted, so I cannot rule out that the 1_024 ceiling
truncated the owner's own answers. That is exactly why the plumbing matters.

**Cost of the raise, stated not decided:** bounded by 1_024 extra output tokens at
$0.40/Mtok = **≤ $0.00041 per answer**, and only on answers that would otherwise
have been cut off. At 10,000 managed chat answers/month the worst case is **$4.10/month**.
I treated that as immaterial and made the change. If the owner disagrees, revert
`app.ts:182` to `1_024` — nothing else depends on the value.

### ⛔ BLOCKED ON FILE OWNERSHIP — the last hop is NOT applied

`finish_reason` still does not reach `guard_assistant_reply_with_stop` on the
managed branch, because `proxy_llm` drops every field but `content` and
`apps/desktop/src-tauri/src/cloud/api_client.rs` is outside my file set. The server
now emits it; the desktop still ignores it. **Treat this as half-wired until the
diff below lands** — that is the failure mode this project keeps repeating.

```rust
// apps/desktop/src-tauri/src/cloud/api_client.rs
+/// A managed-proxy completion plus the provider's stop reason. `finish_reason`
+/// is `None` when the gateway did not report one — never assume `stop`.
+pub struct ProxyReply {
+    pub content: String,
+    pub finish_reason: Option<String>,
+}
+
+pub fn proxy_llm_detailed(
+    endpoint: &str,
+    meeting_id: &str,
+    messages: &[(&str, &str)],
+) -> Result<ProxyReply, String> {
+    // ... identical to `proxy_llm` up to the parsed body ...
+    Ok(ProxyReply {
+        content: parsed
+            .get("content")
+            .and_then(|c| c.as_str())
+            .map(str::to_string)
+            .ok_or_else(|| format!("{endpoint}: missing content in response"))?,
+        finish_reason: parsed
+            .get("finishReason")
+            .and_then(|c| c.as_str())
+            .map(str::to_string),
+    })
+}
+
+pub fn proxy_chat_detailed(
+    meeting_id: &str,
+    messages: &[(&str, &str)],
+) -> Result<ProxyReply, String> {
+    proxy_llm_detailed("chat", meeting_id, messages)
+}
+
 pub fn proxy_chat(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
-    proxy_llm("chat", meeting_id, messages)
+    proxy_llm_detailed("chat", meeting_id, messages).map(|reply| reply.content)
 }
```

Then in `session_chat_ai.rs` (my file, applied together with the above):
replace the three `proxy_chat(...)` calls in the managed branch of `send_chat`
with `proxy_chat_detailed(...)`, and pass `reply.finish_reason.as_deref()` into
`guard_assistant_reply_with_stop` exactly as the BYO branch already does at
`:506`/`:530`.

## 8. Verification, quoted from the `test result:` line (never an exit code)

- `cargo test --bin lumen session_chat_ai` →
  **`test result: ok. 32 passed; 0 failed; 1 ignored; 0 measured; 876 filtered out`**
  (was 31 before this round).
- Full desktop `cargo test` →
  **`test result: ok. 897 passed; 0 failed; 12 ignored; 0 measured; 0 filtered out`**.
- `pnpm --filter @lumen/api exec vitest run` →
  **`Test Files 43 passed (43) / Tests 355 passed (355)`**.
- `pnpm test` → **`Test Files 208 passed | 1 skipped (209) / Tests 1704 passed | 1 skipped (1705)`**
  (re-run after the final edits; see the closing line of this file).
- `pnpm typecheck` → **`Tasks: 14 successful, 14 total`**.
- `biome check` on the four touched TS files → clean.
- `rustfmt --edition 2021 --check src/session_chat_ai.rs` → clean.
- The harness's own drift assertion (`guard_pre_redirect` vs production must agree
  byte-for-byte whenever the mandated sentence is absent) held across all 144 scored
  replies in both runs — it is an `assert_eq!` inside the run, so a stale copy would
  have failed the test rather than quietly skewing a rate.

## 9. What I could NOT measure — say these, do not assert past them

1. **Nothing here is verified in the running desktop app.** Evidence tier is
   labelled corpus + real provider + real meeting data (tier 2), plus unit tests
   (tier 4). No native click-through of a redirect answer was done.
2. **The managed path is not exercised at all.** The harness calls the gateway
   directly (BYO shape). Every managed-specific behaviour — the new `finishReason`
   field, the 2_048 ceiling actually reaching the model — is asserted only by
   TypeScript tests against `FakeLlmGateway`, not observed end to end.
3. **The guard's hallucination protection is still untested at model level** (§5).
4. **The `source_max_s == None` path is unit-tested, not observed.** I did not
   reproduce it against a real empty-transcript session.
5. **The corpus is self-labelled** by agents reading the same transcripts. The
   mechanical `absent_terms` check and the ≥80% quote-recall check from session 4
   mitigate this; they do not make it independent annotation.
6. **`REDIRECT_REPLY` compliance is measured on one model.** 5/5 byte-exact on
   genuinely off-topic asks, 2/7 of the class routed to rule 2 instead. A model
   swap can silently re-open the defect; the shared constant limits, but does not
   eliminate, that risk.
7. **The owner's two real redirect-class asks ("What should I say?" / "What should
   I answer?") both route to HARD RULE 2, not rule 3**, in both runs. So LUM-0156
   does not change the outcome of any question the owner is on record as asking.
   The class is real (his 2026-06-14 reply proves it) but rare in his history: 2
   asks out of 68 chat rows.

## 10. Owner DB integrity

`~/.lumen/lumen.db` mtime at start **1785256387 (Jul 28 22:33:07 2026)**, unchanged
at the end. Only `.backup` (read-only) and `mode=ro` reads were used; the harness
opens its copy with `SQLITE_OPEN_READ_ONLY`.
