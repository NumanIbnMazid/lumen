import { type Ref, memo, useLayoutEffect, useRef } from 'react';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, type SpeakerChrome, speakerColor } from '../lib/transcript.js';
import { patchTailTextContent, transcriptSentenceTextClass } from '../lib/transcriptRowUi.js';
import { resolveTailViewState } from '../lib/transcriptTailView.js';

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
  canEditSpeaker?: boolean;
  onEditSpeaker?: (() => void) | undefined;
  editControls?: React.ReactNode;
  /** When set, partial text is patched imperatively (tail-only hot path). */
  liveTextRef?: Ref<HTMLSpanElement> | undefined;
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
  canEditSpeaker = false,
  onEditSpeaker,
  editControls,
  liveTextRef,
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

  const speakerBadge = (
    <span
      className="mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
      style={speakerBadgeStyle}
      title={speakerMetaTitle}
    >
      {speakerName}
    </span>
  );

  const textSpan = (
    <span ref={liveTextRef} className={textClass} style={color.lineStyle}>
      {liveTextRef ? null : sentence.text}
      {!sentence.isComplete && (
        <span
          className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
          style={{ background: 'var(--lumen-text-muted)' }}
          aria-hidden="true"
        />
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
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div ref={activeLineRef} className={rowClass}>
      {timestamp}
      {onSeek ? (
        <div className={`text-left ${bodyClass}`}>
          {canEditSpeaker ? (
            <button
              type="button"
              className="lumen-interactive-hover mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
              style={speakerBadgeStyle}
              onClick={(e) => {
                e.stopPropagation();
                onEditSpeaker?.();
              }}
              title={speakerMetaTitle}
            >
              {speakerName}
            </button>
          ) : (
            speakerBadge
          )}
          {textSpan}
          {editControls}
        </div>
      ) : (
        <p className={bodyClass}>
          {speakerBadge}
          {textSpan}
          {editControls}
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
    prev.canEditSpeaker === next.canEditSpeaker &&
    prev.editControls === next.editControls &&
    prev.liveTextRef === next.liveTextRef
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

/** Imperative tail row — skips React text reconciliation while partials stream. */
export function TranscriptStreamingTailRow(props: Omit<TranscriptSentenceRowProps, 'liveTextRef'>) {
  const textRef = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    if (textRef.current) patchTailTextContent(textRef.current, props.sentence.text);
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
      {tail.kind === 'merge' ? (
        <TranscriptMergeTailRow
          base={tail.base}
          mergedText={tail.mergedText}
          speakerName={displaySpeakerName(tail.base.speakerId, speakerMap, order)}
          color={speakerColor(tail.base.speakerId, order)}
          formatTime={formatTime}
          size={size}
        />
      ) : null}
      {tail.kind === 'append' ? (
        <TranscriptSentenceRow
          key={tail.sentence.id}
          sentence={tail.sentence}
          speakerName={displaySpeakerName(tail.sentence.speakerId, speakerMap, order)}
          color={speakerColor(tail.sentence.speakerId, order)}
          displayMs={tail.sentence.startMs}
          formatTime={formatTime}
          isLatest
          isSpeakingNow
          size={size}
          className={classNameForRow?.(true) ?? ''}
        />
      ) : null}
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
