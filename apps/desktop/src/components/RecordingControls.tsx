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

const BTN_BASE = 'px-5 py-3 rounded-full active:scale-95 text-white transition-all font-semibold';

export function RecordingControls() {
  const { status, elapsedMs, audioLevel, encryptedPath, error, start, stop, pause, resume } =
    useRecording();

  const isIdle = status === 'idle';
  const isRecording = status === 'recording';
  const isPaused = status === 'paused';
  const isStopped = status === 'stopped';
  const isActive = isRecording || isPaused;

  return (
    <div className="flex flex-col items-center gap-6 p-8 select-none">
      {/* Timer */}
      <div className="font-mono text-5xl tabular-nums text-white/90">
        {formatDuration(elapsedMs)}
      </div>

      {/* Level meter — only visible while active */}
      {isActive && (
        <div className="w-48">
          <AudioLevelMeter level={audioLevel} />
        </div>
      )}

      {/* Controls */}
      <div className="flex gap-3">
        {isIdle && (
          <button
            type="button"
            onClick={() => void start()}
            className={`${BTN_BASE} bg-rose-500 hover:bg-rose-400`}
          >
            Record
          </button>
        )}

        {isRecording && (
          <>
            <button
              type="button"
              onClick={() => void pause()}
              className={`${BTN_BASE} bg-white/10 hover:bg-white/20`}
            >
              Pause
            </button>
            <button
              type="button"
              onClick={() => void stop()}
              className={`${BTN_BASE} bg-white/20 hover:bg-white/30`}
            >
              Stop
            </button>
          </>
        )}

        {isPaused && (
          <>
            <button
              type="button"
              onClick={() => void resume()}
              className={`${BTN_BASE} bg-emerald-500 hover:bg-emerald-400`}
            >
              Resume
            </button>
            <button
              type="button"
              onClick={() => void stop()}
              className={`${BTN_BASE} bg-white/20 hover:bg-white/30`}
            >
              Stop
            </button>
          </>
        )}

        {isStopped && (
          <button
            type="button"
            onClick={() => void start()}
            className={`${BTN_BASE} bg-rose-500 hover:bg-rose-400`}
          >
            Record Again
          </button>
        )}
      </div>

      {/* Status label */}
      {isRecording && (
        <span className="flex items-center gap-2 text-sm text-white/60">
          <span className="inline-block w-2 h-2 rounded-full bg-rose-500 animate-pulse" />
          Recording
        </span>
      )}
      {isPaused && <span className="text-sm text-white/60">Paused</span>}

      {/* Saved file path */}
      {isStopped && encryptedPath && (
        <p className="text-xs text-white/40 text-center max-w-xs break-all">
          Saved: {encryptedPath}
        </p>
      )}

      {/* Error */}
      {error && <p className="text-sm text-rose-400 text-center max-w-xs">{error}</p>}
    </div>
  );
}
