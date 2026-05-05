import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { useEffect, useRef, useState } from 'react';
import type { SummaryRow } from '../hooks/useMeetingFlow.js';

function formatTime(secs: number): string {
  const m = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return `${m}:${s.toString().padStart(2, '0')}`;
}

interface Props {
  summary: SummaryRow;
  meetingId: string;
  encryptedPath: string;
  onReset: () => void;
}

export function SummaryView({ summary, meetingId, encryptedPath, onReset }: Props) {
  const audioRef = useRef<HTMLAudioElement>(null);
  const [audioSrc, setAudioSrc] = useState<string | null>(null);

  useEffect(() => {
    invoke<string>('prepare_playback', { meetingId, encryptedPath })
      .then((tmpPath) => setAudioSrc(convertFileSrc(tmpPath)))
      .catch((e) => console.error('[lumen] prepare_playback failed:', e));
  }, [meetingId, encryptedPath]);

  function seekTo(timeS: number) {
    if (audioRef.current) {
      audioRef.current.currentTime = timeS;
      void audioRef.current.play();
    }
  }

  return (
    <div className="flex w-full max-w-2xl flex-col gap-6 rounded-xl bg-neutral-800 p-6 shadow-xl">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className="text-xl font-bold text-white">{summary.title}</h2>
          <p className="text-xs text-white/40">
            {summary.template} · via {summary.provider}
          </p>
        </div>
        <button
          type="button"
          onClick={onReset}
          className="shrink-0 rounded bg-neutral-700 px-3 py-1 text-xs text-white/60 hover:text-white"
        >
          New Meeting
        </button>
      </div>

      {audioSrc && (
        <audio
          ref={audioRef}
          src={audioSrc}
          controls
          className="w-full rounded"
          style={{ colorScheme: 'dark' }}
        >
          <track kind="captions" />
        </audio>
      )}

      {summary.sections.map((sec) => (
        <section key={sec.title}>
          <h3 className="mb-1 text-sm font-semibold uppercase tracking-widest text-indigo-400">
            {sec.title}
          </h3>
          <p className="text-sm leading-relaxed text-white/80">{sec.content}</p>
        </section>
      ))}

      {summary.actionItems.length > 0 && (
        <section>
          <h3 className="mb-2 text-sm font-semibold uppercase tracking-widest text-indigo-400">
            Action Items
          </h3>
          <ul className="flex flex-col gap-1">
            {summary.actionItems.map((item) => (
              <li key={item} className="flex items-start gap-2 text-sm text-white/80">
                <span className="mt-1 h-1.5 w-1.5 shrink-0 rounded-full bg-indigo-500" />
                {item}
              </li>
            ))}
          </ul>
        </section>
      )}

      {summary.keyTimestamps.length > 0 && (
        <section>
          <h3 className="mb-2 text-sm font-semibold uppercase tracking-widest text-indigo-400">
            Key Moments
          </h3>
          <ul className="flex flex-col gap-1">
            {summary.keyTimestamps.map((ts) => (
              <li key={ts.label}>
                <button
                  type="button"
                  onClick={() => seekTo(ts.timeS)}
                  className="flex items-center gap-3 text-sm text-white/70 hover:text-white"
                >
                  <span className="font-mono text-xs text-indigo-400/80">
                    {formatTime(ts.timeS)}
                  </span>
                  {ts.label}
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
