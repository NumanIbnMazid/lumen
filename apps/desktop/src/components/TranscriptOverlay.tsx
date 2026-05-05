import { useEffect, useRef } from 'react';
import { useTranscript } from '../hooks/useTranscript.js';

interface Props {
  meetingId: string | null;
}

function formatTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  return `${m.toString().padStart(2, '0')}:${(s % 60).toString().padStart(2, '0')}`;
}

export function TranscriptOverlay({ meetingId }: Props) {
  const { segments } = useTranscript(meetingId);
  const bottomRef = useRef<HTMLDivElement>(null);

  const segCount = segments.length;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new segment arrival
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [segCount]);

  return (
    <div className="flex flex-col h-screen bg-black/80 text-white text-sm font-sans overflow-hidden">
      <div className="flex-1 overflow-y-auto px-3 py-2 space-y-1">
        {segments.length === 0 ? (
          <p className="text-white/30 italic text-xs mt-2">Waiting for speech…</p>
        ) : (
          segments.map((seg) => (
            <div key={seg.id} className="flex gap-2 items-start leading-snug">
              <span className="text-white/30 text-xs tabular-nums shrink-0 pt-px">
                {formatTime(seg.start_ms)}
              </span>
              <span className="text-white/90">{seg.text}</span>
            </div>
          ))
        )}
        <div ref={bottomRef} />
      </div>
    </div>
  );
}
