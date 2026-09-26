import { formatUsd } from '@lumen/pricing-presentation';
import {
  formatRateCardLabel,
  formatRateCardUnit,
  formatRateCardUnitCost,
} from '@lumen/pricing-presentation';
import type { ProviderRateCard } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useMemo, useState } from 'react';
import { CreateLiveRateCardModal } from '../components/config/CreateLiveRateCardModal.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { DetailDrawer, DetailGrid, DetailSection } from '../components/ui/DetailDrawer.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { VendorSourceLink, vendorSourceLabel } from '../components/ui/VendorSourceLink.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { deleteRateCard } from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';
import { vendorRefForCard } from '../lib/vendor-ref.js';

export function RateCardsPage() {
  const { data, loading, reload } = useAdminData();
  const [selected, setSelected] = useState<ProviderRateCard | null>(null);
  const [creating, setCreating] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const columns = useMemo<ColumnDef<ProviderRateCard>[]>(
    () => [
      {
        id: 'service',
        accessorFn: (row) => formatRateCardLabel(row),
        header: sortableHeader('Service'),
        cell: ({ row }) => (
          <span className="font-medium text-slate-900">{formatRateCardLabel(row.original)}</span>
        ),
      },
      {
        accessorKey: 'sku',
        header: sortableHeader('SKU'),
        cell: ({ getValue }) => <span className="font-mono text-xs">{getValue<string>()}</span>,
      },
      {
        accessorKey: 'unitCostUsd',
        header: sortableHeader('Stored cost'),
        cell: ({ row }) => (
          <span className="font-medium">{formatRateCardUnitCost(row.original)}</span>
        ),
      },
      {
        id: 'source',
        header: 'Official source',
        cell: ({ row }) => {
          const ref = vendorRefForCard(row.original);
          const url = ref?.sourceUrl ?? row.original.source;
          return (
            <VendorSourceLink
              url={url.startsWith('http') ? url : (ref?.sourceUrl ?? '')}
              label={vendorSourceLabel(ref?.source ?? row.original.source)}
            />
          );
        },
      },
    ],
    []
  );

  const remove = async () => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      await deleteRateCard(selected.id);
      await reload();
      setConfirmDelete(false);
      setSelected(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (loading && !data) return <Spinner label="Loading rate cards…" />;
  if (!data) return null;

  const vendorRef = selected ? vendorRefForCard(selected) : undefined;
  const inSync =
    vendorRef && selected ? Math.abs(vendorRef.unitCostUsd - selected.unitCostUsd) < 0.0001 : null;

  return (
    <>
      <PageHeader
        title="Rate cards"
        description="Verified provider costs used for usage accounting and margin estimates."
        action={<Button onClick={() => setCreating(true)}>Add live speech rate</Button>}
      />
      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}
      <Card>
        <AdminTable
          data={data.rateCards}
          columns={columns}
          searchPlaceholder="Search provider, SKU, or source…"
          onRowClick={setSelected}
          emptyTitle="No rate cards"
        />
      </Card>

      {creating ? (
        <CreateLiveRateCardModal
          onClose={() => setCreating(false)}
          onCreated={async (card) => {
            await reload();
            setSelected(card);
          }}
        />
      ) : null}

      <DetailDrawer
        open={!!selected}
        title={selected ? formatRateCardLabel(selected) : 'Rate card'}
        {...(selected ? { subtitle: selected.id } : {})}
        onClose={() => setSelected(null)}
        footer={
          selected ? (
            <Button variant="danger" onClick={() => setConfirmDelete(true)}>
              Delete rate card
            </Button>
          ) : null
        }
      >
        {selected ? (
          <>
            {vendorRef ? (
              <DetailSection title="Dashboard vs vendor list price">
                <DetailGrid
                  items={[
                    { label: 'Stored (dashboard)', value: formatRateCardUnitCost(selected) },
                    {
                      label: 'Vendor list price',
                      value:
                        selected.unit === 'hour'
                          ? `${formatUsd(vendorRef.unitCostUsd, 4)}/hr`
                          : `${formatUsd(vendorRef.unitCostUsd, 4)} / 1M tokens`,
                    },
                    {
                      label: 'Sync status',
                      value: inSync ? (
                        <Badge tone="success">Matches official page</Badge>
                      ) : (
                        <Badge tone="danger">Drift — run pricing monitor</Badge>
                      ),
                    },
                  ]}
                />
              </DetailSection>
            ) : null}
            {!vendorRef ? (
              <DetailSection title="Stored cost">
                <p className="text-sm font-medium text-slate-900">
                  {formatRateCardUnitCost(selected)}
                </p>
              </DetailSection>
            ) : null}
            <DetailSection title="Catalog entry">
              <DetailGrid
                items={[
                  { label: 'Provider', value: selected.provider },
                  { label: 'SKU', value: <code className="text-xs">{selected.sku}</code> },
                  { label: 'Unit', value: formatRateCardUnit(selected.unit) },
                  {
                    label: 'Official source',
                    value: (
                      <VendorSourceLink
                        url={selected.source.startsWith('http') ? selected.source : ''}
                        label={selected.source}
                      />
                    ),
                  },
                  { label: 'Effective from', value: formatWhen(selected.effectiveFrom) },
                  { label: 'Verified at', value: formatWhen(selected.verifiedAt) },
                ]}
              />
            </DetailSection>
            {!vendorRef ? (
              <p className="text-xs text-slate-500">
                Operator-verified rate. No maintained public comparison price is available.
              </p>
            ) : null}
          </>
        ) : null}
      </DetailDrawer>

      <ConfirmDialog
        open={confirmDelete}
        title="Delete rate card?"
        description="Removes this stored COGS entry. Drift monitor may recreate alerts if vendor prices differ."
        busy={busy}
        onCancel={() => setConfirmDelete(false)}
        onConfirm={() => void remove()}
      />
    </>
  );
}
