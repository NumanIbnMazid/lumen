import { type ModelName, WHISPER_MODELS, useModels } from '../hooks/useModels.js';

interface Props {
  value: ModelName;
  onChange: (name: ModelName) => void;
  /** When true, pressing Download triggers an inline download. Disable to
   *  defer downloads to a separate flow (e.g. the first-run wizard). */
  allowDownload?: boolean;
}

export function WhisperModelPicker({ value, onChange, allowDownload = true }: Props) {
  const { isInstalled, downloading, download, cancel } = useModels();
  const activeDownload = downloading?.model;

  return (
    <div className="flex flex-col gap-2">
      <select
        className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm text-white outline-none focus:glass-input-focus"
        value={value}
        onChange={(e) => onChange(e.target.value as ModelName)}
        disabled={!!activeDownload}
      >
        {WHISPER_MODELS.map((m) => (
          <option key={m.name} value={m.name}>
            {m.name} — {m.diskSize} · {m.accuracy} accuracy · {m.speed}
            {isInstalled(m.name) ? ' ✓ installed' : ''}
          </option>
        ))}
      </select>

      <p className="text-[11px] leading-snug text-white/45">
        {WHISPER_MODELS.find((m) => m.name === value)?.blurb}
      </p>

      {!isInstalled(value) && allowDownload && !activeDownload && (
        <button
          type="button"
          onClick={() => void download(value)}
          className="self-start rounded-full bg-indigo-500/30 px-4 py-1.5 text-xs font-semibold text-indigo-100 transition-colors hover:bg-indigo-500/50"
        >
          Download {value}
        </button>
      )}

      {activeDownload === value && downloading && (
        <DownloadBar
          file={downloading.file}
          downloaded={downloading.downloaded}
          total={downloading.total}
          bytesPerSec={downloading.bytesPerSec}
          onCancel={() => void cancel()}
        />
      )}

      {activeDownload && activeDownload !== value && (
        <p className="text-[11px] italic text-white/40">Downloading {activeDownload}…</p>
      )}
    </div>
  );
}

function DownloadBar({
  file,
  downloaded,
  total,
  bytesPerSec,
  onCancel,
}: {
  file: string;
  downloaded: number;
  total: number;
  bytesPerSec: number;
  onCancel: () => void;
}) {
  const indeterminate = total === 0;
  const pct = indeterminate ? 0 : Math.min(100, (downloaded / total) * 100);
  const etaSec =
    bytesPerSec > 0 && total > 0
      ? Math.max(0, Math.ceil((total - downloaded) / bytesPerSec))
      : null;

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-2">
        <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/10">
          {indeterminate ? (
            <div className="h-full w-1/3 animate-pulse bg-gradient-to-r from-indigo-400 to-fuchsia-400" />
          ) : (
            <div
              className="h-full bg-gradient-to-r from-indigo-400 to-fuchsia-400 transition-[width] duration-200"
              style={{ width: `${pct}%` }}
            />
          )}
        </div>
        <button
          type="button"
          onClick={onCancel}
          aria-label="Cancel download"
          className="rounded-full bg-white/[0.06] px-3 py-1 text-[10px] font-medium text-white/70 transition-colors hover:bg-rose-500/30 hover:text-rose-100"
        >
          Cancel
        </button>
      </div>
      <div className="flex items-baseline justify-between gap-3 text-[10px] tabular-nums text-white/45">
        <span className="truncate">{file ? file : 'Connecting…'}</span>
        <span className="shrink-0 whitespace-nowrap">
          {indeterminate
            ? ''
            : `${formatBytes(downloaded)} / ${formatBytes(total)} · ${pct.toFixed(0)}%`}
        </span>
      </div>
      <div className="flex items-baseline justify-between gap-3 text-[10px] tabular-nums text-white/35">
        <span>{bytesPerSec > 0 ? `${formatBytes(bytesPerSec)}/s` : ''}</span>
        <span>{etaSec !== null ? `${formatEta(etaSec)} left` : ''}</span>
      </div>
    </div>
  );
}

function formatEta(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  if (m < 60) return `${m}m ${s.toString().padStart(2, '0')}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${(m % 60).toString().padStart(2, '0')}m`;
}

function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}
