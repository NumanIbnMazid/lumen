import type { AuditLogEntry } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useMemo, useState } from 'react';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Card } from '../components/ui/Card.js';
import { DetailDrawer, DetailSection } from '../components/ui/DetailDrawer.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { formatWhen } from '../lib/format.js';

export function AuditPage() {
  const { data, loading } = useAdminData();
  const [selected, setSelected] = useState<AuditLogEntry | null>(null);

  const columns = useMemo<ColumnDef<AuditLogEntry>[]>(
    () => [
      {
        accessorKey: 'createdAt',
        header: sortableHeader('When'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
      {
        accessorKey: 'action',
        header: sortableHeader('Action'),
        cell: ({ getValue }) => <Badge tone="info">{getValue<string>()}</Badge>,
      },
      {
        accessorKey: 'actorUserId',
        header: 'Actor',
        cell: ({ getValue }) => (
          <span className="font-mono text-xs">{getValue<string | null>() ?? 'system'}</span>
        ),
      },
      {
        accessorKey: 'target',
        header: 'Target',
        cell: ({ getValue }) => (
          <span className="font-mono text-xs">{getValue<string | null>() ?? '—'}</span>
        ),
      },
    ],
    []
  );

  if (loading && !data) return <Spinner label="Loading audit log…" />;
  if (!data) return null;

  return (
    <>
      <PageHeader
        title="Audit log"
        description="Append-only operator history — click a row for full detail."
      />
      <Card>
        <AdminTable
          data={data.audit}
          columns={columns}
          searchPlaceholder="Search action, actor, or target…"
          pageSize={20}
          onRowClick={setSelected}
          emptyTitle="No audit entries"
        />
      </Card>

      <DetailDrawer
        open={!!selected}
        title={selected?.action ?? 'Audit entry'}
        {...(selected ? { subtitle: formatWhen(selected.createdAt) } : {})}
        onClose={() => setSelected(null)}
      >
        {selected ? (
          <>
            <DetailSection title="Summary">
              <dl className="space-y-2 text-sm">
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Actor</dt>
                  <dd className="font-mono text-xs">{selected.actorUserId ?? 'system'}</dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-slate-500">Target</dt>
                  <dd className="font-mono text-xs">{selected.target ?? '—'}</dd>
                </div>
              </dl>
            </DetailSection>
            <DetailSection title="Detail payload">
              <pre className="max-h-80 overflow-auto rounded-lg bg-slate-900 p-4 text-xs text-slate-100">
                {selected.detail
                  ? JSON.stringify(selected.detail, null, 2)
                  : 'No additional detail recorded.'}
              </pre>
            </DetailSection>
            <p className="text-xs text-slate-500">
              Audit entries are append-only and cannot be deleted from the dashboard.
            </p>
          </>
        ) : null}
      </DetailDrawer>
    </>
  );
}
