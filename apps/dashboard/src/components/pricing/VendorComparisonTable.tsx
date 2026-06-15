import type { RateCardComparisonRow } from '@lumen/billing-core';
import { formatPercent, formatUsd } from '@lumen/pricing-presentation';
import type { ColumnDef } from '@tanstack/react-table';
import { useMemo } from 'react';
import { AdminTable, sortableHeader } from '../ui/AdminTable.js';
import { Badge } from '../ui/Badge.js';
import { VendorSourceLink } from '../ui/VendorSourceLink.js';

function formatUnitCost(unit: RateCardComparisonRow['unit'], usd: number): string {
  if (unit === 'hour') return `${formatUsd(usd, 4)}/hr`;
  if (unit === 'mtok_in') return `${formatUsd(usd, 4)} / 1M in`;
  return `${formatUsd(usd, 4)} / 1M out`;
}

export function VendorComparisonTable({
  rows,
  title,
  description,
}: {
  rows: RateCardComparisonRow[];
  title?: string;
  description?: string;
}) {
  const columns = useMemo<ColumnDef<RateCardComparisonRow>[]>(
    () => [
      {
        accessorKey: 'label',
        header: sortableHeader('Service'),
        cell: ({ row }) => (
          <div>
            <p className="font-medium text-slate-900">{row.original.label}</p>
            <p className="font-mono text-xs text-slate-500">
              {row.original.provider}/{row.original.sku}
            </p>
          </div>
        ),
      },
      {
        id: 'stored',
        header: 'Dashboard (stored)',
        cell: ({ row }) =>
          row.original.storedUnitCostUsd === null ? (
            <span className="text-amber-700">Missing rate card</span>
          ) : (
            formatUnitCost(row.original.unit, row.original.storedUnitCostUsd)
          ),
      },
      {
        id: 'vendor',
        header: 'Vendor list price',
        cell: ({ row }) => (
          <span className="font-medium">
            {formatUnitCost(row.original.unit, row.original.vendorUnitCostUsd)}
          </span>
        ),
      },
      {
        id: 'delta',
        header: 'Change',
        cell: ({ row }) => {
          const d = row.original.deltaFraction;
          if (d === null) return '—';
          const tone = row.original.status === 'drift' ? (d > 0 ? 'danger' : 'warn') : 'success';
          return (
            <Badge tone={tone}>
              {d > 0 ? '+' : ''}
              {formatPercent(d)}
            </Badge>
          );
        },
      },
      {
        id: 'status',
        accessorKey: 'status',
        header: 'Status',
        cell: ({ row }) => {
          const s = row.original.status;
          if (s === 'in_sync') return <Badge tone="success">In sync</Badge>;
          if (s === 'drift') return <Badge tone="danger">Drift</Badge>;
          return <Badge tone="warn">Missing card</Badge>;
        },
      },
      {
        id: 'source',
        header: 'Official source',
        cell: ({ row }) => (
          <VendorSourceLink
            url={row.original.vendorSourceUrl}
            label={row.original.vendorSource || 'Pricing page'}
          />
        ),
      },
    ],
    []
  );

  const driftCount = rows.filter((r) => r.status === 'drift').length;

  return (
    <div>
      {title ? (
        <div className="mb-4">
          <h3 className="text-base font-semibold text-slate-900">{title}</h3>
          {description ? <p className="mt-1 text-sm text-slate-500">{description}</p> : null}
          {driftCount > 0 ? (
            <p className="mt-2 text-sm text-rose-700">
              {driftCount} {driftCount === 1 ? 'SKU has' : 'SKUs have'} drift vs official vendor
              pricing.
            </p>
          ) : (
            <p className="mt-2 text-sm text-emerald-700">
              All tracked SKUs match the official vendor catalogue.
            </p>
          )}
        </div>
      ) : null}
      <AdminTable
        data={rows}
        columns={columns}
        searchPlaceholder="Search services or SKUs…"
        hint={null}
        emptyTitle="No vendor comparisons"
      />
    </div>
  );
}
