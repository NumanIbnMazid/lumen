import { useSettings } from '../hooks/useSettings.js';

export function SettingsSaveStatus() {
  const { saveError, saving, flushQueuedSave } = useSettings();
  if (!saveError) return null;
  return (
    <div
      role="alert"
      className="flex flex-wrap items-center gap-3 px-5 py-3 text-sm"
      style={{ color: 'var(--lumen-status-warn-text)', background: 'var(--lumen-status-warn-bg)' }}
    >
      <p>{saveError}</p>
      <button
        type="button"
        disabled={saving}
        className="rounded px-3 py-2 underline lumen-interactive-hover"
        onClick={() => void flushQueuedSave()}
      >
        Retry saving settings
      </button>
    </div>
  );
}
