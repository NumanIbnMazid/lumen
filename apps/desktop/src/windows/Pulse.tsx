import { invoke } from '@tauri-apps/api/core';

import { LogicalSize } from '@tauri-apps/api/dpi';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  type WheelEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { flushSync } from 'react-dom';
import { useRecording } from '../hooks/useRecording.js';
import { useSettings } from '../hooks/useSettings.js';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useTranscript } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  SMOOTH_JUMP_SUPPRESS_MS,
  distanceFromBottom,
  scheduleInstantScrollToBottom,
} from '../lib/liveTranscriptScroll.js';
import { groupIntoSentences, speakerColor, speakerOrder } from '../lib/transcript.js';
import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
} from '../lib/transcriptionLanguageOptions.js';

const WAVE_BARS = 40;
/** Full chrome + expanded transcript panel (fixed — panel uses flex-1). */
const BOTH_VISIBLE_H = 670;
/** Compact upper area + expanded transcript panel (approx.; compact chrome includes timer row). */
const COMPACT_WITH_TRANSCRIPT_H = 590;
const WINDOW_W = 440;
/**
 * Min window height when transcript is collapsed and full recording chrome is shown — guards low
 * layout reads. Align with `open_pulse_window` inner height in `recording.rs` (first paint).
 */
const PULSE_COLLAPSED_FLOOR_FULL_CHROME_H = 350;
/** Min height when transcript collapsed + compact chrome — keep in sync with `resize_pulse_window` min (Rust). */
const PULSE_COLLAPSED_FLOOR_COMPACT_H = 180;
/** Shrink OS window before measuring compact chrome — avoids shell laying out to the old tall webview. */
const PULSE_COMPACT_PRIMING_H = 292;
/** If compact UI still measures taller than this after priming, prime again (shell was stuck). */
const PULSE_COMPACT_STUCK_THRESHOLD_H = 400;

/** Prefer summing direct children — shell `getBoundingClientRect` can match the webview while it’s still tall. */
function collapsedShellContentHeight(shell: HTMLElement): number {
  let n = 0;
  for (let i = 0; i < shell.children.length; i++) {
    n += (shell.children[i] as HTMLElement).offsetHeight;
  }
  return Math.ceil(n);
}

function pulseExpandedWindowHeight(fullRecordingChrome: boolean): number {
  return fullRecordingChrome ? BOTH_VISIBLE_H : COMPACT_WITH_TRANSCRIPT_H;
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

export function Pulse() {
  const {
    status,
    elapsedMs,
    audioLevel,
    pause,
    resume,
    stop,
    error,
    dismissError,
    transcriptionBackend,
  } = useRecording();
  const { settings, save, saving } = useSettings();
  const [muted, setMuted] = useState(false);
  const [bars, setBars] = useState<number[]>(Array(WAVE_BARS).fill(0));
  const [showTranscript, setShowTranscript] = useState(false);
  /** Full header / waveform / capture summary vs compact (transport + system-audio only). */
  const [showRecordingChrome, setShowRecordingChrome] = useState(true);
  const [atBottom, setAtBottom] = useState(true);
  const hasSeenActiveRef = useRef(false);
  /** While `Date.now() < value`, ignore transcript `onScroll` (programmatic scroll noise). */
  const suppressScrollHandlerUntilRef = useRef(0);
  const transcriptScrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const shellRef = useRef<HTMLDivElement>(null);

  // Pulse is preloaded hidden at app startup with no meetingId, then the main
  // process emits `pulse-set-meeting-id` when a recording actually starts so
  // this window binds to the right session. Initial URL param is kept as a
  // fallback for the on-demand build path (preload failure).
  const initialMeetingId = useMemo(
    () => new URLSearchParams(window.location.search).get('meetingId'),
    []
  );
  const [meetingId, setMeetingId] = useState<string | null>(initialMeetingId);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    listen<string>('pulse-set-meeting-id', ({ payload }) => {
      if (cancelled) return;
      const next = (payload ?? '').trim() || null;
      setMeetingId((prev) => (prev === next ? prev : next));
      // A new session starting on the preloaded shell: clear the "we have
      // seen an active recording" latch so the stop-cleanup effect does not
      // immediately hide this window.
      hasSeenActiveRef.current = false;
      setMuted(false);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // Pulse is preloaded across sessions — keep mute UI aligned with the Rust recorder.
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    void listen<{ muted: boolean }>('recording-state', ({ payload }) => {
      if (!cancelled) setMuted(payload.muted);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (status !== 'recording' && status !== 'paused') return;
    void invoke<boolean>('is_recording_muted')
      .then((m) => setMuted(m))
      .catch(() => setMuted(false));
  }, [status]);

  // Always subscribe to transcript events so segments accumulate even when
  // the panel is hidden — no missed events when the user opens the panel.
  // Pulse only opens during an active recording, so the polling can run fast.
  const { finalSegments, partialSegment } = useTranscript(meetingId, { isActive: true });
  const { speakerMap } = useSpeakers(meetingId);
  // Memoise the heavy group on the stable finals reference; partials append
  // as a single O(1) sentence on top. See LiveTranscript for the full
  // rationale — same hot path.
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

  const expandedWindowHeight = useMemo(
    () => pulseExpandedWindowHeight(showRecordingChrome),
    [showRecordingChrome]
  );

  /** Serialized so overlapping invokes (expand transcript vs collapse) finish in order — last wins. */
  const resizeChainRef = useRef(Promise.resolve());

  const minimizeAndFocusMain = useCallback(async () => {
    let mOk = true;
    let fOk = true;
    try {
      await invoke<void>('minimize_pulse_window');
    } catch {
      mOk = false;
    }
    try {
      await invoke<void>('focus_main_window');
    } catch {
      fOk = false;
    }
    if (!mOk || !fOk) {
      try {
        await getCurrentWindow().minimize();
      } catch {
        /* ignore */
      }
    }
  }, []);

  const applyPulseSize = useCallback(async (height: number) => {
    resizeChainRef.current = resizeChainRef.current.then(async () => {
      try {
        await invoke('resize_pulse_window', { width: WINDOW_W, height });
      } catch (err) {
        console.warn('[pulse] resize_pulse_window failed', err);
        try {
          const win = getCurrentWindow();
          await win.setMinSize(new LogicalSize(400, PULSE_COLLAPSED_FLOOR_COMPACT_H));
          await win.setSize(new LogicalSize(WINDOW_W, height));
        } catch (fallback) {
          console.warn('[pulse] fallback window.resize failed', fallback);
        }
      }
    });
    return resizeChainRef.current;
  }, []);

  // Transcript expanded: fixed heights so the scroll panel’s flex-1 region is predictable.
  useEffect(() => {
    if (!showTranscript) return;
    let cancelled = false;
    const run = async () => {
      await applyPulseSize(expandedWindowHeight);
      await new Promise<void>((r) => requestAnimationFrame(() => r()));
      if (!cancelled) await applyPulseSize(expandedWindowHeight);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [showTranscript, expandedWindowHeight, applyPulseSize]);

  // Transcript collapsed: keep native window height matched to the shell (errors / settings can reflow).
  useLayoutEffect(() => {
    if (showTranscript) return;
    const el = shellRef.current;
    if (!el) return;
    const sync = () => {
      void el.offsetHeight;
      const h = collapsedShellContentHeight(el);
      if (h < 120) return;
      const floor = showRecordingChrome
        ? PULSE_COLLAPSED_FLOOR_FULL_CHROME_H
        : PULSE_COLLAPSED_FLOOR_COMPACT_H;
      // Compact chrome while the webview is still tall often measures as the old height; prime down first.
      if (!showRecordingChrome && !showTranscript && h > PULSE_COMPACT_STUCK_THRESHOLD_H) {
        void applyPulseSize(PULSE_COMPACT_PRIMING_H);
        requestAnimationFrame(() => requestAnimationFrame(() => sync()));
        return;
      }
      void applyPulseSize(Math.max(floor, h));
    };
    requestAnimationFrame(() => requestAnimationFrame(sync));
    const ro = new ResizeObserver(() => requestAnimationFrame(() => requestAnimationFrame(sync)));
    ro.observe(el);
    return () => ro.disconnect();
  }, [showTranscript, showRecordingChrome, applyPulseSize]);

  const resizeThen = useCallback(
    async (
      next: { showRecordingChrome: boolean; showTranscript: boolean },
      applyState: () => void
    ) => {
      if (next.showTranscript) {
        await applyPulseSize(pulseExpandedWindowHeight(next.showRecordingChrome));
      }
      flushSync(() => {
        applyState();
      });
      if (!next.showTranscript) {
        if (!next.showRecordingChrome) {
          await applyPulseSize(PULSE_COMPACT_PRIMING_H);
        }
        await new Promise<void>((r) =>
          requestAnimationFrame(() => requestAnimationFrame(() => r()))
        );
        const el = shellRef.current;
        if (!el) return;
        void el.offsetHeight;
        let h = collapsedShellContentHeight(el);
        if (!next.showRecordingChrome && h > PULSE_COMPACT_STUCK_THRESHOLD_H) {
          await applyPulseSize(PULSE_COMPACT_PRIMING_H);
          await new Promise<void>((r) =>
            requestAnimationFrame(() => requestAnimationFrame(() => r()))
          );
          void el.offsetHeight;
          h = collapsedShellContentHeight(el);
        }
        if (h < 120) return;
        const floor = next.showRecordingChrome
          ? PULSE_COLLAPSED_FLOOR_FULL_CHROME_H
          : PULSE_COLLAPSED_FLOOR_COMPACT_H;
        await applyPulseSize(Math.max(floor, h));
      }
    },
    [applyPulseSize]
  );

  // Accumulate waveform history
  useEffect(() => {
    setBars((prev) => {
      // Keep heartbeat/waveform truthful to incoming audio activity.
      // Mute should affect output/capture behavior, not hide live signal motion.
      const level = Math.min(1, audioLevel * 3);
      return [...prev.slice(1), level];
    });
  }, [audioLevel]);

  // Auto-hide once recording finishes (but not on initial idle mount). We hide
  // rather than close so the preloaded webview survives for the next session;
  // re-creating the WebView2 on demand was the source of the Windows blank-
  // shell hang.
  useEffect(() => {
    if (status === 'recording' || status === 'paused') hasSeenActiveRef.current = true;
    if (hasSeenActiveRef.current && (status === 'stopped' || status === 'idle')) {
      void invoke<void>('hide_pulse_window').catch(() => {});
    }
  }, [status]);

  // Hide orphaned Pulse window: if recording-stopped fires but we never saw
  // an active recording, this window was left visible from a previous failed
  // session. Hide instead of close to keep the preload around.
  useEffect(() => {
    let unlistenFn: (() => void) | null = null;
    listen<string>('recording-stopped', () => {
      if (!hasSeenActiveRef.current) void invoke<void>('hide_pulse_window').catch(() => {});
    }).then((fn) => {
      unlistenFn = fn;
    });
    return () => {
      unlistenFn?.();
    };
  }, []);

  // Auto-scroll to bottom only when already at bottom
  const liveTailKey =
    sentences.length > 0
      ? `${sentences[sentences.length - 1]?.id}:${sentences[sentences.length - 1]?.text.length ?? 0}`
      : 'empty';
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    if (!atBottom || !showTranscript) return;
    scheduleInstantScrollToBottom(transcriptScrollRef.current, suppressScrollHandlerUntilRef);
  }, [liveTailKey, atBottom, showTranscript]);

  // Window/panel height changes (resize, show controls) move the scroll viewport without user intent;
  // re-pin when we were following the live tail.
  // biome-ignore lint/correctness/useExhaustiveDependencies: only re-pin on layout height changes
  useEffect(() => {
    if (!atBottom || !showTranscript) return;
    scheduleInstantScrollToBottom(transcriptScrollRef.current, suppressScrollHandlerUntilRef);
  }, [expandedWindowHeight, atBottom, showTranscript]);

  const handleScroll = useCallback(() => {
    const el = transcriptScrollRef.current;
    if (!el) return;
    if (Date.now() < suppressScrollHandlerUntilRef.current) return;
    const dist = distanceFromBottom(el);
    setAtBottom((prev) => {
      if (dist <= 8) return true;
      if (dist >= 96) return false;
      return prev;
    });
  }, []);

  const scrollToBottom = useCallback(() => {
    suppressScrollHandlerUntilRef.current = Date.now() + SMOOTH_JUMP_SUPPRESS_MS;
    setAtBottom(true);
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, []);

  const handleTranscriptWheel = useCallback((e: WheelEvent<HTMLDivElement>) => {
    if (Date.now() < suppressScrollHandlerUntilRef.current) return;
    if (Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
    if (e.deltaY >= 0) return;
    const el = transcriptScrollRef.current;
    if (!el) return;
    if (distanceFromBottom(el) > 24) setAtBottom(false);
  }, []);

  const mins = Math.floor(elapsedMs / 60000)
    .toString()
    .padStart(2, '0');
  const secs = Math.floor((elapsedMs % 60000) / 1000)
    .toString()
    .padStart(2, '0');

  const isPaused = status === 'paused';
  const isStopping = status === 'stopping';
  const isIdle = status === 'idle';
  const pulseBackend = transcriptionBackend;
  const transcriptionBackendLabel =
    pulseBackend === 'voxtral'
      ? 'Voxtral'
      : pulseBackend === 'speechmatics'
        ? 'Speechmatics'
        : pulseBackend === 'assemblyai'
          ? 'AssemblyAI'
          : '—';

  const spokenLanguageLabel = useMemo(() => {
    const v = settings?.transcriptionLanguage ?? 'auto';
    return TRANSCRIPTION_LANGUAGE_OPTIONS.find((o) => o.value === v)?.label ?? v;
  }, [settings?.transcriptionLanguage]);

  const micSummary = settings?.micDevice?.trim() ? settings.micDevice : 'System default';

  const liveSession = status === 'recording' || status === 'paused';

  const setCaptureSystemAudio = async (enabled: boolean) => {
    if (!settings) return;
    const prev = settings.captureSystemAudio;
    const next = { ...settings, captureSystemAudio: enabled };
    await save(next);
    if (enabled !== prev && liveSession) {
      await invokeWithFeedback<void>('set_capture_system_audio_live', { enabled });
    }
  };

  const toggleMute = async () => {
    const next = !muted;
    setMuted(next);
    await invokeWithFeedback<void>('mute_audio', { muted: next });
  };

  return (
    <div
      ref={shellRef}
      className={`pulse-shell-bg flex min-h-0 w-full flex-col overflow-hidden select-none self-start ${showTranscript ? 'h-full' : 'h-fit'}`}
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <>
        {showRecordingChrome ? (
          <div className="shrink-0">
            {/* ── Header: status dot + label + timer + close ── */}
            <div className="flex items-center justify-between px-5 py-3">
              <div className="flex flex-col gap-1">
                <div className="flex items-center gap-2.5">
                  <StatusDot
                    status={
                      isStopping ? 'stopping' : isIdle ? 'idle' : isPaused ? 'paused' : 'recording'
                    }
                  />
                  <span className="text-sm font-semibold tracking-tight">
                    {isStopping ? 'Stopping…' : isIdle ? 'Idle' : isPaused ? 'Paused' : 'Recording'}
                  </span>
                </div>
                <span
                  className="w-fit rounded-md px-2 py-0.5 text-[10px] font-medium uppercase tracking-[0.16em]"
                  style={{
                    background: 'var(--lumen-glass-fill-strong)',
                    border: '1px solid var(--lumen-glass-border)',
                    color: 'var(--lumen-text-tertiary)',
                  }}
                >
                  {transcriptionBackendLabel}
                </span>
              </div>
              <div className="flex items-center gap-3">
                <span
                  className="font-mono text-[22px] font-semibold tabular-nums leading-none"
                  style={{
                    color:
                      isStopping || isIdle
                        ? 'var(--lumen-text-muted)'
                        : 'var(--lumen-text-primary)',
                  }}
                >
                  {mins}:{secs}
                </span>
                <button
                  type="button"
                  onClick={() => void minimizeAndFocusMain()}
                  aria-label="Minimize"
                  className="lumen-interactive-hover flex h-6 w-6 items-center justify-center rounded-md"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  <svg
                    viewBox="0 0 16 16"
                    fill="currentColor"
                    className="h-3.5 w-3.5"
                    aria-hidden="true"
                  >
                    <path d="M3.72 3.72a.75.75 0 0 1 1.06 0L8 6.94l3.22-3.22a.75.75 0 1 1 1.06 1.06L9.06 8l3.22 3.22a.75.75 0 1 1-1.06 1.06L8 9.06l-3.22 3.22a.75.75 0 0 1-1.06-1.06L6.94 8 3.72 4.78a.75.75 0 0 1 0-1.06z" />
                  </svg>
                </button>
              </div>
            </div>

            {/* ── Waveform ── */}
            <div className="px-5 pb-3">
              <div
                className="flex items-end gap-[2px] h-14 w-full rounded-xl px-2 py-1.5"
                style={{
                  background: 'var(--lumen-glass-fill)',
                  border: '1px solid var(--lumen-glass-border)',
                }}
              >
                {bars.map((bar, i) => (
                  <div
                    // biome-ignore lint/suspicious/noArrayIndexKey: fixed-length decorative bars
                    key={i}
                    className="flex-1 rounded-sm transition-[height] duration-75"
                    style={{
                      height: `${Math.max(6, bar * 92)}%`,
                      opacity: 0.2 + (i / WAVE_BARS) * 0.8,
                      background: muted
                        ? 'var(--lumen-text-muted)'
                        : isPaused
                          ? 'var(--lumen-text-tertiary)'
                          : isStopping || isIdle
                            ? 'var(--lumen-text-muted)'
                            : 'linear-gradient(to top, #6366f1, #a855f7, #d946ef)',
                    }}
                  />
                ))}
              </div>
            </div>

            {error && (
              <div className="px-5 pb-3">
                <div
                  className="flex items-start gap-2 rounded-lg px-3 py-2 text-xs"
                  style={{
                    background: 'rgb(244 63 94 / 0.1)',
                    border: '1px solid rgb(244 63 94 / 0.25)',
                    color: 'rgb(251 113 133)',
                  }}
                >
                  <span className="flex-1 leading-relaxed">{error}</span>
                  <button
                    type="button"
                    onClick={dismissError}
                    className="shrink-0 opacity-70 hover:opacity-100 transition-opacity"
                    aria-label="Dismiss transcription error"
                  >
                    ✕
                  </button>
                </div>
              </div>
            )}

            {/* ── Divider ── */}
            <div className="mx-5 mb-3 h-px" style={{ background: 'var(--lumen-glass-border)' }} />

            {/* ── Controls ── */}
            <div className="flex items-center gap-2 px-5 pb-2">
              <CtrlButton
                onClick={() => void toggleMute()}
                ariaLabel={muted ? 'Unmute' : 'Mute'}
                active={muted}
                disabled={isStopping}
              >
                {muted ? <MutedIcon /> : <MicIcon />}
                <span>{muted ? 'Unmute' : 'Mute'}</span>
              </CtrlButton>

              <CtrlButton
                onClick={() => void (isPaused ? resume() : pause())}
                ariaLabel={isPaused ? 'Resume' : 'Pause'}
                disabled={isStopping || isIdle}
              >
                {isPaused ? <PlayIcon /> : <PauseIcon />}
                <span>{isPaused ? 'Resume' : 'Pause'}</span>
              </CtrlButton>

              <div className="flex-1" />

              <CtrlButton
                onClick={() =>
                  void (isIdle ? invoke<void>('hide_pulse_window').catch(() => {}) : stop())
                }
                ariaLabel={isIdle ? 'Close window' : 'Stop recording'}
                danger={!isIdle}
                disabled={isStopping}
              >
                {isIdle ? <CloseIcon /> : <StopIcon />}
                <span>{isIdle ? 'Close' : 'Stop'}</span>
              </CtrlButton>
            </div>

            {/* Saved prefs from the sidebar (system audio may change mid-session) */}
            <div
              className="mx-5 mb-2 rounded-lg px-3 py-2 space-y-1"
              style={{
                background: 'var(--lumen-glass-fill)',
                border: '1px solid var(--lumen-glass-border)',
              }}
            >
              <p
                className="text-[9px] font-semibold uppercase tracking-[0.14em]"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                Capture settings
              </p>
              <dl className="space-y-0.5 text-[11px] leading-snug">
                <div className="flex justify-between gap-x-3">
                  <dt style={{ color: 'var(--lumen-text-muted)' }} className="shrink-0">
                    Input
                  </dt>
                  <dd
                    className="min-w-0 text-right font-medium truncate"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    title={micSummary}
                  >
                    {micSummary}
                  </dd>
                </div>
                <div className="flex justify-between gap-x-3">
                  <dt style={{ color: 'var(--lumen-text-muted)' }} className="shrink-0">
                    Language
                  </dt>
                  <dd
                    className="min-w-0 text-right font-medium truncate"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    title={spokenLanguageLabel}
                  >
                    {spokenLanguageLabel}
                  </dd>
                </div>
                <div className="flex items-center justify-between gap-x-3 pt-0.5">
                  <dt style={{ color: 'var(--lumen-text-muted)' }} className="shrink-0 text-[11px]">
                    System audio
                  </dt>
                  <dd className="m-0">
                    <input
                      type="checkbox"
                      checked={settings?.captureSystemAudio ?? false}
                      onChange={(e) => void setCaptureSystemAudio(e.target.checked)}
                      disabled={!settings || saving}
                      className="h-4 w-4 cursor-pointer accent-indigo-400 disabled:cursor-not-allowed disabled:opacity-40"
                      aria-label="Capture system audio"
                    />
                  </dd>
                </div>
              </dl>
              {(settings?.transcriptionLanguage ?? 'auto').toLowerCase() === 'auto' ? (
                <p
                  className="mt-1.5 text-[9px] leading-snug"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  {TRANSCRIPTION_LANGUAGE_AUTO_HINT}
                </p>
              ) : null}
            </div>
          </div>
        ) : (
          <div className="shrink-0 border-b" style={{ borderColor: 'var(--lumen-glass-border)' }}>
            {/* Status + elapsed time (same info as full chrome header) */}
            <div className="flex items-center justify-between gap-3 px-5 pt-3 pb-2">
              <div className="flex min-w-0 items-center gap-2">
                <StatusDot
                  status={
                    isStopping ? 'stopping' : isIdle ? 'idle' : isPaused ? 'paused' : 'recording'
                  }
                />
                <span className="truncate text-xs font-semibold tracking-tight">
                  {isStopping ? 'Stopping…' : isIdle ? 'Idle' : isPaused ? 'Paused' : 'Recording'}
                </span>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                <span
                  className="font-mono text-xl font-semibold tabular-nums leading-none"
                  style={{
                    color:
                      isStopping || isIdle
                        ? 'var(--lumen-text-muted)'
                        : 'var(--lumen-text-primary)',
                  }}
                >
                  {mins}:{secs}
                </span>
                <button
                  type="button"
                  onClick={() => void minimizeAndFocusMain()}
                  aria-label="Minimize"
                  className="lumen-interactive-hover flex h-7 w-7 shrink-0 items-center justify-center rounded-md"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  <svg
                    viewBox="0 0 16 16"
                    fill="currentColor"
                    className="h-3.5 w-3.5"
                    aria-hidden="true"
                  >
                    <path d="M3.72 3.72a.75.75 0 0 1 1.06 0L8 6.94l3.22-3.22a.75.75 0 1 1 1.06 1.06L9.06 8l3.22 3.22a.75.75 0 1 1-1.06 1.06L8 9.06l-3.22 3.22a.75.75 0 0 1-1.06-1.06L6.94 8 3.72 4.78a.75.75 0 0 1 0-1.06z" />
                  </svg>
                </button>
              </div>
            </div>

            <div className="flex items-center gap-2 px-5 pb-2">
              <CtrlButton
                onClick={() => void toggleMute()}
                ariaLabel={muted ? 'Unmute' : 'Mute'}
                active={muted}
                disabled={isStopping}
              >
                {muted ? <MutedIcon /> : <MicIcon />}
                <span>{muted ? 'Unmute' : 'Mute'}</span>
              </CtrlButton>

              <CtrlButton
                onClick={() => void (isPaused ? resume() : pause())}
                ariaLabel={isPaused ? 'Resume' : 'Pause'}
                disabled={isStopping || isIdle}
              >
                {isPaused ? <PlayIcon /> : <PauseIcon />}
                <span>{isPaused ? 'Resume' : 'Pause'}</span>
              </CtrlButton>

              <div className="flex-1" />

              <CtrlButton
                onClick={() =>
                  void (isIdle ? invoke<void>('hide_pulse_window').catch(() => {}) : stop())
                }
                ariaLabel={isIdle ? 'Close window' : 'Stop recording'}
                danger={!isIdle}
                disabled={isStopping}
              >
                {isIdle ? <CloseIcon /> : <StopIcon />}
                <span>{isIdle ? 'Close' : 'Stop'}</span>
              </CtrlButton>
            </div>

            <label className="flex cursor-pointer items-center gap-2 px-5 pb-3 text-[11px]">
              <input
                type="checkbox"
                checked={settings?.captureSystemAudio ?? false}
                onChange={(e) => void setCaptureSystemAudio(e.target.checked)}
                disabled={!settings || saving}
                className="h-4 w-4 shrink-0 cursor-pointer accent-indigo-400 disabled:cursor-not-allowed disabled:opacity-40"
              />
              <span style={{ color: 'var(--lumen-text-primary)' }}>Capture system audio</span>
            </label>
          </div>
        )}

        {/* Toggle strip: collapse/expand recording chrome · Transcript */}
        <div
          className="flex shrink-0 divide-x border-t"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            background: 'var(--lumen-glass-fill)',
          }}
        >
          <button
            type="button"
            onClick={() => {
              const next = !showRecordingChrome;
              void resizeThen({ showRecordingChrome: next, showTranscript }, () =>
                setShowRecordingChrome(next)
              );
            }}
            className="lumen-interactive-hover flex flex-1 items-center justify-center gap-1 py-1.5 text-[11px] font-medium"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {showRecordingChrome ? (
              <ChevronUpIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            ) : (
              <ChevronDownIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            )}
            <span>Controls</span>
          </button>
          <button
            type="button"
            onClick={() => {
              if (showTranscript) {
                void resizeThen({ showRecordingChrome, showTranscript: false }, () =>
                  setShowTranscript(false)
                );
              } else {
                void resizeThen({ showRecordingChrome, showTranscript: true }, () => {
                  setShowTranscript(true);
                  setAtBottom(true);
                });
              }
            }}
            className="lumen-interactive-hover flex flex-1 items-center justify-center gap-1 py-1.5 text-[11px] font-medium"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            <span>Transcript</span>
            {showTranscript ? (
              <ChevronUpIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            ) : (
              <ChevronDownIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
            )}
          </button>
        </div>
      </>

      {/* ── Live transcript panel ── */}
      {showTranscript && (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          {/* panel header */}
          <div
            className="flex shrink-0 items-center gap-2 px-5 py-2.5 border-b"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <span className="relative flex h-1.5 w-1.5 shrink-0">
              <span
                className="absolute inset-0 animate-ping rounded-full opacity-75"
                style={{ backgroundColor: 'var(--lumen-status-success-text)' }}
              />
              <span
                className="relative h-1.5 w-1.5 rounded-full"
                style={{ backgroundColor: 'var(--lumen-status-success-text)' }}
              />
            </span>
            <span
              className="text-[10px] font-semibold uppercase tracking-[0.2em]"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              Transcript
            </span>
            <span className="flex-1" />
            {sentences.length > 0 && (
              <span
                className="text-[10px] tabular-nums"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                {sentences.length} {sentences.length === 1 ? 'sentence' : 'sentences'}
              </span>
            )}
            {!showRecordingChrome && (
              <button
                type="button"
                onClick={() => void minimizeAndFocusMain()}
                aria-label="Minimize"
                className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-opacity hover:opacity-80 active:opacity-70"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                <svg
                  viewBox="0 0 16 16"
                  fill="currentColor"
                  className="h-3.5 w-3.5"
                  aria-hidden="true"
                >
                  <path d="M3.72 3.72a.75.75 0 0 1 1.06 0L8 6.94l3.22-3.22a.75.75 0 1 1 1.06 1.06L9.06 8l3.22 3.22a.75.75 0 1 1-1.06 1.06L8 9.06l-3.22 3.22a.75.75 0 0 1-1.06-1.06L6.94 8 3.72 4.78a.75.75 0 0 1 0-1.06z" />
                </svg>
              </button>
            )}
          </div>

          {/* scrollable body */}
          <div className="relative flex-1 overflow-hidden">
            <div
              ref={transcriptScrollRef}
              onScroll={handleScroll}
              onWheel={handleTranscriptWheel}
              className="h-full overflow-y-auto px-5 py-3 space-y-2.5"
            >
              {sentences.length === 0 ? (
                <p
                  className="py-4 text-center text-xs italic"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  Listening… first words appear after ~2s of speech.
                </p>
              ) : (
                sentences.map((s, idx) => {
                  const color = speakerColor(s.speakerId, order);
                  const isLatest = idx === sentences.length - 1;
                  // No clock-alignment gate — see `LiveTranscript.tsx` for
                  // the rationale. The latest in-progress sentence is the
                  // live tail by definition; gating on the heartbeat made
                  // the highlight strobe at ~10 Hz against Speechmatics's
                  // forward-looking partial timestamps.
                  const isSpeakingNow = !s.isComplete && isLatest;
                  const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
                  const sentenceSpanClass = `py-0.5 px-1.5 ${s.isComplete ? '' : 'opacity-90'} ${isSpeakingNow ? 'transcript-active inline' : ''}`;
                  return (
                    <div key={s.id} className="flex gap-3 leading-relaxed">
                      <span
                        className="shrink-0 pt-0.5 font-mono text-[10px] tabular-nums"
                        style={color.labelStyle}
                      >
                        {formatTime(s.startMs)}
                      </span>
                      <p className="text-[13px]">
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
                        <span className={sentenceSpanClass} style={color.lineStyle}>
                          {s.text}
                          {!s.isComplete && (
                            <span
                              className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
                              style={{ background: 'var(--lumen-text-muted)' }}
                            />
                          )}
                        </span>
                      </p>
                    </div>
                  );
                })
              )}
              <div ref={bottomRef} />
            </div>

            {/* jump-to-bottom pill */}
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
      )}
    </div>
  );
}

// ── Sub-components ────────────────────────────────────────────────────────────

function StatusDot({ status }: { status: 'recording' | 'paused' | 'stopping' | 'idle' }) {
  if (status === 'recording') {
    return (
      <span className="relative flex h-2.5 w-2.5 shrink-0">
        <span
          className="absolute inset-0 animate-ping rounded-full opacity-75"
          style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
        />
        <span
          className="relative h-2.5 w-2.5 rounded-full"
          style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
        />
      </span>
    );
  }
  if (status === 'paused')
    return (
      <span
        className="h-2.5 w-2.5 rounded-full shrink-0"
        style={{ backgroundColor: 'var(--lumen-status-warn-text)' }}
      />
    );
  return (
    <span
      className="h-2.5 w-2.5 rounded-full shrink-0"
      style={{ background: 'var(--lumen-text-muted)' }}
    />
  );
}

function CtrlButton({
  onClick,
  ariaLabel,
  active,
  danger,
  disabled,
  children,
}: {
  onClick: () => void;
  ariaLabel: string;
  active?: boolean;
  danger?: boolean;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      disabled={disabled}
      className={[
        'flex items-center gap-1.5 rounded-lg px-3.5 py-2 text-xs font-medium transition-all',
        disabled ? 'cursor-not-allowed opacity-35' : 'cursor-pointer active:scale-95',
        active ? '' : danger ? 'lumen-danger-hover' : 'lumen-interactive-hover',
      ].join(' ')}
      style={{
        ...(active
          ? {
              background: 'color-mix(in srgb, var(--lumen-accent-from) 22%, transparent)',
              color: 'var(--lumen-accent-from)',
            }
          : danger
            ? {
                color: 'var(--lumen-status-live-text)',
                backgroundColor: 'var(--lumen-status-live-bg)',
              }
            : { color: 'var(--lumen-text-secondary)' }),
        border: `1px solid ${
          danger ? 'var(--lumen-status-live-border)' : 'var(--lumen-glass-border)'
        }`,
      }}
    >
      {children}
    </button>
  );
}

// ── Icons ─────────────────────────────────────────────────────────────────────

/** Points down: reveal / expand the **lower** section, or hide the lower section. */
function ChevronDownIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M10 3a.75.75 0 0 1 .75.75v10.638l3.96-4.158a.75.75 0 1 1 1.08 1.04l-5.25 5.5a.75.75 0 0 1-1.08 0l-5.25-5.5a.75.75 0 1 1 1.08-1.04l3.96 4.158V3.75A.75.75 0 0 1 10 3Z"
        clipRule="evenodd"
      />
    </svg>
  );
}

/** Points up: reveal / expand the **upper** section, or hide the upper section. */
function ChevronUpIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M10 17a.75.75 0 0 1-.75-.75V5.612l-3.96 4.158a.75.75 0 1 1-1.08-1.04l5.25-5.5a.75.75 0 0 1 1.08 0l5.25 5.5a.75.75 0 1 1-1.08 1.04l-3.96-4.158V16.25A.75.75 0 0 1 10 17Z"
        clipRule="evenodd"
      />
    </svg>
  );
}

function MicIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M7 4a3 3 0 016 0v6a3 3 0 11-6 0V4z" />
      <path d="M5.5 9.643a.75.75 0 00-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 000 1.5h4.5a.75.75 0 000-1.5H10.5v-1.546A6.001 6.001 0 0016 10v-.357a.75.75 0 00-1.5 0V10a4.5 4.5 0 01-9 0v-.357z" />
    </svg>
  );
}

function MutedIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M3.28 2.22a.75.75 0 00-1.06 1.06l14.5 14.5a.75.75 0 101.06-1.06l-1.745-1.745a6.003 6.003 0 001.965-4.97.75.75 0 00-1.5.1A4.496 4.496 0 0114 13.69V10a4 4 0 00-4-4c-.76 0-1.47.212-2.075.582L3.28 2.22zM7 10.5v.5a3 3 0 005.854.88L7 10.5z" />
      <path d="M7 4a3 3 0 013-3 3 3 0 013 3v5.586L8.12 4.706A2.994 2.994 0 007 4z" />
    </svg>
  );
}

function PauseIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M5.75 3a.75.75 0 00-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 00.75-.75V3.75A.75.75 0 007.25 3h-1.5zM12.75 3a.75.75 0 00-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 00.75-.75V3.75a.75.75 0 00-.75-.75h-1.5z" />
    </svg>
  );
}

function PlayIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M6.3 2.841A1.5 1.5 0 004 4.11V15.89a1.5 1.5 0 002.3 1.269l9.344-5.89a1.5 1.5 0 000-2.538L6.3 2.84z" />
    </svg>
  );
}

function StopIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M5.25 3A2.25 2.25 0 003 5.25v9.5A2.25 2.25 0 005.25 17h9.5A2.25 2.25 0 0017 14.75v-9.5A2.25 2.25 0 0014.75 3h-9.5z" />
    </svg>
  );
}

function CloseIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path d="M6.28 5.22a.75.75 0 0 0-1.06 1.06L8.94 10l-3.72 3.72a.75.75 0 1 0 1.06 1.06L10 11.06l3.72 3.72a.75.75 0 1 0 1.06-1.06L11.06 10l3.72-3.72a.75.75 0 0 0-1.06-1.06L10 8.94 6.28 5.22z" />
    </svg>
  );
}
