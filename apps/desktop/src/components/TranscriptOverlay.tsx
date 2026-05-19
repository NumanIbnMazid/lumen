import { useLayoutEffect, useMemo, useRef } from 'react';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useTranscript } from '../hooks/useTranscript.js';
import { followLiveTail, liveTailContentFingerprint } from '../lib/liveTranscriptScroll.js';
import {
  groupIntoSentences,
  mergePartialIntoSentences,
  speakerColor,
  speakerOrder,
} from '../lib/transcript.js';
import { TranscriptSentenceRow } from './TranscriptSentenceRow.js';

interface Props {
  meetingId: string | null;
}

function formatTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  return `${m.toString().padStart(2, '0')}:${(s % 60).toString().padStart(2, '0')}`;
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

export function TranscriptOverlay({ meetingId }: Props) {
  // Overlay window only exists during an active recording, so the polling
  // safety net should run fast (500ms) to recover from any dropped events.
  const { finalSegments, partialSegment } = useTranscript(meetingId, { isActive: true });
  const { speakerMap } = useSpeakers(meetingId);
  const scrollRef = useRef<HTMLDivElement>(null);
  /** Stays true while the user is parked at the live tail; ignored by overlay (always follow). */
  const suppressScrollHandlerUntilRef = useRef(0);
  const tailFollowScheduledRef = useRef(false);

  // Memoise the heavy group on the stable finals reference; partial updates
  // (~3×/sec) used to re-run `groupIntoSentences` over the full transcript
  // and were the dominant frontend cost on long meetings. `mergePartialIntoSentences`
  // appends the partial using the *same* continuation rule as
  // `groupIntoSentences` so the partial doesn't jump to a new row and then
  // jump back when its final commits.
  const finalSentences = useMemo(() => groupIntoSentences(finalSegments), [finalSegments]);
  const sentences = useMemo(
    () => mergePartialIntoSentences(finalSentences, partialSegment),
    [finalSentences, partialSegment]
  );
  const order = useMemo(() => speakerOrder(finalSentences), [finalSentences]);

  // Live overlay is always pinned to the tail — track new sentences AND partial
  // text growth on the existing tail row (sentence id stays stable while text
  // extends, so a row-count-only effect missed the last few lines).
  const liveTailKey = liveTailContentFingerprint(sentences);
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on tail content change
  useLayoutEffect(() => {
    followLiveTail(scrollRef.current, suppressScrollHandlerUntilRef, tailFollowScheduledRef);
  }, [liveTailKey]);

  return (
    <div
      className="flex h-screen flex-col select-none overflow-hidden"
      style={{
        background: 'var(--lumen-bg-deep)',
        backgroundImage: `radial-gradient(ellipse 85% 60% at 50% -20%, var(--lumen-bg-aura-1), transparent 55%),
          radial-gradient(ellipse 70% 50% at 100% 40%, var(--lumen-bg-aura-2), transparent 50%),
          radial-gradient(ellipse 65% 45% at 0% 100%, var(--lumen-bg-aura-3), transparent 45%)`,
        color: 'var(--lumen-text-primary)',
      }}
    >
      {/* ── Title bar ─────────────────────────────────────────────────── */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-2.5"
        style={{ borderColor: 'var(--lumen-glass-border)', cursor: 'default' }}
        data-tauri-drag-region
      >
        <div className="flex items-center gap-2.5">
          {/* Live recording dot */}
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
          {sentences.length > 0
            ? `${sentences.length} ${sentences.length === 1 ? 'line' : 'lines'}`
            : 'Waiting…'}
        </span>
      </div>

      {/* ── Transcript area ───────────────────────────────────────────── */}
      <div ref={scrollRef} className="flex-1 overflow-y-auto px-4 py-3 space-y-1">
        {sentences.length === 0 ? (
          <div className="flex h-full items-center justify-center">
            <p className="text-xs italic" style={{ color: 'var(--lumen-text-muted)' }}>
              Listening for speech…
            </p>
          </div>
        ) : (
          sentences.map((s, idx) => {
            const isLatest = idx === sentences.length - 1;
            return (
              <div
                key={s.id}
                className="rounded-xl px-3 py-2"
                style={isLatest ? { backgroundColor: 'var(--lumen-hover-surface)' } : undefined}
              >
                <TranscriptSentenceRow
                  sentence={s}
                  speakerName={displaySpeakerName(s.speakerId, speakerMap, order)}
                  color={speakerColor(s.speakerId, order)}
                  displayMs={s.startMs}
                  formatTime={formatTime}
                  isLatest={isLatest}
                  isSpeakingNow={!s.isComplete && isLatest}
                  size="sm"
                  className={isLatest ? '' : 'opacity-90'}
                />
              </div>
            );
          })
        )}
      </div>

      {/* ── Subtle bottom gradient fade ───────────────────────────────── */}
      <div
        className="pointer-events-none absolute bottom-0 left-0 right-0 h-10"
        style={{ background: 'linear-gradient(to top, #0d0d14, transparent)' }}
      />
    </div>
  );
}
