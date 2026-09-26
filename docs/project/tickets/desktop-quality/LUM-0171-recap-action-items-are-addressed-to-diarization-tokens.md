# LUM-0171 — Recap action items can target diarization tokens

**Status:** Ready
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-09-26
**Issue:** #228
**Landed:**
**Related:** LUM-0161, LUM-0172, LUM-0173

## Problem

Generated action items can use provider diarization labels such as `S1` or
`A2` as though they were people. These tokens are session-local technical
artifacts, not stable identities, and may not match any visible speaker record.

## User impact

An action addressed to a token is unactionable, confusing, and unsafe to export
to task systems.

## Goals

- Detect diarization-shaped assignees before recap persistence.
- Repair a supported assignee from transcript evidence when possible.
- Otherwise retain the action as explicitly unassigned.
- Prevent provider tokens from entering recap, export, and Assistant identity.

## Non-goals

- Guessing a person from turn order.
- Treating every alphanumeric code as a speaker token.
- Dropping the whole recap because one item has an invalid assignee.

## Implementation plan

1. Validate each action assignee against the meeting's visible, named speaker
   identities and the cited evidence.
2. Detect provider-token shapes in structured assignee fields, including
   prefixes, suffixes, and compound forms.
3. Run one bounded claim-level repair with an allowlist of supported identities.
4. If repair fails, replace only the assignee with `Unassigned` and attach an
   honest fallback notice.
5. Add technical-code false-positive cases, multilingual names, and every recap
   template/model/vendor.

## Acceptance criteria

- [ ] Unsupported diarization tokens never persist as action owners.
- [ ] A repaired person is present in entailing evidence and in the visible
      speaker identity set.
- [ ] Failed repair preserves the action content as unassigned.
- [ ] Legitimate technical codes are not rewritten when outside assignee shape.
- [ ] Fallback notice renders accessibly in desktop and export.
- [ ] All recap templates and configured models pass the same adversarial suite.

## Verification

- AMI/QMSum-derived action-item fixtures
- deterministic provider-token and technical-code cases
- recap model/template matrix
- native recap, export, and Assistant propagation
- `pnpm privacy:check`

## Rollout and risks

Pattern-only detection can collide with technical codes. Restrict validation to
structured assignee positions, cross-check supported meeting identities, and
degrade only the assignee rather than deleting content.

## Notes

- **2026-07-30:** private-corpus counts and examples were removed. Status remains
  In Progress pending public-corpus and all-model verification.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. Real, well-specified, 8 weeks stale. Related to but distinct from LUM-0129 (already Done) — worth a quick check whether that fix also incidentally covers vendor tokens like S1/A2
