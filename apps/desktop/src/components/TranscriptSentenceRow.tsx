import { type Ref, memo, useLayoutEffect, useRef } from 'react';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, type SpeakerChrome, speakerColor } from '../lib/transcript.js';
import { patchTailTextContent, transcriptSentenceTextClass } from '../lib/transcriptRowUi.js';
import { type TailViewState, resolveTailViewState } from '../lib/transcriptTailView.js';
import {
  TranscriptSpeakerCorrectionBadge,
  type TranscriptSpeakerCorrectionUi,
} from './TranscriptSpeakerAssignMenu.js';

export interface TranscriptSentenceRowProps {
  sentence: Sentence;
  speakerName: string;
  color: SpeakerChrome;
  displayMs: number;
  formatTime: (ms: number) => string;
  isLatest: boolean;
  isSpeakingNow: boolean;
  isPlaybackHighlight?: boolean;
  showJumpFlash?: boolean;
  speakerMetaTitle?: string;
  /** Pulse uses slightly smaller body text. */
  size?: 'sm' | 'md';
  className?: string;
  activeLineRef?: Ref<HTMLDivElement> | undefined;
  onSeek?: (() => void) | undefined;
  /** When set, partial text is patched imperatively (tail-only hot path). */
  liveTextRef?: Ref<HTMLSpanElement> | undefined;
  /** Per-line speaker correction (session Transcript tab). */
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
  /**
   * When true, the row was added after the transcript was already mounted
   * (i.e. a new final arrived during a live session). Triggers the entrance
   * animation so new sentences slide in smoothly instead of popping in.
   */
  isNewRow?: boolean;
}

function TranscriptSentenceRowInner({
  sentence,
  speakerName,
  color,
  displayMs,
  formatTime,
  isLatest,
  isSpeakingNow,
  isPlaybackHighlight = false,
  showJumpFlash = false,
  speakerMetaTitle,
  size = 'md',
  className = '',
  activeLineRef,
  onSeek,
  liveTextRef,
  speakerCorrection,
  isNewRow = false,
}: TranscriptSentenceRowProps) {
  const textClass = transcriptSentenceTextClass({
    isComplete: sentence.isComplete,
    isSpeakingNow,
    isPlaybackHighlight,
    isJumpFlash: showJumpFlash,
  });
  const bodyClass = size === 'sm' ? 'text-[13px]' : 'text-sm';
  const timePad = size === 'sm' ? 'pt-0.5' : 'pt-1';

  const speakerBadgeStyle = {
    borderColor: 'var(--lumen-glass-border-strong)',
    background: 'var(--lumen-glass-fill-strong)',
    ...color.labelStyle,
  };

  const speakerBadge = speakerCorrection ? (
    <TranscriptSpeakerCorrectionBadge
      currentLabel={speakerName}
      badgeStyle={speakerBadgeStyle}
      isOpen={speakerCorrection.openSentenceId === sentence.id}
      onOpen={(rect) => speakerCorrection.onOpen(sentence, rect)}
    />
  ) : (
    <span
      className="lumen-speaker-badge mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
      style={speakerBadgeStyle}
      title={speakerMetaTitle}
    >
      {speakerName}
    </span>
  );

  const textSpan = liveTextRef ? (
    <span className={textClass} style={color.lineStyle}>
      <span ref={liveTextRef} />
      {!sentence.isComplete && (
        <span className="transcript-cursor ml-1 inline-block align-middle" aria-hidden="true" />
      )}
    </span>
  ) : (
    <span className={textClass} style={color.lineStyle}>
      {sentence.text}
      {!sentence.isComplete && (
        <span className="transcript-cursor ml-1 inline-block align-middle" aria-hidden="true" />
      )}
    </span>
  );

  const timestamp = onSeek ? (
    <button
      type="button"
      onClick={() => onSeek()}
      className={`shrink-0 font-mono text-[10px] tabular-nums hover:underline ${timePad}`}
      style={color.labelStyle}
      title="Seek playback to this time"
    >
      {formatTime(displayMs)}
    </button>
  ) : (
    <span
      className={`shrink-0 font-mono text-[10px] tabular-nums ${timePad}`}
      style={color.labelStyle}
    >
      {formatTime(displayMs)}
    </span>
  );

  const rowClass = [
    'lumen-transcript-row flex gap-3 leading-relaxed',
    isLatest ? 'transcript-tail' : 'lumen-transcript-row-virtual',
    isSpeakingNow ? 'lumen-transcript-row-speaking' : '',
    isNewRow && !isLatest ? 'transcript-row-enter' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div ref={activeLineRef} className={rowClass}>
      {timestamp}
      {onSeek ? (
        <div className={`text-left ${bodyClass}`}>
          {speakerBadge}
          {textSpan}
        </div>
      ) : (
        <p className={bodyClass}>
          {speakerBadge}
          {textSpan}
        </p>
      )}
    </div>
  );
}

export const TranscriptSentenceRow = memo(TranscriptSentenceRowInner, (prev, next) => {
  return (
    prev.sentence.id === next.sentence.id &&
    prev.sentence.text === next.sentence.text &&
    prev.sentence.isComplete === next.sentence.isComplete &&
    prev.speakerName === next.speakerName &&
    prev.isLatest === next.isLatest &&
    prev.isSpeakingNow === next.isSpeakingNow &&
    prev.isPlaybackHighlight === next.isPlaybackHighlight &&
    prev.showJumpFlash === next.showJumpFlash &&
    prev.displayMs === next.displayMs &&
    prev.liveTextRef === next.liveTextRef &&
    prev.speakerCorrection === next.speakerCorrection &&
    prev.isNewRow === next.isNewRow
  );
});

function TranscriptMergeTailRow({
  base,
  mergedText,
  speakerName,
  color,
  formatTime,
  size = 'md',
}: {
  base: Sentence;
  mergedText: string;
  speakerName: string;
  color: SpeakerChrome;
  formatTime: (ms: number) => string;
  size?: 'sm' | 'md';
}) {
  return (
    <TranscriptStreamingTailRow
      sentence={{ ...base, text: mergedText, isComplete: false }}
      speakerName={speakerName}
      color={color}
      displayMs={base.startMs}
      formatTime={formatTime}
      isLatest
      isSpeakingNow
      size={size}
    />
  );
}

/** Imperative tail row — patches a dedicated inner span so React-owned siblings stay intact. */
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
  order: string[];
  formatTime: (ms: number) => string;
  size?: 'sm' | 'md';
  classNameForRow?: (isLatest: boolean) => string;
}

/**
 * Renders the stable finals prefix plus an isolated tail that absorbs partial
 * updates. Prefix rows skip React reconciliation while partials stream.
 *
 * Hold-last-visible: when `tail.kind === 'none'` (the brief gap between a
 * final landing and the next partial arriving), we keep the previous tail
 * mounted at `opacity: 0` instead of unmounting it. This eliminates the flash
 * where partial text disappears then reappears. `prefixEnd` is always derived
 * from the live `tail` (not the ghost), so the just-committed sentence appears
 * in the prefix at full opacity while the ghost row fades out invisibly.
 */
function LiveTranscriptRowListInner({
  finalSentences,
  partialSegment,
  speakerMap,
  order,
  formatTime,
  size = 'md',
  classNameForRow,
}: LiveTranscriptRowListProps) {
  const tail = resolveTailViewState(finalSentences, partialSegment);

  // Keep the last non-none tail so we can fade it out instead of unmounting.
  const lastTailRef = useRef<TailViewState>({ kind: 'none' });
  const isVisible = tail.kind !== 'none';
  if (isVisible) lastTailRef.current = tail;
  const displayTail = isVisible ? tail : lastTailRef.current;

  // prefixEnd is always based on the live tail so the committed sentence
  // is immediately visible in the prefix rather than hiding behind the ghost.
  const prefixEnd = tail.kind === 'merge' ? tail.rowIndex : finalSentences.length;
  const prefix = finalSentences.slice(0, prefixEnd);

  return (
    <>
      {prefix.map((s) => (
        <TranscriptSentenceRow
          key={s.id}
          sentence={s}
          speakerName={displaySpeakerName(s.speakerId, speakerMap, order)}
          color={speakerColor(s.speakerId, order)}
          displayMs={s.startMs}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
          size={size}
          className={classNameForRow?.(false) ?? ''}
        />
      ))}
      {displayTail.kind !== 'none' && (
        <div
          style={{
            opacity: isVisible ? 1 : 0,
            transition: 'opacity 120ms ease',
            pointerEvents: isVisible ? undefined : 'none',
          }}
        >
          {displayTail.kind === 'merge' ? (
            <TranscriptMergeTailRow
              base={displayTail.base}
              mergedText={displayTail.mergedText}
              speakerName={displaySpeakerName(displayTail.base.speakerId, speakerMap, order)}
              color={speakerColor(displayTail.base.speakerId, order)}
              formatTime={formatTime}
              size={size}
            />
          ) : (
            <TranscriptSentenceRow
              key={displayTail.sentence.id}
              sentence={displayTail.sentence}
              speakerName={displaySpeakerName(displayTail.sentence.speakerId, speakerMap, order)}
              color={speakerColor(displayTail.sentence.speakerId, order)}
              displayMs={displayTail.sentence.startMs}
              formatTime={formatTime}
              isLatest
              isSpeakingNow
              size={size}
              className={classNameForRow?.(true) ?? ''}
            />
          )}
        </div>
      )}
    </>
  );
}

export const LiveTranscriptRowList = memo(LiveTranscriptRowListInner);

interface LiveSentenceListProps {
  sentences: Sentence[];
  speakerMap: Map<string, string>;
  order: string[];
  formatTime: (ms: number) => string;
  size?: 'sm' | 'md';
}

function displaySpeakerName(
  speakerId: string | null,
  map: Map<string, string>,
  order: string[]
): string {
  if (!speakerId) return 'Speaker';
  const mapped = map.get(speakerId)?.trim();
  if (mapped) return mapped;
  const idx = order.indexOf(speakerId);
  return idx >= 0 ? `S${idx + 1}` : 'Speaker';
}

/**
 * Memoised live transcript list — only re-renders when its three transcript
 * inputs actually change. Crucially this is **decoupled from `audioLevel`**:
 * the `Pulse` window receives a `recording-state` heartbeat every 100 ms,
 * which causes a full Pulse re-render. With the `sentences.map()` rendered
 * inline in `Pulse` that re-iterated the whole list 10×/sec — every iteration
 * allocating fresh JSX and forcing React to walk all children's `memo`
 * comparators — for **no** visible change. By moving the list into a memo'd
 * child we keep the per-heartbeat cost flat regardless of transcript length.
 *
 * The individual {@link TranscriptSentenceRow}s remain memo'd as before, so
 * within a real transcript-driven re-render only the in-flight tail row
 * (whose `sentence.text` changed) does any work.
 */
function LiveSentenceListInner({
  sentences,
  speakerMap,
  order,
  formatTime,
  size = 'md',
}: LiveSentenceListProps) {
  return (
    <>
      {sentences.map((s, idx) => {
        const isLatest = idx === sentences.length - 1;
        const isSpeakingNow = !s.isComplete && isLatest;
        return (
          <TranscriptSentenceRow
            key={s.id}
            sentence={s}
            speakerName={displaySpeakerName(s.speakerId, speakerMap, order)}
            color={speakerColor(s.speakerId, order)}
            displayMs={s.startMs}
            formatTime={formatTime}
            isLatest={isLatest}
            isSpeakingNow={isSpeakingNow}
            size={size}
          />
        );
      })}
    </>
  );
}

export const LiveSentenceList = memo(LiveSentenceListInner);
