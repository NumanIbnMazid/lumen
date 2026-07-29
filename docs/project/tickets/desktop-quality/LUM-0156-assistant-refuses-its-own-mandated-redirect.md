# LUM-0156 — The assistant refuses its own mandated off-topic redirect

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-29  
**Updated:** 2026-07-29  
**Issue:** #197
**Related:** LUM-0143 (parent — this is its open fix-order item 3), LUM-0126,
LUM-0141, LUM-0147

## Why this is a separate ticket and not another LUM-0143 note

LUM-0143 already carries **7 of 9 acceptance criteria checked** and a long
`Notes / updates` history, while its own fix-order item 3 (HARD RULES 2–3) stayed
live for two more sessions. That is exactly the pattern LUM-0147 was filed
against: a ticket that *reads* finished while the defect is still shipping.
Rule 2 was closed in session 4; rule 3 and the two managed-path observability
items are what remain, and they need to be independently visible on the board
rather than buried under a mostly-ticked parent. LUM-0143 stays open and links
here.

## Problem

The system prompt and the evidence guard contradict each other on **HARD RULE 3**,
the same defect shape that produced the identity-reply false refusal.

Prompt rule 3 ordered a **free-form** reply: *"briefly acknowledge and redirect:
tell them you can only help with this session's content."* A free-form redirect
is not `#`, not a pleasantry, not a `**bold**` pseudo-header, not the byte-exact
identity sentence, and carries no timestamp citation **by construction** — there
is nothing in the meeting to cite. So `filter_units_to_evidence` counted it as an
uncited factual unit, `kept_factual` reached 0, and
`guard_assistant_reply_with_stop` replaced the assistant's correct answer with
*"I couldn't verify that answer against this meeting's transcript."*

Confirmed from the owner's own `session_chat_message` history, not from a code
trace:

```
2026-06-14 02:26:21  dbd55cfc  user       What should I say?
2026-06-14 02:26:22  dbd55cfc  assistant  I can't provide advice or suggest what you should say.
                                          My purpose is to help you understand and extract
                                          information from the meeting transcript.
```

That reply is correct, was produced before the 2026-07-19 regression, and is
byte-for-byte refused by today's guard (pinned by
`the_mandated_redirect_reply_survives_its_own_guard`).

Two managed-path defects ride in the same area and are closed here because they
are on the path the owner actually uses (he runs managed mode, not BYO):

1. `finish_reason` was never returned by `apps/api/src/providers/llm.ts`, so the
   managed branch called the guard with `finish_reason = None` and `truncated`
   was permanently false there. A completion cut off at the token ceiling was
   indistinguishable from an ungrounded one, and `TRUNCATED_ANSWER_NOTICE` could
   never fire.
2. `CHAT_MAX_TOKENS` was raised to `2_048` on the desktop/BYO constant only;
   `apps/api/src/app.ts` still capped managed chat at `1_024`. Managed users —
   the default — kept the lower ceiling.

## Goals

- An off-topic question gets an answer, not a grounding refusal.
- Close the rule-2/rule-3 asymmetry **without** opening an uncited surface: the
  exemption is a byte-exact constant, honoured only when it is the whole answer.
- Make a length cut-off distinguishable from a grounding failure on the managed
  path, and give managed and BYO the same completion ceiling.

## Non-goals

- Any fuzzy "looks like a redirect" heuristic. That is an unbounded uncited
  surface and would trade a false refusal for a false answer — the failure this
  guard exists to prevent.
- Relaxing the citation rule for factual units.
- Re-opening the per-unit filter (LUM-0143), which is measured and correct.

## Scope

### In scope

- `apps/desktop/src-tauri/src/session_chat_ai.rs`: `REDIRECT_REPLY`, prompt rule
  3, `is_mandated_redirect_reply`, `is_mandated_standalone_reply`,
  `filter_units_to_evidence`.
- `apps/api/src/providers/llm.ts`, `apps/api/src/app.ts` (chat proxy only).
- The `lum0143_labelled_harness` paired-arm harness: third arm + old-prompt
  switch + corpus extension.

### Out of scope

- `apps/desktop/src-tauri/src/cloud/api_client.rs` — the last hop of the
  `finish_reason` plumbing is a one-function change there and is **not applied**
  (file ownership); the exact diff is in
  `docs/project/handoffs/session5/W6-assistant-redirect.md`.
- The uncited-lead-in surface (`is_lead_in_unit`) and the `**bold claim**`
  without a period, both recorded as open in the session-4 findings.

## Implementation plan

- Mandate an exact redirect sentence in prompt rule 3 and recognise the same
  constant in the guard, so the rule the model is ordered to obey can never
  drift out of the guard's allow-list — identical discipline to rule 2.
- Generalise `kept_mandated_reply` to *both* mandated replies and keep the
  `total_factual == 0` gate, so a factual claim can never ride out beside one.
- Return `choices[0].finish_reason` from the gateway and surface it on the chat
  proxy response; never substitute a default.
- Move `CHAT_MAX_TOKENS` to `2_048` server-side with a comment tying it to the
  desktop constant.

## Data model / migrations

None.

## Acceptance criteria

- [x] The mandated redirect survives its own guard, and a free-form redirect
      still does not.
- [x] A factual claim cannot ride out beside the mandated redirect, appended to
      the same unit or as a following paragraph.
- [x] Measured paired-arm before/after on the owner's real meetings: Arm A false
      refusal drops and the Arm B refusal set does not move.
- [x] `finish_reason` reaches the chat proxy response and is absent, not
      defaulted, when the gateway omits it.
- [x] Managed and BYO chat ceilings are the same number.
- [ ] `finish_reason` reaches `guard_assistant_reply_with_stop` on the managed
      branch (blocked on the `cloud/api_client.rs` hop above).
- [ ] Verified in the running desktop app against a live off-topic question.

## Verification

- [x] `cargo test --bin lumen session_chat_ai`
- [x] Full desktop `cargo test`
- [x] `pnpm test`, `pnpm typecheck`
- [x] Paired-arm harness over 72 labelled cases on the owner's real meetings,
      both prompts, all three guard arms, every anchor tolerance side by side.
- [ ] Native click-through of a redirect answer in the running app.

## Risks / edge cases

- **Byte-exactness is brittle by design.** Any model deviation falls through to
  the refusal. Measured: `gemini-2.5-flash-lite` emitted `REDIRECT_REPLY`
  verbatim on **5 of 5** genuinely off-topic asks; the other 2 asks in the class
  routed to HARD RULE 2 instead and returned the identity reply, which is also
  exempt. A different model, or a prompt edit that changes the constant without
  changing the guard, re-opens the defect — the constant is shared by both, which
  is what prevents that.
- The mandated sentence is a canned line; it drops the "briefly acknowledge"
  half of the old rule. That is the deliberate cost of keeping the surface
  bounded.
- Raising the managed ceiling costs at most the extra 1_024 output tokens at
  $0.40/Mtok = **≤ $0.00041 per answer**, and only on answers that would have
  been truncated. No reply in 139 recorded provider replies exceeded ~646
  estimated output tokens, so this is closing a latent cliff, not a live cost.

## Notes / updates

- 2026-07-29 — Filed from the session-5 assistant round. The redirect defect was
  confirmed from the owner's primary chat history rather than inferred from the
  prompt/guard trace.
- 2026-07-29 — **Method correction worth keeping.** LUM-0156 changes the prompt
  *and* the guard, so a guard-only A/B against the new prompt measures a build
  that never shipped. The harness gained `LUM0156_PROMPT=pre`, which restores the
  old free-form rule-3 line verbatim (asserting the mandated line is present
  first), so the comparison is a genuine (old prompt + old guard) vs (new prompt
  + new guard).
- 2026-07-29 — **The 1_024-token ceiling is NOT a measured contributor to the
  owner's refusals.** Across 139 recorded provider replies the longest was ~646
  estimated output tokens and every `finish_reason` was `stop`. LUM-0143's text
  presents truncation as a second contributor; on this corpus that is
  unsupported. Raising the cap is still right (managed/BYO parity, latent cliff)
  but it must not be credited with the fix.
