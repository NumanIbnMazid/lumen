import {
  type ReactNode,
  type RefObject,
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
} from 'react';
import { subscribeToPartialText, useTranscriptPartial } from '../hooks/useTranscript.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { followLiveTail } from '../lib/liveTranscriptScroll.js';
import type { Sentence } from '../lib/transcript.js';
import { type TailViewState, resolveTailViewState } from '../lib/transcriptTailView.js';

const EMPTY_TAIL: TailViewState = { kind: 'none' };

interface LiveTranscriptPartialLayerContextValue {
  partialSegment: TranscriptSegment | null;
  tail: TailViewState;
  /** Finals rows rendered in the stable prefix (excludes merge target). */
  prefixCount: number;
}

const LiveTranscriptPartialLayerContext =
  createContext<LiveTranscriptPartialLayerContextValue | null>(null);

export function useLiveTranscriptPartialLayer(): LiveTranscriptPartialLayerContextValue {
  return (
    useContext(LiveTranscriptPartialLayerContext) ?? {
      partialSegment: null,
      tail: EMPTY_TAIL,
      prefixCount: 0,
    }
  );
}

interface LiveTranscriptPartialLayerProps {
  meetingId: string;
  isActive: boolean;
  finalSentences: Sentence[];
  scrollRef: RefObject<HTMLDivElement | null>;
  atBottom: boolean;
  isLiveTailFollowMode: boolean;
  suppressScrollHandlerUntilRef: RefObject<number>;
  children: ReactNode;
}

/**
 * Isolates live partial subscription + stick-to-bottom scroll from the rest of
 * `LiveTranscript`. Only this subtree re-renders on ~3 Hz partial events, so
 * the session shell, speaker strip, and virtualized finals prefix stay stable.
 */
export function LiveTranscriptPartialLayer({
  meetingId,
  isActive,
  finalSentences,
  scrollRef,
  atBottom,
  isLiveTailFollowMode,
  suppressScrollHandlerUntilRef,
  children,
}: LiveTranscriptPartialLayerProps) {
  const partialSegment = useTranscriptPartial(meetingId, { isActive });
  const tail = useMemo(
    () => resolveTailViewState(finalSentences, partialSegment),
    [finalSentences, partialSegment]
  );
  // `prefixCount` is derived directly from `tail.kind`. The previous
  // implementation re-ran `mergePartialIntoSentences` (O(N) array spread)
  // here for the sole purpose of inspecting `merged.length` — on a long
  // meeting with thousands of finals that copy ran at the partial cadence
  // (3-10 Hz) and dominated the caption-rendering hot path.
  const prefixCount =
    tail.kind === 'merge' ? Math.max(0, finalSentences.length - 1) : finalSentences.length;

  const tailFollowScheduledRef = useRef(false);
  // Structural-change scroll follow: fires when tail kind/identity changes
  // (new sentence appears, speaker swap, merge ↔ append). For text-only
  // growth inside the same in-flight sentence we subscribe imperatively
  // below — the React tree intentionally does *not* re-render at that
  // cadence, so a deps-driven layout effect would miss those updates.
  const tailFingerprint =
    tail.kind === 'merge'
      ? `merge:${tail.rowIndex}`
      : tail.kind === 'append'
        ? `append:${tail.sentence.id}`
        : `none:${finalSentences.length}`;

  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when tail structure changes
  useLayoutEffect(() => {
    if (!isLiveTailFollowMode || !atBottom) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef as { current: number },
      tailFollowScheduledRef
    );
  }, [tailFingerprint, atBottom, isLiveTailFollowMode, scrollRef, suppressScrollHandlerUntilRef]);

  // Live-tail follow on every text-only partial update. Subscribes once per
  // meetingId; the latest `isLiveTailFollowMode` / `atBottom` values are
  // read through refs so we never tear down the subscription when the user
  // scrolls (a common cause of "captions fell off the bottom and stopped
  // auto-scrolling" on long meetings). `followLiveTail` is rAF-coalesced —
  // a burst of partials in the same frame collapses to one scrollTop write.
  const isLiveTailFollowModeRef = useRef(isLiveTailFollowMode);
  isLiveTailFollowModeRef.current = isLiveTailFollowMode;
  const atBottomRef = useRef(atBottom);
  atBottomRef.current = atBottom;
  useEffect(() => {
    return subscribeToPartialText(meetingId, () => {
      if (!isLiveTailFollowModeRef.current || !atBottomRef.current) return;
      followLiveTail(
        scrollRef.current,
        suppressScrollHandlerUntilRef as { current: number },
        tailFollowScheduledRef
      );
    });
  }, [meetingId, scrollRef, suppressScrollHandlerUntilRef]);

  const value = useMemo(
    () => ({ partialSegment, tail, prefixCount }),
    [partialSegment, tail, prefixCount]
  );

  return (
    <LiveTranscriptPartialLayerContext.Provider value={value}>
      {children}
    </LiveTranscriptPartialLayerContext.Provider>
  );
}
