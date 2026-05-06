import { type ModelName, useModels } from '../hooks/useModels.js';
import { useRecording } from '../hooks/useRecording.js';
import { useSettings } from '../hooks/useSettings.js';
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
  const { settings } = useSettings();
  const { isInstalled, downloading } = useModels();

  const isIdle = status === 'idle';
  const isRecording = status === 'recording';
  const isPaused = status === 'paused';
  const isStopping = status === 'stopping';
  const isStopped = status === 'stopped';
  const isActive = isRecording || isPaused;

  const usingCloudBackend =
    settings?.transcriptionBackend === 'voxtral' ||
    settings?.transcriptionBackend === 'speechmatics';
  const selectedModel = (settings?.whisperModel ?? 'small') as ModelName;
  const modelReady = usingCloudBackend || isInstalled(selectedModel);
  const downloadInFlight = downloading !== null;
  const recordingBlocked = !modelReady || downloadInFlight;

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
          isStopping={isStopping}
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

      {/* Blocked notice — must clear before recording */}
      {isIdle && recordingBlocked && (
        <p className="max-w-xs rounded-xl bg-amber-500/10 px-4 py-2 text-center text-xs text-amber-200/90">
          {downloadInFlight
            ? `Downloading ${downloading?.model}… recording will unlock when it's ready.`
            : `Whisper model "${selectedModel}" isn't downloaded yet. Open Settings → Whisper Model.`}
        </p>
      )}

      {isIdle && settings?.transcriptionBackend === 'voxtral' && !settings?.mistralApiKey && (
        <p className="max-w-xs rounded-xl bg-amber-500/10 px-4 py-2 text-center text-xs text-amber-200/90">
          Mistral API key not set. Add it in Settings → Transcription Backend.
        </p>
      )}

      {isIdle &&
        settings?.transcriptionBackend === 'speechmatics' &&
        !settings?.speechmaticsApiKey && (
          <p className="max-w-xs rounded-xl bg-amber-500/10 px-4 py-2 text-center text-xs text-amber-200/90">
            Speechmatics API key not set. Add it in Settings → Transcription Backend.
          </p>
        )}

      {/* Controls */}
      <div className="flex items-center gap-3 pt-2">
        {isIdle && (
          <RecordButton
            onClick={() => void start()}
            label="Start recording"
            disabled={recordingBlocked}
          />
        )}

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

        {isStopping && <StopButton onClick={() => {}} disabled />}

        {isStopped && <SecondaryButton onClick={() => void start()}>Record again</SecondaryButton>}
      </div>

      {error && <p className="max-w-xs text-center text-sm text-rose-300">{error}</p>}
    </div>
  );
}

function StatusLabel({
  isRecording,
  isPaused,
  isStopping,
  isStopped,
  isIdle,
}: {
  isRecording: boolean;
  isPaused: boolean;
  isStopping: boolean;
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
  if (isStopping) {
    return (
      <span className="text-xs font-medium uppercase tracking-[0.2em] text-white/50">
        Stopping…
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
  disabled = false,
}: {
  onClick: () => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      className={`group relative flex h-20 w-20 items-center justify-center rounded-full bg-gradient-to-br from-rose-500 to-rose-600 shadow-lg shadow-rose-500/40 transition-all ${
        disabled
          ? 'cursor-not-allowed opacity-40'
          : 'hover:scale-105 hover:shadow-xl hover:shadow-rose-500/50 active:scale-95'
      }`}
    >
      <span className="absolute inset-0 rounded-full bg-gradient-to-br from-rose-400 to-rose-600 opacity-0 blur-xl transition-opacity group-hover:opacity-60" />
      <span className="relative h-7 w-7 rounded-full bg-white/95 transition-transform group-hover:scale-110" />
    </button>
  );
}

function StopButton({ onClick, disabled = false }: { onClick: () => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label="Stop recording"
      className={`group relative flex h-20 w-20 items-center justify-center rounded-full bg-gradient-to-br from-rose-500 to-rose-600 shadow-lg shadow-rose-500/40 transition-all ${
        disabled
          ? 'cursor-not-allowed opacity-60'
          : 'hover:scale-105 active:scale-95 recording-glow'
      }`}
    >
      {disabled ? (
        <span className="h-7 w-7 animate-spin rounded-full border-2 border-white/40 border-t-white/95" />
      ) : (
        <span className="relative h-7 w-7 rounded-md bg-white/95 transition-transform group-hover:scale-90" />
      )}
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
