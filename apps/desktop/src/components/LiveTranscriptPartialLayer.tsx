import {
  type RefObject,
  createContext,
  memo,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
} from 'react';
import { useTranscriptPartial } from '../hooks/useTranscript.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { followLiveTail } from '../lib/liveTranscriptScroll.js';
import { isUnknownSpeakerLabel } from '../lib/speakerDisplay.js';
import {
  type TailViewState,
  coalesceTrailingProvisionalTurn,
  resolveLiveTurnViewState,
  resolveTailViewState,
  tailPrefixCount,
  tailScrollFollowKey,
} from '../lib/transcriptTailView.js';
import {
  LiveTranscriptFinalsBlock,
  type LiveTranscriptLiveBodyProps,
} from './LiveTranscriptLiveBody.js';
import { LiveTranscriptPartialTail } from './LiveTranscriptPartialTail.js';

const EMPTY_TAIL: TailViewState = { kind: 'none' };

interface LiveTranscriptPartialLayerContextValue {
  partialSegment: TranscriptSegment | null;
  tail: TailViewState;
  /** Finals rows rendered in the stable prefix (excludes hidden trailing incomplete). */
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

export interface LiveTranscriptPartialLayerProps extends LiveTranscriptLiveBodyProps {
  meetingId: string;
  isActive: boolean;
  scrollRef: RefObject<HTMLDivElement | null>;
  /** Read through a ref so caption cores stay memoised without scroll-state churn. */
  atBottomRef: RefObject<boolean>;
  isLiveTailFollowMode: boolean;
  /**
   * When true, per-word partial growth uses overflow-anchor only (Pulse).
   * Structural stick-to-bottom still runs when {@link isLiveTailFollowMode}.
   */
  anchorOnlyScroll?: boolean;
  /** Bumps tail speaker chrome when assigned names change (stable-speaker Pulse path). */
  tailSpeakerRevision?: string | undefined;
  suppressScrollHandlerUntilRef: RefObject<number>;
}

/**
 * Isolates live partial subscription + stick-to-bottom scroll from the rest of
 * `LiveTranscript`. Only this subtree re-renders on ~3 Hz partial events, so
 * the session shell, speaker strip, and virtualized finals prefix stay stable.
 */
export const LiveTranscriptPartialLayer = memo(function LiveTranscriptPartialLayer({
  meetingId,
  isActive,
  finalSentences,
  scrollRef,
  atBottomRef,
  isLiveTailFollowMode,
  anchorOnlyScroll = false,
  tailSpeakerRevision,
  suppressScrollHandlerUntilRef,
  shouldVirtualize,
  virtualWindow,
  renderRow,
  speakerName,
  color,
  formatTime,
  speakerMetaTitle,
  voiceTag,
  speakerCorrection,
}: LiveTranscriptPartialLayerProps) {
  const partialSegment = useTranscriptPartial(meetingId, { isActive });
  const displayFinalSentences = useMemo(() => {
    // The callback can be stable while its name map changes in place.
    // Reading the revision makes confirmed-attribution updates recompute.
    void tailSpeakerRevision;
    // Coalescing keys off the resolved NAME on purpose — a trailing turn is
    // provisional exactly when its label carries no identity yet. The voice tag
    // (LUM-0134) is a separate, id-keyed channel and must not enter here, or
    // two provisional turns would stop coalescing.
    return coalesceTrailingProvisionalTurn(finalSentences, (speakerId) =>
      isUnknownSpeakerLabel(speakerName(speakerId))
    );
  }, [finalSentences, speakerName, tailSpeakerRevision]);
  const tail = useMemo(
    () =>
      isActive
        ? resolveLiveTurnViewState(displayFinalSentences, partialSegment)
        : resolveTailViewState(displayFinalSentences, partialSegment),
    [displayFinalSentences, partialSegment, isActive]
  );
  // `prefixCount` is derived directly from `tail.kind`. The previous
  // implementation re-ran `mergePartialIntoSentences` (O(N) array spread)
  // here for the sole purpose of inspecting `merged.length` — on a long
  // meeting with thousands of finals that copy ran at the partial cadence
  // (3-10 Hz) and dominated the caption-rendering hot path.
  const prefixCount = tailPrefixCount(displayFinalSentences, tail);
  // Rows the in-flight turn has outgrown render above the tail, in the same
  // block as the committed finals. Without this a vendor that commits rarely
  // leaves the whole turn in one unbounded tail row (LUM-0203).
  const precedingRows = tail.kind === 'append' ? tail.precedingRows : undefined;
  const prefixSentences = useMemo(
    () =>
      precedingRows?.length
        ? [...displayFinalSentences.slice(0, prefixCount), ...precedingRows]
        : displayFinalSentences.slice(0, prefixCount),
    [displayFinalSentences, prefixCount, precedingRows]
  );

  const tailFollowScheduledRef = useRef(false);
  // Structural-change scroll follow: fires when tail kind/identity changes
  // (new sentence appears, speaker swap, merge ↔ append). For text-only
  // growth inside the same in-flight sentence we subscribe imperatively
  // below — the React tree intentionally does *not* re-render at that
  // cadence, so a deps-driven layout effect would miss those updates.
  // Scroll follow on structural changes only — not per-word partial growth (CSS
  // overflow-anchor handles that). Omit last-final text length so an in-flight
  // final growing in the prefix does not queue redundant scrollTop writes.
  const scrollFollowKey = useMemo(() => {
    return tailScrollFollowKey(displayFinalSentences.length, prefixCount, tail);
  }, [displayFinalSentences.length, prefixCount, tail]);

  const isLiveTailFollowModeRef = useRef(isLiveTailFollowMode);
  isLiveTailFollowModeRef.current = isLiveTailFollowMode;

  // Structural tail changes only — in-flight word growth uses overflow-anchor
  // (and optional coalesced partial pin when anchorOnlyScroll is set).
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when tail structure changes
  useLayoutEffect(() => {
    if (!isLiveTailFollowModeRef.current || !atBottomRef.current) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef as { current: number },
      tailFollowScheduledRef
    );
  }, [
    scrollFollowKey,
    isLiveTailFollowMode,
    scrollRef,
    suppressScrollHandlerUntilRef,
    atBottomRef,
  ]);

  const value = useMemo(
    () => ({ partialSegment, tail, prefixCount }),
    [partialSegment, tail, prefixCount]
  );

  return (
    <LiveTranscriptPartialLayerContext.Provider value={value}>
      <LiveTranscriptFinalsBlock
        prefixSentences={prefixSentences}
        shouldVirtualize={shouldVirtualize}
        virtualWindow={virtualWindow}
        renderRow={renderRow}
      />
      <LiveTranscriptPartialTail
        meetingId={meetingId}
        scrollRef={scrollRef}
        atBottomRef={atBottomRef}
        suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
        pinPartialGrowth={anchorOnlyScroll}
        speakerName={speakerName}
        color={color}
        formatTime={formatTime}
        speakerMetaTitle={speakerMetaTitle}
        {...(voiceTag ? { voiceTag } : {})}
        {...(tailSpeakerRevision ? { speakerLabelsRevision: tailSpeakerRevision } : {})}
        {...(speakerCorrection ? { speakerCorrection } : {})}
      />
    </LiveTranscriptPartialLayerContext.Provider>
  );
});
