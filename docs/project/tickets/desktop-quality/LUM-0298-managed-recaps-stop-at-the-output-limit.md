# LUM-0298 — Recaps of managed meetings stop at the model's output limit

**Status:** Todo
**Issue:** #436
**Created:** 2026-09-27
**Updated:** 2026-09-27
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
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

## Notes

2026-09-27 — Opened from LUM-0287's native acceptance (run journal, entry 2026-09-27 07:30Z).
Capabilities: none selected yet.
