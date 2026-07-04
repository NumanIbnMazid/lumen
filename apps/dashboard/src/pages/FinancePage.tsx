import { buildAdminMarginRows } from '@lumen/pricing-presentation';
import type { ColumnDef } from '@tanstack/react-table';
import { useMemo, useState } from 'react';
import { AdminGuidePanel, AdminHelpButton } from '../components/ui/AdminGuide.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Card } from '../components/ui/Card.js';
import { DetailDrawer, DetailGrid, DetailSection } from '../components/ui/DetailDrawer.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { useAdminData } from '../hooks/useAdminData.js';

type MarginRow = ReturnType<typeof buildAdminMarginRows>[number];

const healthTone = {
  good: 'success',
  thin: 'warn',
  loss: 'danger',
} as const;

export function FinancePage() {
  const { data, loading } = useAdminData();
  const [selected, setSelected] = useState<MarginRow | null>(null);

  const rows = useMemo(
    () => (data ? buildAdminMarginRows(data.plans, data.rateCards) : []),
    [data]
  );

  const columns = useMemo<ColumnDef<MarginRow>[]>(
    () => [
      {
        accessorKey: 'name',
        header: sortableHeader('Plan'),
        cell: ({ getValue }) => (
          <span className="font-medium text-slate-900">{getValue<string>()}</span>
        ),
      },
      { accessorKey: 'priceLabel', header: sortableHeader('Price') },
      { accessorKey: 'grossMarginLabel', header: sortableHeader('Gross margin') },
      {
        accessorKey: 'health',
        header: sortableHeader('Health'),
        cell: ({ getValue }) => (
          <Badge tone={healthTone[getValue<MarginRow['health']>()]}>{getValue<string>()}</Badge>
        ),
      },
    ],
    []
  );

  if (loading && !data) return <Spinner label="Loading finance…" />;
  if (!data) return null;

  return (
    <>
      <PageHeader
        title="Finance"
        description="Full-utilization economics per plan revision (read-only analysis)."
        action={<AdminHelpButton guideId="finance" />}
      />
      <AdminGuidePanel guideId="finance" />
      <Card>
        <AdminTable
          data={rows}
          columns={columns}
          searchPlaceholder="Search plans…"
          onRowClick={setSelected}
          emptyTitle="No margin data"
        />
      </Card>
      <p className="mt-4 text-xs text-slate-500">
        Assumes subscriber fully consumes included minutes and AI credits. Validate against beta P95
        telemetry before locking launch numbers.
      </p>

      <DetailDrawer
        open={!!selected}
        title={selected?.name ?? 'Plan economics'}
        {...(selected ? { subtitle: selected.revisionId } : {})}
        onClose={() => setSelected(null)}
      >
        {selected ? (
          <>
            <DetailSection title="Revenue & COGS">
              <DetailGrid
                items={[
                  { label: 'List price', value: selected.priceLabel },
                  { label: 'COGS at full utilization', value: selected.cogsAtFullUtilLabel },
                  { label: 'Net revenue (after Paddle)', value: selected.netRevenueLabel },
                  { label: 'Gross margin', value: selected.grossMarginLabel },
                  { label: 'Break-even hours', value: selected.breakEvenHoursLabel },
                  {
                    label: 'Health',
                    value: <Badge tone={healthTone[selected.health]}>{selected.health}</Badge>,
                  },
                ]}
              />
            </DetailSection>
            <p className="text-xs text-slate-500">
              Finance rows are computed snapshots — they cannot be edited or deleted.
            </p>
          </>
        ) : null}
      </DetailDrawer>
    </>
  );
}
