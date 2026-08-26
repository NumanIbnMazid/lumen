import { memo, useEffect, useRef, useState } from 'react';
import {
  INITIAL_LIVE_ANNOUNCER_STATE,
  type LiveAnnouncerState,
  nextLiveTranscriptAnnouncement,
} from '../lib/liveTranscriptAnnouncer.js';

export interface LiveTranscriptAnnouncerProps {
  /** True only while following an in-progress recording. */
  isLive: boolean;
  /** Any transcript evidence yet — a committed row or an in-flight partial. */
  hasEvidence: boolean;
  /** Rendered rows (speaker turns), not raw vendor segments. */
  rowCount: number;
  /**
   * Characters of transcript on screen, and the only progress signal that
   * survives a long turn.
   *
   * A turn ends when somebody else starts (LUM-0207), so one person presenting
   * for fifteen minutes is one row that grows. Counting rows, the announcer
   * concluded transcription had stalled and said so four times to a blind user
   * while the speaker was still talking. Include the in-flight partial: a
   * vendor that finalises in long pause-to-pause windows can leave the
   * committed total still across a whole milestone gap.
   */
  charCount: number;
}

/**
 * How often the transition function is re-evaluated. Milestones have 60 s
 * granularity, so 5 s resolution is ample; this component renders nothing
 * visible and holds no children, so the tick is not on the transcript's
 * render path.
 */
const TICK_MS = 5_000;

export const LIVE_TRANSCRIPT_ANNOUNCER_ID = 'lumen-live-transcript-announcer';

/**
 * The live transcript's only `aria-live` region (LUM-0164, WCAG 4.1.3).
 *
 * Two structural decisions carry the whole design; changing either reintroduces
 * the defect this fixes.
 *
 * **1. The region is this node, never the transcript list.** The transcript
 * container is the intuitive place to put `aria-live` and it is the wrong one:
 * `groupIntoSentences` merges multiple vendor segments into a single rendered
 * row, and each merge mutates text inside a node the live region already
 * contains. `aria-relevant` defaults to `"additions text"`, so those mutations
 * can produce a burst of word-by-word announcements.
 * Keeping the region as a separate, otherwise-empty node means only the strings
 * this component writes are ever spoken.
 *
 * **2. The node is always mounted while the surface is.** A live region has to
 * be in the accessibility tree *before* its content changes, or the change is
 * not observed as an update. Rendering `{message && <output>…}` would silently
 * announce nothing.
 *
 * Content is written imperatively with a clear-then-set, the same technique
 * `SpeakerQuickPicker` uses: two separate writes so two identical consecutive
 * strings still register as a DOM mutation rather than a same-value no-op.
 *
 * Deliberately NOT rendered in the Pulse webview. Pulse is a separate JS realm
 * with its own copy of this module's state, so mounting it there would announce
 * every transition twice for a user with both windows open.
 */
export const LiveTranscriptAnnouncer = memo(function LiveTranscriptAnnouncer({
  isLive,
  hasEvidence,
  rowCount,
  charCount,
}: LiveTranscriptAnnouncerProps) {
  const nodeRef = useRef<HTMLOutputElement>(null);
  const stateRef = useRef<LiveAnnouncerState>(INITIAL_LIVE_ANNOUNCER_STATE);
  // Only used to wake the effect on a timer; the announcement itself never
  // depends on this value.
  const [, setTick] = useState(0);

  useEffect(() => {
    if (!isLive) return;
    const id = window.setInterval(() => setTick((t) => t + 1), TICK_MS);
    return () => window.clearInterval(id);
  }, [isLive]);

  useEffect(() => {
    const { message, state } = nextLiveTranscriptAnnouncement(
      { isLive, hasEvidence, rowCount, charCount, nowMs: Date.now() },
      stateRef.current
    );
    stateRef.current = state;
    if (message == null) return;
    const node = nodeRef.current;
    if (!node) return;
    node.textContent = '';
    node.textContent = message;
  });

  return (
    <output
      id={LIVE_TRANSCRIPT_ANNOUNCER_ID}
      ref={nodeRef}
      className="sr-only"
      aria-live="polite"
      aria-atomic="true"
      // `aria-relevant` is deliberately left at its default. The temptation is
      // to narrow it to "additions", but the default is what every other
      // `<output aria-live="polite">` in this app already uses and is the
      // configuration with the widest real-screen-reader coverage. The flooding
      // problem is solved by *what this node contains* (only the strings written
      // below), not by narrowing relevance on a node that contains one string.
    />
  );
});
