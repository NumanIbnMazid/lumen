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
  // These only change on structural transitions (merge ↔ append, new
  // sentence id, speaker swap). The component re-renders solely when one of
  // them flips — never on text-only updates.
  const kind = tail.kind;
  // `baseText` is the prefix that always sits in front of the in-flight
  // partial text in the merge case (the last final's accumulated text). In
  // append mode there is no prefix — the partial text stands alone.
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

  // ── Imperative text subscription ─────────────────────────────────────────
  // Fires on every partial (including text-only growth). Updates the ref and
  // patches the DOM directly so the visible caption stays in lock-step with
  // Speechmatics without paying React's reconciliation cost.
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
  // Only when the row's structural identity flips (new sentence id / merge
  // ↔ append / speaker swap) do we adopt the snapshot-derived initial text.
  // Crucially this does NOT depend on `initialPartialText` itself — that
  // value is frozen against `partialStructureSnapshot` and can lag the
  // truly-latest text by tens of ms when a final lands between partials.
  // Subsequent text growth flows through the imperative subscription which
  // also lives in this ref.
  // biome-ignore lint/correctness/useExhaustiveDependencies: structural identity is the only valid reset trigger
  useLayoutEffect(() => {
    if (!sentenceKey) {
      latestPartialTextRef.current = '';
      return;
    }
    latestPartialTextRef.current = initialPartialText;
  }, [sentenceKey]);

  // ── DOM sync on every React render ───────────────────────────────────────
  // Catches the case where the React tree re-rendered for non-text reasons
  // (a new final landed → `baseText` changed) but no partial event has
  // arrived since to drive the imperative subscriber. Reads from the ref
  // (truly-latest text) rather than props (potentially-stale snapshot text)
  // so we never regress the DOM to text Speechmatics has already updated.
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

  if (kind === 'none' || !sentenceKey) return null;

  // The TranscriptSentenceRow's `liveTextRef` mode renders an empty <span>
  // for the text — we own it imperatively from here. `sentence.text` only
  // matters for the `memo` comparator's identity tracking; the DOM is
  // patched in the effects above.
  const sentence =
    kind === 'merge'
      ? { ...tail.base, text: '', isComplete: false }
      : { ...tail.sentence, isComplete: false };

  return (
    <TranscriptSentenceRow
      key={sentenceKey}
      sentence={sentence}
      speakerName={speakerName(speakerId)}
      color={color(speakerId)}
      displayMs={initialDisplayMs}
      formatTime={formatTime}
      isLatest
      isSpeakingNow
      speakerMetaTitle={speakerMetaTitle(speakerId)}
      liveTextRef={textSpanRef}
      {...(speakerCorrection ? { speakerCorrection } : {})}
    />
  );
}

export const LiveTranscriptPartialTail = memo(LiveTranscriptPartialTailInner);
