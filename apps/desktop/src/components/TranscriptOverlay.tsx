import { type WheelEvent, useCallback, useMemo, useRef } from 'react';
import { useIncrementalGroupedSentences } from '../hooks/useIncrementalGroupedSentences.js';
import { useTranscriptFinals, useTranscriptPartial } from '../hooks/useTranscript.js';
import { judgeLiveTailScroll, useLiveTailScrollSignals } from '../lib/liveTailPin.js';
import {
  distanceFromBottom,
  followLiveTail,
  scheduleInstantScrollToBottom,
} from '../lib/liveTranscriptScroll.js';
import { formatRecordingClock as formatTime } from '../lib/sessionFormat.js';
import { sentencesWithPartial } from '../lib/transcriptTailView.js';
import { LiveTranscriptCaptionCore } from './LiveTranscriptCaptionCore.js';

interface Props {
  meetingId: string | null;
}

export function TranscriptOverlay({ meetingId }: Props) {
  const finalSegments = useTranscriptFinals(meetingId, { isActive: true });
  const partialStructure = useTranscriptPartial(meetingId, { isActive: true });
  const scrollRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const suppressScrollHandlerUntilRef = useRef(0);
  const listChangeFollowScheduledRef = useRef(false);
  const followListChange = useCallback(() => {
    if (!atBottomRef.current) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef,
      listChangeFollowScheduledRef,
      () => atBottomRef.current
    );
  }, []);
  const takeScrollSignals = useLiveTailScrollSignals(scrollRef, followListChange);

  // Track whether the reader is parked at the bottom so live-tail follow only
  // auto-scrolls when they haven't scrolled up to re-read. Without this,
  // `atBottomRef` was permanently `true` and every caption yanked the view back
  // to the bottom (LUM-0097). The same decision as every live surface
  // (`judgeLiveTailScroll`): a layout-caused scroll never counts as the reader
  // leaving (LUM-0294). It only writes a ref, so it runs on the event itself —
  // the caption core reads the ref on the next frame.
  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const signals = takeScrollSignals();
    // Our own scroll is ignored for a moment after we make it; a reader's is not.
    if (!signals.readerActive && Date.now() < suppressScrollHandlerUntilRef.current) return;
    const verdict = judgeLiveTailScroll(atBottomRef.current, {
      distancePx: distanceFromBottom(el),
      ...signals,
    });
    atBottomRef.current = verdict.pinned;
    if (verdict.repin) scheduleInstantScrollToBottom(el, suppressScrollHandlerUntilRef);
  }, [takeScrollSignals]);

  // An upward wheel stops the follow at once, before the next caption can pull
  // the view back — the rule the recording window and main window already have.
  const handleWheel = useCallback((event: WheelEvent<HTMLDivElement>) => {
    if (Date.now() < suppressScrollHandlerUntilRef.current) return;
    if (Math.abs(event.deltaY) < Math.abs(event.deltaX) || event.deltaY >= 0) return;
    const el = scrollRef.current;
    if (el && distanceFromBottom(el) > 24) atBottomRef.current = false;
  }, []);

  // The same grouper as every other live caption surface. Grouping afresh here
  // recomputed row boundaries from whatever was known at that moment, so a
  // speaker-heal could dissolve a row the reader was part-way through and move
  // its words up a line (LUM-0202).
  const finalSentences = useIncrementalGroupedSentences(finalSegments);
  const displayLineCount = useMemo(
    () => sentencesWithPartial(finalSentences, partialStructure).length,
    [finalSentences, partialStructure]
  );
  const listIsEmpty = !meetingId || (finalSegments.length === 0 && partialStructure == null);

  return (
    <div
      className="relative flex h-screen flex-col select-none overflow-hidden"
      style={{
        background: 'var(--lumen-bg-deep)',
        backgroundImage: `radial-gradient(ellipse 85% 60% at 50% -20%, var(--lumen-bg-aura-1), transparent 55%),
          radial-gradient(ellipse 70% 50% at 100% 40%, var(--lumen-bg-aura-2), transparent 50%),
          radial-gradient(ellipse 65% 45% at 0% 100%, var(--lumen-bg-aura-3), transparent 45%)`,
        color: 'var(--lumen-text-primary)',
      }}
    >
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-2.5"
        style={{ borderColor: 'var(--lumen-glass-border)', cursor: 'default' }}
        data-tauri-drag-region
      >
        <div className="flex items-center gap-2.5">
          <span className="relative flex h-2 w-2">
            <span
              className="absolute inset-0 animate-ping rounded-full opacity-60"
              style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
            />
            <span
              className="relative h-2 w-2 rounded-full"
              style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
            />
          </span>
          <span className="text-xs font-semibold" style={{ color: 'var(--lumen-text-secondary)' }}>
            Live captions
          </span>
          <span className="lumen-pill lumen-pill-live text-[9px]">Live</span>
        </div>
        <span className="text-[10px] tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
          {displayLineCount > 0
            ? `${displayLineCount} ${displayLineCount === 1 ? 'line' : 'lines'}`
            : 'Waiting…'}
        </span>
      </div>

      <div
        ref={scrollRef}
        onScroll={handleScroll}
        onWheel={handleWheel}
        className="lumen-live-transcript-scroll flex-1 space-y-0.5 overflow-y-auto px-3 py-2"
      >
        {listIsEmpty ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 py-10 text-center">
            <div
              className="flex h-8 w-8 items-center justify-center rounded-full"
              style={{ background: 'var(--lumen-hover-surface)' }}
            >
              <svg
                viewBox="0 0 20 20"
                fill="currentColor"
                className="h-4 w-4"
                style={{ color: 'var(--lumen-text-muted)' }}
                aria-hidden="true"
              >
                <path d="M7 4a3 3 0 0 1 6 0v6a3 3 0 1 1-6 0V4Z" />
                <path d="M5.5 9.643a.75.75 0 0 0-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 0 0 0 1.5h4.5a.75.75 0 0 0 0-1.5h-1.5v-1.546A6.001 6.001 0 0 0 16 10v-.357a.75.75 0 0 0-1.5 0V10a4.5 4.5 0 0 1-9 0v-.357Z" />
              </svg>
            </div>
            <p className="text-xs font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
              Listening…
            </p>
            <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
              Captions appear after a few seconds of speech.
            </p>
          </div>
        ) : meetingId ? (
          <LiveTranscriptCaptionCore
            meetingId={meetingId}
            isActive
            scrollRef={scrollRef}
            atBottomRef={atBottomRef}
            isLiveTailFollowMode
            suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
            formatTime={formatTime}
            rowSize="sm"
          />
        ) : null}
        <div className="lumen-live-transcript-anchor" aria-hidden="true" />
      </div>

      <div
        className="pointer-events-none absolute bottom-0 left-0 right-0 h-10"
        style={{
          background: 'linear-gradient(to top, var(--lumen-bg-deep), transparent)',
        }}
      />
    </div>
  );
}
