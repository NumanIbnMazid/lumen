import type { PlanStudioSuggestion, UtilizationMarginRow } from '@lumen/billing-core';
import { formatPercent, formatUsd } from '@lumen/pricing-presentation';
import type { ColumnDef } from '@tanstack/react-table';
import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  type PlanRevisionDraft,
  PlanRevisionModal,
} from '../components/plans/PlanRevisionModal.js';
import { technicalUpdateFromDraft } from '../components/plans/PlanTechnicalProfileEditor.js';
import { AdminGuidePanel, AdminHelpButton } from '../components/ui/AdminGuide.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { VendorSourceLink } from '../components/ui/VendorSourceLink.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { createPlanRevision, fetchPlanStudio } from '../lib/admin-api.js';
import type { PlanStudioData } from '../lib/admin-api.js';

const healthTone = { good: 'success', thin: 'warn', loss: 'danger' } as const;

export function PlanStudioPage() {
  const navigate = useNavigate();
  const { data, loading, reload } = useAdminData();
  const [studio, setStudio] = useState<PlanStudioData | null>(null);
  const [targetMargin, setTargetMargin] = useState(55);
  const [loadingStudio, setLoadingStudio] = useState(true);
  const [forkPlan, setForkPlan] = useState<PlanStudioSuggestion | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setLoadingStudio(true);
    fetchPlanStudio(targetMargin / 100)
      .then(setStudio)
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoadingStudio(false));
  }, [targetMargin]);

  const suggestionColumns: ColumnDef<PlanStudioSuggestion>[] = [
    {
      accessorKey: 'displayName',
      header: sortableHeader('Plan'),
      cell: ({ row }) => (
        <span className="font-medium text-slate-900">{row.original.displayName}</span>
      ),
    },
    {
      accessorKey: 'currentPriceUsd',
      header: sortableHeader('Current price'),
      cell: ({ getValue }) => formatUsd(getValue<number>(), 0),
    },
    {
      accessorKey: 'suggestedMinPriceUsd',
      header: 'Suggested min',
      cell: ({ getValue }) => (
        <span className="font-medium text-indigo-700">{formatUsd(getValue<number>(), 2)}</span>
      ),
    },
    {
      accessorKey: 'currentMarginFraction',
      header: sortableHeader('Margin @ full use'),
      cell: ({ getValue }) => formatPercent(getValue<number>()),
    },
    {
      accessorKey: 'health',
      header: 'Health',
      cell: ({ getValue }) => (
        <Badge tone={healthTone[getValue<PlanStudioSuggestion['health']>()]}>
          {getValue<string>()}
        </Badge>
      ),
    },
  ];

  const utilizationColumns: ColumnDef<UtilizationMarginRow>[] = [
    {
      accessorKey: 'displayName',
      header: sortableHeader('Plan'),
      cell: ({ row }) => (
        <span className="font-medium text-slate-900">{row.original.displayName}</span>
      ),
    },
    {
      accessorKey: 'utilizationLabel',
      header: 'Utilization',
    },
    {
      accessorKey: 'priceUsd',
      header: 'Price',
      cell: ({ getValue }) => formatUsd(getValue<number>(), 0),
    },
    {
      accessorKey: 'cogsUsd',
      header: 'COGS',
      cell: ({ getValue }) => formatUsd(getValue<number>(), 2),
    },
    {
      accessorKey: 'grossMarginFraction',
      header: sortableHeader('Gross margin'),
      cell: ({ getValue }) => formatPercent(getValue<number>()),
    },
    {
      accessorKey: 'health',
      header: 'Health',
      cell: ({ getValue }) => (
        <Badge tone={healthTone[getValue<UtilizationMarginRow['health']>()]}>
          {getValue<string>()}
        </Badge>
      ),
    },
  ];

  const submitRevision = async (draft: PlanRevisionDraft) => {
    if (!forkPlan) return;
    setBusy(true);
    try {
      const basePlan = data?.plans.find(
        (p) => p.id === (draft.baseRevisionId || forkPlan.revisionId)
      );
      const technical =
        basePlan &&
        Object.keys(technicalUpdateFromDraft(basePlan.technical, draft.technical)).length > 0
          ? { technical: technicalUpdateFromDraft(basePlan.technical, draft.technical) }
          : {};
      await createPlanRevision({
        baseRevisionId: draft.baseRevisionId || forkPlan.revisionId,
        ...(draft.planSlug.trim() ? { planSlug: draft.planSlug.trim() } : {}),
        displayName: draft.displayName || forkPlan.displayName,
        priceUsd: draft.priceUsd !== '' ? Number(draft.priceUsd) : forkPlan.suggestedMinPriceUsd,
        ...(draft.includedMinutes !== '' ? { includedMinutes: Number(draft.includedMinutes) } : {}),
        ...(draft.aiCredits !== '' ? { aiCredits: Number(draft.aiCredits) } : {}),
        isPublic: draft.isPublic,
        ...technical,
      });
      await reload();
      setModalOpen(false);
      setForkPlan(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (loading && !data) return <Spinner label="Loading plan studio…" />;

  return (
    <>
      <PageHeader
        title="Plan studio"
        description="Analyze unit economics, compare vendor list prices, and generate suggested plan pricing."
        action={
          <div className="flex flex-wrap gap-2">
            <AdminHelpButton guideId="plan-studio" />
            <Button variant="secondary" onClick={() => navigate('/plans')}>
              Open plans
            </Button>
          </div>
        }
      />

      <AdminGuidePanel guideId="plan-studio" />

      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      <Card className="mb-6" title="Target gross margin">
        <div className="flex flex-wrap items-end gap-4">
          <label className="text-sm">
            <span className="font-medium text-slate-700">Target margin at full utilization</span>
            <div className="mt-1 flex items-center gap-2">
              <input
                type="range"
                min={40}
                max={75}
                value={targetMargin}
                onChange={(e) => setTargetMargin(Number(e.target.value))}
                className="w-48"
              />
              <span className="tabular-nums text-slate-900">{targetMargin}%</span>
            </div>
          </label>
          <p className="text-xs text-slate-500">
            Uses stored rate cards + Paddle fee assumptions. Validate against beta telemetry before
            shipping.
          </p>
        </div>
      </Card>

      {loadingStudio || !studio ? (
        <Spinner label="Analyzing plans…" />
      ) : (
        <>
          <Card className="mb-6" title="Plan recommendations">
            <AdminTable
              data={studio.suggestions}
              columns={suggestionColumns}
              searchPlaceholder="Search plans…"
              onRowClick={(row) => {
                setForkPlan(row);
                setModalOpen(true);
              }}
              hint="Click a plan to open the revision wizard with suggested pricing pre-filled."
            />
            <ul className="mt-6 space-y-4">
              {studio.suggestions.map((s) => (
                <li key={s.revisionId} className="rounded-xl border border-slate-200 p-4 text-sm">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="font-semibold text-slate-900">{s.displayName}</p>
                    <Badge tone={healthTone[s.health]}>{s.health}</Badge>
                  </div>
                  <ul className="mt-2 list-disc space-y-1 pl-5 text-slate-700">
                    {s.bullets.map((b) => (
                      <li key={b}>{b}</li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
          </Card>

          <Card
            className="mb-6"
            title="Utilization margin bands"
            description="P50 / P95 / full included quota — scales minutes and AI credits before COGS estimate."
          >
            <AdminTable
              data={studio.utilizationMargins}
              columns={utilizationColumns}
              searchPlaceholder="Search plans…"
              hint="Uses stored rate cards. Validate against beta telemetry before changing prices."
            />
          </Card>

          <Card
            title="Official vendor catalogue"
            description="Reference list prices from Speechmatics and AssemblyAI pricing pages."
          >
            <ul className="divide-y divide-slate-100 text-sm">
              {studio.vendorCatalogue.map((v) => (
                <li
                  key={`${v.provider}-${v.sku}-${v.unit}`}
                  className="flex flex-wrap justify-between gap-2 py-3"
                >
                  <div>
                    <p className="font-medium text-slate-900">{v.label}</p>
                    <p className="text-xs text-slate-500">
                      {formatUsd(v.unitCostUsd, 4)} · {v.provider}/{v.sku}
                    </p>
                  </div>
                  <VendorSourceLink url={v.sourceUrl ?? ''} label={v.source} />
                </li>
              ))}
            </ul>
          </Card>
        </>
      )}

      {data ? (
        <PlanRevisionModal
          open={modalOpen}
          mode="create"
          plans={data.plans}
          rateCards={data.rateCards}
          {...(forkPlan ? { initialBaseId: forkPlan.revisionId } : {})}
          {...(forkPlan ? { suggestedPriceUsd: forkPlan.suggestedMinPriceUsd } : {})}
          busy={busy}
          error={error}
          onClose={() => {
            if (!busy) {
              setModalOpen(false);
              setForkPlan(null);
            }
          }}
          onSubmit={submitRevision}
        />
      ) : null}
    </>
  );
}
