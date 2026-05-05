import { useRecording } from '../hooks/useRecording.js';
import { AudioLevelMeter } from './AudioLevelMeter.js';

function formatDuration(ms: number): string {
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const hh = h > 0 ? `${h}:` : '';
  return `${hh}${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
}

export function RecordingControls() {
  const { status, elapsedMs, audioLevel, error, start, stop, pause, resume } = useRecording();

  const isIdle = status === 'idle';
  const isRecording = status === 'recording';
  const isPaused = status === 'paused';
  const isStopped = status === 'stopped';
  const isActive = isRecording || isPaused;

  return (
    <div className="flex select-none flex-col items-center gap-7">
      {/* Timer */}
      <div className="flex flex-col items-center gap-2">
        <div className="font-mono text-6xl font-light tabular-nums tracking-tight text-white/95 sm:text-7xl">
          {formatDuration(elapsedMs)}
        </div>
        <StatusLabel
          isRecording={isRecording}
          isPaused={isPaused}
          isStopped={isStopped}
          isIdle={isIdle}
        />
      </div>

      {/* Level meter */}
      {isActive && (
        <div className="w-56">
          <AudioLevelMeter level={audioLevel} />
        </div>
      )}

      {/* Controls */}
      <div className="flex items-center gap-3 pt-2">
        {isIdle && <RecordButton onClick={() => void start()} label="Start recording" />}

        {isRecording && (
          <>
            <SecondaryButton onClick={() => void pause()}>Pause</SecondaryButton>
            <StopButton onClick={() => void stop()} />
          </>
        )}

        {isPaused && (
          <>
            <SecondaryButton onClick={() => void resume()} variant="emerald">
              Resume
            </SecondaryButton>
            <StopButton onClick={() => void stop()} />
          </>
        )}

        {isStopped && <SecondaryButton onClick={() => void start()}>Record again</SecondaryButton>}
      </div>

      {error && <p className="max-w-xs text-center text-sm text-rose-300">{error}</p>}
    </div>
  );
}

function StatusLabel({
  isRecording,
  isPaused,
  isStopped,
  isIdle,
}: {
  isRecording: boolean;
  isPaused: boolean;
  isStopped: boolean;
  isIdle: boolean;
}) {
  if (isIdle) {
    return (
      <span className="text-xs font-medium uppercase tracking-[0.2em] text-white/40">Ready</span>
    );
  }
  if (isRecording) {
    return (
      <span className="flex items-center gap-2 text-xs font-medium uppercase tracking-[0.2em] text-rose-300/90">
        <span className="relative flex h-2 w-2">
          <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
          <span className="relative h-2 w-2 rounded-full bg-rose-400" />
        </span>
        Recording
      </span>
    );
  }
  if (isPaused) {
    return (
      <span className="text-xs font-medium uppercase tracking-[0.2em] text-amber-300/80">
        Paused
      </span>
    );
  }
  if (isStopped) {
    return (
      <span className="text-xs font-medium uppercase tracking-[0.2em] text-emerald-300/80">
        Stopped
      </span>
    );
  }
  return null;
}

// ─── Buttons ────────────────────────────────────────────────────────────

function RecordButton({
  onClick,
  label,
}: {
  onClick: () => void;
  label: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      className="group relative flex h-20 w-20 items-center justify-center rounded-full bg-gradient-to-br from-rose-500 to-rose-600 shadow-lg shadow-rose-500/40 transition-all hover:scale-105 hover:shadow-xl hover:shadow-rose-500/50 active:scale-95"
    >
      <span className="absolute inset-0 rounded-full bg-gradient-to-br from-rose-400 to-rose-600 opacity-0 blur-xl transition-opacity group-hover:opacity-60" />
      <span className="relative h-7 w-7 rounded-full bg-white/95 transition-transform group-hover:scale-110" />
    </button>
  );
}

function StopButton({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label="Stop recording"
      className="group relative flex h-20 w-20 items-center justify-center rounded-full bg-gradient-to-br from-rose-500 to-rose-600 shadow-lg shadow-rose-500/40 transition-all hover:scale-105 active:scale-95 recording-glow"
    >
      <span className="relative h-7 w-7 rounded-md bg-white/95 transition-transform group-hover:scale-90" />
    </button>
  );
}

function SecondaryButton({
  onClick,
  children,
  variant = 'neutral',
}: {
  onClick: () => void;
  children: React.ReactNode;
  variant?: 'neutral' | 'emerald';
}) {
  const accent =
    variant === 'emerald'
      ? 'from-emerald-400/20 to-emerald-400/5 hover:from-emerald-400/30 text-emerald-100'
      : 'from-white/[0.08] to-white/[0.02] hover:from-white/[0.14] text-white/90';

  return (
    <button
      type="button"
      onClick={onClick}
      className={`glass rounded-full bg-gradient-to-b ${accent} px-6 py-3 text-sm font-medium transition-all hover:scale-[1.02] active:scale-95`}
    >
      {children}
    </button>
  );
}
