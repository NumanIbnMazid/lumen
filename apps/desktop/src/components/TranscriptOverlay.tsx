import { useEffect, useMemo, useRef } from 'react';
import { useSpeakers } from '../hooks/useSpeakers.js';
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
  const { segments } = useTranscript(meetingId);
  const { speakerMap } = useSpeakers(meetingId);
  const bottomRef = useRef<HTMLDivElement>(null);

  const sentences = useMemo(() => groupIntoSentences(segments), [segments]);
  const order = useMemo(() => speakerOrder(sentences), [sentences]);

  const sentenceCount = sentences.length;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [sentenceCount]);

  return (
    <div
      className="flex h-screen flex-col select-none overflow-hidden"
      style={{ background: 'linear-gradient(160deg, #0d0d14 0%, #11111d 100%)' }}
    >
      {/* ── Title bar ─────────────────────────────────────────────────── */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-2.5"
        style={{ borderColor: 'rgba(255,255,255,0.07)', cursor: 'default' }}
        data-tauri-drag-region
      >
        <div className="flex items-center gap-2.5">
          {/* Live recording dot */}
          <span className="relative flex h-2 w-2">
            <span className="absolute inset-0 animate-ping rounded-full bg-rose-500 opacity-60" />
            <span className="relative h-2 w-2 rounded-full bg-rose-400" />
          </span>
          <span className="text-[11px] font-semibold uppercase tracking-[0.18em] text-white/40">
            Live Captions
          </span>
        </div>
        <span className="text-[10px] tabular-nums text-white/25">
          {sentences.length > 0
            ? `${sentences.length} ${sentences.length === 1 ? 'line' : 'lines'}`
            : 'Waiting…'}
        </span>
      </div>

      {/* ── Transcript area ───────────────────────────────────────────── */}
      <div className="flex-1 overflow-y-auto px-4 py-3 space-y-1">
        {sentences.length === 0 ? (
          <div className="flex h-full items-center justify-center">
            <p className="text-xs italic text-white/20">Listening for speech…</p>
          </div>
        ) : (
          sentences.map((s, idx) => {
            const color = speakerColor(s.speakerId, order);
            const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
            const isLatest = idx === sentences.length - 1;
            return (
              <div
                key={s.id}
                className={`flex items-start gap-3 rounded-xl px-3 py-2 transition-colors ${
                  isLatest ? 'bg-white/[0.04]' : ''
                }`}
              >
                {/* Timestamp */}
                <span
                  className={`shrink-0 pt-px font-mono text-[10px] tabular-nums leading-5 ${color.label} opacity-60`}
                >
                  {formatTime(s.startMs)}
                </span>

                {/* Text */}
                <p
                  className={`text-[13px] leading-relaxed ${color.text} ${
                    isLatest ? 'opacity-100' : 'opacity-60'
                  }`}
                >
                  <span
                    className={`mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${color.label}`}
                    style={{
                      borderColor: 'rgba(255,255,255,0.35)',
                      background: 'rgba(255,255,255,0.12)',
                    }}
                  >
                    {speakerName}
                  </span>
                  {s.text}
                  {!s.isComplete && (
                    <span className="ml-1 inline-block h-3.5 w-0.5 animate-pulse rounded-full bg-white/50 align-middle" />
                  )}
                </p>
              </div>
            );
          })
        )}
        <div ref={bottomRef} />
      </div>

      {/* ── Subtle bottom gradient fade ───────────────────────────────── */}
      <div
        className="pointer-events-none absolute bottom-0 left-0 right-0 h-10"
        style={{ background: 'linear-gradient(to top, #0d0d14, transparent)' }}
      />
    </div>
  );
}
