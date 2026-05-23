import { memo, useEffect, useLayoutEffect, useRef } from 'react';
import { subscribeToPartialText } from '../hooks/useTranscript.js';
import type { SpeakerChrome } from '../lib/transcript.js';
import { patchTailTextContent } from '../lib/transcriptRowUi.js';
import { useLiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { TranscriptSentenceRow } from './TranscriptSentenceRow.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

export interface LiveTranscriptPartialTailProps {
  meetingId: string;
  speakerName: (speakerId: string | null) => string;
  color: (speakerId: string | null) => SpeakerChrome;
  formatTime: (ms: number) => string;
  speakerMetaTitle: (speakerId: string | null) => string;
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
}

/**
 * In-flight partial tail row.
 *
 * **Hot path**: this subtree is the only thing on screen that changes ~5-10
 * times per second on fast speech. Going through the React reconciliation
 * chain for every Speechmatics partial — even with `memo` and stable
 * subscriptions — accumulated enough per-event cost to feel laggy on long
 * meetings. The fix:
 *
 *  - The React tree only re-renders when the partial's *structural* identity
 *    changes (merge ↔ append, speaker change, appear / disappear) — handled
 *    by `useTranscriptPartial` returning the partial's
 *    `partialStructureSnapshot` rather than its latest reference.
 *  - In between structural changes, text growth flows through
 *    `subscribeToPartialText` directly to a `textContent` write. No React,
 *    no virtual-DOM diff, no `memo` comparators.
 *
 * The tail row keeps a `latestPartialTextRef` so any React render that does
 * fire (e.g. when a final lands and the parent re-renders with new
 * `finalSentences`) can patch the DOM with the truly-latest text rather
 * than the stale value frozen in `partialStructureSnapshot`.
 */
/**
 * Frozen render state for the tail row. We hold the last non-`none` state
 * so the DOM node is never unmounted during the brief gap between a final
 * landing and the next partial arriving — that gap previously caused a
 * visible flash (words disappear, then reappear). Instead we smoothly fade
 * the opacity to 0 while `kind === 'none'`, then restore it when the next
 * structural state arrives.
 */
interface TailRenderState {
  sentenceKey: string;
  baseText: string;
  speakerId: string | null;
  displayMs: number;
  initialPartialText: string;
  sentence: import('../lib/transcript.js').Sentence;
}

function LiveTranscriptPartialTailInner({
  meetingId,
  speakerName,
  color,
  formatTime,
  speakerMetaTitle,
  speakerCorrection,
}: LiveTranscriptPartialTailProps) {
  const { tail } = useLiveTranscriptPartialLayer();
  const textSpanRef = useRef<HTMLSpanElement>(null);
  const latestPartialTextRef = useRef<string>('');

  // ── Layout key derivation ───────────────────────────────────────────────
  const kind = tail.kind;
  const baseText = kind === 'merge' ? tail.base.text : '';
  const speakerId =
    kind === 'merge' ? tail.base.speakerId : kind === 'append' ? tail.sentence.speakerId : null;
  const sentenceKey =
    kind === 'merge' ? `merge:${tail.base.id}` : kind === 'append' ? tail.sentence.id : null;
  const initialPartialText =
    kind === 'merge'
      ? tail.mergedText.slice(baseText.length).trimStart()
      : kind === 'append'
        ? tail.sentence.text
        : '';
  const initialDisplayMs =
    kind === 'merge' ? tail.base.startMs : kind === 'append' ? tail.sentence.startMs : 0;

  // ── Hold-last-visible: prevents DOM unmount/remount flash ────────────────
  // When `kind === 'none'` (the gap between a final landing and the next
  // partial arriving), we keep the previous render state and fade the row
  // to opacity 0 rather than unmounting it. This eliminates the "words
  // disappear then reappear" flash that occurred during that transition.
  const lastRenderStateRef = useRef<TailRenderState | null>(null);

  const isVisible = kind !== 'none' && sentenceKey !== null;

  if (isVisible && sentenceKey) {
    const sentence =
      kind === 'merge'
        ? { ...tail.base, text: '', isComplete: false }
        : { ...tail.sentence, isComplete: false };
    lastRenderStateRef.current = {
      sentenceKey,
      baseText,
      speakerId,
      displayMs: initialDisplayMs,
      initialPartialText,
      sentence,
    };
  }

  // ── Imperative text subscription ─────────────────────────────────────────
  useEffect(() => {
    if (!sentenceKey) return;
    return subscribeToPartialText(meetingId, (text) => {
      latestPartialTextRef.current = text;
      const el = textSpanRef.current;
      if (!el) return;
      const merged = baseText.length > 0 ? `${baseText} ${text}` : text;
      patchTailTextContent(el, merged);
    });
  }, [meetingId, baseText, sentenceKey]);

  // ── Structural reset ─────────────────────────────────────────────────────
  // biome-ignore lint/correctness/useExhaustiveDependencies: structural identity is the only valid reset trigger
  useLayoutEffect(() => {
    if (!sentenceKey) {
      latestPartialTextRef.current = '';
      return;
    }
    latestPartialTextRef.current = initialPartialText;
  }, [sentenceKey]);

  // ── DOM sync on every React render ───────────────────────────────────────
  useLayoutEffect(() => {
    if (!sentenceKey) return;
    const el = textSpanRef.current;
    if (!el) return;
    const merged =
      baseText.length > 0
        ? `${baseText} ${latestPartialTextRef.current}`
        : latestPartialTextRef.current;
    patchTailTextContent(el, merged);
  });

  // Never rendered yet — don't show a placeholder row before the first partial.
  if (!lastRenderStateRef.current) return null;

  const rs = lastRenderStateRef.current;

  return (
    <div
      className="transcript-partial-tail-wrapper"
      style={{
        opacity: isVisible ? 1 : 0,
        transition: 'opacity 120ms ease',
        pointerEvents: isVisible ? undefined : 'none',
      }}
    >
      <TranscriptSentenceRow
        key={rs.sentenceKey}
        sentence={rs.sentence}
        speakerName={speakerName(rs.speakerId)}
        color={color(rs.speakerId)}
        displayMs={rs.displayMs}
        formatTime={formatTime}
        isLatest
        isSpeakingNow
        speakerMetaTitle={speakerMetaTitle(rs.speakerId)}
        liveTextRef={textSpanRef}
        {...(speakerCorrection ? { speakerCorrection } : {})}
      />
    </div>
  );
}

export const LiveTranscriptPartialTail = memo(LiveTranscriptPartialTailInner);
