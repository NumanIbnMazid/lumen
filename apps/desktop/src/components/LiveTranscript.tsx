import { useEffect, useMemo, useRef } from 'react';
import { useTranscript } from '../hooks/useTranscript.js';
import { groupIntoSentences, speakerColor, speakerOrder } from '../lib/transcript.js';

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

  const sentences = useMemo(() => groupIntoSentences(segments), [segments]);
  const order = useMemo(() => speakerOrder(sentences), [sentences]);

  const sentenceCount = sentences.length;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [sentenceCount]);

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
        {sentences.length > 0 && (
          <span className="text-[10px] tabular-nums text-white/30">
            {sentences.length} {sentences.length === 1 ? 'sentence' : 'sentences'}
          </span>
        )}
      </div>

      <div className="flex-1 space-y-3 overflow-y-auto px-5 py-4">
        {sentences.length === 0 ? (
          <p className="text-center text-xs italic text-white/30">
            Listening… first words appear after ~2 seconds of speech.
          </p>
        ) : (
          sentences.map((s) => {
            const color = speakerColor(s.speakerId, order);
            return (
              <div key={s.id} className="flex gap-3 leading-relaxed">
                <span className={`shrink-0 pt-1 font-mono text-[10px] tabular-nums ${color.label}`}>
                  {formatTime(s.startMs)}
                </span>
                <p className={`text-sm ${color.text} ${s.isComplete ? '' : 'opacity-80'}`}>
                  {s.text}
                  {!s.isComplete && (
                    <span className="ml-1 inline-block h-3 w-[2px] animate-pulse bg-white/40 align-middle" />
                  )}
                </p>
              </div>
            );
          })
        )}
        <div ref={bottomRef} />
      </div>
    </div>
  );
}
