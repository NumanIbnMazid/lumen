import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useState } from 'react';
import { useRecording } from '../hooks/useRecording.js';

const WAVE_BARS = 24;

export function Pulse() {
  const { status, elapsedMs, audioLevel, pause, resume, stop } = useRecording();
  const [muted, setMuted] = useState(false);
  const [bars, setBars] = useState<number[]>(Array(WAVE_BARS).fill(0));

  // Accumulate audio level history for the waveform
  useEffect(() => {
    setBars((prev) => {
      const level = muted ? 0 : Math.min(1, audioLevel * 3);
      return [...prev.slice(1), level];
    });
  }, [audioLevel, muted]);

  // Close when recording finishes
  useEffect(() => {
    if (status === 'stopped' || status === 'idle') {
      void getCurrentWindow().close();
    }
  }, [status]);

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

  const handleStop = async () => {
    await stop();
  };

  const handleExpand = async () => {
    await invoke('focus_main_window').catch(() => {});
  };

  return (
    <div
      className="h-screen flex flex-col justify-between px-4 py-3 select-none overflow-hidden"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      {/* Top row: status indicator + timer (drag region) */}
      <div data-tauri-drag-region className="flex items-center justify-between cursor-default">
        <div className="flex items-center gap-2 pointer-events-none">
          {isStopping ? (
            <span className="h-2 w-2 rounded-full bg-white/30 shrink-0" />
          ) : isPaused ? (
            <span className="h-2 w-2 rounded-full bg-amber-400 shrink-0" />
          ) : (
            <span className="relative flex h-2 w-2 shrink-0">
              <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
              <span className="relative h-2 w-2 rounded-full bg-rose-400" />
            </span>
          )}
          <span
            className="text-xs font-medium"
            style={{ color: isStopping ? 'var(--lumen-text-muted)' : 'var(--lumen-text-primary)' }}
          >
            {isStopping ? 'Stopping…' : isPaused ? 'Paused' : 'Recording'}
          </span>
        </div>
        <span
          className="text-xs font-mono pointer-events-none"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          {mins}:{secs}
        </span>
      </div>

      {/* Waveform */}
      <div className="flex items-end gap-px h-8 px-0.5">
        {bars.map((bar, i) => (
          <div
            // biome-ignore lint/suspicious/noArrayIndexKey: static-length decorative bars
            key={i}
            className="flex-1 rounded-[1px] transition-[height] duration-75"
            style={{
              height: `${Math.max(3, bar * 100)}%`,
              opacity: 0.35 + (i / WAVE_BARS) * 0.65,
              background: muted
                ? 'var(--lumen-text-muted)'
                : isPaused
                  ? 'var(--lumen-text-tertiary)'
                  : 'linear-gradient(to top, #6366f1, #d946ef)',
            }}
          />
        ))}
      </div>

      {/* Controls */}
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-1">
          <ControlButton
            onClick={() => void toggleMute()}
            title={muted ? 'Unmute mic' : 'Mute mic'}
            active={muted}
            disabled={isStopping}
          >
            {muted ? <MutedIcon /> : <MicIcon />}
          </ControlButton>

          <ControlButton
            onClick={() => void (isPaused ? resume() : pause())}
            title={isPaused ? 'Resume' : 'Pause'}
            disabled={isStopping}
          >
            {isPaused ? <PlayIcon /> : <PauseIcon />}
          </ControlButton>

          <ControlButton
            onClick={() => void handleStop()}
            title="Stop recording"
            danger
            disabled={isStopping}
          >
            <StopIcon />
          </ControlButton>
        </div>

        <ControlButton onClick={() => void handleExpand()} title="Open Lumen">
          <ExpandIcon />
        </ControlButton>
      </div>
    </div>
  );
}

function ControlButton({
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
        'flex h-7 w-7 items-center justify-center rounded-lg transition-colors',
        disabled ? 'opacity-40 cursor-not-allowed' : 'cursor-pointer',
        active
          ? 'bg-rose-500/20 text-rose-300'
          : danger
            ? 'hover:bg-rose-500/20 hover:text-rose-300'
            : 'hover:bg-white/[0.08]',
      ].join(' ')}
      style={{ color: active || danger ? undefined : 'var(--lumen-text-secondary)' }}
    >
      {children}
    </button>
  );
}

function MicIcon() {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path d="M7 4a3 3 0 016 0v6a3 3 0 11-6 0V4z" />
      <path d="M5.5 9.643a.75.75 0 00-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 000 1.5h4.5a.75.75 0 000-1.5H10.5v-1.546A6.001 6.001 0 0016 10v-.357a.75.75 0 00-1.5 0V10a4.5 4.5 0 01-9 0v-.357z" />
    </svg>
  );
}

function MutedIcon() {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path d="M3.28 2.22a.75.75 0 00-1.06 1.06l14.5 14.5a.75.75 0 101.06-1.06l-1.745-1.745a6.003 6.003 0 001.965-4.97.75.75 0 00-1.5.1A4.496 4.496 0 0114 13.69V10a4 4 0 00-4-4c-.76 0-1.47.212-2.075.582L3.28 2.22zM7 10.5v.5a3 3 0 005.854.88L7 10.5z" />
      <path d="M7 4a3 3 0 013-3 3 3 0 013 3v5.586L8.12 4.706A2.994 2.994 0 007 4z" />
      <path d="M5.5 9.643a.75.75 0 00-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 000 1.5h4.5a.75.75 0 000-1.5H10.5v-1.546a6.032 6.032 0 00.785-.123L5.5 9.643z" />
    </svg>
  );
}

function PauseIcon() {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path d="M5.75 3a.75.75 0 00-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 00.75-.75V3.75A.75.75 0 007.25 3h-1.5zM12.75 3a.75.75 0 00-.75.75v12.5c0 .414.336.75.75.75h1.5a.75.75 0 00.75-.75V3.75a.75.75 0 00-.75-.75h-1.5z" />
    </svg>
  );
}

function PlayIcon() {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path d="M6.3 2.841A1.5 1.5 0 004 4.11V15.89a1.5 1.5 0 002.3 1.269l9.344-5.89a1.5 1.5 0 000-2.538L6.3 2.84z" />
    </svg>
  );
}

function StopIcon() {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path d="M5.25 3A2.25 2.25 0 003 5.25v9.5A2.25 2.25 0 005.25 17h9.5A2.25 2.25 0 0017 14.75v-9.5A2.25 2.25 0 0014.75 3h-9.5z" />
    </svg>
  );
}

function ExpandIcon() {
  return (
    <svg viewBox="0 0 20 20" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
      <path
        fillRule="evenodd"
        d="M3 4.25A1.25 1.25 0 014.25 3h2.5a.75.75 0 010 1.5h-2.5v2.5a.75.75 0 01-1.5 0v-2.5zM3 15.75A1.25 1.25 0 014.25 17h2.5a.75.75 0 010-1.5h-2.5v-2.5a.75.75 0 01-1.5 0v2.5zm11.5 0A1.25 1.25 0 0115.75 17h-2.5a.75.75 0 010-1.5h2.5v-2.5a.75.75 0 011.5 0v2.5zm0-11.5A1.25 1.25 0 0015.75 3h-2.5a.75.75 0 010 1.5h2.5v2.5a.75.75 0 001.5 0v-2.5z"
        clipRule="evenodd"
      />
    </svg>
  );
}
