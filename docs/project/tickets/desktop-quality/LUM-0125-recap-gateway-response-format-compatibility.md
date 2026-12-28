# LUM-0125 — Recap gateway response-format compatibility

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Desktop & Cloud
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #166
**Related:** LUM-0115; `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

The recap proxy always sends AssemblyAI LLM Gateway
`response_format: {"type":"json_object"}`. A live `gpt-4.1` comparison was
rejected before inference with HTTP 400:
`model gpt-4.1 does not support response_format`. This prevents an operator from
evaluating or rolling out a currently documented gateway model even though the
desktop already validates recap JSON, template shape, citations, actions, and
timestamps before persistence.

## Goals

- Keep JSON formatting constraints when a model accepts them.
- Recover safely when the gateway explicitly rejects only the response-format
  hint.
- Preserve the unchanged fail-closed recap parser and semantic/structural
  validators.

## Non-goals

- Selecting `gpt-4.1` as the production default.
- Adding rate cards or claiming a model is release-ready from one natural
  meeting.
- Retrying arbitrary 400 responses or weakening recap validation.

## User stories

- As an operator, I want supported gateway models to be testable without a
  model-specific proxy failure, so I can compare quality, latency, and cost.
- As a user, I want formatting compatibility recovery to retain the same recap
  safety checks.

## Scope

### In scope

- One internal retry without `response_format` only when the gateway's 400 body
  explicitly says that the selected model does not support it.
- Stable user-facing recovery copy that never displays the raw gateway body,
  model details, or request identifiers.
- Unit coverage for the constrained-first and compatibility-retry requests.
- Native product-path verification on the preserved natural meeting.

### Out of scope

- Generic upstream retries, automatic model fallback, or production routing
  changes.
- Supporting a model that cannot return recap JSON accepted by the desktop
  validator.

## Implementation plan

- `apps/api/src/providers/llm.ts` — add the narrowly scoped compatibility retry.
- `apps/api/src/providers/llm.test.ts` — assert request bodies and fail-closed
  behavior.
- `docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md` —
  record the live comparison and limitations.

## Data model / migrations

None.

## Acceptance criteria

- [x] A model-specific `response_format` rejection is retried exactly once
      without that field.
- [x] Other 400 responses are returned without a compatibility retry.
- [x] A compatibility response still passes the desktop recap parser and
      validators before persistence.
- [x] An upstream failure banner preserves the existing recap and exposes no
      raw gateway JSON.
- [x] The temporary managed-config model change is restored after the test.

## Verification

- [x] Focused API provider tests.
- [x] API typecheck and formatting.
- [x] Rebuilt native desktop recap generation on the 270.24-second natural
      meeting.

## Risks / edge cases

- Matching a broad error string could hide an unrelated bad request. Match both
  HTTP 400 and the explicit `does not support response_format` signal.
- An unconstrained model may emit invalid JSON. The existing bounded repair and
  unchanged validator must remain authoritative.
- A missing rate card makes cost telemetry unsuitable for rollout decisions;
  this test remains an isolated quality comparison.

## Notes / updates

- 2026-07-26 — Ticket opened from a live `gpt-4.1` product-path probe. The API
  failed cleanly in 2.502 seconds with no tokens or recap persisted.
- 2026-07-26 — The API now retries only the exact HTTP 400 compatibility
  signal without `response_format`; six focused provider tests cover success,
  constrained fallback, and unrelated-400 rejection. The rebuilt native path
  generated and validated a GPT-4.1 recap in 9.499 seconds (5,333 input and
  1,099 output tokens). Raw upstream payloads are mapped to stable safe UI
  copy. The global model was restored to `gpt-5-nano`. Full JS 1,505 and Rust
  748 gates, typecheck, formatting, and diff checks pass.
- 2026-07-26 — The live comparison exposed a separate unpriced-model fail-open
  risk; LUM-0127 owns rate-card enforcement. This ticket does not recommend a
  default-model change.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
