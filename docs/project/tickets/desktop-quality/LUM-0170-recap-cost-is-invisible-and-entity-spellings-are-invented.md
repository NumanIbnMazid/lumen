# LUM-0170 — Recap cost is hidden and entity spellings can be invented

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-30
**Issue:** #211
**Landed:**
**Related:** LUM-0158, LUM-0166, LUM-0168

## Problem

Recap usage metadata may stop at the cloud boundary instead of reaching the
desktop, so users cannot understand model cost. In multilingual or non-Latin
meetings, the model can also normalize a name into an unsupported spelling.

## User impact

Hidden cost weakens user control, while invented entity spellings make summaries
hard to trust, search, or share.

## Goals

- Carry model, token, latency, and estimated-cost metadata end to end.
- Distinguish provider-reported usage from estimates.
- Ground entity spellings in transcript evidence or mark transliteration.
- Test non-Latin and code-switched meetings across recap models.

## Non-goals

- Exposing API keys or raw provider payloads.
- Pretending estimates are exact billing amounts.
- Forcing Latin transliteration when the user requests source-script output.

## Implementation plan

1. Define a versioned usage envelope from provider adapter through API, Rust
   client, persistence, and desktop UI.
2. Preserve finish reason and missing-usage state instead of defaulting values.
3. Display cost as provider-reported or estimated with model/pricing version.
4. Add entity-copy, transliteration, acronym, and mixed-script grounding checks.
5. Run English, Bengali, and multilingual public fixtures on every recap model.

## Acceptance criteria

- [ ] Desktop shows model, latency, input/output tokens, and cost provenance.
- [ ] Missing usage is shown as unavailable, never zero.
- [ ] No secrets or transcript content enter usage telemetry.
- [ ] Generated entity spellings map to transcript evidence or are explicitly
      identified as a transliteration.
- [ ] Source-script output preserves supported names.
- [ ] All recap models/templates pass the multilingual matrix.

## Verification

- usage-envelope unit and API contract tests
- FLEURS Bengali and multilingual public fixtures
- synthetic entity/transliteration cases
- native desktop recap metadata and accessibility review
- provider/model matrix
- `pnpm privacy:check`

## Rollout and risks

Pricing changes over time; version estimates and avoid financial precision
claims. Entity normalization must preserve user-requested output language while
preventing unsupported invention.

## Notes

- **2026-07-30:** the private-language example was removed. The ticket remains
  In Progress pending public multilingual and end-to-end metadata verification.
