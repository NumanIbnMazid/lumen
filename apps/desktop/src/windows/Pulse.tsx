import { invoke } from '@tauri-apps/api/core';
import { LogicalSize } from '@tauri-apps/api/dpi';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useRecording } from '../hooks/useRecording.js';
import { useSettings } from '../hooks/useSettings.js';
import { useTranscript } from '../hooks/useTranscript.js';
import { groupIntoSentences, speakerColor, speakerOrder } from '../lib/transcript.js';

interface AudioDeviceInfo {
  name: string;
  id: string;
}

const WAVE_BARS = 48;
const COMPACT_H = 360;
const EXPANDED_H = 680;
const WINDOW_W = 440;

function formatTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  return `${m.toString().padStart(2, '0')}:${(s % 60).toString().padStart(2, '0')}`;
}

export function Pulse() {
  const {
    status,
    elapsedMs,
    audioLevel,
    meetingId: hookMeetingId,
    pause,
    resume,
    stop,
  } = useRecording();
  const { settings, save } = useSettings();
  const [muted, setMuted] = useState(false);
  const [bars, setBars] = useState<number[]>(Array(WAVE_BARS).fill(0));
  const [showTranscript, setShowTranscript] = useState(false);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const hasSeenActiveRef = useRef(false);
  const bottomRef = useRef<HTMLDivElement>(null);

  const urlMeetingId = useMemo(
    () => new URLSearchParams(window.location.search).get('meetingId'),
    []
  );
  const meetingId = hookMeetingId ?? urlMeetingId;

  const { segments } = useTranscript(showTranscript ? meetingId : null);
  const sentences = useMemo(() => groupIntoSentences(segments), [segments]);
  const order = useMemo(() => speakerOrder(sentences), [sentences]);

  useEffect(() => {
    invoke<AudioDeviceInfo[]>('list_audio_input_devices')
      .then(setDevices)
      .catch(() => {});
  }, []);

  useEffect(() => {
    setBars((prev) => {
      const level = muted ? 0 : Math.min(1, audioLevel * 3);
      return [...prev.slice(1), level];
    });
  }, [audioLevel, muted]);

  // Auto-close once recording finishes (but not on initial idle mount)
  useEffect(() => {
    if (status === 'recording' || status === 'paused') hasSeenActiveRef.current = true;
    if (hasSeenActiveRef.current && (status === 'stopped' || status === 'idle')) {
      void getCurrentWindow().close();
    }
  }, [status]);

  const sentenceCount = sentences.length;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [sentenceCount]);

  const mins = Math.floor(elapsedMs / 60000)
    .toString()
    .padStart(2, '0');
  const secs = Math.floor((elapsedMs % 60000) / 1000)
    .toString()
    .padStart(2, '0');

  const isPaused = status === 'paused';
  const isStopping = status === 'stopping';

  const toggleMute = async () => {
    const next = !muted;
    setMuted(next);
    await invoke('mute_audio', { muted: next }).catch(() => {});
  };

  const toggleTranscript = async () => {
    const next = !showTranscript;
    setShowTranscript(next);
    try {
      await getCurrentWindow().setSize(new LogicalSize(WINDOW_W, next ? EXPANDED_H : COMPACT_H));
    } catch {}
  };

  const handleDeviceChange = async (val: string) => {
    if (!settings) return;
    await save({ ...settings, micDevice: val || null });
  };

  return (
    <div
      className="flex h-screen flex-col overflow-hidden select-none"
      style={{ background: 'var(--lumen-bg-deep)', color: 'var(--lumen-text-primary)' }}
    >
      {/* ── Status + Timer ── */}
      <div className="flex items-center justify-between px-5 pt-5 pb-3">
        <div className="flex items-center gap-2.5">
          {isStopping ? (
            <span
              className="h-2.5 w-2.5 rounded-full shrink-0"
              style={{ background: 'var(--lumen-text-muted)' }}
            />
          ) : isPaused ? (
            <span className="h-2.5 w-2.5 rounded-full bg-amber-400 shrink-0" />
          ) : (
            <span className="relative flex h-2.5 w-2.5 shrink-0">
              <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
              <span className="relative h-2.5 w-2.5 rounded-full bg-rose-400" />
            </span>
          )}
          <span className="text-sm font-semibold">
            {isStopping ? 'Stopping…' : isPaused ? 'Paused' : 'Recording'}
          </span>
        </div>
        <span
          className="font-mono text-2xl font-semibold tabular-nums"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          {mins}:{secs}
        </span>
      </div>

      {/* ── Waveform ── */}
      <div className="px-5 pb-3">
        <div
          className="flex items-end gap-[2px] h-16 rounded-xl px-2 py-1.5"
          style={{
            background: 'rgb(255 255 255 / 0.03)',
            border: '1px solid var(--lumen-glass-border)',
          }}
        >
          {bars.map((bar, i) => (
            <div
              // biome-ignore lint/suspicious/noArrayIndexKey: fixed-length decorative bars
              key={i}
              className="flex-1 rounded-[1px] transition-[height] duration-75"
              style={{
                height: `${Math.max(4, bar * 100)}%`,
                opacity: 0.25 + (i / WAVE_BARS) * 0.75,
                background: muted
                  ? 'var(--lumen-text-muted)'
                  : isPaused
                    ? 'var(--lumen-text-tertiary)'
                    : 'linear-gradient(to top, #6366f1, #d946ef)',
              }}
            />
          ))}
        </div>
      </div>

      {/* ── Divider ── */}
      <div className="mx-5 h-px" style={{ background: 'var(--lumen-glass-border)' }} />

      {/* ── Input Device ── */}
      <div className="px-5 py-4">
        <label
          htmlFor="pulse-device"
          className="mb-1.5 block text-[10px] font-medium uppercase tracking-[0.15em]"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Input Device
        </label>
        <div className="relative">
          <select
            id="pulse-device"
            value={settings?.micDevice ?? ''}
            onChange={(e) => void handleDeviceChange(e.target.value)}
            disabled={isStopping || settings === null}
            className="glass-input w-full appearance-none rounded-lg px-3 py-2 pr-8 text-sm disabled:cursor-not-allowed disabled:opacity-40"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            <option value="">System Default</option>
            {devices.map((d) => (
              <option key={d.id} value={d.name}>
                {d.name}
              </option>
            ))}
          </select>
          <div
            className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            <svg className="h-3.5 w-3.5" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                clipRule="evenodd"
              />
            </svg>
          </div>
        </div>
        <p className="mt-1.5 text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
          Takes effect on the next recording
        </p>
      </div>

      {/* ── Divider ── */}
      <div className="mx-5 h-px" style={{ background: 'var(--lumen-glass-border)' }} />

      {/* ── Controls ── */}
      <div className="flex items-center gap-2 px-5 py-4">
        <ActionButton
          onClick={() => void toggleMute()}
          title={muted ? 'Unmute mic' : 'Mute mic'}
          active={muted}
          disabled={isStopping}
        >
          {muted ? <MutedIcon /> : <MicIcon />}
          <span>{muted ? 'Unmute' : 'Mute'}</span>
        </ActionButton>

        <ActionButton
          onClick={() => void (isPaused ? resume() : pause())}
          title={isPaused ? 'Resume recording' : 'Pause recording'}
          disabled={isStopping}
        >
          {isPaused ? <PlayIcon /> : <PauseIcon />}
          <span>{isPaused ? 'Resume' : 'Pause'}</span>
        </ActionButton>

        <div className="flex-1" />

        <ActionButton
          onClick={() => void stop()}
          title="Stop recording"
          danger
          disabled={isStopping}
        >
          <StopIcon />
          <span>Stop</span>
        </ActionButton>
      </div>

      {/* ── Transcript Toggle ── */}
      <div className="px-5 pb-4">
        <button
          type="button"
          onClick={() => void toggleTranscript()}
          className="flex w-full items-center justify-center gap-2 rounded-lg py-2 text-xs font-medium transition-colors hover:bg-white/[0.05]"
          style={{
            color: 'var(--lumen-text-tertiary)',
            border: '1px solid var(--lumen-glass-border)',
          }}
        >
          <EchoIcon />
          {showTranscript ? 'Hide Live Transcript' : 'Show Live Transcript'}
          <svg
            className={`h-3.5 w-3.5 transition-transform ${showTranscript ? 'rotate-180' : ''}`}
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
        </button>
      </div>

      {/* ── Live Transcript ── */}
      {showTranscript && (
        <div
          className="flex flex-1 flex-col overflow-hidden border-t"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
        >
          <div
            className="flex items-center gap-2 border-b px-5 py-2.5"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <span className="relative flex h-1.5 w-1.5 shrink-0">
              <span className="absolute inset-0 animate-ping rounded-full bg-emerald-400 opacity-75" />
              <span className="relative h-1.5 w-1.5 rounded-full bg-emerald-400" />
            </span>
            <span
              className="text-[10px] font-medium uppercase tracking-[0.2em]"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              Echo
            </span>
            {sentences.length > 0 && (
              <span
                className="ml-auto text-[10px] tabular-nums"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                {sentences.length} {sentences.length === 1 ? 'sentence' : 'sentences'}
              </span>
            )}
          </div>

          <div className="flex-1 space-y-3 overflow-y-auto px-5 py-4">
            {sentences.length === 0 ? (
              <p
                className="text-center text-xs italic"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Listening… first words appear after ~2 seconds of speech.
              </p>
            ) : (
              sentences.map((s) => {
                const color = speakerColor(s.speakerId, order);
                return (
                  <div key={s.id} className="flex gap-3 leading-relaxed">
                    <span
                      className={`shrink-0 pt-1 font-mono text-[10px] tabular-nums ${color.label}`}
                    >
                      {formatTime(s.startMs)}
                    </span>
                    <p className={`text-sm ${color.text} ${s.isComplete ? '' : 'opacity-80'}`}>
                      {s.text}
                      {!s.isComplete && (
                        <span
                          className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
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
        </div>
      )}
    </div>
  );
}

function ActionButton({
  onClick,
  title,
  active,
  danger,
  disabled,
  children,
}: {
  onClick: () => void;
  title: string;
  active?: boolean;
  danger?: boolean;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      disabled={disabled}
      className={[
        'flex items-center gap-1.5 rounded-lg px-3.5 py-2 text-xs font-medium transition-colors',
        disabled ? 'cursor-not-allowed opacity-40' : 'cursor-pointer',
        active
          ? 'bg-rose-500/20 text-rose-300'
          : danger
            ? 'bg-rose-500/10 text-rose-400 hover:bg-rose-500/20 hover:text-rose-300'
            : 'hover:bg-white/[0.07]',
      ].join(' ')}
      style={{
        color: active || danger ? undefined : 'var(--lumen-text-secondary)',
        border: `1px solid ${danger ? 'rgb(244 63 94 / 0.25)' : 'var(--lumen-glass-border)'}`,
      }}
    >
      {children}
    </button>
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
      <path d="M5.5 9.643a.75.75 0 00-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 000 1.5h4.5a.75.75 0 000-1.5H10.5v-1.546a6.032 6.032 0 00.785-.123L5.5 9.643z" />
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

function EchoIcon() {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5 shrink-0"
      aria-hidden="true"
    >
      <path
        fillRule="evenodd"
        d="M2 5a2 2 0 012-2h12a2 2 0 012 2v8a2 2 0 01-2 2H4a2 2 0 01-2-2V5zm3.293 1.293a1 1 0 011.414 0l3 3a1 1 0 010 1.414l-3 3a1 1 0 01-1.414-1.414L7.586 10 5.293 7.707a1 1 0 010-1.414zM11 12a1 1 0 100 2h3a1 1 0 100-2h-3z"
        clipRule="evenodd"
      />
    </svg>
  );
}
