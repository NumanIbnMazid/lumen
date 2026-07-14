import { type Ref, memo, useLayoutEffect, useRef } from 'react';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { speakerCaptionName } from '../lib/speakerDisplay.js';
import {
  type Sentence,
  type SpeakerChrome,
  isAutoHealedSentence,
  speakerColor,
} from '../lib/transcript.js';
import { patchTailTextContent, transcriptSentenceTextClass } from '../lib/transcriptRowUi.js';
import {
  type TailViewState,
  resolveTailViewState,
  tailPrefixCount,
} from '../lib/transcriptTailView.js';
import { SpeakerAvatar } from './SpeakerAvatar.js';
import {
  TranscriptSpeakerCorrectionBadge,
  type TranscriptSpeakerCorrectionUi,
} from './TranscriptSpeakerAssignMenu.js';

export interface TranscriptSentenceRowProps {
  sentence: Sentence;
  speakerName: string;
  color: SpeakerChrome;
  /** Stable speaker ordering — drives the avatar's palette slot. */
  order?: string[];
  displayMs: number;
  formatTime: (ms: number) => string;
  isLatest: boolean;
  isSpeakingNow: boolean;
  isPlaybackHighlight?: boolean;
  showJumpFlash?: boolean;
  speakerMetaTitle?: string;
  /**
   * Set ONLY on the live partial tail. That line's speaker attribution has not
   * settled: the engine needs a second divergent turn before it forks (LUM-0091),
   * so a new speaker's opening words still carry the PREVIOUS speaker's name and
   * the label visibly flips a moment later. The finalized-row title says
   * "Confirmed speaker" — true of the voice PROFILE, but not of THIS line's
   * attribution. Asserting it here is a category error, on precisely the label
   * users watch change.
   */
  speakerAttributionProvisional?: boolean;
  size?: 'sm' | 'md';
  className?: string;
  activeLineRef?: Ref<HTMLDivElement> | undefined;
  onSeek?: (() => void) | undefined;
  liveTextRef?: Ref<HTMLSpanElement> | undefined;
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
  isNewRow?: boolean;
  /** Invalidates memo when stable speaker callbacks refresh assigned names. */
  speakerLabelRevision?: string;
}

function TranscriptSentenceRowInner({
  sentence,
  speakerName,
  color,
  order,
  displayMs,
  formatTime,
  isLatest,
  isSpeakingNow,
  isPlaybackHighlight = false,
  showJumpFlash = false,
  speakerMetaTitle,
  speakerAttributionProvisional = false,
  size = 'md',
  className = '',
  activeLineRef,
  onSeek,
  liveTextRef,
  speakerCorrection,
  isNewRow = false,
  speakerLabelRevision: _speakerLabelRevision,
}: TranscriptSentenceRowProps) {
  const textClass = transcriptSentenceTextClass({
    isComplete: sentence.isComplete,
    isSpeakingNow,
    isPlaybackHighlight,
    isJumpFlash: showJumpFlash,
  });
  const bodyClass = size === 'sm' ? 'text-[13px] leading-[1.55]' : 'text-[15px] leading-[1.55]';
  const accentColor =
    typeof color.labelStyle.color === 'string'
      ? color.labelStyle.color
      : 'var(--lumen-text-secondary)';
  const wasAutoHealed = isAutoHealedSentence(sentence);

  const speakerControl = speakerCorrection ? (
    <TranscriptSpeakerCorrectionBadge
      currentLabel={speakerName}
      labelStyle={color.labelStyle}
      isOpen={speakerCorrection.openSentenceId === sentence.id}
      onOpen={(rect) => speakerCorrection.onOpen(sentence, rect)}
    />
  ) : (
    <span
      className={`lumen-transcript-speaker-name pointer-events-none${
        speakerAttributionProvisional ? ' lumen-transcript-speaker-name--provisional' : ''
      }`}
      style={{ color: accentColor }}
      title={
        speakerAttributionProvisional
          ? `${speakerName} — still confirming who is speaking; this may update`
          : speakerMetaTitle
      }
      {...(speakerAttributionProvisional ? { 'data-attribution': 'provisional' } : {})}
    >
      {speakerName}
    </span>
  );

  const textContent = liveTextRef ? (
    <>
      <span ref={liveTextRef} />
      {!sentence.isComplete && (
        <span className="transcript-cursor ml-0.5 inline-block align-middle" aria-hidden="true" />
      )}
    </>
  ) : (
    <>
      {sentence.text}
      {!sentence.isComplete && (
        <span className="transcript-cursor ml-0.5 inline-block align-middle" aria-hidden="true" />
      )}
    </>
  );

  const timeEl = onSeek ? (
    <button
      type="button"
      onClick={() => onSeek()}
      className="lumen-transcript-time lumen-transcript-time--clickable"
      title="Jump to this moment"
    >
      {formatTime(displayMs)}
    </button>
  ) : (
    <span className="lumen-transcript-time">{formatTime(displayMs)}</span>
  );

  const rowClass = [
    'lumen-transcript-row lumen-transcript-turn',
    isLatest ? 'transcript-tail' : 'lumen-transcript-row-virtual',
    isSpeakingNow ? 'lumen-transcript-turn--live' : '',
    isNewRow && !isLatest ? 'transcript-row-enter' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article ref={activeLineRef} className={rowClass}>
      <header className="lumen-transcript-turn-meta">
        {timeEl}
        {sentence.speakerId && order ? (
          <SpeakerAvatar
            name={speakerName}
            speakerId={sentence.speakerId}
            order={order}
            size={18}
          />
        ) : (
          <span
            className="lumen-transcript-turn-dot"
            style={{ background: accentColor }}
            aria-hidden
          />
        )}
        {speakerControl}
        <span
          className="lumen-transcript-corrected-slot"
          data-visible={wasAutoHealed}
          {...(wasAutoHealed
            ? {
                title:
                  'Speaker was auto-corrected — the engine matched this voice to the right speaker',
                'aria-label': 'Speaker auto-corrected',
              }
            : { 'aria-hidden': true })}
        >
          <span className="lumen-transcript-corrected">
            <svg viewBox="0 0 16 16" fill="none" className="h-3 w-3" aria-hidden>
              <title>Auto-corrected</title>
              <path
                d="M13.5 4.5 6.5 11.5 3 8"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </span>
        </span>
        <span className="lumen-transcript-turn-colon" style={{ color: accentColor }}>
          :
        </span>
        {isSpeakingNow ? (
          <span className="lumen-pill lumen-pill-live ml-auto text-[9px]">Live</span>
        ) : null}
      </header>
      <p className={`lumen-transcript-turn-text ${bodyClass} ${textClass}`} style={color.lineStyle}>
        {textContent}
      </p>
    </article>
  );
}

export const TranscriptSentenceRow = memo(TranscriptSentenceRowInner, (prev, next) => {
  return (
    prev.sentence.id === next.sentence.id &&
    prev.sentence.text === next.sentence.text &&
    prev.sentence.isComplete === next.sentence.isComplete &&
    // Re-render when the engine heals this row's speaker so the "corrected"
    // marker appears even if the display name happens to be unchanged (G2).
    prev.sentence.speakerUpdatedAt === next.sentence.speakerUpdatedAt &&
    prev.sentence.speakerUpdateReason === next.sentence.speakerUpdateReason &&
    prev.speakerName === next.speakerName &&
    prev.order === next.order &&
    prev.isLatest === next.isLatest &&
    prev.isSpeakingNow === next.isSpeakingNow &&
    prev.isPlaybackHighlight === next.isPlaybackHighlight &&
    prev.showJumpFlash === next.showJumpFlash &&
    prev.displayMs === next.displayMs &&
    prev.liveTextRef === next.liveTextRef &&
    prev.speakerCorrection === next.speakerCorrection &&
    prev.isNewRow === next.isNewRow &&
    prev.speakerLabelRevision === next.speakerLabelRevision &&
    prev.speakerAttributionProvisional === next.speakerAttributionProvisional
  );
});

export function TranscriptStreamingTailRow(props: Omit<TranscriptSentenceRowProps, 'liveTextRef'>) {
  const textRef = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const el = textRef.current;
    if (!el?.isConnected) return;
    patchTailTextContent(el, props.sentence.text);
  }, [props.sentence.text]);

  return <TranscriptSentenceRow {...props} liveTextRef={textRef} />;
}

interface LiveTranscriptRowListProps {
  finalSentences: Sentence[];
  partialSegment: TranscriptSegment | null;
  speakerMap: Map<string, string>;
  order?: string[];
  formatTime: (ms: number) => string;
  speakerMetaTitle?: (speakerId: string | null) => string;
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
  size?: 'sm' | 'md';
  classNameForRow?: (isLatest: boolean) => string;
}

export function LiveTranscriptRowList({
  finalSentences,
  partialSegment,
  speakerMap,
  order: orderProp,
  formatTime,
  speakerMetaTitle,
  speakerCorrection,
  size = 'md',
  classNameForRow,
}: LiveTranscriptRowListProps) {
  const order = orderProp ?? speakerOrder(finalSentences);
  const tail = resolveTailViewState(finalSentences, partialSegment);
  const prefixSentences = finalSentences.slice(0, tailPrefixCount(finalSentences, tail));

  return (
    <>
      {prefixSentences.map((s) => (
        <TranscriptSentenceRow
          key={s.id}
          sentence={s}
          speakerName={speakerCaptionName(s.speakerId, speakerMap, order)}
          color={speakerColor(s.speakerId, order)}
          order={order}
          displayMs={s.startMs}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
          {...(speakerMetaTitle ? { speakerMetaTitle: speakerMetaTitle(s.speakerId) } : {})}
          size={size}
          className={classNameForRow?.(false) ?? ''}
          {...(speakerCorrection ? { speakerCorrection } : {})}
        />
      ))}
      {tail.kind === 'append' ? (
        <TranscriptStreamingTailRow
          sentence={tail.sentence}
          speakerName={speakerCaptionName(tail.sentence.speakerId, speakerMap, order)}
          color={speakerColor(tail.sentence.speakerId, order)}
          order={order}
          displayMs={tail.sentence.startMs}
          formatTime={formatTime}
          isLatest
          isSpeakingNow
          size={size}
          className={classNameForRow?.(true) ?? ''}
          {...(speakerCorrection ? { speakerCorrection } : {})}
        />
      ) : null}
    </>
  );
}

function speakerOrder(sentences: Sentence[]): string[] {
  const seen = new Set<string>();
  const order: string[] = [];
  for (const s of sentences) {
    const sid = s.speakerId;
    if (!sid || seen.has(sid)) continue;
    seen.add(sid);
    order.push(sid);
  }
  return order;
}

export type { TailViewState };
