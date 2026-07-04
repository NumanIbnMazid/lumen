import type { AdminRevenueReport } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Card } from '../components/ui/Card.js';
import { ErrorBanner } from '../components/ui/Feedback.js';
import { FormField, Input, Select } from '../components/ui/FormField.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { StatCard } from '../components/ui/StatCard.js';
import { fetchRevenueReport } from '../lib/admin-api.js';
import { formatUsd, formatWhen } from '../lib/format.js';

type RangePreset = 'month' | 'quarter' | 'ytd' | 'last_month' | 'custom';

function startOfMonth(d: Date): Date {
  return new Date(d.getFullYear(), d.getMonth(), 1);
}

function rangeForPreset(preset: RangePreset): { fromMs: number; toMs: number } {
  const now = new Date();
  const end = now.getTime() + 60_000;
  switch (preset) {
    case 'month':
      return { fromMs: startOfMonth(now).getTime(), toMs: end };
    case 'last_month': {
      const start = startOfMonth(now);
      start.setMonth(start.getMonth() - 1);
      const endLast = startOfMonth(now).getTime();
      return { fromMs: start.getTime(), toMs: endLast };
    }
    case 'quarter':
      return { fromMs: now.getTime() - 90 * 86_400_000, toMs: end };
    case 'ytd':
      return { fromMs: new Date(now.getFullYear(), 0, 1).getTime(), toMs: end };
    default:
      return { fromMs: startOfMonth(now).getTime(), toMs: end };
  }
}

export function RevenuePage() {
  const [preset, setPreset] = useState<RangePreset>('month');
  const [customFrom, setCustomFrom] = useState('');
  const [customTo, setCustomTo] = useState('');
  const [report, setReport] = useState<AdminRevenueReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const range = useMemo(() => {
    if (preset === 'custom' && customFrom && customTo) {
      const fromMs = Date.parse(customFrom);
      const toMs = Date.parse(customTo) + 86_400_000;
      if (Number.isFinite(fromMs) && Number.isFinite(toMs)) return { fromMs, toMs };
    }
    return rangeForPreset(preset);
  }, [preset, customFrom, customTo]);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setReport(await fetchRevenueReport(range.fromMs, range.toMs));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [range.fromMs, range.toMs]);

  useEffect(() => {
    load().catch(console.error);
  }, [load]);

  const planColumns = useMemo<ColumnDef<AdminRevenueReport['byPlan'][number]>[]>(
    () => [
      { accessorKey: 'planDisplayName', header: sortableHeader('Plan') },
      { accessorKey: 'transactionCount', header: sortableHeader('Payments') },
      {
        accessorKey: 'grossRevenueUsd',
        header: sortableHeader('Gross'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'netRevenueUsd',
        header: sortableHeader('Net'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'refundsUsd',
        header: sortableHeader('Refunds'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
    ],
    []
  );

  const monthColumns = useMemo<ColumnDef<AdminRevenueReport['byMonth'][number]>[]>(
    () => [
      { accessorKey: 'month', header: sortableHeader('Month') },
      { accessorKey: 'transactionCount', header: sortableHeader('Payments') },
      {
        accessorKey: 'grossRevenueUsd',
        header: sortableHeader('Gross'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'netRevenueUsd',
        header: sortableHeader('Net'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
    ],
    []
  );

  return (
    <>
      <PageHeader
        title="Revenue"
        description="Collected income, fees, refunds, trials, and admin usage adjustments."
      />

      <Card className="mb-6">
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <FormField label="Report period">
            <Select value={preset} onChange={(e) => setPreset(e.target.value as RangePreset)}>
              <option value="month">This month</option>
              <option value="last_month">Last month</option>
              <option value="quarter">Last 90 days</option>
              <option value="ytd">Year to date</option>
              <option value="custom">Custom range</option>
            </Select>
          </FormField>
          {preset === 'custom' ? (
            <>
              <FormField label="From">
                <Input
                  type="date"
                  value={customFrom}
                  onChange={(e) => setCustomFrom(e.target.value)}
                />
              </FormField>
              <FormField label="To">
                <Input type="date" value={customTo} onChange={(e) => setCustomTo(e.target.value)} />
              </FormField>
            </>
          ) : null}
        </div>
        {report ? (
          <p className="mt-3 text-xs text-slate-500">
            {formatWhen(report.from)} → {formatWhen(report.to)} · Gateway:{' '}
            {report.summary.paymentGateway}
          </p>
        ) : null}
      </Card>

      {error ? <ErrorBanner message={error} onRetry={load} /> : null}

      {loading && !report ? (
        <Spinner label="Loading revenue report…" />
      ) : report ? (
        <>
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <StatCard label="Gross revenue" value={formatUsd(report.summary.grossRevenueUsd)} />
            <StatCard
              label="Net revenue"
              value={formatUsd(report.summary.netRevenueUsd)}
              tone="success"
            />
            <StatCard label="Processor fees" value={formatUsd(report.summary.feesUsd)} />
            <StatCard label="Refunds" value={formatUsd(report.summary.refundsUsd)} tone="warn" />
            <StatCard label="MRR (estimate)" value={formatUsd(report.summary.mrrUsd)} />
            <StatCard
              label="Active subscribers"
              value={report.summary.activeSubscribersAtEnd}
              hint={`${report.summary.trialGrantsInPeriod} new trials in period`}
            />
            <StatCard
              label="Completed payments"
              value={report.summary.completedCount}
              hint={`${report.summary.failedCount} failed · ${report.summary.refundedCount} refunded`}
            />
          </div>

          <div className="mt-6 grid gap-6 lg:grid-cols-2">
            <Card title="Revenue by plan" description="Gross and net totals per product.">
              <AdminTable
                data={report.byPlan}
                columns={planColumns}
                pageSize={10}
                emptyTitle="No plan revenue"
              />
            </Card>
            <Card title="Revenue by month" description="Calendar-month breakdown within the range.">
              <AdminTable
                data={report.byMonth}
                columns={monthColumns}
                pageSize={12}
                emptyTitle="No monthly data"
              />
            </Card>
          </div>

          <Card
            className="mt-6"
            title="Usage support & offers"
            description="Admin-granted bonus allowance and usage reductions (not cash revenue, but affects unit economics)."
          >
            <dl className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4 text-sm">
              <div>
                <dt className="text-slate-500">Adjustments</dt>
                <dd className="font-medium text-slate-900">
                  {report.usageSupport.adjustmentCount.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt className="text-slate-500">Bonus minutes granted</dt>
                <dd className="font-medium text-slate-900">
                  {report.usageSupport.bonusMinutesGranted.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt className="text-slate-500">Bonus AI credits granted</dt>
                <dd className="font-medium text-slate-900">
                  {report.usageSupport.bonusAiCreditsGranted.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt className="text-slate-500">Usage minutes reduced</dt>
                <dd className="font-medium text-slate-900">
                  {report.usageSupport.usageMinutesReduced.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt className="text-slate-500">AI credits usage reduced</dt>
                <dd className="font-medium text-slate-900">
                  {report.usageSupport.usageAiCreditsReduced.toLocaleString()}
                </dd>
              </div>
            </dl>
          </Card>
        </>
      ) : null}
    </>
  );
}
