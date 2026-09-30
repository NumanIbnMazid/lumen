import {
  type RefObject,
  createContext,
  memo,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
} from 'react';
import { useTranscriptPartial } from '../hooks/useTranscript.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import {
  markSpeakerContinuations,
  speakerContinuationStateAfter,
  stepSpeakerContinuation,
} from '../lib/transcript.js';
import type { Sentence } from '../lib/transcript.js';
import {
  type TranscriptParagraphProjectionOptions,
  type TranscriptParagraphViewModel,
  isBriefUnnamedReply,
  projectTranscriptParagraphs,
  transcriptParagraphLineKey,
} from '../lib/transcriptParagraphs.js';
import {
  type TailViewState,
  resolveLiveTurnViewState,
  resolveTailViewState,
  tailPrefixCount,
  tailScrollFollowKey,
} from '../lib/transcriptTailView.js';
import {
  LiveTranscriptFinalsBlock,
  type TranscriptParagraphLinePropsResolver,
  type VirtualParagraphWindowSlice,
} from './LiveTranscriptLiveBody.js';
import {
  useCommittedTailFollow,
  useLiveTranscriptPartialTailTextRef,
} from './LiveTranscriptPartialTail.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

const EMPTY_TAIL: TailViewState = { kind: 'none' };

/**
 * This layer is only ever the live lane, so lines still waiting for a speaker
 * share one heading here — including the line still being spoken (LUM-0294).
 */
const LIVE_PROJECTION: TranscriptParagraphProjectionOptions = { groupAwaitingSpeaker: true };

interface LiveTranscriptPartialLayerContextValue {
  partialSegment: TranscriptSegment | null;
  tail: TailViewState;
  /** Finals lines rendered before the mutable tail child. */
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

export interface LiveTranscriptPartialLayerProps {
  meetingId: string;
  isActive: boolean;
  finalSentences: Sentence[];
  commitBoundarySentences: Sentence[];
  scrollRef: RefObject<HTMLDivElement | null>;
  atBottomRef: RefObject<boolean>;
  isLiveTailFollowMode: boolean;
  tailSpeakerRevision?: string | undefined;
  suppressScrollHandlerUntilRef: RefObject<number>;
  speakerContinuationMap: ReadonlyMap<string, string>;
  shouldVirtualize: boolean;
  virtualWindow: VirtualParagraphWindowSlice;
  getLineProps: TranscriptParagraphLinePropsResolver;
  preferredLineIndex?: number | null;
  preferTail?: boolean;
  scrollOffsetPx?: number | null;
  geometryRevision?: number;
  /** The remaining fields are kept at this seam for the correction contract. */
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
}

function withoutLastParagraphLine(
  paragraphs: readonly TranscriptParagraphViewModel[]
): TranscriptParagraphViewModel[] {
  const last = paragraphs.at(-1);
  if (!last) return [];
  if (last.lines.length === 1) return paragraphs.slice(0, -1);
  return [...paragraphs.slice(0, -1), { ...last, lines: last.lines.slice(0, -1) }];
}

function appendTailParagraph(
  prefix: readonly TranscriptParagraphViewModel[],
  sentence: Sentence,
  sourceIndex: number,
  identities: ReadonlyMap<string, string>
): TranscriptParagraphViewModel[] {
  const projected = projectTranscriptParagraphs([sentence], identities, LIVE_PROJECTION)[0];
  const line = projected?.lines[0];
  if (!projected || !line) return prefix.slice();
  const indexedLine = { ...line, sourceIndex };
  const previous = prefix.at(-1);
  if (
    projected.canonicalOwnerKey !== null &&
    previous?.canonicalOwnerKey === projected.canonicalOwnerKey
  ) {
    return [...prefix.slice(0, -1), { ...previous, lines: [...previous.lines, indexedLine] }];
  }
  // Projected alone, the newest line cannot see the paragraph before it, so it
  // applies here the rule the full projection applies: after a brief unnamed
  // reply the speaker's name is printed again (LUM-0307), from the first moment
  // instead of only once another line arrives.
  const isContinuation =
    projected.isContinuation && !(previous !== undefined && isBriefUnnamedReply(previous));
  return [...prefix, { ...projected, isContinuation, lines: [indexedLine] }];
}

/**
 * Shared live paragraph lane for Home, Overlay and Pulse. Stable finals are
 * projected only when finals change; partial text mutates one keyed child.
 */
export const LiveTranscriptPartialLayer = memo(function LiveTranscriptPartialLayer({
  meetingId,
  isActive,
  finalSentences,
  scrollRef,
  atBottomRef,
  isLiveTailFollowMode,
  tailSpeakerRevision,
  commitBoundarySentences,
  suppressScrollHandlerUntilRef,
  speakerContinuationMap,
  shouldVirtualize,
  virtualWindow,
  getLineProps,
  preferredLineIndex = null,
  preferTail = false,
  scrollOffsetPx = null,
  geometryRevision = 0,
}: LiveTranscriptPartialLayerProps) {
  const partialSegment = useTranscriptPartial(meetingId, { isActive });
  const displayFinalSentences = useMemo(() => {
    void tailSpeakerRevision;
    return markSpeakerContinuations(finalSentences, speakerContinuationMap);
  }, [finalSentences, tailSpeakerRevision, speakerContinuationMap]);
  const finalParagraphs = useMemo(
    () =>
      projectTranscriptParagraphs(displayFinalSentences, speakerContinuationMap, LIVE_PROJECTION),
    [displayFinalSentences, speakerContinuationMap]
  );

  const commitBoundary = commitBoundarySentences.at(-1) ?? null;
  const unresolvedTail = useMemo(
    () =>
      isActive
        ? resolveLiveTurnViewState(displayFinalSentences, partialSegment, commitBoundary)
        : resolveTailViewState(displayFinalSentences, partialSegment),
    [displayFinalSentences, partialSegment, isActive, commitBoundary]
  );
  const tail = useMemo(() => {
    if (unresolvedTail.kind === 'none') return unresolvedTail;
    const count = tailPrefixCount(displayFinalSentences, unresolvedTail);
    const previous = count > 0 ? (displayFinalSentences[count - 1] ?? null) : null;
    // Same rule the committed finals use (`markSpeakerContinuations`), not a
    // narrower adjacent-only approximation of it — otherwise a line arriving
    // after a bridged unattributed row would show its header while still
    // streaming and lose it the moment it commits.
    const state = speakerContinuationStateAfter(displayFinalSentences.slice(0, count));
    const { continues } = stepSpeakerContinuation(
      state,
      previous,
      unresolvedTail.sentence,
      speakerContinuationMap
    );
    if (continues === !!unresolvedTail.sentence.continuesSpeaker) return unresolvedTail;
    return {
      ...unresolvedTail,
      sentence: { ...unresolvedTail.sentence, continuesSpeaker: continues },
    };
  }, [displayFinalSentences, speakerContinuationMap, unresolvedTail]);
  const prefixCount = tailPrefixCount(displayFinalSentences, tail);
  const prefixParagraphs = useMemo(
    () =>
      prefixCount === displayFinalSentences.length
        ? finalParagraphs
        : withoutLastParagraphLine(finalParagraphs),
    [displayFinalSentences.length, finalParagraphs, prefixCount]
  );
  const displayParagraphs = useMemo(() => {
    if (tail.kind === 'none') return prefixParagraphs;
    return appendTailParagraph(
      prefixParagraphs,
      { ...tail.sentence, isComplete: false },
      prefixCount,
      speakerContinuationMap
    );
  }, [prefixParagraphs, prefixCount, speakerContinuationMap, tail]);

  const hasPartial = partialSegment !== null && partialSegment.text.trim().length > 0;
  const tailSentenceKey = tail.kind === 'append' ? tail.sentence.id : null;
  const tailLane = hasPartial ? 'partial' : 'settled';
  const liveTextRef = useLiveTranscriptPartialTailTextRef({
    tail,
    hasPartial,
    initialRawPartialText: partialSegment?.text ?? null,
    meetingId,
    scrollRef,
    atBottomRef,
    suppressScrollHandlerUntilRef,
    // Every live surface keeps the growing line in view. There is no CSS
    // scroll anchoring on macOS WebKit to do it instead (LUM-0294).
    pinPartialGrowth: isLiveTailFollowMode,
  });
  const tailLineKey = tail.kind === 'append' ? transcriptParagraphLineKey(tail.sentence) : null;
  const scheduleStructuralTailFollow = useCommittedTailFollow({
    meetingId,
    sentenceKey: tailSentenceKey,
    lane: tailLane,
    enabled: isLiveTailFollowMode,
    scrollRef,
    atBottomRef,
    suppressScrollHandlerUntilRef,
  });
  const getLiveLineProps = useCallback<TranscriptParagraphLinePropsResolver>(
    (line, paragraphLineIndex) => {
      const props = getLineProps(line, paragraphLineIndex);
      if (line.key !== tailLineKey) return props;
      return {
        ...props,
        sentence: line.sentence,
        isLatest: true,
        isSpeakingNow: true,
        liveTextRef,
      };
    },
    [getLineProps, liveTextRef, tailLineKey]
  );

  const paragraphWindow = useMemo(() => {
    if (
      !shouldVirtualize ||
      displayParagraphs.length <= finalParagraphs.length ||
      virtualWindow.endIndex < finalParagraphs.length
    ) {
      return virtualWindow;
    }
    return { ...virtualWindow, endIndex: displayParagraphs.length, bottomSpacerPx: 0 };
  }, [displayParagraphs.length, finalParagraphs.length, shouldVirtualize, virtualWindow]);

  const scrollFollowKey = useMemo(
    () => tailScrollFollowKey(displayFinalSentences.length, prefixCount, tail),
    [displayFinalSentences.length, prefixCount, tail]
  );
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on structural tail changes
  useLayoutEffect(() => {
    scheduleStructuralTailFollow();
  }, [scrollFollowKey, scheduleStructuralTailFollow]);

  const value = useMemo(
    () => ({ partialSegment, tail, prefixCount }),
    [partialSegment, tail, prefixCount]
  );

  return (
    <LiveTranscriptPartialLayerContext.Provider value={value}>
      <LiveTranscriptFinalsBlock
        meetingId={meetingId}
        paragraphs={displayParagraphs}
        shouldVirtualize={shouldVirtualize}
        virtualWindow={paragraphWindow}
        getLineProps={getLiveLineProps}
        preferredLineIndex={preferredLineIndex}
        preferTail={preferTail}
        scrollOffsetPx={scrollOffsetPx}
        scrollRef={scrollRef}
        geometryRevision={geometryRevision}
      />
    </LiveTranscriptPartialLayerContext.Provider>
  );
});
