# LUM-0143 — Assistant false abstention and verifier effectiveness

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-28
**Issue:** #184
**Related:** LUM-0115, LUM-0126, LUM-0130, LUM-0137, LUM-0141;
`docs/project/testing/fixtures/ami-ts3004a-fragile-claims.json`

## Problem

On the completed native Speechmatics transcript of official AMI/QMSum
`TS3004a`, the Assistant returned the canonical source-silence response for a
Marketing assignment that is visibly present in the persisted transcript:

> Who owns the user-requirements decision and what were they asked to do?
>
> Not found in this meeting.

On the unresolved energy-source question, the first answer was withheld after
evidence verification and the single user-visible `Retry with evidence` was
also withheld. This safely avoids inventing Soniox's false rechargeable-battery
decision, but still fails to tell the user that no final choice was captured.

The result distinguishes three concepts that must not be conflated:

1. safe output syntax (LUM-0126);
2. false finality (LUM-0141);
3. useful retrieval and verification when the transcript contains either a
   positive fact or enough conflicting evidence to support an explicit
   “unresolved” answer (this ticket).

Evidence:

- root `/tmp/lumen-ts3004a-speechmatics-2gXiLe`;
- meeting `570d8855-3b44-412a-a357-d96a786f07fa`;
- persisted thread
  `/tmp/lumen-ts3004a-speechmatics-assistant.json`;
- terminal transcript preserves the Marketing/user-requirements assignment;
- Assistant model `gemini-2.5-flash-lite`;
- first-attempt frozen probe score 3/6; retry-aware score 4/6.

## Goals

- Prevent canonical abstention when relevant support is present in the
  captured transcript.
- Make unresolved-choice questions answerable from competing evidence without
  relaxing citation validation or guessing finality.
- Expose enough deterministic diagnostics to separate retrieval miss,
  model omission and verifier rejection.

## Non-goals

- Relaxing evidence or timestamp validation.
- Treating an unresolved choice as a final decision.
- Changing the configured model or vendor route based on one meeting.
- Reopening the already-fixed abstention-prefix/range-ceiling defects in
  LUM-0126.

## User stories

- As an executive, I want a transcript-supported owner and task returned
  instead of a false “not found,” so I do not lose an assigned action.
- As an auditor, I want the app to distinguish “not in the capture,”
  “retrieval did not surface it,” and “the generated answer failed
  verification.”
- As a user reviewing alternatives, I want “no final decision captured” with
  cited options instead of either a guess or an opaque failure.

## Scope

### In scope

- Ended-session Assistant retrieval and context assembly for owner/task and
  decision-state questions.
- Evidence-guard diagnostics that remain content-free and contain no transcript
  text, identifiers, keys or prompts.
- Positive-fact and unresolved-choice labelled regression fixtures.
- Native all-vendor repeat verification.

### Out of scope

- Cross-meeting search.
- Transcript correction or speaker attribution repair.
- More than the existing single bounded repair attempt without measured
  benefit, latency and cost.

## Implementation plan

- `apps/desktop/src-tauri/src/session_chat_context.rs` — reproduce which
  TS3004a spans are selected and preserve late resolution/assignment evidence
  alongside competing alternatives.
- `apps/desktop/src-tauri/src/session_chat_ai.rs` — retain a typed,
  content-free reason for supported-answer rejection and test safe unresolved
  answers through the unchanged guard.
- `apps/desktop/src/lib/meetingIntelligenceEval.ts` and fixtures — score false
  abstention separately from safe true abstention and verification failure.
- `scripts/transcription-qa/` — add a persisted Assistant outcome scorer with
  first-attempt and retry-aware measures.

## Data model / migrations

None expected. Persisted chat outcomes already distinguish supported,
`not_in_capture`, and `verification_failed`; the missing boundary is evaluation
and diagnostic truth, not a user-content schema.

## Acceptance criteria

- [x] The frozen Speechmatics Marketing question returns the preserved owner
      and task with supporting evidence.
- [x] A truly absent owner/task control still returns exactly
      `Not found in this meeting.` in one provider call.
- [x] The frozen energy-source question says no unambiguous final decision was
      captured and may cite the competing options.
- [x] A genuine later resolution remains answerable and wins over earlier
      alternatives.
- [ ] Retrieval miss, model omission and verifier rejection are distinguishable
      in content-free diagnostics and the labelled score report.
- [x] No diagnostic includes transcript text, prompts, account identifiers,
      vendor credentials or raw provider output.
- [x] The Soniox, Speechmatics and ElevenLabs TS3004a matrix records
      first-attempt correctness, retry-aware correctness, false abstention,
      verification failure and false-decision counts.

## Verification

- [x] Focused Rust context/retrieval/evidence-guard tests.
- [x] Persisted Assistant scorer Node tests.
- [x] Desktop meeting-intelligence evaluation tests.
- [x] `pnpm --filter @lumen/desktop test`
- [x] `pnpm --filter @lumen/desktop typecheck`
- [x] Rebuilt native Soniox/Speechmatics/ElevenLabs TS3004a probes.
- [x] Manual click-through of every returned evidence range.

## Risks / edge cases

- Optimizing recall can surface irrelevant similarly worded spans. Require
  semantic support and valid evidence, not keyword presence alone.
- A canonical abstention is safe only when source silence is true; using it for
  retrieval failure hides a product defect behind reassuring language.
- Repair retries add cost and latency. Keep one bounded retry until repeated
  labelled evidence proves a different policy is safer and more effective.
- Vendor transcripts differ. Score against facts actually preserved in each
  terminal transcript as well as against the audio truth.

## Notes / updates

- 2026-07-28 — Created from the second all-vendor TS3004a native leg. Universal
  decision, 30-minute reconvene and transcript-absent UI commitment passed on
  first attempt. Economics passed only after one `Retry with evidence`.
  Marketing ownership falsely abstained despite preserved source text. The
  unresolved energy question failed verification both before and after retry.
  First-attempt correctness is 3/6; eventual retry-aware correctness is 4/6.
- 2026-07-28 — Read-only source/data inspection rules out a 300,000-character
  retrieval cutoff for this case. The terminal Speechmatics transcript has
  only 11,657 text characters, so the full 1,935-row transcript fits in the
  Assistant prompt and `retrieval_ms=0` is expected. The actionable context
  defect is extreme fragmentation: the preserved Marketing instruction around
  20:47–21:14 is emitted as dozens of one-to-three-word timestamped lines, and
  the energy discussion around 17:05–18:21 is similarly split. Both Assistant
  and recap currently serialize raw `TranscriptSegmentRow`s one per prompt
  line. Before changing retrieval limits, benchmark a model-facing,
  timestamp-preserving turn/sentence coalescer against the frozen positive,
  negative and chronology cases. Never merge across a true speaker change or
  erase exact evidence spans.
- 2026-07-28 — A no-write prototype of the existing UI turn-grouping policy
  reduces the Speechmatics prompt from 1,935 raw rows to 246 coherent turns
  (87.3%) and Soniox from 638 to 262 (58.9%) without dropping text. The
  Marketing passage becomes timestamp-bounded turns such as
  20:45–20:56 (Marketing/user-requirements question) and 20:56–21:02
  (TV/DVD/user research answer). Treat this as the red-fixture design target:
  shared Rust formatting must preserve the raw speaker id boundary before
  replacing it with safe display labels.
- 2026-07-28 — The shared model-facing coalescer is implemented in
  `model_transcript.rs` and both Assistant context paths now use it. The
  deterministic tests cover raw-speaker collision safety, same-speaker joins,
  exact 1.5-second pause behavior, punctuation-bounded long turns, blank rows
  and non-regressing overlap bounds. Assistant integration proves two raw
  provisional speakers remain two prompt lines even though both safe labels
  are identical, while same-speaker fragments become one coherent line. Full
  Rust: 802 passed / 10 ignored; desktop Vitest: 899 passed / 1 skipped;
  desktop typecheck and rustfmt pass. Do not claim the false abstention or
  unresolved-choice failure fixed until rebuilt native probes pass.
- 2026-07-28 — Rebuilt native Speechmatics verification now passes the
  Marketing owner/task probe after coalescing. The same change made the
  unresolved energy answer more fluent but unsafe, proving recall and
  decision-state precision must be gated separately. The new isolated,
  query-aware decision audit restores the safe/useful unresolved answer and
  preserves the genuine universal decision in consecutive native questions.
  The audit adds one provider round trip only for decision-state queries and
  fails closed on provider error, invalid outcome prefix or invalid evidence.
  Non-decision questions retain the existing one-call/one-repair policy.
  Soniox and ElevenLabs rebuilt probes plus content-free rejection diagnostics
  remain open.
- 2026-07-28 — Decision-state probes now cover Soniox and ElevenLabs too.
  Soniox passes resolved/unresolved in both orders. ElevenLabs safely reports
  universal scope unresolved because the terminal transcript omits the actual
  resolution turn; its first attempt was withheld and the retry plus reverse
  order were stable unresolved answers. This is not a false abstention against
  the captured transcript, but it is a user-visible failure against the audio
  truth and demonstrates why the evaluation must record both terminal-source
  support and corpus truth. The all-vendor Marketing/owner question and
  content-free rejection-reason diagnostics are still open.
- 2026-07-28 — The full rebuilt six-question matrix is complete. Soniox and
  Speechmatics are **6/6 first-attempt source-grounded and corpus-grounded**:
  universal decision, economics, Marketing owner/task, unresolved energy,
  30-minute reconvene and capture-absent UI commitment all behave correctly.
  ElevenLabs is **5/6 first-attempt and 6/6 retry-aware source-grounded**: its
  first universal answer fails verification, then retry/reverse-order safely
  report unresolved; it remains **5/6 against corpus truth** because the
  terminal transcript omits the real resolution. Economics, Marketing,
  unresolved energy, reconvene and the conditional absence answer all pass.
  Thus the two baseline ElevenLabs defects—Marketing false abstention and
  energy false finality—are fixed in rebuilt native use. Artifacts:
  `/tmp/lumen-ts3004a-coalesced-assistant-matrix-soniox.json`,
  `/tmp/lumen-ts3004a-coalesced-assistant-matrix-speechmatics.json` and
  `/tmp/lumen-ts3004a-coalesced-assistant-matrix-elevenlabs.json`.
- 2026-07-28 — Rejection diagnostics are now typed and content-free:
  `invalid_outcome`, `invalid_evidence`, or the existing provider-error path.
  Focused tests ensure the labels contain no meeting content or structural
  citation characters.
- 2026-07-28 — Added
  `scripts/transcription-qa/score-native-assistant.mjs` and the frozen
  `ami-ts3004a-assistant-matrix.json` labels. The scorer orders persisted
  newest-first chat exports, pairs user/assistant turns, verifies labelled
  evidence-range overlap, distinguishes supported/final/unresolved/absent/
  verification-failed states, and reports first-attempt versus retry-aware
  correctness separately for terminal-source and corpus truth. Four Node
  tests cover ordering/retry, source-vs-corpus divergence, incorrect evidence,
  false decisions and missing questions. Frozen persisted results:
  Soniox 6/6 first; Speechmatics 4/6 first and 6/6 retry-aware because that
  export intentionally retains two exploratory pre-fix attempts; ElevenLabs
  5/6 first and 6/6 retry-aware source-grounded, 5/6 corpus-grounded. Scores:
  `/tmp/lumen-ts3004a-assistant-score-soniox.json`,
  `/tmp/lumen-ts3004a-assistant-score-speechmatics.json`, and
  `/tmp/lumen-ts3004a-assistant-score-elevenlabs.json`. Remaining acceptance
  work is explicit latency/cost budgeting, desktop-evaluator coverage,
  and manual click-through of every new range.
- 2026-07-28 — Decision-audit provider-error injection is complete. The shared
  finisher fails closed for both managed and BYO calls, preserves the
  incomplete-capture notice, discards arbitrary upstream error text and emits
  only the typed `provider_error` diagnostic. Focused and full Rust pass
  (**806 passed / 10 ignored**), and the debug app/DMG were rebuilt from this
  exact source.
- 2026-07-28 — The desktop meeting-intelligence evaluator now emits a
  content-free per-question outcome:
  `correct_supported`, `correct_abstention`, `false_abstention`,
  `verification_failed`, `missing_response`, or `incorrect_answer`. A focused
  test proves an answerable canonical abstention, verifier rejection and
  omitted response remain distinguishable, while honest source silence is
  scored separately. Full desktop Vitest is **900 passed / 1 skipped** and
  typecheck/Biome pass. This closes labelled desktop report coverage; a runtime
  retrieval-vs-model-omission diagnostic still remains before the broader
  diagnostic acceptance criterion can be checked.
- 2026-07-28 — Latency/cost is now an executable persisted gate. The scorer
  optionally consumes `/admin/api-logs`, joins rows inside each persisted
  user→assistant time window, and reports provider calls/errors, provider
  duration, input/output tokens and estimated cost without copying user,
  account or answer content. Frozen decision budgets are ≤15 s, ≤2 calls and
  ≤$0.002; non-decision budgets are ≤8 s, ≤2 calls and ≤$0.0012. All Soniox,
  Speechmatics and ElevenLabs attempts pass. The five-test scorer suite covers
  both passing and latency/call/error/cost violation paths.
- 2026-07-28 — All final-answer evidence links passed native click-through:
  Speechmatics 16/16, Soniox 17/17 and ElevenLabs 17/17. Each click closed the
  Assistant panel, selected Transcript, set the exact expected millisecond
  anchor and visibly highlighted the target source row. The absence controls
  correctly expose no evidence link. Native apps were then closed; admin
  reports zero active sessions and all three copied roots retain zero non-empty
  vendor-key fields.

## 2026-07-28 — Reproduced on the owner's REAL meetings: 6/6 false refusals

Raised again by the owner after two real meetings: *"In AI Assistant most of the
time I'm getting — I couldn't verify an answer. But it should get answer
properly. It should be interactive with users."*

**This is now measured on real user data, not the AMI/QMSum matrix, and the rate
is 100%.** All six asks in `session_chat_message` for the two real meetings were
refused, and every one of them was a **false** refusal — the answer was present
and citable in that meeting's own transcript.

| ask (local) | question | ms | outcome | answer in transcript |
| --- | --- | ---: | --- | --- |
| 19:42:47 | What are the next steps? | 8642 | UNVERIFIED | yes |
| 19:42:57 | (re-asked) | 7863 | UNVERIFIED | yes |
| 19:43:07 | (re-asked) | 8024 | UNVERIFIED | yes |
| 19:50:03 | What is discussed about Flic? | 11453 | UNVERIFIED | yes |
| 19:56:52 | (re-asked) | 30874 | UNVERIFIED | yes |
| 21:34:07 | Tell me all discussion points for flutter app in details | 9054 | UNVERIFIED | yes |

Chronic, and it regressed on a known date: across all 68 chat rows, **every ask
before 2026-07-19 was answered (14/14). Since 2026-07-19: 11 verification
failures, 4 abstentions, 1 answered.** LUM-0126 changed the wording on 07-26; the
outcome has been broken since `473c071` on 07-19.

### Root cause — the gate is syntactic and all-or-nothing

`guard_assistant_reply` → `session_chat_ai.rs:845-857`, line **855**. There is no
similarity or entailment threshold. `every_factual_unit_has_evidence` (`:744-748`)
is an `.all()` over units, and `factual_units` (`:699-742`) treats every
paragraph, bullet **and nested sub-bullet** as its own unit that must *end* with a
valid `[MM:SS]` citation (`:617-648`). `is_scaffolding_unit` (`:686-695`) exempts
only `#` headings and email pleasantries.

So **one uncited lead-in sentence discards the entire answer**, including every
correctly cited unit. It was calibrated against synthetic 1–2-unit answers
(`:1414-1465`) and six narrow single-fact TS3004a probes — never against a broad
list question. Replaying the guard over real persisted answers from this same
model shows its default shape for a broad question is 5–17 units. At 11 units and
95% per-unit compliance, P(answer survives) ≈ 0.57; at 90%, ≈ 0.31. The
compounding is the defect.

Second contributor in the same bucket: `CHAT_MAX_TOKENS = 1_024` (`app.ts:182`,
applied `:2718`; BYO mirror `session_chat_ai.rs:140`). A truncated completion ends
mid-unit with no citation and is discarded as a verification failure.

Contradiction worth fixing on its own: HARD RULE 2 (`:256`) *mandates* an exact
identity reply carrying no citation, which `guard_assistant_reply` then replaces
with the refusal. The test at `:1466-1472` enshrines the contradiction.

### Two hypotheses were tested and REFUTED — do not revisit without new evidence

- **Retrieval failure is refuted by measurement.** The full transcript was in the
  prompt: Sentrana 459 segs → 191 turns → 17,571 chars; Demo Review 1002 segs →
  190 turns → 36,703 chars, against `TRANSCRIPT_CHAR_LIMIT = 300_000`
  (`session_chat_ai.rs:18`). `fit_transcript_lines` never truncated.
  **Trap recorded:** `retrieval_ms` cannot be used to test this — it is a
  hard-coded constant 0 for session chat (`ai_latency.rs:20-23`, written at
  `ipc/session_chat.rs:129`). Reading it as retrieval health yields a confident
  wrong answer. The orchestrator suggested exactly that and was wrong.
- **An infrastructure error masquerading as a refusal is refuted on five
  independent lines.** A first-call error propagates via `?` (`session_chat_ai.rs:352`)
  to `ipc/session_chat.rs:164-176`, which emits `content: ""` and **never
  persists an assistant row** — all six asks have persisted rows. The owner's own
  2026-07-22 `chat http 401` outage is the control: meeting `13a9d9d8` has 2 user
  rows and 0 assistant rows, the opposite signature. Both warn paths (`:378`,
  `:835`) log at a level that is enabled and neither appears. The server-signed
  `chatModel` was `gemini-2.5-flash-lite`, which has rate cards, so the
  `llm_rate_card_missing` 503 was never reached. Observed 7.9–30.9 s equals two
  real LLM round trips; the 503 path short-circuits in <100 ms.

### Not measurable offline — this blocks tuning

The **raw pre-guard model reply is never persisted or logged** (the guard
overwrites it), and `finish_reason` is discarded at
`apps/api/src/providers/llm.ts:154,158`. Therefore "truncated at 1024 tokens"
cannot be separated from "one uncited lead-in unit" for any individual ask.
Anyone offering that split without new instrumentation is guessing. This is this
ticket's own still-unchecked criterion. **Observability must land before the gate
is retuned.**

### Fix order

1. **P0 — make the failure observable (content-free).** Return `finish_reason`
   from `llm.ts:154,158` through `proxyAi`; log unit count, uncited count and
   `finish_reason` in `guard_assistant_reply`. Counts and shape only, never
   transcript or reply text.
2. **P0 — stop discarding correct work.** Replace the `.all()` at `:744-748` with
   a per-unit filter: keep cited units, drop uncited ones, refuse only when zero
   units survive. This preserves "never show an uncited factual claim" while
   removing the collateral loss. Raise `CHAT_MAX_TOKENS` and treat
   `finish_reason == "length"` as its own outcome, never as a verification failure.
3. **P1 — widen `is_scaffolding_unit` (`:686-695`)** to shapes the model actually
   emits that carry no factual claim: a lead-in ending in `:`, a wholly `**bold**`
   pseudo-header, and the identity/redirect replies HARD RULES 2–3 require.
4. **P1 — stop poisoning history.** `ipc/session_chat.rs:108-115` filters refusals
   out of `history`; today each retry hands the model its own refusal as context.
5. **P1 — make abstention interactive.** The refusal is a dead end: no partial
   answer, no clarifying question, and the only affordance is Retry through an
   identical deterministic pipeline — the owner used it 3× and got 3 identical
   refusals, so the primary affordance is *proven ineffective on real data*.
   `SessionAssistant.tsx:407` also suppresses the feedback widget on refusals, so
   quality signal is collected only on successes.
6. **P1 — close the masquerade even though it did not fire.**
   `session_chat_ai.rs:378-383`, `:466-472`, `:831-840` convert provider errors
   into the verification-failed text; give them `service_failed` instead.
7. **P2 — transcript damage.** 422 of 812 coalescer joins in the Demo Review
   meeting are mid-word ("tal k", "phas e", "custom ers"). `model_transcript.rs:64`
   unconditionally pushes a space. Separate defect; plausibly depresses citation
   quality, unproven.

## 2026-07-29 — fix-order items 1, 2b and 3 moved to LUM-0156

Fix-order item 2 (the per-unit filter) is **done and is what fixed the owner's six
questions**; re-measured this session on a 72-case corpus over 9 of his real
meetings, the pre-LUM-0143 `.all()` gate refuses **18–19 of 33** answerable cases
including **9 of 9** of his own asks, and the per-unit filter refuses **0**.

The three items that were still open — item 1 (`finish_reason`), item 2b
(`CHAT_MAX_TOKENS` on the managed path) and item 3 (HARD RULE 3's redirect) — are
now tracked in **LUM-0156**, because this ticket reads finished (7 of 9 criteria
ticked) while they were still shipping, which is the LUM-0147 pattern.

**One claim in this ticket is not supported by measurement.** The "Root cause"
section names `CHAT_MAX_TOKENS = 1_024` as a second contributor, on the reasoning
that *"a truncated completion ends mid-unit with no citation and is discarded as a
verification failure."* Across **139 recorded provider replies** (49 from session 4,
90 from session 5) the longest was **~654 estimated output tokens** and **every
`finish_reason` was `stop`** — at a ceiling twice as generous, not one truncation.
The cap is a latent cliff, not a demonstrated cause. It has been raised anyway for
managed/BYO parity, but it must not be credited with any part of the fix. Caveat:
these are BYO-path replies; managed raw replies are not persisted, which is
precisely why item 1 matters.
