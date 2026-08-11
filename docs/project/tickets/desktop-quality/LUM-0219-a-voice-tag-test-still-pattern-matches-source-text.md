# LUM-0219 — A voice-tag test still asserts by pattern-matching source text

**Status:** Todo
**Issue:** #281
**Track:** desktop-quality
**Priority:** P2
**Type:** test
**Owner:** Unassigned
**Created:** 2026-08-12
**Updated:** 2026-08-12
**Related:** LUM-0154 (the sibling assertion of this exact kind that was already fixed), LUM-0206,
LUM-0220 (the coverage gap right next to this one, same file)

## Problem

`apps/desktop/src/hooks/useVoiceTags.test.tsx` still proves one of its claims by reading a component
file as text and running a regular expression over it, instead of rendering the component and
observing what it does. The block is `describe('live surfaces feed the resolver raw grouped finals
(F2 source lock)', ...)` (currently lines 409–448): for each of `LiveTranscript.tsx` and
`LiveTranscriptCaptionCore.tsx`, it calls `readFileSync` on the component source, matches
`useVoiceTagResolver\(\s*meetingId,\s*([A-Za-z0-9_]+)\s*(?:,|\))/` to find the identifier passed as
the second argument, finds that identifier's `const <id> = ` declaration in the source text, and
asserts the declaration body does not contain the substring `coalesce`; a second test asserts the
call site matches
`useVoiceTagResolver\(\s*meetingId,\s*[A-Za-z0-9_]+,\s*voiceTagEligibleSpeakerIds,\s*voiceTagBudget\s*\)`
against the raw source string.

Commit `fab9aa4` (2026-08-12, same file) already removed a sibling assertion of exactly this shape.
The old `LUM-0154` guard matched `const rowProps = \{[\s\S]*?voiceTag: transcriptVoiceTag\(s\.speakerId\)`
against `LiveTranscript.tsx`'s source text, and a refactor that turned that call site into a callback
returning the literal directly made the regex stop matching while the behaviour underneath was
unchanged — "a passing assertion that measured nothing," in that commit's own words. It was rewritten
to render `<LiveTranscript />` and read `[data-voice-tag]` out of the DOM instead, proven behavioural
with three mutations (see LUM-0220 for the gap that proof exposed in the live-caption path).

The F2 source-lock block is the same trap and it is still armed. A future refactor that renames the
local variable holding the grouped-finals list, inlines the `useVoiceTagResolver` call, or restructures
either component's props threading can make either regex silently stop matching — or silently match
something that no longer means what the test assumes — while the actual behaviour (which list each
live surface feeds the resolver) is unaffected either way. The test would keep reporting green while
proving nothing.

## User impact

None directly — this is test-only. The impact is indirect: if this coverage silently stops measuring
anything (as its sibling did), a future regression in which live surface feeds the voice-tag resolver
a coalesced list (the F2 hazard the block exists to catch — two different people sharing one letter,
per `it('documents the hazard: a coalesced list spends one letter fewer', ...)` at line 400) could ship
undetected.

## Scope

### In scope

- The two `it(...)` cases (looped over both surfaces, four test cases total) inside
  `describe('live surfaces feed the resolver raw grouped finals (F2 source lock)', ...)` in
  `apps/desktop/src/hooks/useVoiceTags.test.tsx`.
- Replacing the source-text assertions with assertions that render `LiveTranscript` and
  `LiveTranscriptCaptionCore` (or drive `useVoiceTagResolver` through each surface's real props) and
  observe resolved voice-tag output, proving the same claim: both surfaces feed the resolver the raw
  grouped-finals list gated through `voiceTagEligibleSpeakerIds` and `voiceTagBudget`, not a coalesced
  view.

### Out of scope

- Any change to `LiveTranscript.tsx`, `LiveTranscriptCaptionCore.tsx`, or `useVoiceTags.ts` themselves.
- The F2 cross-surface-agreement tests earlier in the same file (`describe('useVoiceTagResolver
  cross-surface agreement (F2)', ...)`) — already DOM/render-based, not in question here.
- LUM-0220's live-caption voice-tag coverage gap — related, tracked separately.

## Implementation plan

1. Render each surface (or a harness that exercises `useVoiceTagResolver` through the surface's actual
   prop-threading) with a fixture list containing a short unresolved run adjacent to a named run — the
   same hazard shape `it('documents the hazard: ...')` already demonstrates at the resolver level.
2. Assert on resolved voice-tag letters read from the DOM (or resolver output), in a shape that fails
   if either surface fed a *coalesced* finals list, or omitted `voiceTagEligibleSpeakerIds` /
   `voiceTagBudget`.
3. Prove the replacement is behavioural with a mutation, the way `fab9aa4` proved the LUM-0154
   rewrite: temporarily make a surface feed the coalesced list and confirm the new test fails; restore
   it and confirm the test passes. Record the mutation result.
4. Remove the `readFileSync` / regex assertions once the render-based replacement covers the same
   claim.

## Acceptance criteria

- [ ] No test in `useVoiceTags.test.tsx` proves a claim by pattern-matching component source text.
- [ ] The replacement fails when a surface is mutated to feed `useVoiceTagResolver` a coalesced list
  instead of the raw grouped-finals list.
- [ ] The replacement fails when a surface is mutated to skip `voiceTagEligibleSpeakerIds` or
  `voiceTagBudget`.
- [ ] `pnpm --filter @lumen/desktop test -- --run useVoiceTags` passes.

## Verification

- `pnpm --filter @lumen/desktop test -- --run useVoiceTags`.
- A documented mutation run (same discipline as `fab9aa4`'s own commit message) showing the new
  assertion is behavioural, not textual.

## Risks / edge cases

None beyond ordinary test-authoring risk; no product code changes.

## Owner review / decision

None needed.

## Notes / updates

- 2026-08-12 — Filed while auditing test coverage after `fab9aa4` fixed the sibling LUM-0154 source-
  text assertion in the same file; this block was not covered by that fix and is the same shape.
- 2026-08-12 — Capability discovery: this session's skill catalog lists `tdd` and `tdd-guide`, but both
  resolve to dangling symlinks in this environment (no reachable `SKILL.md`), so neither loaded.
  `webapp-testing` is reachable but is a Playwright browser-automation toolkit, not a match for a
  Vitest/React Testing Library unit test. No cataloged skill matched "prove behaviour by rendering
  instead of matching source text" directly; the implementation plan above follows the pattern
  `fab9aa4` already established in this same file rather than a packaged skill.
