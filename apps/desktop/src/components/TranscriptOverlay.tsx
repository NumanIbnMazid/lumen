import { useLayoutEffect, useMemo, useRef } from 'react';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useTranscript } from '../hooks/useTranscript.js';
import { followLiveTail, liveTailContentFingerprint } from '../lib/liveTranscriptScroll.js';
import { groupIntoSentences, speakerOrder } from '../lib/transcript.js';
import { sentencesWithPartial } from '../lib/transcriptTailView.js';
import { LiveTranscriptRowList } from './TranscriptSentenceRow.js';

interface Props {
  meetingId: string | null;
}

function formatTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  return `${m.toString().padStart(2, '0')}:${(s % 60).toString().padStart(2, '0')}`;
}

export function TranscriptOverlay({ meetingId }: Props) {
  const { finalSegments, partialSegment } = useTranscript(meetingId, { isActive: true });
  const { speakerMap } = useSpeakers(meetingId);
  const scrollRef = useRef<HTMLDivElement>(null);
  const suppressScrollHandlerUntilRef = useRef(0);
  const tailFollowScheduledRef = useRef(false);

  const finalSentences = useMemo(() => groupIntoSentences(finalSegments), [finalSegments]);
  const tailSentences = useMemo(
    () => sentencesWithPartial(finalSentences, partialSegment),
    [finalSentences, partialSegment]
  );
  const order = useMemo(() => speakerOrder(finalSentences), [finalSentences]);

  const liveTailKey = liveTailContentFingerprint(tailSentences);
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on tail content change
  useLayoutEffect(() => {
    followLiveTail(scrollRef.current, suppressScrollHandlerUntilRef, tailFollowScheduledRef);
  }, [liveTailKey]);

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
          <span
            className="text-[11px] font-semibold uppercase tracking-[0.18em]"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            Live Captions
          </span>
        </div>
        <span className="text-[10px] tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
          {tailSentences.length > 0
            ? `${tailSentences.length} ${tailSentences.length === 1 ? 'line' : 'lines'}`
            : 'Waiting…'}
        </span>
      </div>

      <div ref={scrollRef} className="flex-1 overflow-y-auto px-4 py-3 space-y-1">
        {tailSentences.length === 0 ? (
          <div className="flex h-full items-center justify-center">
            <p className="text-xs italic" style={{ color: 'var(--lumen-text-muted)' }}>
              Listening for speech…
            </p>
          </div>
        ) : (
          <LiveTranscriptRowList
            finalSentences={finalSentences}
            partialSegment={partialSegment}
            speakerMap={speakerMap}
            order={order}
            formatTime={formatTime}
            size="sm"
            classNameForRow={(isLatest) => (isLatest ? '' : 'opacity-90')}
          />
        )}
      </div>

      <div
        className="pointer-events-none absolute bottom-0 left-0 right-0 h-10"
        style={{
          background:
            'linear-gradient(to top, var(--lumen-bg-deep), transparent)',
        }}
      />
    </div>
  );
}
