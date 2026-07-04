import { formatUsd } from '@lumen/pricing-presentation';
import type {
  SpeechmaticsUsageChannel,
  VendorUsageBreakdownRow,
  VendorUsageSummaryExtended,
} from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { AdminGuidePanel, AdminHelpButton } from '../components/ui/AdminGuide.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { StatCard } from '../components/ui/StatCard.js';
import {
  VendorPeriodSelector,
  type VendorPeriodState,
  defaultVendorPeriodState,
  vendorPeriodToQuery,
} from '../components/vendor/VendorPeriodSelector.js';
import {
  fetchVendorUsage,
  recordAssemblyAiVendorSnapshot,
  recordSpeechmaticsPortalSnapshot,
  syncSpeechmaticsVendorUsage,
} from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';
import {
  formatDurationSeconds,
  parseDurationToSeconds,
  parseOptionalHoursToSeconds,
} from '../lib/vendor-duration.js';

const sourceTone = {
  speechmatics_api: 'info',
  speechmatics_portal: 'success',
  manual: 'warn',
  unavailable: 'neutral',
  not_synced: 'neutral',
} as const;

const PORTAL_CHANNEL_FIELDS: Array<{ key: SpeechmaticsUsageChannel; label: string }> = [
  { key: 'rt_standard', label: 'Realtime · Standard (hr)' },
  { key: 'rt_enhanced', label: 'Realtime · Enhanced (hr)' },
  { key: 'batch_standard', label: 'Batch · Standard (hr)' },
  { key: 'batch_enhanced', label: 'Batch · Enhanced (hr)' },
];

function breakdownUsageCell(row: VendorUsageBreakdownRow): string {
  if (row.billableSeconds != null && row.billableSeconds > 0) {
    return formatDurationSeconds(row.billableSeconds);
  }
  const tokens = (row.inTokens ?? 0) + (row.outTokens ?? 0);
  if (tokens > 0) return `${tokens.toLocaleString()} tokens`;
  if (row.eventCount != null) return `${row.eventCount.toLocaleString()} events`;
  return '—';
}

export function VendorOpsPage() {
  const [periodState, setPeriodState] = useState<VendorPeriodState>(defaultVendorPeriodState);
  const [appliedQuery, setAppliedQuery] = useState(() =>
    vendorPeriodToQuery(defaultVendorPeriodState())
  );
  const [summary, setSummary] = useState<VendorUsageSummaryExtended | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [assemblyCost, setAssemblyCost] = useState('');
  const [recordingAssembly, setRecordingAssembly] = useState(false);
  const [portalCost, setPortalCost] = useState('');
  const [portalDuration, setPortalDuration] = useState('');
  const [portalChannels, setPortalChannels] = useState<Record<SpeechmaticsUsageChannel, string>>({
    rt_standard: '',
    rt_enhanced: '',
    batch_standard: '',
    batch_enhanced: '',
  });
  const [recordingPortal, setRecordingPortal] = useState(false);

  const loadSummary = useCallback(
    (query = appliedQuery) => {
      setLoading(true);
      setError(null);
      return fetchVendorUsage(query)
        .then(setSummary)
        .catch((e) => setError(e instanceof Error ? e.message : String(e)))
        .finally(() => setLoading(false));
    },
    [appliedQuery]
  );

  useEffect(() => {
    void loadSummary(appliedQuery);
  }, [appliedQuery, loadSummary]);

  const applyPeriod = () => {
    const query = vendorPeriodToQuery(periodState);
    setAppliedQuery(query);
  };

  const syncSpeechmatics = async () => {
    setSyncing(true);
    setError(null);
    try {
      const res = await syncSpeechmaticsVendorUsage(appliedQuery);
      setSummary(res.summary);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSyncing(false);
    }
  };

  const submitAssemblySnapshot = async () => {
    const cost = Number.parseFloat(assemblyCost);
    if (!Number.isFinite(cost) || cost < 0) {
      setError('Enter a valid spend amount (USD) for the selected period');
      return;
    }
    setRecordingAssembly(true);
    setError(null);
    try {
      const res = await recordAssemblyAiVendorSnapshot(
        {
          provider: 'assemblyai',
          reportedCostUsd: cost,
          ...(summary?.periodStart !== undefined ? { periodStart: summary.periodStart } : {}),
          ...(summary?.periodEnd !== undefined ? { periodEnd: summary.periodEnd } : {}),
        },
        appliedQuery
      );
      setSummary(res.summary);
      setAssemblyCost('');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRecordingAssembly(false);
    }
  };

  const submitPortalSnapshot = async () => {
    const cost = Number.parseFloat(portalCost);
    if (!Number.isFinite(cost) || cost < 0) {
      setError('Enter the portal invoice amount (USD) for the selected period');
      return;
    }
    const billableSeconds = parseDurationToSeconds(portalDuration);
    if (billableSeconds == null || billableSeconds <= 0) {
      setError('Enter total portal hours (e.g. 32:28:03 or 32.47)');
      return;
    }
    const breakdown = PORTAL_CHANNEL_FIELDS.flatMap(({ key }) => {
      const seconds = parseOptionalHoursToSeconds(portalChannels[key]);
      if (seconds == null || seconds <= 0) return [];
      return [{ channel: key, billableSeconds: seconds }];
    });

    setRecordingPortal(true);
    setError(null);
    try {
      const res = await recordSpeechmaticsPortalSnapshot(
        {
          reportedCostUsd: cost,
          billableSeconds,
          ...(breakdown.length > 0 ? { breakdown } : {}),
          ...(summary?.periodStart !== undefined ? { periodStart: summary.periodStart } : {}),
          ...(summary?.periodEnd !== undefined ? { periodEnd: summary.periodEnd } : {}),
        },
        appliedQuery
      );
      setSummary(res.summary);
      setPortalCost('');
      setPortalDuration('');
      setPortalChannels({
        rt_standard: '',
        rt_enhanced: '',
        batch_standard: '',
        batch_enhanced: '',
      });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRecordingPortal(false);
    }
  };

  const breakdownColumns = useMemo<ColumnDef<VendorUsageBreakdownRow>[]>(
    () => [
      {
        accessorKey: 'label',
        header: 'Channel',
        cell: ({ row }) => (
          <span className="flex flex-col">
            <span className="font-medium">{row.original.label}</span>
            <span className="text-xs text-slate-500">{row.original.provider}</span>
          </span>
        ),
      },
      {
        id: 'internal',
        header: 'Internal (Lumen)',
        cell: ({ row }) => (
          <span className="flex flex-col tabular-nums">
            <span>{formatUsd(row.original.internalEstCostUsd)}</span>
            <span className="text-xs text-slate-500">{breakdownUsageCell(row.original)}</span>
          </span>
        ),
      },
      {
        id: 'vendorApi',
        header: 'Vendor API',
        cell: ({ row }) => {
          const cost = row.original.vendorApiCostUsd;
          const seconds = row.original.vendorApiBillableSeconds;
          return (
            <span className="flex flex-col tabular-nums">
              <span>{cost != null ? formatUsd(cost) : '—'}</span>
              <span className="text-xs text-slate-500">
                {seconds != null && seconds > 0 ? formatDurationSeconds(seconds) : '—'}
              </span>
            </span>
          );
        },
      },
      {
        id: 'portal',
        header: 'Portal invoice',
        cell: ({ row }) => {
          const cost = row.original.portalCostUsd;
          const seconds = row.original.portalBillableSeconds;
          return (
            <span className="flex flex-col tabular-nums">
              <span>{cost != null ? formatUsd(cost) : '—'}</span>
              <span className="text-xs text-slate-500">
                {seconds != null && seconds > 0 ? formatDurationSeconds(seconds) : '—'}
              </span>
            </span>
          );
        },
      },
    ],
    []
  );

  const reconciliationColumns = useMemo<
    ColumnDef<VendorUsageSummaryExtended['reconciliation'][number]>[]
  >(
    () => [
      { accessorKey: 'provider', header: 'Provider' },
      {
        accessorKey: 'internalEstCostUsd',
        header: 'Internal est.',
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'vendorReportedCostUsd',
        header: 'Vendor API',
        cell: ({ getValue }) => {
          const v = getValue<number | null>();
          return v != null ? formatUsd(v) : '—';
        },
      },
      {
        accessorKey: 'portalReportedCostUsd',
        header: 'Portal invoice',
        cell: ({ getValue }) => {
          const v = getValue<number | null>();
          return v != null ? formatUsd(v) : '—';
        },
      },
      {
        accessorKey: 'deltaCostUsd',
        header: 'Delta',
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'vendorSource',
        header: 'Source',
        cell: ({ getValue }) => (
          <Badge tone={sourceTone[getValue<keyof typeof sourceTone>()] ?? 'neutral'}>
            {getValue<string>()}
          </Badge>
        ),
      },
      {
        accessorKey: 'lastSyncedAt',
        header: 'Last sync',
        cell: ({ getValue }) => {
          const v = getValue<number | null>();
          return v != null ? formatWhen(v) : '—';
        },
      },
    ],
    []
  );

  const providerColumns = useMemo<ColumnDef<VendorUsageSummaryExtended['byProvider'][number]>[]>(
    () => [
      { accessorKey: 'provider', header: sortableHeader('Provider') },
      {
        accessorKey: 'billableHours',
        header: sortableHeader('STT hours'),
        cell: ({ getValue }) => `${getValue<number>().toFixed(2)} hr`,
      },
      {
        accessorKey: 'inTokens',
        header: 'LLM in tokens',
        cell: ({ getValue }) => getValue<number>().toLocaleString(),
      },
      {
        accessorKey: 'outTokens',
        header: 'LLM out tokens',
        cell: ({ getValue }) => getValue<number>().toLocaleString(),
      },
      {
        accessorKey: 'eventCount',
        header: 'Events',
        cell: ({ getValue }) => getValue<number>().toLocaleString(),
      },
      {
        accessorKey: 'estCostUsd',
        header: sortableHeader('Est. spend'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
    ],
    []
  );

  const billingColumns = useMemo<
    ColumnDef<VendorUsageSummaryExtended['activeSubscriptions'][number]>[]
  >(
    () => [
      {
        id: 'user',
        accessorFn: (row) => row.email ?? row.userId,
        header: sortableHeader('Subscriber'),
        cell: ({ row }) => (
          <span className="flex flex-col">
            <span className="font-medium">{row.original.email ?? row.original.userId}</span>
            {row.original.email ? (
              <span className="font-mono text-[11px] text-slate-500">{row.original.userId}</span>
            ) : null}
          </span>
        ),
      },
      { accessorKey: 'planDisplayName', header: sortableHeader('Plan') },
      { accessorKey: 'status', header: 'Status' },
      {
        accessorKey: 'priceUsd',
        header: 'MRR',
        cell: ({ getValue }) => formatUsd(getValue<number>(), 0),
      },
      {
        accessorKey: 'currentPeriodEnd',
        header: sortableHeader('Next billing'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
    ],
    []
  );

  if (loading && !summary) return <Spinner label="Loading vendor ops…" />;

  const costSummary = summary?.costSummary;

  return (
    <>
      <PageHeader
        title="Vendor ops"
        description="Internal usage ledger, vendor reconciliation, and subscription billing cycles."
        action={
          <div className="flex flex-wrap gap-2">
            <AdminHelpButton guideId="vendor-ops" />
            <Button variant="secondary" disabled={syncing} onClick={syncSpeechmatics}>
              {syncing ? 'Syncing…' : 'Sync Speechmatics'}
            </Button>
            <button
              type="button"
              className="rounded-lg border border-slate-200 px-3 py-1.5 text-sm text-slate-700 hover:bg-slate-50"
              onClick={() => void loadSummary()}
            >
              Refresh
            </button>
          </div>
        }
      />

      <AdminGuidePanel guideId="vendor-ops" />

      <div className="mb-6">
        <VendorPeriodSelector
          value={periodState}
          onChange={setPeriodState}
          onApply={applyPeriod}
          applying={loading}
        />
      </div>

      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      {summary ? (
        <>
          <div className="mb-4 rounded-lg border border-slate-200 bg-slate-50 px-4 py-3 text-sm">
            <p className="font-semibold text-slate-900">{summary.periodLabel}</p>
            <p className="mt-1 text-slate-600">{summary.periodDescription}</p>
            <p className="mt-2 text-xs text-indigo-800">{summary.speechmaticsPortalHint}</p>
          </div>

          <div className="mb-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
            <StatCard
              label="Internal est. (Lumen)"
              value={formatUsd(costSummary?.internalEstCostUsd ?? summary.totalEstCostUsd)}
              {...(costSummary
                ? {
                    hint: `${costSummary.internalBillableHours.toFixed(2)} hr STT in ledger`,
                  }
                : {})}
            />
            <StatCard
              label="Vendor API (Speechmatics)"
              value={
                costSummary?.vendorApiEstCostUsd != null
                  ? formatUsd(costSummary.vendorApiEstCostUsd)
                  : '—'
              }
              hint={
                costSummary?.vendorApiBillableHours != null
                  ? `${costSummary.vendorApiBillableHours.toFixed(2)} hr (batch API)`
                  : 'Run Sync Speechmatics'
              }
            />
            <StatCard
              label="Portal invoice"
              value={
                costSummary?.portalInvoiceCostUsd != null
                  ? formatUsd(costSummary.portalInvoiceCostUsd)
                  : '—'
              }
              hint={
                costSummary?.portalBillableHours != null
                  ? `${costSummary.portalBillableHours.toFixed(2)} hr (portal row)`
                  : 'Record portal snapshot below'
              }
            />
            <StatCard
              label="Active subscriptions"
              value={summary.activeSubscriptions.length}
              hint="Paddle — not filtered by period"
            />
            <StatCard
              label="Last vendor sync"
              value={summary.lastVendorSyncAt ? formatWhen(summary.lastVendorSyncAt) : 'Never'}
              hint="API or portal snapshot"
            />
          </div>

          {costSummary?.ledgerCoverageNote ? (
            <p className="mb-4 rounded-lg border border-amber-200 bg-amber-50 px-4 py-2 text-sm text-amber-900">
              {costSummary.ledgerCoverageNote}
            </p>
          ) : null}

          <p className="mb-2 text-xs text-slate-500">{summary.note}</p>
          <p className="mb-6 text-xs text-slate-500">{summary.speechmaticsBillingNote}</p>

          <Card className="mb-6" title="Reconciliation">
            <AdminTable
              data={summary.reconciliation}
              columns={reconciliationColumns}
              hint="Internal ledger vs Speechmatics usage API vs portal invoice (authoritative for billing)."
              searchPlaceholder="Filter providers…"
            />
          </Card>

          <Card className="mb-6" title="Speechmatics portal snapshot">
            <p className="mb-3 text-sm text-slate-600">
              Copy the invoice row from your Speechmatics dashboard (Payments tab). Use{' '}
              <strong>Speechmatics — prior invoice</strong> for the period due on the 1st. Optional
              channel hours match the Realtime/Batch · Standard/Enhanced breakdown in the portal.
            </p>
            <div className="flex flex-wrap items-end gap-3">
              <label className="text-sm">
                <span className="font-medium text-slate-700">Invoice amount (USD)</span>
                <input
                  type="number"
                  min={0}
                  step="0.01"
                  className="mt-1 block w-40 rounded-lg border border-slate-200 px-3 py-2"
                  value={portalCost}
                  onChange={(e) => setPortalCost(e.target.value)}
                  placeholder="6.51"
                />
              </label>
              <label className="text-sm">
                <span className="font-medium text-slate-700">Total hours</span>
                <input
                  type="text"
                  className="mt-1 block w-40 rounded-lg border border-slate-200 px-3 py-2 font-mono text-sm"
                  value={portalDuration}
                  onChange={(e) => setPortalDuration(e.target.value)}
                  placeholder="32:28:03"
                />
              </label>
            </div>
            <div className="mt-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
              {PORTAL_CHANNEL_FIELDS.map(({ key, label }) => (
                <label key={key} className="text-sm">
                  <span className="font-medium text-slate-700">{label}</span>
                  <input
                    type="number"
                    min={0}
                    step="0.01"
                    className="mt-1 block w-full rounded-lg border border-slate-200 px-3 py-2"
                    value={portalChannels[key]}
                    onChange={(e) =>
                      setPortalChannels((prev) => ({ ...prev, [key]: e.target.value }))
                    }
                    placeholder="optional"
                  />
                </label>
              ))}
            </div>
            <div className="mt-4">
              <Button disabled={recordingPortal} onClick={submitPortalSnapshot}>
                {recordingPortal ? 'Saving…' : 'Record portal snapshot'}
              </Button>
            </div>
          </Card>

          <Card className="mb-6" title="Usage breakdown">
            <AdminTable
              data={summary.usageBreakdown}
              columns={breakdownColumns}
              hint="Compare managed ingest vs Speechmatics API vs portal invoice by channel."
              searchPlaceholder="Filter channels…"
            />
          </Card>

          <Card className="mb-6" title="Manual AssemblyAI snapshot">
            <p className="mb-3 text-sm text-slate-600">
              AssemblyAI has no public billing API — enter spend from their dashboard for the
              selected period above.
            </p>
            <div className="flex flex-wrap items-end gap-3">
              <label className="text-sm">
                <span className="font-medium text-slate-700">Reported spend (USD)</span>
                <input
                  type="number"
                  min={0}
                  step="0.01"
                  className="mt-1 block w-40 rounded-lg border border-slate-200 px-3 py-2"
                  value={assemblyCost}
                  onChange={(e) => setAssemblyCost(e.target.value)}
                  placeholder="0.00"
                />
              </label>
              <Button disabled={recordingAssembly} onClick={submitAssemblySnapshot}>
                {recordingAssembly ? 'Saving…' : 'Record snapshot'}
              </Button>
            </div>
          </Card>

          <Card className="mb-6" title="Spend by provider">
            <AdminTable
              data={summary.byProvider}
              columns={providerColumns}
              hint={null}
              searchPlaceholder="Filter providers…"
            />
          </Card>

          <Card className="mb-6" title="Usage by event kind">
            <ul className="divide-y divide-slate-100 text-sm">
              {summary.byKind.length === 0 ? (
                <li className="py-4 text-slate-500">No usage recorded this period.</li>
              ) : (
                summary.byKind.map((row) => (
                  <li
                    key={row.kind}
                    className="flex flex-wrap items-center justify-between gap-2 py-3"
                  >
                    <div>
                      <p className="font-medium text-slate-900">{row.label ?? row.kind}</p>
                      <p className="text-xs text-slate-500">
                        {row.provider}
                        {row.channel ? ` · ${row.channel}` : ''} · {row.eventCount.toLocaleString()}{' '}
                        events
                        {row.billableSeconds > 0
                          ? ` · ${(row.billableSeconds / 3600).toFixed(2)} hr STT`
                          : ''}
                        {row.inTokens + row.outTokens > 0
                          ? ` · ${(row.inTokens + row.outTokens).toLocaleString()} tokens`
                          : ''}
                      </p>
                    </div>
                    <span className="font-medium tabular-nums">{formatUsd(row.estCostUsd)}</span>
                  </li>
                ))
              )}
            </ul>
          </Card>

          <Card title="Billing cycles" description="Next renewal per active subscriber (Paddle).">
            <AdminTable
              data={summary.activeSubscriptions}
              columns={billingColumns}
              searchPlaceholder="Search subscribers…"
              hint={null}
            />
          </Card>
        </>
      ) : null}
    </>
  );
}
