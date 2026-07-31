import { memo } from 'react';
import { type CaptureProgressStatus, captureProgressState } from '../lib/captureProgress.js';

export interface PulseCaptureProgressProps {
  /** Whether the captions pane is open, so the hint stops telling the user to
      open something they are already reading (LUM-0196). */
  captionsVisible?: boolean | undefined;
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
  /**
   * Why live captions were refused, in the user's words (LUM-0174). Wins over
   * every other state — see `captureProgressState`.
   */
  blockedMessage?: string | null;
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
 * 2. **Screen-reader reachable, but no longer the announcer.** The HUD level bar
 *    is `aria-hidden`, so this `<output>` (implicit `role="status"`, semantic
 *    element preferred over `role="status"` per biome `useSemanticElements`) is
 *    how a screen-reader user *queries* live capture state — its `aria-label`
 *    is the flattened sentence, so navigating here answers "what is capture
 *    doing right now?".
 *
 *    **`aria-live` is explicitly `off`, and that is the fix rather than a
 *    regression** (LUM-0164). This row cannot be the push channel: it returns
 *    `null` while inactive, so at idle → recording its region is *inserted
 *    already containing* its first message, and a live region that is created in
 *    the same tick as its content announces nothing. It also announces its
 *    subtree — the truncated 28 px visual copy — rather than the `announcement`
 *    sentence composed on the label. `CaptureAnnouncer` is always mounted and
 *    owns every announcement now; leaving this one live as well would speak the
 *    same fact twice in one realm.
 */
export const PulseCaptureProgress = memo(function PulseCaptureProgress({
  status,
  elapsedMs,
  captionCount,
  heardAudio,
  blockedMessage,
  captionsVisible,
}: PulseCaptureProgressProps) {
  const state = captureProgressState({
    status,
    elapsedMs,
    finalCount: captionCount,
    heardAudio,
    blockedMessage,
    captionsVisible,
  });
  if (state.kind === 'inactive') return null;

  const blocked = state.kind === 'blocked';
  const quiet = state.kind === 'silent' || state.kind === 'paused';
  return (
    <output
      className="pulse-capture-progress flex h-7 shrink-0 items-center gap-2 overflow-hidden px-3"
      data-kind={state.kind}
      // Explicit: `<output>`'s implicit `role="status"` implies `aria-live="polite"`,
      // so silencing it needs the attribute, not its absence.
      aria-live="off"
      aria-label={state.announcement}
    >
      <span
        className="inline-flex shrink-0 items-center gap-[3px]"
        aria-hidden="true"
        style={{
          color: blocked
            ? 'var(--lumen-status-warn-text)'
            : quiet
              ? 'var(--lumen-text-muted)'
              : 'var(--lumen-accent-from)',
        }}
      >
        {blocked ? (
          // A refused stream must not animate: the marching dots are the
          // universal "still working on it" cue and would contradict the words.
          <span
            className="rounded-full"
            style={{ width: '5px', height: '5px', background: 'currentColor' }}
          />
        ) : (
          DOT_DELAY_STEPS.map((step) => (
            <span
              key={step}
              className="lumen-spinner-dot"
              style={{ width: '4px', height: '4px', animationDelay: `${step * 150}ms` }}
            />
          ))
        )}
      </span>
      <span
        className="shrink-0 text-[10px] font-semibold"
        style={{
          color: blocked ? 'var(--lumen-status-warn-text)' : 'var(--lumen-text-secondary)',
        }}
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
