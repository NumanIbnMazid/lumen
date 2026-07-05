import type { Capability, Vendor } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useEffect, useMemo, useState } from 'react';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Card } from '../components/ui/Card.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { StatCard } from '../components/ui/StatCard.js';
import {
  type AdminVendorsResponse,
  type RoutingSummaryRow,
  fetchVendors,
} from '../lib/admin-api.js';
import {
  capabilityLabel,
  primaryHealthTone,
  vendorName,
  vendorStatusTone,
} from '../lib/vendor-routing-view.js';

export function VendorRoutingPage() {
  const [data, setData] = useState<AdminVendorsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    fetchVendors(controller.signal)
      .then(setData)
      .catch((e) => {
        if (controller.signal.aborted) return;
        setError(e instanceof Error ? e.message : String(e));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, []);

  const vendors = data?.vendors ?? [];

  const routingColumns = useMemo<ColumnDef<RoutingSummaryRow>[]>(
    () => [
      {
        accessorKey: 'capability',
        header: sortableHeader('Capability'),
        cell: ({ getValue }) => (
          <span className="font-medium">{capabilityLabel(getValue<Capability>())}</span>
        ),
      },
      {
        accessorKey: 'primaryVendorId',
        header: 'Primary',
        cell: ({ row }) => (
          <div className="flex items-center gap-2">
            <span>{vendorName(vendors, row.original.primaryVendorId)}</span>
            <Badge tone={primaryHealthTone(row.original.primaryActive)}>
              {row.original.primaryActive ? 'active' : 'inactive'}
            </Badge>
          </div>
        ),
      },
      {
        id: 'fallbacks',
        header: 'Fallbacks',
        cell: ({ row }) =>
          row.original.fallbackVendorIds.length === 0 ? (
            <span className="text-slate-400">—</span>
          ) : (
            <span className="text-sm">
              {row.original.fallbackVendorIds.map((id) => vendorName(vendors, id)).join(' → ')}
            </span>
          ),
      },
      {
        id: 'bengali',
        header: 'Bengali route',
        cell: ({ row }) =>
          row.original.hasBengaliSelector ? (
            <Badge tone="info">bn selector</Badge>
          ) : (
            <span className="text-slate-400">—</span>
          ),
      },
      {
        accessorKey: 'enabled',
        header: 'Enabled',
        cell: ({ getValue }) => (
          <Badge tone={getValue<boolean>() ? 'success' : 'neutral'}>
            {getValue<boolean>() ? 'on' : 'off'}
          </Badge>
        ),
      },
    ],
    [vendors]
  );

  const vendorColumns = useMemo<ColumnDef<Vendor>[]>(
    () => [
      {
        accessorKey: 'displayName',
        header: sortableHeader('Vendor'),
        cell: ({ row }) => (
          <div className="flex flex-col">
            <span className="font-medium">{row.original.displayName}</span>
            <span className="font-mono text-xs text-slate-400">{row.original.id}</span>
          </div>
        ),
      },
      {
        accessorKey: 'status',
        header: sortableHeader('Status'),
        cell: ({ row }) => (
          <Badge tone={vendorStatusTone(row.original.status)}>{row.original.status}</Badge>
        ),
      },
      {
        id: 'bengali',
        header: 'Bengali',
        cell: ({ row }) =>
          row.original.supportsBengali ? (
            <Badge tone="success">yes</Badge>
          ) : (
            <span className="text-slate-400">no</span>
          ),
      },
      {
        id: 'capabilities',
        header: 'Capabilities',
        cell: ({ row }) => (
          <div className="flex flex-wrap gap-1">
            {row.original.capabilities.map((cap: Capability) => (
              <Badge key={cap} tone="neutral">
                {cap}
              </Badge>
            ))}
          </div>
        ),
      },
    ],
    []
  );

  if (loading && !data) return <Spinner label="Loading vendor routing…" />;

  if (error) {
    return (
      <>
        <PageHeader title="Vendor routing" description="How each capability routes to a vendor." />
        <Card>
          <p className="text-sm text-red-600">Could not load vendor routing: {error}</p>
        </Card>
      </>
    );
  }

  if (!data) return null;

  const activeVendors = vendors.filter((v) => v.status === 'active').length;
  const bengaliRoutes = data.routing.filter((r) => r.hasBengaliSelector).length;
  const inactivePrimaries = data.routing.filter((r) => !r.primaryActive).length;

  return (
    <>
      <PageHeader
        title="Vendor routing"
        description={`Capability → vendor policy (v${data.policyVersion}). Read-only; editing lands next.`}
      />

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <StatCard
          label="Active vendors"
          value={activeVendors}
          hint={`${vendors.length} in registry`}
        />
        <StatCard label="Bengali-routed capabilities" value={bengaliRoutes} />
        <StatCard
          label="Routes with inactive primary"
          value={inactivePrimaries}
          hint={inactivePrimaries > 0 ? 'needs attention' : 'all healthy'}
        />
      </div>

      <Card title="Capability routing">
        <AdminTable
          data={data.routing}
          columns={routingColumns}
          searchPlaceholder="Search capability…"
          pageSize={20}
          emptyTitle="No routes configured"
        />
      </Card>

      <Card title="Vendor registry">
        <AdminTable
          data={vendors}
          columns={vendorColumns}
          searchPlaceholder="Search vendor…"
          pageSize={20}
          emptyTitle="No vendors"
        />
      </Card>
    </>
  );
}
