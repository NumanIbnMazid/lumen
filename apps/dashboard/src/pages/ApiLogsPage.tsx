import { formatUsd } from '@lumen/pricing-presentation';
import {
  type ApiCallLogEntry,
  type ApiCallLogSummary,
  KNOWN_VENDOR_IDS,
} from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { DetailDrawer, DetailSection } from '../components/ui/DetailDrawer.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { StatCard } from '../components/ui/StatCard.js';
import { fetchApiLogs } from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';

const statusTone = {
  ok: 'success',
  error: 'warn',
  blocked: 'info',
} as const;

function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(2)} s`;
}

export function ApiLogsPage() {
  const [entries, setEntries] = useState<ApiCallLogEntry[]>([]);
  const [summary, setSummary] = useState<ApiCallLogSummary | null>(null);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<ApiCallLogEntry | null>(null);
  const [userEmail, setUserEmail] = useState('');
  const [provider, setProvider] = useState('');
  const [operation, setOperation] = useState('');
  const [status, setStatus] = useState('');
  const [meetingId, setMeetingId] = useState('');

  const load = useCallback(() => {
    setLoading(true);
    setError(null);
    return fetchApiLogs({
      ...(userEmail.trim() ? { userEmail: userEmail.trim() } : {}),
      ...(provider.trim() ? { provider: provider.trim() } : {}),
      ...(operation.trim() ? { operation: operation.trim() } : {}),
      ...(status === 'ok' || status === 'error' || status === 'blocked' ? { status } : {}),
      ...(meetingId.trim() ? { meetingId: meetingId.trim() } : {}),
      limit: 200,
    })
      .then((res) => {
        setEntries(res.entries);
        setSummary(res.summary);
        setTotal(res.total);
      })
      .catch((e) => {
        setEntries([]);
        setSummary(null);
        setTotal(0);
        setError(e instanceof Error ? e.message : String(e));
      })
      .finally(() => setLoading(false));
  }, [userEmail, provider, operation, status, meetingId]);

  useEffect(() => {
    void load();
  }, [load]);

  const columns = useMemo<ColumnDef<ApiCallLogEntry>[]>(
    () => [
      {
        accessorKey: 'createdAt',
        header: sortableHeader('When'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
      {
        id: 'user',
        accessorFn: (row) => row.userEmail ?? row.userId ?? '—',
        header: 'User',
        cell: ({ row }) => (
          <span className="flex flex-col">
            <span className="font-medium">{row.original.userEmail ?? '—'}</span>
            {row.original.userId ? (
              <span className="font-mono text-[11px] text-slate-500">{row.original.userId}</span>
            ) : null}
          </span>
        ),
      },
      {
        accessorKey: 'operation',
        header: sortableHeader('Operation'),
        cell: ({ row }) => (
          <span className="flex flex-col">
            <span className="font-mono text-xs">{row.original.operation}</span>
            {row.original.channel ? (
              <span className="text-[11px] text-slate-500">{row.original.channel}</span>
            ) : null}
          </span>
        ),
      },
      {
        accessorKey: 'provider',
        header: 'Provider',
      },
      {
        accessorKey: 'status',
        header: 'Status',
        cell: ({ getValue }) => (
          <Badge tone={statusTone[getValue<keyof typeof statusTone>()] ?? 'neutral'}>
            {getValue<string>()}
          </Badge>
        ),
      },
      {
        accessorKey: 'durationMs',
        header: sortableHeader('Duration'),
        cell: ({ getValue }) => formatDuration(getValue<number>()),
      },
      {
        id: 'usage',
        header: 'Usage / cost',
        cell: ({ row }) => {
          const e = row.original;
          if (e.billableSeconds != null && e.billableSeconds > 0) {
            return `${(e.billableSeconds / 3600).toFixed(2)} hr STT`;
          }
          const tokens = (e.inTokens ?? 0) + (e.outTokens ?? 0);
          if (tokens > 0) return `${tokens.toLocaleString()} tok`;
          if (e.estCostUsd != null) return formatUsd(e.estCostUsd);
          return '—';
        },
      },
    ],
    []
  );

  if (loading && entries.length === 0) return <Spinner label="Loading API logs…" />;

  return (
    <>
      <PageHeader
        title="API logs"
        description="Managed proxy calls from the desktop app across routed speech and AI vendors."
        action={
          <Button variant="secondary" onClick={() => void load()}>
            Refresh
          </Button>
        }
      />

      {summary ? (
        <div className="mb-6 grid gap-4 sm:grid-cols-4">
          <StatCard label="Calls (page)" value={summary.totalCalls.toLocaleString()} />
          <StatCard label="Errors" value={summary.errorCalls.toLocaleString()} />
          <StatCard label="Blocked" value={summary.blockedCalls.toLocaleString()} />
          <StatCard
            label="Avg duration"
            value={formatDuration(Math.round(summary.avgDurationMs))}
          />
        </div>
      ) : null}

      <Card className="mb-6" title="Filters">
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
          <label className="text-sm">
            <span className="font-medium text-slate-700">User email</span>
            <input
              className="mt-1 block w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
              value={userEmail}
              onChange={(e) => setUserEmail(e.target.value)}
              placeholder="contains…"
            />
          </label>
          <label className="text-sm">
            <span className="font-medium text-slate-700">Provider</span>
            <input
              className="mt-1 block w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
              value={provider}
              onChange={(e) => setProvider(e.target.value)}
              placeholder="all or vendor slug…"
              list="api-log-provider-options"
              autoComplete="off"
            />
            <datalist id="api-log-provider-options">
              {KNOWN_VENDOR_IDS.map((vendor) => (
                <option key={vendor} value={vendor} />
              ))}
            </datalist>
          </label>
          <label className="text-sm">
            <span className="font-medium text-slate-700">Operation</span>
            <input
              className="mt-1 block w-full rounded-lg border border-slate-200 px-3 py-2 font-mono text-xs"
              value={operation}
              onChange={(e) => setOperation(e.target.value)}
              placeholder="speechmatics.session_token"
            />
          </label>
          <label className="text-sm">
            <span className="font-medium text-slate-700">Status</span>
            <select
              className="mt-1 block w-full rounded-lg border border-slate-200 px-3 py-2 text-sm"
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              <option value="">All</option>
              <option value="ok">ok</option>
              <option value="error">error</option>
              <option value="blocked">blocked</option>
            </select>
          </label>
          <label className="text-sm">
            <span className="font-medium text-slate-700">Meeting ID</span>
            <input
              className="mt-1 block w-full rounded-lg border border-slate-200 px-3 py-2 font-mono text-xs"
              value={meetingId}
              onChange={(e) => setMeetingId(e.target.value)}
            />
          </label>
        </div>
        <div className="mt-3">
          <Button onClick={() => void load()}>Apply filters</Button>
        </div>
      </Card>

      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      <Card title="Recent calls" description={`${total.toLocaleString()} matching rows in store`}>
        <AdminTable
          data={entries}
          columns={columns}
          searchPlaceholder="Search operation, channel, meeting…"
          pageSize={25}
          onRowClick={setSelected}
          emptyTitle="No API calls logged yet"
        />
      </Card>

      <DetailDrawer
        open={!!selected}
        title={selected?.operation ?? 'API call'}
        {...(selected ? { subtitle: formatWhen(selected.createdAt) } : {})}
        onClose={() => setSelected(null)}
      >
        {selected ? (
          <>
            <DetailSection title="Request">
              <dl className="space-y-2 text-sm">
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Request ID</dt>
                  <dd className="font-mono text-xs">{selected.requestId}</dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">User</dt>
                  <dd className="text-right">
                    {selected.userEmail ?? '—'}
                    {selected.userId ? (
                      <div className="font-mono text-[11px] text-slate-500">{selected.userId}</div>
                    ) : null}
                  </dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Provider / channel</dt>
                  <dd>
                    {selected.provider}
                    {selected.channel ? ` · ${selected.channel}` : ''}
                  </dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Meeting / session</dt>
                  <dd className="font-mono text-xs text-right">
                    {selected.meetingId ?? '—'}
                    {selected.sessionId ? ` / ${selected.sessionId}` : ''}
                  </dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">HTTP / status</dt>
                  <dd>
                    {selected.httpStatus ?? '—'} · {selected.status}
                    {selected.errorCode ? ` (${selected.errorCode})` : ''}
                  </dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Duration</dt>
                  <dd>{formatDuration(selected.durationMs)}</dd>
                </div>
              </dl>
            </DetailSection>
            <DetailSection title="Billing">
              <dl className="space-y-2 text-sm">
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">STT seconds</dt>
                  <dd>{selected.billableSeconds ?? '—'}</dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Tokens in/out</dt>
                  <dd>
                    {(selected.inTokens ?? 0).toLocaleString()} /{' '}
                    {(selected.outTokens ?? 0).toLocaleString()}
                  </dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Est. cost</dt>
                  <dd>{selected.estCostUsd != null ? formatUsd(selected.estCostUsd) : '—'}</dd>
                </div>
              </dl>
            </DetailSection>
            <DetailSection title="Metadata">
              <pre className="max-h-64 overflow-auto rounded-lg bg-slate-50 p-3 font-mono text-xs text-slate-800">
                {JSON.stringify(selected.metadata, null, 2)}
              </pre>
            </DetailSection>
          </>
        ) : null}
      </DetailDrawer>
    </>
  );
}
