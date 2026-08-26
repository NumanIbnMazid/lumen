# LUM-0167 — Custom recap templates bypass evidence guards

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #208
**Landed:**
**Related:** LUM-0132, LUM-0129, LUM-0158, LUM-0166, LUM-0173

## Problem

Custom-template recap generation can follow a different response path from
built-in templates and skip evidence, empty-result, citation, entity, and
finish-reason checks. Abstention recognition can also be limited to English.

## User impact

A custom template may produce confident unsupported content or accept a
truncated/empty response even when built-in recaps would fail safely.

## Goals

- Apply one validation pipeline to built-in and custom templates.
- Make abstention handling language-aware without weakening evidence rules.
- Preserve finish reason, usage, citations, and fallback notice.
- Test every template/model/vendor combination.

## Non-goals

- Trusting custom instructions to opt out of safety.
- Maintaining an unbounded translated phrase allowlist.
- Hiding a failed section by accepting an empty recap.

## Implementation plan

1. Route all recap candidates through one typed validator.
2. Validate schema, minimum supported content, citations, decisions/actions,
   numbers, named entities, speaker certainty, and finish reason.
3. Represent abstention structurally in the model response schema.
4. Add prompt-injection, empty, truncated, multilingual, and unsupported-claim
   cases for custom templates.
5. Render claim-level fallback and retry consistently.

## Acceptance criteria

- [ ] Custom and built-in templates execute the same validation stages.
- [ ] Structured abstention works for every supported output language.
- [ ] A truncated, empty, or unsupported candidate cannot be accepted as normal.
- [ ] Citations and evidence click-through behave identically across templates.
- [ ] Every recap model/vendor passes the same adversarial matrix.
- [ ] Template instructions cannot disable product safety rules.

## Verification

- validator parity unit tests
- custom-template adversarial corpus
- multilingual structured-abstention cases
- provider/model/template matrix
- native retry/fallback/evidence UX
- `pnpm privacy:check`

## Rollout and risks

Unifying paths may expose previously hidden template failures. Roll out with
clear retry/fallback telemetry that contains no meeting content.

## Notes

- **2026-07-30:** private recap examples and outcomes were removed. The P0
  remains open until all template paths share the validator.
