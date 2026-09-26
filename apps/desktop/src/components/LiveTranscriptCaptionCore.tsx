import {
  type RefObject,
  memo,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { useIncrementalGroupedSentences } from '../hooks/useIncrementalGroupedSentences.js';
import { useSettings } from '../hooks/useSettings.js';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import { useTranscriptFinals, useTranscriptPartial } from '../hooks/useTranscript.js';
import { useVoiceTagResolver } from '../hooks/useVoiceTags.js';
import { speakerCaptionName, speakerNumberingOrder } from '../lib/speakerDisplay.js';
import {
  speakerLabelsFingerprint,
  useStableSpeakerChromeResolvers,
} from '../lib/stableSpeakerChrome.js';
import { speakerColor } from '../lib/transcript.js';
import type { TranscriptParagraphLineViewModel } from '../lib/transcriptParagraphs.js';
import { LiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { mixedOwnership } from './TranscriptOwnership.js';
import type { TranscriptSentenceRowProps } from './TranscriptSentenceRow.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

const EMPTY_VIRTUAL_WINDOW = {
  firstIndex: 0,
  endIndex: 0,
  topSpacerPx: 0,
  bottomSpacerPx: 0,
};

export interface LiveTranscriptCaptionCoreProps {
  meetingId: string;
  isActive: boolean;
  scrollRef: RefObject<HTMLDivElement | null>;
  atBottomRef: RefObject<boolean>;
  isLiveTailFollowMode: boolean;
  suppressScrollHandlerUntilRef: RefObject<number>;
  formatTime: (ms: number) => string;
  rowSize?: 'sm' | 'md';
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
  /**
   * Pulse: keep row labels stable while the authoritative speaker projection
   * changes; transcript-only hypotheses remain `Identifying…`.
   */
  stableSpeakerChrome?: boolean;
  /**
   * Pulse: skip per-word `scrollTop` during partial streaming (overflow-anchor
   * handles in-flight growth). Structural stick-to-bottom still runs when
   * {@link isLiveTailFollowMode} is true.
   */
  anchorOnlyScroll?: boolean;
  /** Skip empty check — caller already gated (Pulse captions mount). */
  assumeHasContent?: boolean;
}

/**
 * Memoised live-caption list — isolates transcript/finals subscriptions from
 * scroll chrome and parent shell state so partial word growth never reconciles
 * the full page.
 */
export const LiveTranscriptCaptionCore = memo(function LiveTranscriptCaptionCore({
  meetingId,
  isActive,
  scrollRef,
  atBottomRef,
  isLiveTailFollowMode,
  suppressScrollHandlerUntilRef,
  formatTime,
  rowSize = 'md',
  speakerCorrection,
  stableSpeakerChrome = false,
  anchorOnlyScroll = false,
  assumeHasContent = false,
}: LiveTranscriptCaptionCoreProps) {
  const finalSegments = useTranscriptFinals(meetingId, { isActive });
  const partialStructure = useTranscriptPartial(
    assumeHasContent ? null : meetingId,
    assumeHasContent ? undefined : { isActive }
  );
  const finalSentences = useIncrementalGroupedSentences(finalSegments);
  const liveSpeakers = useSpeakers(meetingId);
  const { settings } = useSettings();
  const { status: cloudStatus } = useCloudEntitlements();
  const listIsEmpty = !assumeHasContent && finalSegments.length === 0 && partialStructure == null;
  const [scrollWindow, setScrollWindow] = useState(() => ({
    topPx: scrollRef.current?.scrollTop ?? 0,
    atBottom: atBottomRef.current === true,
    geometryRevision: 0,
  }));
  const scrollFrameRef = useRef<number | null>(null);

  useLayoutEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const publishScroll = () => {
      scrollFrameRef.current = null;
      const distance = Math.max(0, element.scrollHeight - element.scrollTop - element.clientHeight);
      setScrollWindow((previous) => {
        let nextAtBottom = previous.atBottom;
        if (distance <= 8) nextAtBottom = true;
        else if (distance >= 96) nextAtBottom = false;
        if (previous.topPx === element.scrollTop && previous.atBottom === nextAtBottom) {
          return previous;
        }
        return { ...previous, topPx: element.scrollTop, atBottom: nextAtBottom };
      });
    };
    const onScroll = () => {
      if (scrollFrameRef.current !== null) return;
      scrollFrameRef.current = -1;
      const frameId = requestAnimationFrame(publishScroll);
      if (scrollFrameRef.current === -1) scrollFrameRef.current = frameId;
    };
    const resizeObserver = new ResizeObserver(() => {
      setScrollWindow((previous) => ({
        ...previous,
        geometryRevision: previous.geometryRevision + 1,
      }));
    });
    element.addEventListener('scroll', onScroll, { passive: true });
    resizeObserver.observe(element);
    return () => {
      element.removeEventListener('scroll', onScroll);
      resizeObserver.disconnect();
      if (scrollFrameRef.current !== null) cancelAnimationFrame(scrollFrameRef.current);
      scrollFrameRef.current = null;
    };
  }, [scrollRef]);

  // Only the authoritative backend projection may reserve a Speaker N slot.
  // Transcript-only acoustic hypotheses remain `Identifying…` until they have
  // enough settled evidence to appear in the speaker rail.
  const snapshotOrder = useMemo(
    () => speakerNumberingOrder(liveSpeakers.speakers),
    [liveSpeakers.speakers]
  );
  // Session-sticky: once numbered, a speaker keeps their "Speaker N" even when
  // a backend fork/merge/evidence-filter reshuffles the snapshot (LUM-0055).
  const order = useStickySpeakerNumbering(meetingId, snapshotOrder);

  const speakerLabelsRevision = useMemo(
    () => speakerLabelsFingerprint(liveSpeakers.speakers),
    [liveSpeakers.speakers]
  );

  const stableChrome = useStableSpeakerChromeResolvers(
    order,
    liveSpeakers.speakerMap,
    liveSpeakers.speakerStatusMap
  );

  const liveSpeakerName = useCallback(
    (sid: string | null) => speakerCaptionName(sid, liveSpeakers.speakerMap, order),
    [liveSpeakers.speakerMap, order]
  );
  const liveColor = useCallback((sid: string | null) => speakerColor(sid, order), [order]);
  const liveSpeakerMetaTitle = useCallback(
    (sid: string | null) => {
      const speakerStatus = sid ? liveSpeakers.speakerStatusMap.get(sid) || 'unknown' : 'unknown';
      if (speakerStatus === 'auto') return 'Recognised voice';
      if (speakerStatus === 'manual') return 'Confirmed speaker';
      return 'Unidentified speaker';
    },
    [liveSpeakers.speakerStatusMap]
  );

  // Non-colour differentiator for the unnamed phase (LUM-0134). Built from the
  // transcript's own speaker sequence, not `order`: a speaker the backend has
  // not promoted is absent from the numbering order, which is precisely when
  // every row collapses to the same `Unknown speaker` label.
  const voiceTagEligibleSpeakerIds = useMemo(() => {
    const ids = new Set(liveSpeakers.speakers.map((speaker) => speaker.id));
    for (const id of liveSpeakers.provisionalSpeakerIds) ids.add(id);
    return ids;
  }, [liveSpeakers.speakers, liveSpeakers.provisionalSpeakerIds]);
  const voiceTagBudget = cloudStatus.managedMode
    ? (cloudStatus.config?.maxSpeakers ?? 0)
    : (settings?.maxSpeakers ?? 0);
  const voiceTag = useVoiceTagResolver(
    meetingId,
    finalSentences,
    voiceTagEligibleSpeakerIds,
    voiceTagBudget
  );

  const speakerName = stableSpeakerChrome ? stableChrome.speakerName : liveSpeakerName;
  const color = stableSpeakerChrome ? stableChrome.color : liveColor;
  const speakerMetaTitle = stableSpeakerChrome
    ? stableChrome.speakerMetaTitle
    : liveSpeakerMetaTitle;

  const getLineProps = useCallback(
    (line: TranscriptParagraphLineViewModel): TranscriptSentenceRowProps => {
      const sentence = line.sentence;
      return {
        sentence,
        speakerName: mixedOwnership(sentence)
          ? 'Multiple speakers'
          : speakerName(sentence.speakerId),
        speakerNameForId: speakerName,
        color: color(sentence.speakerId),
        voiceTag: voiceTag(sentence.speakerId),
        displayMs: sentence.startMs,
        formatTime,
        isLatest: false,
        isSpeakingNow: false,
        speakerMetaTitle: speakerMetaTitle(sentence.speakerId),
        size: rowSize,
        ...(stableSpeakerChrome ? { speakerLabelRevision: speakerLabelsRevision } : {}),
        ...(speakerCorrection ? { speakerCorrection } : {}),
      };
    },
    [
      formatTime,
      rowSize,
      speakerCorrection,
      speakerName,
      speakerMetaTitle,
      color,
      voiceTag,
      stableSpeakerChrome,
      speakerLabelsRevision,
    ]
  );

  if (listIsEmpty) {
    return null;
  }

  const tailWindowPinned = isLiveTailFollowMode && scrollWindow.atBottom;

  return (
    <LiveTranscriptPartialLayer
      meetingId={meetingId}
      isActive={isActive}
      finalSentences={finalSentences}
      // This pane does not fold and does not re-sort, so the list it renders
      // and the list the commit path judges against are the same one. Stated
      // rather than defaulted (LUM-0191).
      commitBoundarySentences={finalSentences}
      scrollRef={scrollRef}
      atBottomRef={atBottomRef}
      isLiveTailFollowMode={isLiveTailFollowMode}
      anchorOnlyScroll={anchorOnlyScroll}
      tailSpeakerRevision={stableSpeakerChrome ? speakerLabelsRevision : undefined}
      suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
      speakerContinuationMap={liveSpeakers.speakerContinuationMap}
      shouldVirtualize={false}
      virtualWindow={EMPTY_VIRTUAL_WINDOW}
      getLineProps={getLineProps}
      preferredLineIndex={tailWindowPinned ? finalSentences.length : null}
      preferTail={tailWindowPinned}
      scrollOffsetPx={scrollWindow.topPx}
      geometryRevision={scrollWindow.geometryRevision}
    />
  );
});
