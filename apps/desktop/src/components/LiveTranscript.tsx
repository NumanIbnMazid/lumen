import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useTranscript } from '../hooks/useTranscript.js';
import { groupIntoSentences, speakerColor, speakerOrder } from '../lib/transcript.js';

interface Props {
  meetingId: string | null;
  onSeek?: (ms: number) => void;
  activeMs?: number | null;
  enableSpeakerActions?: boolean;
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

export function LiveTranscript({
  meetingId,
  onSeek,
  activeMs = null,
  enableSpeakerActions = false,
}: Props) {
  const { segments } = useTranscript(meetingId);
  const { speakers, speakerMap, speakerStatusMap } = useSpeakers(meetingId);
  const [atBottom, setAtBottom] = useState(true);
  const [editingSentenceId, setEditingSentenceId] = useState<string | null>(null);
  const [targetSpeakerId, setTargetSpeakerId] = useState('');
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const activeLineRef = useRef<HTMLDivElement>(null);
  const didInitialPlaybackAlignRef = useRef(false);
  const lastAutoCenteredSentenceRef = useRef<string | null>(null);
  const autoScrollUntilRef = useRef(0);

  useEffect(() => {
    void activeMs;
    didInitialPlaybackAlignRef.current = false;
    lastAutoCenteredSentenceRef.current = null;
  }, [activeMs]);

  const sentences = useMemo(() => groupIntoSentences(segments), [segments]);
  const order = useMemo(() => speakerOrder(sentences), [sentences]);

  const liveTailKey =
    sentences.length > 0
      ? `${sentences[sentences.length - 1]?.id}:${sentences[sentences.length - 1]?.text.length ?? 0}`
      : 'empty';
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    if (activeMs !== null) return;
    if (atBottom) {
      autoScrollUntilRef.current = Date.now() + 420;
      bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
      setTimeout(() => {
        const el = scrollRef.current;
        if (!el) return;
        const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
        setAtBottom(distFromBottom <= 72);
      }, 430);
    }
  }, [liveTailKey, atBottom, activeMs]);

  useEffect(() => {
    if (activeMs === null || didInitialPlaybackAlignRef.current) return;
    if (!sentences.length) return;

    const timer = setTimeout(() => {
      if (activeLineRef.current) {
        activeLineRef.current.scrollIntoView({ behavior: 'smooth', block: 'center' });
        setAtBottom(false);
      }
      didInitialPlaybackAlignRef.current = true;
    }, 0);

    return () => clearTimeout(timer);
  }, [activeMs, sentences]);

  useEffect(() => {
    if (activeMs === null) return;
    if (!sentences.length) return;

    const activeSentence = sentences.find(
      (s) => activeMs >= s.startMs && activeMs <= Math.max(s.endMs, s.startMs + 1)
    );
    if (!activeSentence) return;
    if (lastAutoCenteredSentenceRef.current === activeSentence.id) return;

    lastAutoCenteredSentenceRef.current = activeSentence.id;
    autoScrollUntilRef.current = Date.now() + 300;
    activeLineRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }, [activeMs, sentences]);

  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    if (Date.now() < autoScrollUntilRef.current) return;
    const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    // Hysteresis prevents flicker when the user is near the bottom boundary.
    setAtBottom((prev) => {
      if (distFromBottom <= 12) return true;
      if (distFromBottom >= 72) return false;
      return prev;
    });
  }, []);

  const scrollToBottom = useCallback(() => {
    autoScrollUntilRef.current = Date.now() + 450;
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
    setAtBottom(true);
    setTimeout(() => {
      const el = scrollRef.current;
      if (!el) return;
      const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
      setAtBottom(distFromBottom <= 72);
    }, 480);
  }, []);

  return (
    <div className="glass flex h-[56vh] min-h-[320px] max-h-[560px] flex-col overflow-hidden rounded-3xl">
      <div
        className="flex items-center justify-between border-b px-5 py-3"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
      >
        <div
          className="flex items-center gap-2 text-[10px] font-medium uppercase tracking-[0.2em]"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          <span className="relative flex h-1.5 w-1.5">
            <span className="absolute inset-0 animate-ping rounded-full bg-emerald-400 opacity-75" />
            <span className="relative h-1.5 w-1.5 rounded-full bg-emerald-400" />
          </span>
          Transcript
        </div>
        {sentences.length > 0 && (
          <span className="text-[10px] tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
            {sentences.length} {sentences.length === 1 ? 'sentence' : 'sentences'}
          </span>
        )}
      </div>

      <div className="relative flex-1 overflow-hidden">
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          className="h-full space-y-3 overflow-y-auto px-5 py-4 pb-16"
        >
          {sentences.length === 0 ? (
            <p className="text-center text-xs italic" style={{ color: 'var(--lumen-text-muted)' }}>
              Listening… first words appear after ~2 seconds of speech.
            </p>
          ) : (
            sentences.map((s, idx) => {
              const color = speakerColor(s.speakerId, order);
              const isActive =
                activeMs !== null &&
                activeMs >= s.startMs &&
                activeMs <= Math.max(s.endMs, s.startMs + 1);
              const isLatest = idx === sentences.length - 1;
              const isSpeakingNow = isActive || (activeMs === null && !s.isComplete && isLatest);
              const textClass = `text-sm ${color.text} ${s.isComplete ? '' : 'opacity-90'} ${isActive ? 'font-semibold' : ''} ${isSpeakingNow ? 'transcript-active' : ''}`;
              const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
              const speakerStatus = s.speakerId
                ? speakerStatusMap.get(s.speakerId) || 'unknown'
                : 'unknown';
              const speakerMetaTitle = buildSpeakerMetaTitle(
                speakerStatus,
                s.speakerUpdateReason,
                s.speakerUpdatedAt,
                enableSpeakerActions
              );
              const canEdit = enableSpeakerActions && !!meetingId;
              return (
                <div
                  key={s.id}
                  className="flex gap-3 leading-relaxed"
                  ref={isActive ? activeLineRef : null}
                >
                  {onSeek ? (
                    <>
                      <button
                        type="button"
                        onClick={() => onSeek(s.startMs)}
                        className={`shrink-0 pt-1 font-mono text-[10px] tabular-nums ${color.label} hover:underline`}
                        title="Seek playback to this time"
                      >
                        {formatTime(s.startMs)}
                      </button>
                      <button
                        type="button"
                        onClick={() => onSeek(s.startMs)}
                        className={`text-left ${textClass}`}
                        title="Seek playback to this segment"
                      >
                        {canEdit ? (
                          <button
                            type="button"
                            className={`mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${color.label} hover:bg-white/[0.16]`}
                            style={{
                              borderColor: 'var(--lumen-glass-border-strong)',
                              background: 'var(--lumen-glass-fill-strong)',
                            }}
                            onClick={(e) => {
                              e.stopPropagation();
                              setEditingSentenceId(s.id);
                              setTargetSpeakerId(s.speakerId ?? '');
                            }}
                            title={speakerMetaTitle}
                          >
                            {speakerName}
                          </button>
                        ) : (
                          <span
                            className={`mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${color.label}`}
                            style={{
                              borderColor: 'var(--lumen-glass-border-strong)',
                              background: 'var(--lumen-glass-fill-strong)',
                            }}
                            title={speakerMetaTitle}
                          >
                            {speakerName}
                          </span>
                        )}
                        {s.text}
                        {!s.isComplete && (
                          <span
                            className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
                            style={{ background: 'var(--lumen-text-muted)' }}
                          />
                        )}
                      </button>
                    </>
                  ) : (
                    <>
                      <span
                        className={`shrink-0 pt-1 font-mono text-[10px] tabular-nums ${color.label}`}
                      >
                        {formatTime(s.startMs)}
                      </span>
                      <p className={textClass}>
                        <span
                          className={`mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${color.label}`}
                          style={{
                            borderColor: 'var(--lumen-glass-border-strong)',
                            background: 'var(--lumen-glass-fill-strong)',
                          }}
                          title={speakerMetaTitle}
                        >
                          {speakerName}
                        </span>
                        {s.text}
                        {!s.isComplete && (
                          <span
                            className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
                            style={{ background: 'var(--lumen-text-muted)' }}
                          />
                        )}
                      </p>
                    </>
                  )}
                  {canEdit && editingSentenceId === s.id && (
                    <div className="ml-14 mt-1 flex items-center gap-2">
                      <select
                        value={targetSpeakerId}
                        onChange={(e) => setTargetSpeakerId(e.target.value)}
                        className="glass-input rounded px-2 py-1 text-xs"
                        style={{ color: 'var(--lumen-text-primary)' }}
                      >
                        <option value="">Unassigned</option>
                        {speakers.map((sp) => (
                          <option key={sp.id} value={sp.id}>
                            {sp.name?.trim() || sp.label}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        className="rounded px-2 py-1 text-xs hover:bg-white/[0.08]"
                        style={{ color: 'var(--lumen-text-secondary)' }}
                        onClick={() => {
                          if (!meetingId) return;
                          void invoke('assign_sentence_speaker', {
                            meeting_id: meetingId,
                            meetingId,
                            start_ms: s.startMs,
                            startMs: s.startMs,
                            end_ms: s.endMs,
                            endMs: s.endMs,
                            speaker_id: targetSpeakerId || null,
                            speakerId: targetSpeakerId || null,
                          }).catch(() => {});
                          setEditingSentenceId(null);
                        }}
                      >
                        Apply
                      </button>
                      <button
                        type="button"
                        className="rounded px-2 py-1 text-xs hover:bg-white/[0.08]"
                        style={{ color: 'var(--lumen-text-muted)' }}
                        onClick={() => setEditingSentenceId(null)}
                      >
                        Cancel
                      </button>
                    </div>
                  )}
                </div>
              );
            })
          )}
          <div ref={bottomRef} />
        </div>
        {!atBottom && (
          <button
            type="button"
            onClick={scrollToBottom}
            className="absolute bottom-3 left-1/2 flex -translate-x-1/2 items-center gap-1.5 rounded-full px-3 py-1.5 text-[11px] font-medium shadow-lg transition-all hover:scale-105 active:scale-95"
            style={{
              background: 'var(--lumen-glass-fill-strong)',
              border: '1px solid var(--lumen-glass-border-strong)',
              color: 'var(--lumen-text-secondary)',
              backdropFilter: 'blur(12px)',
              WebkitBackdropFilter: 'blur(12px)',
            }}
          >
            <svg className="h-3 w-3" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M10 3a.75.75 0 0 1 .75.75v10.638l3.96-4.158a.75.75 0 1 1 1.08 1.04l-5.25 5.5a.75.75 0 0 1-1.08 0l-5.25-5.5a.75.75 0 1 1 1.08-1.04l3.96 4.158V3.75A.75.75 0 0 1 10 3Z"
                clipRule="evenodd"
              />
            </svg>
            Jump to bottom
          </button>
        )}
      </div>
    </div>
  );
}

function buildSpeakerMetaTitle(
  status: 'auto' | 'manual' | 'unknown',
  reason: string | null,
  updatedAt: number | null,
  editable: boolean
): string {
  const statusText =
    status === 'auto' ? 'Match: Auto' : status === 'manual' ? 'Match: Manual' : 'Match: Unknown';
  void reason;
  const updatedText = updatedAt ? `Updated: ${new Date(updatedAt).toLocaleString()}` : null;
  const actionText = editable ? 'Click speaker name to change assignment' : null;
  return [statusText, updatedText, actionText].filter(Boolean).join('\n');
}
