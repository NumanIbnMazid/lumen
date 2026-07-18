import type { EffectiveManagedConfig } from '@lumen/shared-contracts';
import { useEffect, useState } from 'react';
import { fetchUserEffectiveConfig } from '../../lib/admin-api.js';
import { Badge } from '../ui/Badge.js';
import { DetailGrid } from '../ui/DetailDrawer.js';
import { Spinner } from '../ui/Spinner.js';

function lockBadge(locked: boolean) {
  return locked ? <Badge tone="neutral">Locked</Badge> : <Badge tone="info">User-adjustable</Badge>;
}

function policyRow(label: string, value: string, locked: boolean) {
  return {
    label,
    value: (
      <span className="inline-flex items-center gap-2">
        <span>{value}</span>
        {lockBadge(locked)}
      </span>
    ),
  };
}

function gridFromConfig(config: EffectiveManagedConfig) {
  return [
    policyRow('Live STT', config.liveAccuracy.value, config.liveAccuracy.locked),
    policyRow('Batch STT', config.batchAccuracy.value, config.batchAccuracy.locked),
    policyRow('Transcript mode', config.transcriptLatency.value, config.transcriptLatency.locked),
    policyRow('Region', config.region.value, config.region.locked),
    { label: 'Recap model', value: config.recapModel },
    { label: 'Chat model', value: config.chatModel },
    { label: 'Max speakers', value: String(config.maxSpeakers) },
    { label: 'Speaker threshold', value: config.speakerThreshold.toFixed(2) },
    { label: 'Acoustic match threshold', value: config.acousticMatchThreshold.toFixed(2) },
    { label: 'Local context advance', value: `${config.localContextAdvanceMs} ms` },
    {
      label: 'Soniox endpoints',
      value: config.sonioxEndpointing.enabled
        ? `Level ${config.sonioxEndpointing.latencyAdjustmentLevel} · ${config.sonioxEndpointing.maxDelayMs} ms max`
        : 'Off',
    },
    {
      label: 'Post-meeting batch',
      value: config.postMeetingBatchEnabled ? 'Enabled' : 'Off',
    },
  ];
}

export function EffectiveConfigPreview({ userId }: { userId: string }) {
  const [config, setConfig] = useState<EffectiveManagedConfig | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setLoading(true);
    setError(null);
    void fetchUserEffectiveConfig(userId)
      .then(({ config: c }) => setConfig(c))
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, [userId]);

  if (loading) return <Spinner label="Loading effective config…" />;
  if (error) return <p className="text-sm text-rose-600">{error}</p>;
  if (!config) return null;

  return (
    <>
      <p className="mb-3 text-xs text-slate-500">
        What the desktop receives via <code className="text-[11px]">/me/config</code> after merging
        global defaults, plan profile, and any user override.
      </p>
      <DetailGrid items={gridFromConfig(config)} />
    </>
  );
}
