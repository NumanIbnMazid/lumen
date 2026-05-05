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
    <div className="glass-strong flex flex-col gap-7 rounded-3xl p-8">
      {/* Header */}
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="mb-2 flex items-center gap-2 text-[10px] font-medium uppercase tracking-[0.2em] text-white/40">
            <span className="rounded-full bg-white/[0.06] px-2 py-0.5">{summary.template}</span>
            <span>·</span>
            <span>{summary.provider}</span>
          </div>
          <h2 className="bg-gradient-to-br from-white to-white/70 bg-clip-text text-2xl font-semibold tracking-tight text-transparent">
            {summary.title}
          </h2>
        </div>
        <button
          type="button"
          onClick={onReset}
          className="glass shrink-0 rounded-full px-4 py-2 text-xs font-medium text-white/70 transition-colors hover:bg-white/[0.08] hover:text-white"
        >
          New meeting
        </button>
      </div>

      {/* Audio player */}
      {audioSrc && (
        <audio
          ref={audioRef}
          src={audioSrc}
          controls
          preload="metadata"
          className="w-full rounded-xl"
          style={{ colorScheme: 'dark' }}
        >
          <track kind="captions" />
        </audio>
      )}

      {/* Sections */}
      {summary.sections.map((sec) => (
        <Section key={sec.title} title={sec.title}>
          <p className="text-sm leading-relaxed text-white/80">{sec.content}</p>
        </Section>
      ))}

      {/* Action items */}
      {summary.actionItems.length > 0 && (
        <Section title="Action items">
          <ul className="flex flex-col gap-2">
            {summary.actionItems.map((item) => (
              <li
                key={item}
                className="flex items-start gap-3 rounded-xl bg-white/[0.02] px-3 py-2 text-sm text-white/85"
              >
                <span className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-gradient-to-br from-indigo-400 to-fuchsia-400" />
                <span>{item}</span>
              </li>
            ))}
          </ul>
        </Section>
      )}

      {/* Key timestamps */}
      {summary.keyTimestamps.length > 0 && (
        <Section title="Key moments">
          <ul className="flex flex-col gap-1">
            {summary.keyTimestamps.map((ts) => (
              <li key={ts.label}>
                <button
                  type="button"
                  onClick={() => seekTo(ts.timeS)}
                  className="group flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/[0.05]"
                >
                  <span className="rounded-md bg-indigo-400/10 px-2 py-0.5 font-mono text-xs text-indigo-300 transition-colors group-hover:bg-indigo-400/20">
                    {formatTime(ts.timeS)}
                  </span>
                  <span className="flex-1 text-white/80 group-hover:text-white">{ts.label}</span>
                  <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    className="h-3.5 w-3.5 text-white/30 transition-colors group-hover:text-indigo-300"
                    aria-hidden="true"
                  >
                    <path
                      d="M5.25 5.653c0-.856.917-1.398 1.667-.986l11.54 6.348a1.125 1.125 0 010 1.971l-11.54 6.347a1.125 1.125 0 01-1.667-.985V5.653z"
                      stroke="currentColor"
                      strokeWidth="1.5"
                      fill="currentColor"
                      fillOpacity="0.2"
                    />
                  </svg>
                </button>
              </li>
            ))}
          </ul>
        </Section>
      )}
    </div>
  );
}

function Section({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <section>
      <h3 className="mb-3 text-xs font-semibold uppercase tracking-[0.18em] text-indigo-300/90">
        {title}
      </h3>
      {children}
    </section>
  );
}
