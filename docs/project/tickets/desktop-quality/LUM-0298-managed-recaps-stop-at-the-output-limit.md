# LUM-0298 — Recaps of managed meetings stop at the model's output limit

**Status:** Done
**Issue:** #436
**Created:** 2026-09-27
**Updated:** 2026-10-06
**Landed:** commit 8b14f657128b76a5ba064301c94b8af2236a0dec (PR #439), commit c2869b8f8112962c3929e46410a095e688f9dc3d (PR #442), commit 82971a94156cef0e7a6e1d18a8ce263f1a533bff (PR #488)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Related:** LUM-0287, LUM-0125, LUM-0140

## Problem

During native desktop acceptance of the live speaker work (LUM-0287, runs 5–9 on 2026-09-26 and
2026-09-27), the recap never completed for a managed meeting. Every run recorded the registered
five-voice synthetic fixture (about 80 seconds of speech, sessions of one to three minutes) through
the managed route on the local stack:

- Runs 5, 7 and 9 (two meetings in run 9): the recap model stopped at its output limit before
  finishing (`finish_reason=length`). In run 9 the desktop's repair attempt stopped at the limit
  too. The app then says "Recap incomplete: the model stopped at its output limit before finishing,
  so there is no complete recap to save."
- Run 8: the recap request ended with HTTP 502 (`llm_upstream_failed`) after 240 seconds.
- Run 6 logged no recap outcome.

The recap asks for at most 16,384 output tokens (the desktop's `assemblyai_gateway_recap.rs` and
the API's `RECAP_MAX_TOKENS`). A recap of a one-to-three-minute meeting needs a small fraction of
that, so reaching the limit points at the request or the model, not the meeting's length. Each
`/recap` call took 67–114 seconds.

**User impact:** a managed user gets no recap for a short meeting, and the message reads as if the
meeting were too long.

**Owner report, 2026-09-29:** "most of the time the auto summarization after record end fails to
generate summary, then I need to regenerate it manually" — the most important defect in that day's
real-meeting test. That meeting's recap (about 33 minutes, local stack) ended with HTTP 502
`llm_upstream_failed`, "llm gateway timed out after 120s". Raised to P0.

## Goals

A managed recap completes for the registered fixture meeting, and an answer that really is cut off
still fails closed with a clear message.

## Scope

### In scope

- Find out why the model spends its whole output budget: which recap model the managed route uses,
  the response's token usage (including any hidden reasoning tokens), and what a truncated answer
  contains.
- Fix the cause — model choice or its reasoning settings, the token budget, or the prompt and
  template — as the evidence says.
- A regression test at the narrowest layer that reproduces it, and a native check.

### Out of scope

- Recap content quality (LUM-0140, LUM-0172, LUM-0173).
- Other models' response-format compatibility (LUM-0125).

## Plan

1. Read the managed recap model and its settings on the local stack. Replay one fixture recap
   request directly against the gateway and record the token usage and finish reason.
2. Decide the fix from that evidence and implement it with a test.
3. Native lane: record the fixture on the managed route and confirm the recap completes.

## Acceptance criteria

1. On the native lane, the registered fixture meeting gets a complete recap on the managed route.
2. An answer cut off at the output limit is still refused with a clear message.
3. The cause is recorded here with the measurement behind it.

## Verification

A unit or integration test for the cause; a native run with the registered fixture;
`pnpm ci:parity` before merge.

## Cause (measured 2026-09-29)

The managed recap model is `gpt-5-nano` (the plan default in `packages/billing-core/src/catalog.ts`).
It is a reasoning model: before writing, it spends hidden "reasoning" tokens, and those count against
the same 16,384-token output budget and take time. The request never says how much to reason, so the
model uses its default (medium) effort.

Measured by sending the desktop's own managed recap request (smart recap template, standard detail,
the prompt files on main) straight to the AssemblyAI LLM Gateway, the way `apps/api` sends it:

| Setting | Short fixture (81 s, 20 lines) | AMI ES2004a (17 min, 765 lines) |
|---|---|---|
| Current (no effort set) | 99–130 s; 12,544–16,384 hidden tokens; **2 of 3 runs empty at the limit** | 83–103 s; 9,344–13,312 hidden tokens |
| `reasoning_effort: low` | 18–21 s; 832–1,344 hidden tokens; complete | 16–18 s; 768–896 hidden tokens; complete |
| `reasoning_effort: minimal` | 9–12 s; no hidden tokens; complete | 12–13 s; no hidden tokens; complete |

So a short meeting can spend the entire budget reasoning and return nothing (the "stopped at its
output limit" message), and any meeting takes 80–130 s, which is at or past the API's 120-second
gateway deadline — the owner's 502.

Quality check on the public AMI meeting (its facts are known): `low` stated the price and cost
correctly, invented no action items and said plainly that no decision was made, like the current
setting. `minimal` invented an action item, confused the price, and in two of four runs wrote key
timestamps past the end of the meeting (1,980 s, 5,580 s and 12,360 s in a ~1,050 s meeting), which
the desktop's validator rejects. `low` did that once in four runs (one key timestamp); the desktop's
one bounded repair handles it.

Other models on the same request: `gpt-5-mini` behaves the same way (51 s and 4,736 hidden tokens by
default, 20 s at `low`); `gpt-5.2` already reasons by default at "none" (17 s, no hidden tokens) and
rejects `reasoning_effort` together with the recap's temperature 0.25. Chat uses
`gemini-2.5-flash-lite`, which does not reason by default.

## Decision

Ask the models that reason by default (`gpt-5`, `gpt-5-mini`, `gpt-5-nano`) for `low` effort, in the
API's managed recap and chat requests and in the desktop's direct (own-key) gateway path. Leave every
other model's request unchanged. In the API, if the gateway rejects the setting, the request is
retried once without it; the desktop's own-key path has no such fallback, which is acceptable
because all three models were measured to accept `low` on the US gateway (gpt-5 took 41 s at `low` on
the short fixture — slower, but complete). The output budget, the timeouts and the desktop's recap
validation stay as they are: a recap that really runs out still fails closed with the existing
message.

Found along the way, not changed here: the EU gateway answers "model … is not supported" for
`gpt-5-nano` and `gpt-5-mini`, with or without the setting, so an own-key user on the EU region with
the default model cannot get a recap at all. Tracked in LUM-0301 (#441).

## Notes

2026-09-27 — Opened from LUM-0287's native acceptance (run journal, entry 2026-09-27 07:30Z).
Capabilities: none selected yet.

2026-09-30 — In Progress on branch `fix/lum-0298-recap-reasoning`. Cause measured with a run-local
probe against the real gateway (registered synthetic fixture and the public AMI meeting only; no
private meeting text). Capabilities: no skill loaded — the change is a request parameter in existing
provider code, and the claude-api skill does not apply (the recap models here are OpenAI and Gemini
models behind the AssemblyAI gateway). The AssemblyAI gateway documentation confirmed
`reasoning_effort` is supported for GPT-5 models. An independent reviewer agent before merge.

2026-09-29 — Landed on main as commit 8b14f657 (PR #439) under the recorded local-verification
protocol: clean-commit `pnpm ci:parity` passed at the verified head, whose tree the squash commit
matches, after an independent review (approve with nits, all addressed). In Review until a native run
shows a fixture meeting getting a complete recap on the managed route (criterion 1).

2026-09-30 — Reopened by native verification. Two native runs on the managed route (Soniox, the
registered five-voice fixture, the integration build with the fix): in the driven run the recap came
back in 21.6 s and was saved; in the button-driven run it came back in 23.6 s but the desktop
rejected it twice — "Recap remained invalid after one bounded repair attempt" (class
`template_content`) — and saved nothing. Measured on the same request, 8 recaps at `low` effort: 5
broke the "At a glance" 120-word maximum as the desktop counts it (128–146), because the count
includes list markers, `###` headings and `[mm:ss]` citations; counting prose words only, 3 of the 5
are within it (110–117) and 2 are just over (124). Medium effort (the old default) stayed inside
the limits but is the 80–130 s that timed out. So one long section now discards the whole recap.
Fix in progress on `fix/lum-0298-recap-word-limits` (PR #442): count prose words, and trim a
section that is still over its maximum by whole units instead of rejecting the recap.

2026-09-30 — PR #442 reviewed (independent reviewer: approve with nits) and revised:

- **What a section may run to.** A section may run a tenth over its maximum (132 words for a
  120-word section, 242 for 220): models overshoot by a few words, which no reader notices, and
  cutting a cited point for that loses more than it gains. Beyond that, the first answer is sent
  back once, with an instruction to shorten that section by condensing rather than by dropping the
  latest state of anything that changed (the same one-repair pattern the recap already uses for a
  speaker label in an action item). If the repaired answer is still too long, whole trailing units
  (a list item, or a run of paragraph lines) are dropped until the section fits, and the recap shows
  its warning banner naming the section ("The “At a glance” section ran past its length, so its last
  2 points were left out …"), because content the reader would have seen is gone. The first unit is
  never dropped, so one unbroken unit over the allowance is still refused.
- **Review fixes.** A section with no unit to cut at (only `#` lines) was trimmed to nothing and
  accepted; it is now left unchanged and refused, and the trim runs before every other check so
  each check judges the text that is stored. Chunk candidates of long meetings (over about 100,000
  characters) are not held to the reader's word maximums, since they are never stored and their
  last points may be the latest state the reconciliation needs; the reconciled recap is. The
  evidence check and the trim now share one unit split. The log names the template's section title.
- **Replay of 22 saved gateway recaps** (the probe outputs of 2026-09-29/30, smart recap template):
  3 sections a few words over (124, 124, 132) are now kept whole; 1 recap (162 words in "At a
  glance") is sent back once, and if the repair were still too long it would keep 131 words and
  show the banner.
- **Delta review (approve with nits) and its fix.** Sending a long first answer back made the recap
  depend on the retry: a retry that fails for any other reason (the call fails, stops at its
  output limit, or comes back invalid) lost a recap that trimming would have kept. Now, when the
  first answer was refused only for a fault the second parse repairs in place — a long section, or
  a speaker label in an action item — and the retry cannot replace it, the first answer is kept,
  repaired in place with its banner, provided it passes every other check. A stop by the user is
  never rescued. So no recap is lost to length alone. Also: a chunked meeting keeps both banners
  when its final pass trims a section, a cut line that Markdown shows as text counts as a lost
  point, and the runbook tells the operator to record a banner's text.
- **A further cause, not changed here.** In the same replay, 3 of 22 recaps are refused because the
  model added a framing sentence with no citation ("… rather than proposing new, unconfirmed plans",
  "no assumptions added beyond what was stated"). On main that costs one repair call and fails the
  recap if the repair repeats it. Next step on this ticket: measure how often the repair clears it,
  then decide between a prompt change and leaving out an uncited sentence with a notice.

2026-09-30 — PR #442 (keep a recap whose section runs long) landed on main as commit c2869b8f under
the recorded local-verification protocol (`pnpm ci:parity` passed at the verified head, whose tree
the squash commit matches; the owner's written authorization is quoted on the PR). In the native
check of every open fix (a local build including it, the synthetic five-voice fixture, managed
Soniox) the recap was saved on its own about 41 s after Stop. Stays In Progress for the second cause
above: 3 of 22 replayed recaps are refused for an uncited framing sentence.

2026-10-06 — The repair rate, and keeping a recap whose only fault is an uncited point.

- **Measured on 2026-09-29, recorded here now.** 16 fresh `gpt-5-nano` recaps of the registered
  fixture at `low` effort, through the run-local probe that sends the desktop's request and, for the
  repair, its exact repair block: 1 of 8 first answers was refused by the evidence rule (its whole
  Discussion section had no citation), and 0 of 8 answers to the repair request were. With the 3 of
  22 replayed recaps above, about 13% of first answers (4 of 30) are refused for missing citations
  and cost one extra call (about 20 s at `low`).
- **What those refused answers held** (the 38 saved probe recaps, 190 sections, replayed with the
  branch's own functions by the independent review): in two, a framing sentence beside cited points
  (a trailing "Note: ..." line; an intro line and "... no assumptions added beyond what was
  stated"); in two, a whole section without any citation. The repair re-asks from scratch and came
  back clean 8 times of 8, but 8 is too few to rule out it failing as often as about one time in
  three, and when it failed the whole recap was lost.
- **Decision (owner, 2026-10-06): keep the recap.** As for a long section since PR #442: when the
  repaired answer still has a point without valid evidence, or the repair cannot replace the first
  answer, the recap is kept with each such point left out (a heading left with nothing under it goes
  too), and a banner names the section: "The “Discussion” section had a point Lumen couldn't link to
  a moment in the meeting, so it was left out." That keeps the two framing-sentence recaps. It still
  fails closed, and the recap still depends on the repair, when a section would keep no point ending
  in a citation (a whole uncited section, or one that would keep only a "not discussed" line beside
  the removed claim) and when an uncited bullet runs on into the next line. The first answer is
  still refused, so the model keeps its repair, and action items are judged as before.
- **The remaining cause** (found by the review): the shared recap instructions
  (`prompts/summarize/json_contract.md`) tell the model to omit the citation on a high-level summary
  line, a header gloss or a meta observation ("A bullet without a citation is correct and
  expected"), while the built-in templates ask for evidence on every factual claim and their
  validator refuses every uncited point. Two of the measured refusals are exactly such lines, and
  the two uncited Discussion sections read as summaries. Aligning the instructions would probably
  remove most of these refusals and the extra call; that is a separate decision.
- **Known limit:** a long meeting recapped in chunks carries only the first chunk's banner into the
  final recap (the existing mechanism), so the banner can name fewer sections than lost a point.
- Branch `fix/lum-0298-keep-recap-without-uncited-point`: seven new tests in
  `assemblyai_gateway_recap.rs` (54 recap tests pass); undo checks, each caught by a test; an
  independent review (approve with fixes; all made except the long-meeting banner limit, recorded
  above) and a delta review (approve). Capabilities: writing-for-humans for the banner the reader
  sees; a fresh reviewer agent.

2026-10-06 — Landed and closed.

- PR #488 (keep a recap whose only fault is an uncited point) merged on main as commit 82971a94, a
  squash of the reviewed and checked head, after an independent review and a delta review (both
  approve), CI 13 of 13, and a native check of that build (driven native core lane, background
  variant, the registered five-voice fixture, managed Soniox): five speakers for five voices, and
  the recap saved 24 s after Stop with five sections, four action items and no banner, from a single
  recap call.
- **Acceptance criteria met.** (1) The fixture meeting gets a complete recap on the managed route in
  the native lane, again today on two builds. (2) An answer cut off at the output limit is still
  refused with the clear message, unchanged and tested. (3) The causes are recorded above with the
  measurements behind them.
- **Status: Done.** The remaining cause, the shared recap instructions asking for uncited summary
  lines that the built-in templates refuse, moves to LUM-0316 (#489), which measures a prompt fix
  before anything ships.
