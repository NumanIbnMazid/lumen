import type { RateCardComparisonRow } from '@lumen/billing-core';
import { VENDOR_PRICING_REFERENCE, lookupVendorReference } from '@lumen/billing-core';
import { formatPercent, formatUsd } from '@lumen/pricing-presentation';
import type { PricingAlert } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useEffect, useMemo, useState } from 'react';
import { VendorComparisonTable } from '../components/pricing/VendorComparisonTable.js';
import { AdminGuidePanel, AdminHelpButton } from '../components/ui/AdminGuide.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { DetailDrawer, DetailGrid, DetailSection } from '../components/ui/DetailDrawer.js';
import { EmptyState } from '../components/ui/Feedback.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { VendorSourceLink } from '../components/ui/VendorSourceLink.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { deletePricingAlert, fetchPricingMonitorReport } from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';

export function PricingPage() {
  const { data, loading, runMonitor, runningMonitor, resolveAlert, busyAlertId, reload } =
    useAdminData();
  const [selected, setSelected] = useState<PricingAlert | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<RateCardComparisonRow[]>([]);
  const [referenceSource, setReferenceSource] = useState<string>('');

  const loadReport = () => {
    fetchPricingMonitorReport()
      .then((r) => {
        setReport(r.report);
        setReferenceSource(r.referenceSource);
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  };

  // biome-ignore lint/correctness/useExhaustiveDependencies: load once on mount
  useEffect(() => {
    loadReport();
  }, []);

  const handleRunMonitor = async () => {
    setError(null);
    await runMonitor();
    loadReport();
  };

  const pendingColumns = useMemo<ColumnDef<PricingAlert>[]>(
    () => [
      {
        id: 'service',
        accessorFn: (row) => `${row.provider}/${row.sku}`,
        header: sortableHeader('Service'),
        cell: ({ row }) => (
          <span className="font-medium">
            {row.original.provider} · {row.original.sku}
          </span>
        ),
      },
      {
        id: 'delta',
        accessorFn: (row) => row.deltaFraction,
        header: sortableHeader('Change'),
        cell: ({ row }) => formatPercent(row.original.deltaFraction),
      },
      {
        accessorKey: 'detectedAt',
        header: sortableHeader('Detected'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
      {
        accessorKey: 'status',
        header: 'Status',
        cell: () => <Badge tone="warn">pending</Badge>,
      },
    ],
    []
  );

  const historyColumns = useMemo<ColumnDef<PricingAlert>[]>(
    () => [
      {
        id: 'service',
        accessorFn: (row) => `${row.provider}/${row.sku}`,
        header: sortableHeader('Service'),
        cell: ({ row }) => (
          <span className="font-medium">
            {row.original.provider} · {row.original.sku}
          </span>
        ),
      },
      {
        accessorKey: 'status',
        header: sortableHeader('Outcome'),
        cell: ({ getValue }) => (
          <Badge tone={getValue<string>() === 'approved' ? 'success' : 'neutral'}>
            {getValue<string>()}
          </Badge>
        ),
      },
      {
        id: 'delta',
        accessorFn: (row) => row.deltaFraction,
        header: 'Change',
        cell: ({ row }) => formatPercent(row.original.deltaFraction),
      },
      {
        accessorKey: 'detectedAt',
        header: sortableHeader('Detected'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
    ],
    []
  );

  const removeAlert = async () => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      await deletePricingAlert(selected.id);
      await reload();
      setConfirmDelete(false);
      setSelected(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (loading && !data) return <Spinner label="Loading pricing inbox…" />;
  if (!data) return null;

  const pending = data.alerts.filter((a) => a.status === 'pending');
  const resolved = data.alerts.filter((a) => a.status !== 'pending');
  const isPending = selected?.status === 'pending';

  return (
    <>
      <PageHeader
        title="Pricing inbox"
        description="Review vendor price drift — click a row for details and actions."
        action={
          <div className="flex flex-wrap gap-2">
            <AdminHelpButton guideId="pricing-inbox" />
            <Button onClick={() => void handleRunMonitor()} disabled={runningMonitor}>
              {runningMonitor ? 'Running monitor…' : 'Run monitor now'}
            </Button>
          </div>
        }
      />
      <AdminGuidePanel guideId="pricing-inbox" />

      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      <Card className="mb-6" title="Monitor status">
        <dl className="grid gap-4 text-sm sm:grid-cols-2 lg:grid-cols-4">
          <div>
            <dt className="text-slate-500">Last run</dt>
            <dd className="font-medium">{formatWhen(data.monitor.lastRunAt)}</dd>
          </div>
          <div>
            <dt className="text-slate-500">Interval</dt>
            <dd className="font-medium">
              every {Math.round(data.monitor.intervalMs / 3_600_000)}h
            </dd>
          </div>
          <div>
            <dt className="text-slate-500">Reference</dt>
            <dd className="font-mono text-xs">{data.monitor.referenceSource}</dd>
          </div>
          <div>
            <dt className="text-slate-500">Pending alerts</dt>
            <dd className="font-medium">{data.monitor.pendingAlertCount}</dd>
          </div>
        </dl>
      </Card>

      <Card className="mb-6" title="Vendor price reconciliation">
        <p className="mb-4 text-sm text-slate-600">
          Compares stored dashboard rate cards against the official vendor catalogue
          {referenceSource.startsWith('http') ? (
            <>
              {' '}
              (<VendorSourceLink url={referenceSource} label="remote feed" />)
            </>
          ) : (
            <> ({referenceSource})</>
          )}
          . Highlighted rows need review — approve in the inbox or update rate cards.
        </p>
        <VendorComparisonTable rows={report} />
      </Card>

      <Card className="mb-6" title="Pending review">
        {pending.length === 0 ? (
          <EmptyState title="Inbox clear" description="No vendor price drift awaiting approval." />
        ) : (
          <AdminTable
            data={pending}
            columns={pendingColumns}
            searchPlaceholder="Search pending alerts…"
            onRowClick={setSelected}
            emptyTitle="No pending alerts"
          />
        )}
      </Card>

      {resolved.length > 0 ? (
        <Card title="History">
          <AdminTable
            data={resolved}
            columns={historyColumns}
            searchPlaceholder="Search resolved alerts…"
            pageSize={10}
            onRowClick={setSelected}
            emptyTitle="No history"
          />
        </Card>
      ) : null}

      <DetailDrawer
        open={!!selected}
        title={selected ? `${selected.provider} · ${selected.sku}` : 'Pricing alert'}
        {...(selected ? { subtitle: selected.id } : {})}
        onClose={() => setSelected(null)}
        footer={
          selected ? (
            <>
              {isPending ? (
                <>
                  <Button
                    disabled={busyAlertId === selected.id || busy}
                    onClick={async () => {
                      await resolveAlert(selected.id, 'approve');
                      setSelected(null);
                    }}
                  >
                    Approve & update
                  </Button>
                  <Button
                    variant="secondary"
                    disabled={busyAlertId === selected.id || busy}
                    onClick={async () => {
                      await resolveAlert(selected.id, 'dismiss');
                      setSelected(null);
                    }}
                  >
                    Dismiss
                  </Button>
                </>
              ) : null}
              <Button variant="danger" onClick={() => setConfirmDelete(true)}>
                Delete
              </Button>
            </>
          ) : null
        }
      >
        {selected ? (
          <>
            <DetailSection title="Drift summary">
              <DetailGrid
                items={[
                  { label: 'Provider', value: selected.provider },
                  { label: 'SKU', value: selected.sku },
                  { label: 'Unit', value: selected.unit },
                  { label: 'Status', value: selected.status },
                  {
                    label: 'Stored cost',
                    value: formatUsd(selected.previousUnitCostUsd, 4),
                  },
                  {
                    label: 'Observed cost',
                    value: formatUsd(selected.observedUnitCostUsd, 4),
                  },
                  { label: 'Delta', value: formatPercent(selected.deltaFraction) },
                  { label: 'Detected', value: formatWhen(selected.detectedAt) },
                  { label: 'Reference', value: selected.referenceSource ?? '—' },
                  {
                    label: 'Official source',
                    value: (() => {
                      const ref = lookupVendorReference(
                        selected.provider,
                        selected.sku,
                        selected.unit,
                        VENDOR_PRICING_REFERENCE
                      );
                      return ref?.sourceUrl ? (
                        <VendorSourceLink url={ref.sourceUrl} label={ref.source} />
                      ) : (
                        '—'
                      );
                    })(),
                  },
                ]}
              />
            </DetailSection>
          </>
        ) : null}
      </DetailDrawer>

      <ConfirmDialog
        open={confirmDelete}
        title="Delete pricing alert?"
        description="Removes this alert from the inbox history."
        busy={busy}
        onCancel={() => setConfirmDelete(false)}
        onConfirm={() => void removeAlert()}
      />
    </>
  );
}
