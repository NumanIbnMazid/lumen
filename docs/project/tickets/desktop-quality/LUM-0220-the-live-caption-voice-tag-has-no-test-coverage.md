# LUM-0220 — The live-caption voice tag has no test coverage

**Status:** Todo
**Issue:** #282
**Track:** desktop-quality
**Priority:** P2
**Type:** test
**Owner:** Unassigned
**Created:** 2026-08-12
**Updated:** 2026-08-12
**Related:** LUM-0154 (the saved-path assertion that already covers the sibling call site),
LUM-0219 (the same file's other source-vs-behaviour gap), LUM-0206

## Problem

`apps/desktop/src/components/LiveTranscript.tsx:1127` sets `voiceTag: transcriptVoiceTag(s.speakerId)`
on the **live-caption** row path (`getLiveCaptionLineProps`). Nothing in the desktop test suite covers
it.

The only test of this expression's shape covers a different call site. Commit `fab9aa4` rewrote the
`LUM-0154` guard in `useVoiceTags.test.tsx` to render `<LiveTranscript isFollowingLiveRecording={false}
/>` and read `[data-voice-tag]` out of the DOM for the **saved/post-meeting** row path
(`getSavedLineProps`, line 1183 — the identical expression, one function over). That commit's own
message records the mutation proof: "deleting the saved-path `voiceTag` fails it, deleting the
live-caption copy of the same expression does not (so it is bound to the path the ticket is about)."

Proved again directly for this ticket: deleting `voiceTag: transcriptVoiceTag(s.speakerId)` at line
1127 leaves the entire desktop suite green — 21/21 on the voice-tag suite, no other failure anywhere.
This is a pre-existing gap; `fab9aa4` did not introduce it, it only proved the gap exists while fixing
the neighbouring saved-path test.

## User impact

If this line regresses (removed, or its argument changed) during a future edit to
`getLiveCaptionLineProps`, every live caption row for an unnamed-but-eligible speaker silently loses
its voice-tag letter — the only thing that lets a reader tell two different "Unknown speaker" rows
apart while the meeting is still running. Nothing in the suite would catch it.

## Scope

### In scope

- Test coverage for the live-caption row path's `voiceTag: transcriptVoiceTag(s.speakerId)`
  (`LiveTranscript.tsx:1127`), equivalent to the DOM assertion `fab9aa4` added for the saved path.

### Out of scope

- Any change to `LiveTranscript.tsx` itself.
- The saved-path test (already covered by the `LUM-0154` block `fab9aa4` added).
- LUM-0219's F2 source-lock rewrite — related, tracked separately.

## Implementation plan

1. Add a live-caption sibling to `describe('LUM-0154: the saved transcript row path carries the voice
   tag', ...)` in `useVoiceTags.test.tsx` (or a new adjacent `describe` block), reusing the existing
   tagged/untagged fixture pair (`useIncrementalGroupedSentences` mock: one row with an eligible
   provisional speaker id, one with `speakerId: null`).
2. Render the live-caption branch (however it is reached — the same `<LiveTranscript />` mount as the
   saved-path test, with the props that route through `getLiveCaptionLineProps` rather than
   `getSavedLineProps`) and assert the voice-tag letter renders on the eligible unnamed row and not on
   the unattributed one.
3. Prove it behaviourally: delete `voiceTag: transcriptVoiceTag(s.speakerId)` at line 1127 and confirm
   the new test fails; restore it and confirm the test passes. Record the mutation result.

## Acceptance criteria

- [ ] A test fails when `voiceTag: transcriptVoiceTag(s.speakerId)` is removed from the live-caption
  path (`LiveTranscript.tsx:1127`).
- [ ] The existing saved-path coverage (`LUM-0154` block) is unaffected.
- [ ] `pnpm --filter @lumen/desktop test -- --run useVoiceTags` passes.

## Verification

- `pnpm --filter @lumen/desktop test -- --run useVoiceTags`.
- The mutation-at-1127 proof above, recorded in the PR the way `fab9aa4`'s commit message recorded it
  for the saved path.

## Risks / edge cases

None beyond ordinary test-authoring risk; no product code changes.

## Owner review / decision

None needed.

## Notes / updates

- 2026-08-12 — Filed from a mutation check performed while reviewing `fab9aa4`: deleting the
  live-caption `voiceTag` expression passes the full desktop suite unchanged.
- 2026-08-12 — Capability discovery: same finding as LUM-0219 — `tdd`/`tdd-guide` are listed in this
  session's skill catalog but resolve to dangling symlinks, so neither loaded; no other cataloged skill
  matched a Vitest/RTL DOM-assertion task. Following the pattern `fab9aa4` already established for the
  sibling saved-path test in the same file.
