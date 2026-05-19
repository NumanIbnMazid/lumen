import {
  type ReactNode,
  type RefObject,
  createContext,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
} from 'react';
import { useTranscriptPartial } from '../hooks/useTranscript.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { followLiveTail } from '../lib/liveTranscriptScroll.js';
import { type Sentence, mergePartialIntoSentences } from '../lib/transcript.js';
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
  const prefixCount = useMemo(() => {
    if (!partialSegment?.text.trim()) return finalSentences.length;
    const merged = mergePartialIntoSentences(finalSentences, partialSegment);
    if (merged.length === finalSentences.length) {
      return Math.max(0, finalSentences.length - 1);
    }
    return finalSentences.length;
  }, [finalSentences, partialSegment]);

  const tailFollowScheduledRef = useRef(false);
  const tailFingerprint =
    tail.kind === 'merge'
      ? `merge:${tail.rowIndex}:${tail.mergedText.length}`
      : tail.kind === 'append'
        ? `append:${tail.sentence.id}:${tail.sentence.text.length}`
        : `none:${finalSentences.length}`;

  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when tail content changes
  useLayoutEffect(() => {
    if (!isLiveTailFollowMode || !atBottom) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef as { current: number },
      tailFollowScheduledRef
    );
  }, [tailFingerprint, atBottom, isLiveTailFollowMode, scrollRef, suppressScrollHandlerUntilRef]);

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
