import { memo, useEffect, useRef, useState } from 'react';
import {
  type CaptureAnnouncerState,
  INITIAL_CAPTURE_ANNOUNCER_STATE,
  nextCaptureAnnouncement,
} from '../lib/captureAnnouncer.js';
import { type CaptureProgressStatus, captureProgressState } from '../lib/captureProgress.js';

export interface CaptureAnnouncerProps {
  status: CaptureProgressStatus;
  /** Recording duration. Quantise at the call site; the thresholds are seconds-grained. */
  elapsedMs: number;
  /** Finalised caption count. Partials never reach the Pulse shell (see `Pulse.tsx`). */
  captionCount: number;
  /** Sticky "audio has been picked up at least once this session" latch. */
  heardAudio: boolean;
  /** Why live captions were refused, in the user's words (LUM-0174). */
  blockedMessage?: string | null;
}

/**
 * How often the transition function is re-evaluated while a session is live.
 *
 * Needed because the throttle *coalesces* rather than queues: a transition
 * suppressed by the gap is re-checked on the next evaluation, and a suppressed
 * transition may be the last prop change for a while (`elapsedMs` stops
 * advancing while paused). Renders nothing visible and holds no children, so
 * this tick is not on any layout or transcript path.
 */
const TICK_MS = 2_000;

export const CAPTURE_ANNOUNCER_POLITE_ID = 'lumen-capture-announcer-polite';
export const CAPTURE_ANNOUNCER_ASSERTIVE_ID = 'lumen-capture-announcer-assertive';

/**
 * The capture surface's `aria-live` regions (LUM-0164, WCAG 4.1.3).
 *
 * A whole real recording used to pass with **zero** live regions anywhere on the
 * capture surface — no announcement that capture started, that captions were
 * refused, or that anything recovered. Three structural decisions carry the fix;
 * changing any of them reintroduces the defect.
 *
 * **1. Always mounted, never conditional.** A live region has to be in the
 * accessibility tree *before* its content changes, or the change is not observed
 * as an update. `PulseCaptureProgress` returned `null` while inactive, so at
 * idle → recording its `<output>` was **inserted already containing** its first
 * message — which announces nothing and is also why an AX probe counted zero.
 * This component is mounted at the top of the Pulse shell unconditionally and
 * renders empty until there is something true to say.
 *
 * **2. Two nodes, one politeness each — not one node whose `aria-live` flips.**
 * React does not guarantee that an attribute update commits before a text update
 * in the same commit, so swapping `polite`↔`assertive` on a single node can race
 * its own content and be announced at the wrong urgency. Two fixed-politeness
 * nodes cannot.
 *
 * **3. It announces state transitions, never transcript content.** An
 * `aria-live` on the transcript container measures at 95.5 announcements/min
 * (145 in the worst minute) and its polite queue provably never drains — see
 * `lib/captureAnnouncer.ts` for the arithmetic. This emits 3 for a healthy
 * meeting.
 *
 * Content is written imperatively with a clear-then-set, the same technique
 * `LiveTranscriptAnnouncer` and `SpeakerQuickPicker` use: two separate writes so
 * two identical consecutive strings still register as a DOM mutation rather than
 * a same-value no-op.
 *
 * Mounted only in the Pulse webview. Pulse is a separate JS realm with its own
 * copy of this state, and `start()` guarantees the window is shown before
 * capture goes live (`open_pulse_window` → `w.show()`, and a failure there
 * aborts the recording). Mounting a second copy in the main window would put one
 * fact in two realms with no shared clock and speak every line twice.
 */
export const CaptureAnnouncer = memo(function CaptureAnnouncer({
  status,
  elapsedMs,
  captionCount,
  heardAudio,
  blockedMessage,
}: CaptureAnnouncerProps) {
  const politeRef = useRef<HTMLOutputElement>(null);
  const assertiveRef = useRef<HTMLOutputElement>(null);
  const stateRef = useRef<CaptureAnnouncerState>(INITIAL_CAPTURE_ANNOUNCER_STATE);
  // Only used to wake the effect on a timer; the announcement itself never
  // depends on this value.
  const [, setTick] = useState(0);

  const live = status === 'recording' || status === 'paused';

  useEffect(() => {
    if (!live) return;
    const id = window.setInterval(() => setTick((t) => t + 1), TICK_MS);
    return () => window.clearInterval(id);
  }, [live]);

  useEffect(() => {
    // Recomputed from the same inputs the visible strip uses, rather than passed
    // across from it: `captureProgressState` is pure, so deriving both from one
    // input list is what keeps the spoken and the drawn state from drifting.
    const progress = captureProgressState({
      status,
      elapsedMs,
      finalCount: captionCount,
      heardAudio,
      blockedMessage,
    });
    const { message, assertive, state } = nextCaptureAnnouncement(
      { kind: progress.kind, detail: progress.detail, nowMs: Date.now() },
      stateRef.current
    );
    stateRef.current = state;
    if (message == null) return;
    const node = assertive ? assertiveRef.current : politeRef.current;
    if (!node) return;
    node.textContent = '';
    node.textContent = message;
  });

  return (
    <div className="sr-only">
      {/*
        `<output>` carries an implicit `role="status"`; biome's
        `useSemanticElements` prefers the element over the role. `aria-atomic`
        is set because each write replaces the whole sentence — without it a
        screen reader may speak only the diff between two similar lines.
      */}
      <output
        id={CAPTURE_ANNOUNCER_POLITE_ID}
        ref={politeRef}
        aria-live="polite"
        aria-atomic="true"
      />
      {/*
        Reserved for a refused stream. A capture failure discovered after the
        meeting cannot be undone, so it is worth interrupting for — and it is
        the only thing that is.
      */}
      <output
        id={CAPTURE_ANNOUNCER_ASSERTIVE_ID}
        ref={assertiveRef}
        aria-live="assertive"
        aria-atomic="true"
      />
    </div>
  );
});
