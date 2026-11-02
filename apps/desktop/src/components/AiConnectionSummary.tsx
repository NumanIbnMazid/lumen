import { Link } from 'react-router-dom';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { useSettings } from '../hooks/useSettings.js';
import { legacyOpenAiEffort, selectedAi } from '../lib/personalAiModels.js';

export function AiConnectionSummary() {
  const { settings, saving, autosavePending, saveError } = useSettings();
  const { status, loading } = useCloudEntitlements();
  if (!settings || loading) return <p className="text-xs">Loading AI connection…</p>;
  const managed =
    status.managedMode ||
    !!status.apiBase ||
    ['true', '1'].includes(import.meta.env.VITE_LUMEN_MANAGED_RELEASE ?? '');
  const selection = selectedAi(settings);
  const legacyEffort = legacyOpenAiEffort('openai', selection.model);
  const effortLabel =
    selection.provider === 'assemblyai' && legacyEffort
      ? `Lumen default (${legacyEffort})`
      : !selection.effort || selection.effort === 'default'
        ? selection.provider === 'openai' && !selection.effort && legacyEffort
          ? legacyEffort
          : 'Provider default'
        : selection.effort;
  return (
    <div
      className="mb-3 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs"
      style={{ color: 'var(--lumen-text-secondary)' }}
    >
      {(saving || autosavePending) && (
        <span>{saveError ? 'Settings changes are not saved' : 'Saving settings…'}</span>
      )}
      {managed ? (
        <span>Managed AI · {status.config?.chatModel ?? 'Service model'}</span>
      ) : (
        <>
          <span>
            {selection.configured
              ? 'Configured, access checked on send'
              : 'Disconnected: configure your connection'}
          </span>
          <span>
            {selection.provider} ·{' '}
            {selection.model ||
              (selection.provider === 'claude-code' ? 'CLI default' : 'No model selected')}
          </span>
          <span>Requested effort: {effortLabel}</span>
        </>
      )}
      <Link
        className="rounded px-1 py-1 underline lumen-interactive-hover"
        to="/settings?tab=recap"
      >
        Change AI settings
      </Link>
    </div>
  );
}
