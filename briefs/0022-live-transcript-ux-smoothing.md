# 0022 — Live Transcript UX Smoothing

## Problem

The live transcript panel shows distracting jumps during active recording:

1. **Partial-tail flash**: 5 words appear in the current line, then the entire
   line disappears briefly before new words arrive. Root cause: when a
   Speechmatics final lands, the in-flight partial temporarily becomes `null`
   (`tail.kind === 'none'`), which unmounts the tail DOM node. When the next
   partial arrives it remounts — a visible flash of empty content.

2. **Multiple sentences appearing together**: several finals can land in the
   same React batch, making them all appear simultaneously instead of
   sequentially. Without an entrance animation this reads as a sudden content
   shift rather than speech flowing in.

3. **Jumps on previous line**: when the tail transitions `merge → none → append`,
   the merge row (last final + partial) unmounts and the last final row
   re-renders as part of the prefix at the same moment the new tail mounts.
   Layout shift ensues.

## Goals

- Eliminate the partial-tail flash without regressing accuracy, speed, or scroll
  behaviour.
- New final rows animate in smoothly (fade-up, ~200 ms).
- Entrance animation is gated so it only fires for rows added after mount (not
  the full history on load).
- Add scroll-shadow affordances (top/bottom fade gradient) for visual depth.
- Keep all existing settings-driven controls intact.
- No new dependencies.

## Scope

UI-only. No changes to data flow, IPC, or domain logic.

Files touched:
- `apps/desktop/src/components/LiveTranscriptPartialTail.tsx`
- `apps/desktop/src/components/TranscriptSentenceRow.tsx`
- `apps/desktop/src/components/LiveTranscript.tsx`
- `apps/desktop/src/index.css`

## Out of scope

- Speechmatics latency, partial frequency, or any other STT provider change.
- Settings page additions.
- Playback / Echo / Pulse windows (those paths do not use the partial tail).
