import { invoke } from '@tauri-apps/api/core';
import { LogicalSize } from '@tauri-apps/api/dpi';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { type WheelEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useRecording } from '../hooks/useRecording.js';
import { useSettings } from '../hooks/useSettings.js';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useTranscript } from '../hooks/useTranscript.js';
import {
  SMOOTH_JUMP_SUPPRESS_MS,
  distanceFromBottom,
  scheduleInstantScrollToBottom,
} from '../lib/liveTranscriptScroll.js';
import {
  LIVE_TRANSCRIPT_HIGHLIGHT_LAG_MS,
  groupIntoSentences,
  speakerColor,
  speakerOrder,
} from '../lib/transcript.js';

interface AudioDeviceInfo {
  name: string;
  id: string;
}

const WAVE_BARS = 40;
/** Tight fit: recording chrome + compact two-button strip (no dead space below). */
const CONTROLS_ONLY_H = 330;
const TRANSCRIPT_ONLY_H = 390;
const BOTH_VISIBLE_H = 600;
const WINDOW_W = 440;

function pulseWindowHeight(controls: boolean, transcript: boolean): number {
  if (controls && transcript) return BOTH_VISIBLE_H;
  if (controls && !transcript) return CONTROLS_ONLY_H;
  if (!controls && transcript) return TRANSCRIPT_ONLY_H;
  return CONTROLS_ONLY_H;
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
  const { settings, save } = useSettings();
  const [muted, setMuted] = useState(false);
  const [bars, setBars] = useState<number[]>(Array(WAVE_BARS).fill(0));
  const [showTranscript, setShowTranscript] = useState(false);
  const [showControls, setShowControls] = useState(true);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [atBottom, setAtBottom] = useState(true);
  const hasSeenActiveRef = useRef(false);
  /** While `Date.now() < value`, ignore transcript `onScroll` (programmatic scroll noise). */
  const suppressScrollHandlerUntilRef = useRef(0);
  const transcriptScrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);

  // meetingId comes from URL params; hook.meetingId is always null in Pulse
  // since start() is never called from this window.
  const meetingId = useMemo(() => new URLSearchParams(window.location.search).get('meetingId'), []);

  // Always subscribe to transcript events so segments accumulate even when
  // the panel is hidden — no missed events when the user opens the panel.
  const { segments } = useTranscript(meetingId);
  const { speakerMap } = useSpeakers(meetingId);
  const sentences = useMemo(() => groupIntoSentences(segments), [segments]);
  const order = useMemo(() => speakerOrder(sentences), [sentences]);

  const targetWindowHeight = useMemo(
    () => pulseWindowHeight(showControls, showTranscript),
    [showControls, showTranscript]
  );

  const applyPulseSize = useCallback(async (height: number) => {
    try {
      // Prefer Rust: resizes the labeled `pulse` window and bypasses ACL gaps on the webview.
      await invoke('resize_pulse_window', { width: WINDOW_W, height });
    } catch (err) {
      console.warn('[pulse] resize_pulse_window failed', err);
      try {
        const win = getCurrentWindow();
        await win.setMinSize(new LogicalSize(400, 260));
        await win.setSize(new LogicalSize(WINDOW_W, height));
      } catch (fallback) {
        console.warn('[pulse] fallback window.resize failed', fallback);
      }
    }
  }, []);

  // Keep the native window in sync whenever layout mode changes. A follow-up pass
  // catches races where the first setSize runs before the webview reports the new inner height.
  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      await applyPulseSize(targetWindowHeight);
      await new Promise<void>((r) => requestAnimationFrame(() => r()));
      if (!cancelled) await applyPulseSize(targetWindowHeight);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [targetWindowHeight, applyPulseSize]);

  const resizeThen = useCallback(
    async (next: { showControls: boolean; showTranscript: boolean }, applyState: () => void) => {
      await applyPulseSize(pulseWindowHeight(next.showControls, next.showTranscript));
      applyState();
    },
    [applyPulseSize]
  );

  // Never leave the window empty: at least one of controls or transcript stays visible.
  useEffect(() => {
    if (!showControls && !showTranscript) setShowControls(true);
  }, [showControls, showTranscript]);

  useEffect(() => {
    invoke<AudioDeviceInfo[]>('list_audio_input_devices')
      .then(setDevices)
      .catch(() => {});
  }, []);

  // Accumulate waveform history
  useEffect(() => {
    setBars((prev) => {
      // Keep heartbeat/waveform truthful to incoming audio activity.
      // Mute should affect output/capture behavior, not hide live signal motion.
      const level = Math.min(1, audioLevel * 3);
      return [...prev.slice(1), level];
    });
  }, [audioLevel]);

  // Auto-close once recording finishes (but not on initial idle mount)
  useEffect(() => {
    if (status === 'recording' || status === 'paused') hasSeenActiveRef.current = true;
    if (hasSeenActiveRef.current && (status === 'stopped' || status === 'idle')) {
      void getCurrentWindow().close();
    }
  }, [status]);

  // Close orphaned Pulse window: if recording-stopped fires but we never saw
  // an active recording, this window was left open from a previous failed session.
  useEffect(() => {
    let unlistenFn: (() => void) | null = null;
    listen<string>('recording-stopped', () => {
      if (!hasSeenActiveRef.current) void getCurrentWindow().close();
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
  }, [targetWindowHeight, atBottom, showTranscript]);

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
        : pulseBackend === 'deepgram'
          ? 'Deepgram'
          : pulseBackend === 'whisper'
            ? 'Whisper'
            : '—';

  const toggleMute = async () => {
    const next = !muted;
    setMuted(next);
    await invoke('mute_audio', { muted: next }).catch(() => {});
  };

  const handleDeviceChange = async (val: string) => {
    if (!settings) return;
    await save({ ...settings, micDevice: val || null });
  };

  return (
    <div
      className="flex h-full min-h-0 flex-col overflow-hidden select-none"
      style={{ background: 'var(--lumen-bg-deep)', color: 'var(--lumen-text-primary)' }}
    >
      {showControls && (
        <>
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
                  onClick={() =>
                    void invoke('minimize_pulse_window')
                      .then(() => invoke('focus_main_window'))
                      .catch(() => getCurrentWindow().minimize())
                  }
                  aria-label="Minimize"
                  className="flex h-6 w-6 items-center justify-center rounded-md transition-colors hover:bg-white/[0.08] active:bg-white/[0.04]"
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

            {/* ── Input device ── */}
            <div className="px-5 pb-3">
              <div className="flex items-center gap-2">
                <MicSmallIcon />
                <div className="relative flex-1">
                  <select
                    value={settings?.micDevice ?? ''}
                    onChange={(e) => void handleDeviceChange(e.target.value)}
                    disabled={isStopping || settings === null}
                    className="glass-input w-full appearance-none rounded-lg px-3 py-2 pr-7 text-xs font-medium disabled:cursor-not-allowed disabled:opacity-40"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    <option value="">System Default</option>
                    {devices.map((d) => (
                      <option key={d.id} value={d.name}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                  <div
                    className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    <svg
                      className="h-3 w-3"
                      viewBox="0 0 20 20"
                      fill="currentColor"
                      aria-hidden="true"
                    >
                      <path
                        fillRule="evenodd"
                        d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                        clipRule="evenodd"
                      />
                    </svg>
                  </div>
                </div>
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
                onClick={() => void (isIdle ? getCurrentWindow().close() : stop())}
                ariaLabel={isIdle ? 'Close window' : 'Stop recording'}
                danger={!isIdle}
                disabled={isStopping}
              >
                {isIdle ? <CloseIcon /> : <StopIcon />}
                <span>{isIdle ? 'Close' : 'Stop'}</span>
              </CtrlButton>
            </div>
          </div>

          {/* Toggle strip: ↑ hide controls (when transcript is open) · Transcript ↑/↓ */}
          <div
            className="flex shrink-0 divide-x border-t"
            style={{
              borderColor: 'var(--lumen-glass-border)',
              background: 'var(--lumen-glass-fill)',
            }}
          >
            <button
              type="button"
              disabled={!showTranscript}
              onClick={() => {
                if (!showTranscript) return;
                void resizeThen({ showControls: false, showTranscript: true }, () =>
                  setShowControls(false)
                );
              }}
              className="flex flex-1 items-center justify-center gap-1 py-1.5 text-[11px] font-medium transition-colors hover:bg-white/[0.06] disabled:cursor-not-allowed disabled:opacity-35"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              <ChevronUpIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
              <span>Controls</span>
            </button>
            <button
              type="button"
              onClick={() => {
                if (showTranscript) {
                  void resizeThen({ showControls: true, showTranscript: false }, () =>
                    setShowTranscript(false)
                  );
                } else {
                  void resizeThen({ showControls: true, showTranscript: true }, () => {
                    setShowTranscript(true);
                    setAtBottom(true);
                  });
                }
              }}
              className="flex flex-1 items-center justify-center gap-1 py-1.5 text-[11px] font-medium transition-colors hover:bg-white/[0.06]"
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
      )}

      {/* ── Live transcript panel ── */}
      {showTranscript && (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          {/* Top of lower layout — bring back controls when transcript-only. */}
          {!showControls && (
            <button
              type="button"
              onClick={() => {
                void resizeThen({ showControls: true, showTranscript: true }, () =>
                  setShowControls(true)
                );
              }}
              className="flex w-full shrink-0 items-center justify-center gap-1.5 border-b py-1.5 text-[11px] font-medium transition-colors hover:bg-white/[0.06]"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-secondary)',
                background: 'var(--lumen-bg-deep)',
              }}
            >
              <ChevronDownIcon className="h-3.5 w-3.5 shrink-0 opacity-90" />
              <span>Controls</span>
            </button>
          )}

          {/* panel header */}
          <div
            className="flex shrink-0 items-center gap-2 px-5 py-2.5 border-b"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <span className="relative flex h-1.5 w-1.5 shrink-0">
              <span className="absolute inset-0 animate-ping rounded-full bg-emerald-400 opacity-75" />
              <span className="relative h-1.5 w-1.5 rounded-full bg-emerald-400" />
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
            {!showControls && (
              <button
                type="button"
                onClick={() =>
                  void invoke('minimize_pulse_window')
                    .then(() => invoke('focus_main_window'))
                    .catch(() => getCurrentWindow().minimize())
                }
                aria-label="Minimize"
                className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-colors hover:bg-white/[0.08] active:bg-white/[0.04]"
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
                  const recordingClockAligned =
                    Number.isFinite(elapsedMs) &&
                    s.startMs <= elapsedMs - LIVE_TRANSCRIPT_HIGHLIGHT_LAG_MS;
                  const isSpeakingNow = !s.isComplete && isLatest && recordingClockAligned;
                  const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
                  const sentenceSpanClass = `${color.text} ${s.isComplete ? '' : 'opacity-90'} ${isSpeakingNow ? 'transcript-active inline' : ''}`;
                  return (
                    <div key={s.id} className="flex gap-3 leading-relaxed">
                      <span
                        className={`shrink-0 pt-0.5 font-mono text-[10px] tabular-nums ${color.label}`}
                      >
                        {formatTime(s.startMs)}
                      </span>
                      <p className="text-[13px]">
                        <span
                          className={`mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${color.label}`}
                          style={{
                            borderColor: 'var(--lumen-glass-border-strong)',
                            background: 'var(--lumen-glass-fill-strong)',
                          }}
                        >
                          {speakerName}
                        </span>
                        <span className={sentenceSpanClass}>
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
        <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
        <span className="relative h-2.5 w-2.5 rounded-full bg-rose-400" />
      </span>
    );
  }
  if (status === 'paused')
    return <span className="h-2.5 w-2.5 rounded-full bg-amber-400 shrink-0" />;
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
        active
          ? 'bg-indigo-500/20 text-indigo-200'
          : danger
            ? 'bg-rose-500/10 text-rose-400 hover:bg-rose-500/20 hover:text-rose-300'
            : 'hover:bg-white/[0.07]',
      ].join(' ')}
      style={{
        color: active || danger ? undefined : 'var(--lumen-text-secondary)',
        border: `1px solid ${danger ? 'rgb(244 63 94 / 0.2)' : 'var(--lumen-glass-border)'}`,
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

function MicSmallIcon() {
  return (
    <svg
      viewBox="0 0 16 16"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      style={{ color: 'var(--lumen-text-muted)' }}
      aria-hidden="true"
    >
      <path d="M8 1a2 2 0 0 0-2 2v4a2 2 0 1 0 4 0V3a2 2 0 0 0-2-2z" />
      <path d="M4.5 7.5a.5.5 0 0 0-1 0v.5a4.5 4.5 0 0 0 4 4.48V14H6a.5.5 0 0 0 0 1h4a.5.5 0 0 0 0-1H8.5v-1.52A4.5 4.5 0 0 0 12.5 8v-.5a.5.5 0 0 0-1 0V8a3.5 3.5 0 0 1-7 0v-.5z" />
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
