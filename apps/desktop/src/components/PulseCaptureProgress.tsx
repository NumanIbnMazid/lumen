import { memo } from 'react';
import { type CaptureProgressStatus, captureProgressState } from '../lib/captureProgress.js';

export interface PulseCaptureProgressProps {
  status: CaptureProgressStatus;
  /**
   * Recording duration. Quantise to whole seconds at the call site: this row is
   * memoised so it re-renders once a second instead of on every ~10 Hz heartbeat.
   */
  elapsedMs: number;
  /** Finalised caption count. Partials never reach the Pulse shell (see `Pulse.tsx`). */
  captionCount: number;
  /** Sticky "audio has been picked up at least once this session" latch. */
  heardAudio: boolean;
}

/** Dot column reused from the assistant typing indicator — one motion vocabulary, and
 *  `.lumen-spinner-dot` already carries the `prefers-reduced-motion` opt-out. */
const DOT_DELAY_STEPS = [0, 1, 2];

/**
 * Always-visible capture-progress strip for the collapsed Pulse header (LUM-0134).
 *
 * Reports capture / stream health only — it makes no claim about accuracy or
 * correctness — and reuses the expanded panel's `Listening…` vocabulary rather
 * than inventing a second set of copy.
 *
 * Two hard constraints live in this file:
 *
 * 1. **28 px, fixed** (`h-7`). Collapsed Pulse must stay at or under the 140 px
 *    floor in `Pulse.tsx` (`PULSE_COLLAPSED_FLOOR_COMPACT_H`) or the resize
 *    logic (`Math.max(floor, contentHeight)`) silently grows the OS window on
 *    every recording start. Budget: 71 px HUD + 28 px here + 33 px disclosure
 *    strip = 132 px.
 * 2. **Screen-reader reachable.** The HUD level bar is `aria-hidden`, so this
 *    `<output>` (implicit `role="status"`, semantic element preferred over
 *    `role="status"` per biome `useSemanticElements`) is the only announcement
 *    of live capture state — same pattern as `ActiveSpeakerIndicator`.
 */
export const PulseCaptureProgress = memo(function PulseCaptureProgress({
  status,
  elapsedMs,
  captionCount,
  heardAudio,
}: PulseCaptureProgressProps) {
  const state = captureProgressState({
    status,
    elapsedMs,
    finalCount: captionCount,
    heardAudio,
  });
  if (state.kind === 'inactive') return null;

  const quiet = state.kind === 'silent' || state.kind === 'paused';
  return (
    <output
      className="pulse-capture-progress flex h-7 shrink-0 items-center gap-2 overflow-hidden px-3"
      data-kind={state.kind}
      aria-live="polite"
      aria-label={state.announcement}
    >
      <span
        className="inline-flex shrink-0 items-center gap-[3px]"
        aria-hidden="true"
        style={{ color: quiet ? 'var(--lumen-text-muted)' : 'var(--lumen-accent-from)' }}
      >
        {DOT_DELAY_STEPS.map((step) => (
          <span
            key={step}
            className="lumen-spinner-dot"
            style={{ width: '4px', height: '4px', animationDelay: `${step * 150}ms` }}
          />
        ))}
      </span>
      <span
        className="shrink-0 text-[10px] font-semibold"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        {state.label}
      </span>
      <span
        className="pulse-capture-detail min-w-0 truncate text-[10px]"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        {state.detail}
      </span>
    </output>
  );
});
