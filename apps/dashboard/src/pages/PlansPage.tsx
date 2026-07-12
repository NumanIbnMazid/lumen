import { formatUsd } from '@lumen/pricing-presentation';
import type { PlanRevision } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useEffect, useMemo, useState } from 'react';
import { PlanDetailContent } from '../components/plans/PlanDetailContent.js';
import {
  type PlanRevisionDraft,
  PlanRevisionModal,
} from '../components/plans/PlanRevisionModal.js';
import { technicalUpdateFromDraft } from '../components/plans/PlanTechnicalProfileEditor.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { DetailDrawer } from '../components/ui/DetailDrawer.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { createPlanRevision, deletePlanRevision, updatePlanRevision } from '../lib/admin-api.js';
import { formatMinutes } from '../lib/format.js';

function paddlePriceLabel(id: string | null | undefined): string {
  if (!id) return 'Not mapped';
  return id.length > 18 ? `${id.slice(0, 14)}…` : id;
}

function revisionBodyFromDraft(
  draft: PlanRevisionDraft,
  basePlanTechnical?: PlanRevision['technical']
) {
  const body = {
    ...(draft.displayName ? { displayName: draft.displayName } : {}),
    ...(draft.priceUsd !== '' ? { priceUsd: Number(draft.priceUsd) } : {}),
    ...(draft.includedMinutes !== '' ? { includedMinutes: Number(draft.includedMinutes) } : {}),
    ...(draft.aiCredits !== '' ? { aiCredits: Number(draft.aiCredits) } : {}),
    ...(draft.overageUsdPerHour !== ''
      ? { overageUsdPerHour: Number(draft.overageUsdPerHour) }
      : {}),
    paddlePriceId: draft.paddlePriceId.trim() ? draft.paddlePriceId.trim() : null,
    isPublic: draft.isPublic,
  };
  if (basePlanTechnical) {
    const technical = technicalUpdateFromDraft(basePlanTechnical, draft.technical);
    if (Object.keys(technical).length > 0) return { ...body, technical };
  }
  return body;
}

export function PlansPage() {
  const { data, loading, reload } = useAdminData();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [modalMode, setModalMode] = useState<'create' | 'edit'>('create');
  const [forkBaseId, setForkBaseId] = useState<string | undefined>();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  const sorted = useMemo(
    () =>
      data
        ? [...data.plans].sort((a, b) =>
            a.planSlug === b.planSlug ? b.version - a.version : a.planSlug.localeCompare(b.planSlug)
          )
        : [],
    [data]
  );

  const selected = useMemo(
    () => (selectedId ? (sorted.find((p) => p.id === selectedId) ?? null) : null),
    [selectedId, sorted]
  );

  const subscriberCount = useMemo(() => {
    if (!selectedId || !data) return 0;
    // Authoritative server-side count (over ALL subscriptions), not a tally of
    // the /admin/users page — which is capped at 100 and silently under-counted
    // plan distribution past that (LUM-0013).
    return data.overview.planDistribution[selectedId] ?? 0;
  }, [selectedId, data]);

  const columns = useMemo<ColumnDef<PlanRevision>[]>(
    () => [
      {
        accessorKey: 'id',
        header: sortableHeader('Revision'),
        cell: ({ row }) => {
          const plan = row.original;
          return (
            <div>
              <p className="font-mono text-xs font-medium text-slate-900">{plan.id}</p>
              <p className="text-xs text-slate-500">
                {plan.displayName} · v{plan.version}
              </p>
            </div>
          );
        },
      },
      {
        accessorKey: 'planSlug',
        header: sortableHeader('Product slug'),
        cell: ({ row }) => (
          <span className="font-mono text-xs text-slate-700">{row.original.planSlug}</span>
        ),
      },
      {
        accessorKey: 'priceUsd',
        header: sortableHeader('Price'),
        cell: ({ row }) => {
          const plan = row.original;
          return plan.priceUsd === 0 ? 'Free' : formatUsd(plan.priceUsd, 0);
        },
      },
      {
        id: 'paddlePriceId',
        header: 'Paddle price',
        cell: ({ row }) => {
          const id = row.original.paddlePriceId;
          return id ? (
            <code className="text-xs text-indigo-700">{paddlePriceLabel(id)}</code>
          ) : (
            <span className="text-amber-700">Not mapped</span>
          );
        },
      },
      {
        accessorKey: 'includedMinutes',
        header: sortableHeader('Included'),
        cell: ({ getValue }) => formatMinutes(getValue<number>()),
      },
      {
        accessorKey: 'isPublic',
        header: sortableHeader('Visibility'),
        cell: ({ getValue }) => (
          <Badge tone={getValue<boolean>() ? 'success' : 'neutral'}>
            {getValue<boolean>() ? 'Public' : 'Hidden'}
          </Badge>
        ),
      },
    ],
    []
  );

  useEffect(() => {
    if (selectedId && !sorted.some((p) => p.id === selectedId)) {
      setSelectedId(null);
    }
  }, [selectedId, sorted]);

  const openCreate = (baseId?: string) => {
    setModalMode('create');
    setForkBaseId(baseId);
    setError(null);
    setModalOpen(true);
  };

  const openEdit = () => {
    if (!selectedId) return;
    setModalMode('edit');
    setForkBaseId(undefined);
    setError(null);
    setModalOpen(true);
  };

  const submitRevision = async (draft: PlanRevisionDraft) => {
    setBusy(true);
    setError(null);
    try {
      const baseTechnical =
        modalMode === 'edit' && selected
          ? selected.technical
          : sorted.find((p) => p.id === draft.baseRevisionId)?.technical;
      const body = revisionBodyFromDraft(draft, baseTechnical);
      if (modalMode === 'edit' && selectedId) {
        await updatePlanRevision(selectedId, body);
        setSuccess(`Updated ${selectedId}.`);
      } else {
        const slug = draft.planSlug.trim();
        const created = await createPlanRevision({
          baseRevisionId: draft.baseRevisionId,
          ...(slug ? { planSlug: slug } : {}),
          ...body,
        });
        setSelectedId(created.revision.id);
        setSuccess(`Created ${created.revision.id}.`);
      }
      await reload();
      setModalOpen(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const removeRevision = async () => {
    if (!selectedId) return;
    setBusy(true);
    setError(null);
    try {
      await deletePlanRevision(selectedId);
      await reload();
      setConfirmDelete(false);
      setSelectedId(null);
      setSuccess('Plan revision deleted.');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (loading && !data) return <Spinner label="Loading plans…" />;
  if (!data) return null;

  return (
    <>
      <PageHeader
        title="Plans"
        description="Each row is a revision (unique id). The product slug groups versions — fork with the same slug for grandfathering, or change the slug for a new product line."
        action={<Button onClick={() => openCreate()}>New revision</Button>}
      />

      {success ? (
        <p className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-2 text-sm text-emerald-800">
          {success}
        </p>
      ) : null}
      {error && !modalOpen && !confirmDelete ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      <Card title="All revisions">
        <AdminTable
          data={sorted}
          columns={columns}
          getRowId={(row) => row.id}
          searchPlaceholder="Search revision id, slug, or Paddle price…"
          onRowClick={(row) => setSelectedId(row.id)}
          emptyTitle="No plan revisions"
        />
      </Card>

      <DetailDrawer
        open={!!selected}
        title={selected?.displayName ?? 'Plan'}
        {...(selected
          ? { subtitle: `${selected.id} · ${selected.planSlug} v${selected.version}` }
          : {})}
        onClose={() => setSelectedId(null)}
        footer={
          selected ? (
            <>
              <Button onClick={openEdit}>Edit revision</Button>
              <Button variant="secondary" onClick={() => openCreate(selected.id)}>
                Fork revision
              </Button>
              <Button variant="danger" onClick={() => setConfirmDelete(true)}>
                Delete
              </Button>
            </>
          ) : null
        }
      >
        {selected ? <PlanDetailContent plan={selected} subscriberCount={subscriberCount} /> : null}
      </DetailDrawer>

      <PlanRevisionModal
        open={modalOpen}
        mode={modalMode}
        plans={sorted}
        rateCards={data?.rateCards ?? []}
        editRevisionId={modalMode === 'edit' ? selectedId : null}
        subscriberCount={subscriberCount}
        {...(forkBaseId ? { initialBaseId: forkBaseId } : {})}
        busy={busy}
        error={error}
        onClose={() => {
          if (!busy) setModalOpen(false);
        }}
        onSubmit={submitRevision}
      />

      <ConfirmDialog
        open={confirmDelete}
        title="Delete plan revision?"
        description={`Remove ${selected?.displayName ?? 'this revision'} permanently. Fails if any subscriber is pinned to it.`}
        busy={busy}
        onCancel={() => setConfirmDelete(false)}
        onConfirm={() => void removeRevision()}
      />
    </>
  );
}
