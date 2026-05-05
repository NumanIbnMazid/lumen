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

export function LiveTranscript({ meetingId }: Props) {
  const { segments } = useTranscript(meetingId);
  const bottomRef = useRef<HTMLDivElement>(null);

  const segCount = segments.length;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new segment arrival
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [segCount]);

  return (
    <div className="glass flex max-h-72 flex-col overflow-hidden rounded-3xl">
      <div className="flex items-center justify-between border-b border-white/[0.06] px-5 py-3">
        <div className="flex items-center gap-2 text-[10px] font-medium uppercase tracking-[0.2em] text-white/50">
          <span className="relative flex h-1.5 w-1.5">
            <span className="absolute inset-0 animate-ping rounded-full bg-emerald-400 opacity-75" />
            <span className="relative h-1.5 w-1.5 rounded-full bg-emerald-400" />
          </span>
          Live transcript
        </div>
        {segCount > 0 && (
          <span className="text-[10px] tabular-nums text-white/30">
            {segCount} segment{segCount === 1 ? '' : 's'}
          </span>
        )}
      </div>

      <div className="flex-1 space-y-2 overflow-y-auto px-5 py-4">
        {segments.length === 0 ? (
          <p className="text-center text-xs italic text-white/30">
            Listening… first segment appears after ~3 seconds of speech.
          </p>
        ) : (
          segments.map((seg) => (
            <div key={seg.id} className="flex gap-3 leading-snug">
              <span className="shrink-0 pt-0.5 font-mono text-[10px] tabular-nums text-white/30">
                {formatTime(seg.start_ms)}
              </span>
              <span className="text-sm text-white/85">{seg.text}</span>
            </div>
          ))
        )}
        <div ref={bottomRef} />
      </div>
    </div>
  );
}
