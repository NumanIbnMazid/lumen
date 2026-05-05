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
    <div className="flex h-screen flex-col overflow-hidden bg-black/70 text-sm text-white backdrop-blur-2xl">
      <div className="border-b border-white/10 px-4 py-2">
        <div className="flex items-center gap-2 text-[10px] font-medium uppercase tracking-[0.2em] text-white/50">
          <span className="relative flex h-1.5 w-1.5">
            <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
            <span className="relative h-1.5 w-1.5 rounded-full bg-rose-400" />
          </span>
          Live captions
        </div>
      </div>

      <div className="flex-1 space-y-1.5 overflow-y-auto px-4 py-3">
        {segments.length === 0 ? (
          <p className="mt-2 text-xs italic text-white/30">Waiting for speech…</p>
        ) : (
          segments.map((seg) => (
            <div key={seg.id} className="flex items-start gap-3 leading-snug">
              <span className="shrink-0 pt-px font-mono text-[10px] tabular-nums text-white/30">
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
