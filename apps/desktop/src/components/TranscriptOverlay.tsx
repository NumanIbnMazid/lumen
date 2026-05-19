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
  // Overlay window only exists during an active recording, so the polling
  // safety net should run fast (500ms) to recover from any dropped events.
  const { finalSegments, partialSegment } = useTranscript(meetingId, { isActive: true });
  const { speakerMap } = useSpeakers(meetingId);
  const bottomRef = useRef<HTMLDivElement>(null);

  // Memoise the heavy group on the stable finals reference; partial updates
  // (~3×/sec) used to re-run `groupIntoSentences` over the full transcript
  // and were the dominant frontend cost on long meetings. Append the partial
  // as a single sentence on top with O(1) work.
  const finalSentences = useMemo(() => groupIntoSentences(finalSegments), [finalSegments]);
  const sentences = useMemo(() => {
    if (!partialSegment) return finalSentences;
    const text = partialSegment.text.trim();
    if (!text) return finalSentences;
    let inherited = partialSegment.speaker_id ?? partialSegment.speakerId ?? null;
    if (!inherited) {
      for (let i = finalSentences.length - 1; i >= 0; i--) {
        const sid = finalSentences[i]?.speakerId ?? null;
        if (sid) {
          inherited = sid;
          break;
        }
      }
    }
    const startMs = Number(partialSegment.start_ms ?? partialSegment.startMs ?? 0);
    const endMs = Number(partialSegment.end_ms ?? partialSegment.endMs ?? startMs);
    return [
      ...finalSentences,
      {
        id: partialSegment.id,
        speakerId: inherited,
        startMs: Number.isFinite(startMs) ? startMs : 0,
        endMs: Number.isFinite(endMs) ? endMs : startMs,
        text,
        speakerUpdatedAt: partialSegment.speaker_updated_at ?? null,
        speakerUpdateReason: partialSegment.speaker_update_reason ?? null,
        isComplete: false,
      },
    ];
  }, [finalSentences, partialSegment]);
  const order = useMemo(() => speakerOrder(finalSentences), [finalSentences]);

  const sentenceCount = sentences.length;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [sentenceCount]);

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
      <div className="flex-1 overflow-y-auto px-4 py-3 space-y-1">
        {sentences.length === 0 ? (
          <div className="flex h-full items-center justify-center">
            <p className="text-xs italic" style={{ color: 'var(--lumen-text-muted)' }}>
              Listening for speech…
            </p>
          </div>
        ) : (
          sentences.map((s, idx) => {
            const color = speakerColor(s.speakerId, order);
            const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
            const isLatest = idx === sentences.length - 1;
            return (
              <div
                key={s.id}
                className="flex items-start gap-3 rounded-xl px-3 py-2 transition-colors"
                style={isLatest ? { backgroundColor: 'var(--lumen-hover-surface)' } : undefined}
              >
                {/* Timestamp */}
                <span
                  className="shrink-0 pt-px font-mono text-[10px] tabular-nums leading-5 opacity-75"
                  style={color.labelStyle}
                >
                  {formatTime(s.startMs)}
                </span>

                {/* Text */}
                <p
                  className={`text-[13px] leading-relaxed ${
                    isLatest ? 'opacity-100' : 'opacity-75'
                  }`}
                  style={color.lineStyle}
                >
                  <span
                    className="mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
                    style={{
                      borderColor: 'var(--lumen-glass-border-strong)',
                      background: 'var(--lumen-glass-fill-strong)',
                      ...color.labelStyle,
                    }}
                  >
                    {speakerName}
                  </span>
                  {s.text}
                  {!s.isComplete && (
                    <span
                      className="ml-1 inline-block h-3.5 w-0.5 animate-pulse rounded-full align-middle"
                      style={{ background: 'var(--lumen-text-muted)' }}
                    />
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
