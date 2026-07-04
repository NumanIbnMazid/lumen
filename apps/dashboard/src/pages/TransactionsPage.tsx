import type { BillingTransaction } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { DetailDrawer, DetailGrid, DetailSection } from '../components/ui/DetailDrawer.js';
import { ErrorBanner } from '../components/ui/Feedback.js';
import { FormField, Input, Select } from '../components/ui/FormField.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { fetchTransactions } from '../lib/admin-api.js';
import { formatUsd, formatWhen } from '../lib/format.js';

type RangePreset = '30d' | '90d' | 'ytd' | 'all' | 'custom';

function rangeForPreset(preset: RangePreset): { fromMs: number; toMs: number } {
  const now = Date.now();
  const startOfYear = new Date(new Date().getUTCFullYear(), 0, 1).getTime();
  switch (preset) {
    case '30d':
      return { fromMs: now - 30 * 86_400_000, toMs: now + 60_000 };
    case '90d':
      return { fromMs: now - 90 * 86_400_000, toMs: now + 60_000 };
    case 'ytd':
      return { fromMs: startOfYear, toMs: now + 60_000 };
    case 'all':
      return { fromMs: 0, toMs: now + 86_400_000 };
    default:
      return { fromMs: now - 30 * 86_400_000, toMs: now + 60_000 };
  }
}

const statusTone = {
  completed: 'success',
  refunded: 'warn',
  failed: 'danger',
  pending: 'neutral',
} as const;

export function TransactionsPage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const userFilter = searchParams.get('userId')?.trim() ?? '';
  const [preset, setPreset] = useState<RangePreset>('90d');
  const [customFrom, setCustomFrom] = useState('');
  const [customTo, setCustomTo] = useState('');
  const [rows, setRows] = useState<BillingTransaction[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<BillingTransaction | null>(null);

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
      const res = await fetchTransactions({
        fromMs: range.fromMs,
        toMs: range.toMs,
        ...(userFilter ? { userId: userFilter } : {}),
        limit: 500,
      });
      setRows(res.transactions);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [range.fromMs, range.toMs, userFilter]);

  useEffect(() => {
    load().catch(console.error);
  }, [load]);

  const columns = useMemo<ColumnDef<BillingTransaction>[]>(
    () => [
      {
        accessorKey: 'occurredAt',
        header: sortableHeader('Date'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
      {
        accessorKey: 'userId',
        header: sortableHeader('User'),
        cell: ({ getValue }) => (
          <span className="font-mono text-xs">{getValue<string | null>() ?? '—'}</span>
        ),
      },
      {
        id: 'plan',
        accessorFn: (row) => row.planDisplayName ?? row.planSlug ?? '',
        header: sortableHeader('Plan'),
        cell: ({ row }) => row.original.planDisplayName ?? row.original.planSlug ?? '—',
      },
      {
        accessorKey: 'grossAmountUsd',
        header: sortableHeader('Gross'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'netAmountUsd',
        header: sortableHeader('Net'),
        cell: ({ getValue }) => formatUsd(getValue<number>()),
      },
      {
        accessorKey: 'paymentGateway',
        header: 'Gateway',
        cell: ({ getValue }) => <Badge tone="info">{getValue<string>()}</Badge>,
      },
      {
        accessorKey: 'status',
        header: sortableHeader('Status'),
        cell: ({ getValue }) => {
          const status = getValue<BillingTransaction['status']>();
          return <Badge tone={statusTone[status]}>{status}</Badge>;
        },
      },
    ],
    []
  );

  return (
    <>
      <PageHeader
        title="Transactions"
        description="Payment ledger — Paddle checkout, renewals, and refunds."
        action={
          <Button variant="secondary" onClick={() => load()} disabled={loading}>
            Refresh
          </Button>
        }
      />

      <Card className="mb-6">
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <FormField label="Period">
            <Select value={preset} onChange={(e) => setPreset(e.target.value as RangePreset)}>
              <option value="30d">Last 30 days</option>
              <option value="90d">Last 90 days</option>
              <option value="ytd">Year to date</option>
              <option value="all">All time</option>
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
          <FormField label="User ID filter">
            <Input
              value={userFilter}
              placeholder="Optional user id"
              onChange={(e) => {
                const next = e.target.value.trim();
                if (next) setSearchParams({ userId: next });
                else setSearchParams({});
              }}
            />
          </FormField>
        </div>
      </Card>

      {error ? <ErrorBanner message={error} onRetry={load} /> : null}

      {loading ? (
        <Spinner label="Loading transactions…" />
      ) : (
        <Card>
          <AdminTable
            data={rows}
            columns={columns}
            searchPlaceholder="Search plan, user, transaction id…"
            pageSize={25}
            onRowClick={setSelected}
            emptyTitle="No transactions in this period"
            emptyDescription="Payments appear after Paddle checkout or when webhooks are processed."
          />
        </Card>
      )}

      <DetailDrawer
        open={!!selected}
        title={selected?.planDisplayName ?? 'Transaction'}
        {...(selected ? { subtitle: selected.paddleTransactionId ?? selected.id } : {})}
        onClose={() => setSelected(null)}
      >
        {selected ? (
          <>
            <DetailSection title="Payment">
              <DetailGrid
                items={[
                  {
                    label: 'Status',
                    value: <Badge tone={statusTone[selected.status]}>{selected.status}</Badge>,
                  },
                  { label: 'Kind', value: selected.kind },
                  { label: 'Gross', value: formatUsd(selected.grossAmountUsd) },
                  { label: 'Fees', value: formatUsd(selected.feeAmountUsd) },
                  { label: 'Net', value: formatUsd(selected.netAmountUsd) },
                  { label: 'Discount', value: formatUsd(selected.discountUsd) },
                  { label: 'Gateway', value: selected.paymentGateway },
                  { label: 'Payment method', value: selected.paymentMethodType ?? '—' },
                  { label: 'Occurred', value: formatWhen(selected.occurredAt) },
                ]}
              />
            </DetailSection>
            <DetailSection title="Customer & plan">
              <DetailGrid
                items={[
                  {
                    label: 'User',
                    value: <span className="font-mono text-xs">{selected.userId ?? '—'}</span>,
                  },
                  { label: 'Plan', value: selected.planDisplayName ?? '—' },
                  { label: 'Billing interval', value: selected.billingInterval ?? '—' },
                  { label: 'Paddle customer', value: selected.paddleCustomerId ?? '—' },
                  { label: 'Paddle subscription', value: selected.paddleSubscriptionId ?? '—' },
                ]}
              />
            </DetailSection>
            {selected.description ? (
              <p className="text-sm text-slate-600">{selected.description}</p>
            ) : null}
          </>
        ) : null}
      </DetailDrawer>
    </>
  );
}
