import { type RefObject, memo, useEffect, useLayoutEffect, useRef } from 'react';
import { subscribeToPartialText } from '../hooks/useTranscript.js';
import { followLiveTail } from '../lib/liveTranscriptScroll.js';
import type { SpeakerChrome } from '../lib/transcript.js';
import { patchTailTextContent, patchTailVisibility } from '../lib/transcriptRowUi.js';
import { livePartialDisplayText, liveTurnDisplayText } from '../lib/transcriptTailView.js';
import { useLiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { TranscriptSentenceRow } from './TranscriptSentenceRow.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

export interface LiveTranscriptPartialTailProps {
  meetingId: string;
  scrollRef?: RefObject<HTMLDivElement | null>;
  atBottomRef?: RefObject<boolean>;
  suppressScrollHandlerUntilRef?: RefObject<number>;
  /** Pulse: rAF-coalesced pin while words stream (no per-event scrollTop). */
  pinPartialGrowth?: boolean;
  speakerName: (speakerId: string | null) => string;
  color: (speakerId: string | null) => SpeakerChrome;
  formatTime: (ms: number) => string;
  speakerMetaTitle: (speakerId: string | null) => string;
  /** Busts row memo when assigned speaker names change (stable-callback Pulse path). */
  speakerLabelsRevision?: string;
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
}

/**
 * In-flight partial tail row — always the bottom line; never mutates finals above.
 *
 * Text growth uses imperative `subscribeToPartialText` patches so React does not
 * reconcile at partial cadence. Structural changes (new tail, speaker swap)
 * still flow through `partialStructureSnapshot`.
 */
function LiveTranscriptPartialTailInner({
  meetingId,
  scrollRef,
  atBottomRef,
  suppressScrollHandlerUntilRef,
  pinPartialGrowth = false,
  speakerName,
  color,
  formatTime,
  speakerMetaTitle,
  speakerLabelsRevision,
  speakerCorrection,
}: LiveTranscriptPartialTailProps) {
  const { tail } = useLiveTranscriptPartialLayer();
  const wrapperRef = useRef<HTMLDivElement>(null);
  const textSpanRef = useRef<HTMLSpanElement>(null);
  const latestPartialTextRef = useRef<string>('');
  const partialScrollScheduledRef = useRef(false);

  const kind = tail.kind;
  const trailingFinalText = kind === 'append' ? (tail.trailingFinalText ?? null) : null;
  const committedPrefixText = kind === 'append' ? (tail.committedPrefixText ?? null) : null;
  const speakerId = kind === 'append' ? tail.sentence.speakerId : null;
  const sentenceKey = kind === 'append' ? tail.sentence.id : null;
  const initialPartialText = kind === 'append' ? tail.sentence.text : '';
  const displayMs = kind === 'append' ? tail.sentence.startMs : 0;
  const sentence = kind === 'append' ? { ...tail.sentence, isComplete: false } : null;

  useEffect(() => {
    if (!sentenceKey) return;
    return subscribeToPartialText(meetingId, (text) => {
      latestPartialTextRef.current = text;
      const el = textSpanRef.current;
      if (!el) return;
      const displayText = committedPrefixText
        ? liveTurnDisplayText(committedPrefixText, text)
        : livePartialDisplayText(trailingFinalText, text);
      patchTailTextContent(el, displayText);
      const wrapper = wrapperRef.current;
      if (wrapper) patchTailVisibility(wrapper, displayText);
      if (
        pinPartialGrowth &&
        atBottomRef?.current &&
        scrollRef?.current &&
        suppressScrollHandlerUntilRef
      ) {
        followLiveTail(
          scrollRef.current,
          suppressScrollHandlerUntilRef as { current: number },
          partialScrollScheduledRef
        );
      }
    });
  }, [
    meetingId,
    sentenceKey,
    trailingFinalText,
    committedPrefixText,
    pinPartialGrowth,
    atBottomRef,
    scrollRef,
    suppressScrollHandlerUntilRef,
  ]);

  useLayoutEffect(() => {
    if (!sentenceKey) {
      latestPartialTextRef.current = '';
      return;
    }
    latestPartialTextRef.current = initialPartialText;
    const el = textSpanRef.current;
    if (!el) return;
    const displayText = initialPartialText;
    patchTailTextContent(el, displayText);
    const wrapper = wrapperRef.current;
    if (wrapper) patchTailVisibility(wrapper, displayText);
  }, [sentenceKey, initialPartialText]);

  if (kind === 'none' || !sentenceKey || !sentence) {
    return null;
  }

  return (
    <div ref={wrapperRef} className="transcript-partial-tail-wrapper">
      <TranscriptSentenceRow
        key={sentenceKey}
        sentence={sentence}
        speakerName={speakerName(speakerId)}
        color={color(speakerId)}
        displayMs={displayMs}
        formatTime={formatTime}
        isLatest
        isSpeakingNow
        // This row is the in-flight partial: its ATTRIBUTION is still settling
        // under the turn-boundary hysteresis, so never assert a confirmed
        // identity here — the voice profile's status ("Confirmed speaker")
        // describes the profile, not this line (LUM-0101 overlay QA).
        speakerMetaTitle={`${speakerMetaTitle(speakerId)} · live — attribution may adjust`}
        liveTextRef={textSpanRef}
        {...(speakerLabelsRevision ? { speakerLabelRevision: speakerLabelsRevision } : {})}
        {...(speakerCorrection ? { speakerCorrection } : {})}
      />
    </div>
  );
}

export const LiveTranscriptPartialTail = memo(LiveTranscriptPartialTailInner);
