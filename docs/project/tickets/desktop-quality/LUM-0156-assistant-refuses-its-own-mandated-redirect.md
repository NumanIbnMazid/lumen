# LUM-0156 — Assistant verifier rejects the mandated off-topic redirect

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #197
**Related:** LUM-0143, LUM-0126, LUM-0141, LUM-0147

## Problem

For an off-topic question with no meeting-factual claim, the Assistant prompt
requires a short redirect. A general evidence verifier can reject that redirect
because it intentionally has no transcript citation, causing an unnecessary
repair call or a false refusal.

## User impact

The Assistant can appear inconsistent, waste provider latency and cost, or
answer an unrelated question with an unhelpful refusal.

## Goals

- Define one exact redirect response shared by prompt and verifier.
- Allow it only when the response contains no factual meeting claim.
- Avoid unnecessary evidence-repair calls.
- Keep mixed redirect-plus-factual responses fully grounded.

## Non-goals

- Fuzzy matching arbitrary uncited text as a redirect.
- Relaxing verification for factual claims.
- Evaluating with private chat history.

## Implementation plan

1. Use a single `REDIRECT_REPLY` constant in prompt construction and response
   verification.
2. Exempt the exact response only when the claim parser finds zero factual
   meeting claims.
3. Preserve verification for any additional sentence or interpolated entity.
4. Add labelled off-topic, mixed-intent, no-transcript, prompt-injection, and
   decision-audit cases.
5. Measure provider-call count, latency, false refusal, and unsupported answer.

## Acceptance criteria

- [ ] Exact redirect cases return the mandated response without a repair call.
- [ ] Any added factual claim requires normal evidence verification.
- [ ] Mixed-intent questions either answer the meeting-grounded part with
      citations or safely abstain.
- [ ] No-transcript and decision-audit paths behave consistently.
- [ ] Provider-call count and latency improve without unsupported-answer
      regression.
- [ ] Every configured model/vendor passes the same labelled suite.

## Verification

- deterministic redirect and mixed-intent unit tests
- public/synthetic Assistant evaluation corpus
- provider/model matrix with repeated trials
- native desktop UX for redirect, refusal, and retry
- `pnpm privacy:check`

## Rollout and risks

An overly broad exemption becomes an uncited-answer bypass. Exact matching,
zero-factual-claim gating, and adversarial suffix/prefix tests are mandatory.

## Notes

- **2026-07-30:** private prompts and derived outcomes were removed. The ticket
  remains In Progress pending a clean candidate and all-model verification.
