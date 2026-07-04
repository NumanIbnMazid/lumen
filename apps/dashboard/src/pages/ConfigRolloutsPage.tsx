import { formatPercent } from '@lumen/pricing-presentation';
import type { ConfigRolloutJob } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { AdminGuidePanel, AdminHelpButton } from '../components/ui/AdminGuide.js';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import {
  advanceConfigRollout,
  cancelConfigRollout,
  createConfigRollout,
  fetchConfigRollouts,
} from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';

const statusTone = {
  draft: 'neutral',
  canary: 'info',
  rolling: 'warn',
  complete: 'success',
  cancelled: 'neutral',
} as const;

export function ConfigRolloutsPage() {
  const [rollouts, setRollouts] = useState<ConfigRolloutJob[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const [planRevisionId, setPlanRevisionId] = useState('');
  const [chatModel, setChatModel] = useState('');
  const [canaryFraction, setCanaryFraction] = useState(10);
  const [creating, setCreating] = useState(false);

  const reload = useCallback(() => {
    setLoading(true);
    setError(null);
    fetchConfigRollouts()
      .then((r) => setRollouts(r.rollouts))
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    reload();
  }, [reload]);

  const columns = useMemo<ColumnDef<ConfigRolloutJob>[]>(
    () => [
      { accessorKey: 'id', header: 'Job' },
      {
        accessorKey: 'status',
        header: 'Status',
        cell: ({ getValue }) => (
          <Badge tone={statusTone[getValue<ConfigRolloutJob['status']>()] ?? 'neutral'}>
            {getValue<string>()}
          </Badge>
        ),
      },
      {
        id: 'cohort',
        header: 'Users updated',
        cell: ({ row }) =>
          `${row.original.appliedUserIds.length} / ${row.original.cohortUserIds.length} in cohort`,
      },
      {
        accessorKey: 'canaryFraction',
        header: 'Canary',
        cell: ({ getValue }) => formatPercent(getValue<number>()),
      },
      {
        accessorKey: 'updatedAt',
        header: sortableHeader('Updated'),
        cell: ({ getValue }) => formatWhen(getValue<number>()),
      },
      {
        id: 'actions',
        header: '',
        cell: ({ row }) => {
          const job = row.original;
          const closed = job.status === 'complete' || job.status === 'cancelled';
          return (
            <div className="flex flex-wrap gap-2">
              <Button
                variant="secondary"
                disabled={closed || busyId === job.id}
                onClick={async () => {
                  setBusyId(job.id);
                  try {
                    await advanceConfigRollout(job.id, { promoteAll: false });
                    reload();
                  } catch (e) {
                    setError(e instanceof Error ? e.message : String(e));
                  } finally {
                    setBusyId(null);
                  }
                }}
              >
                Advance
              </Button>
              <Button
                variant="secondary"
                disabled={closed || busyId === job.id}
                onClick={async () => {
                  setBusyId(job.id);
                  try {
                    await advanceConfigRollout(job.id, { promoteAll: true });
                    reload();
                  } catch (e) {
                    setError(e instanceof Error ? e.message : String(e));
                  } finally {
                    setBusyId(null);
                  }
                }}
              >
                Promote all
              </Button>
              <Button
                variant="ghost"
                disabled={closed || busyId === job.id}
                onClick={async () => {
                  setBusyId(job.id);
                  try {
                    await cancelConfigRollout(job.id);
                    reload();
                  } catch (e) {
                    setError(e instanceof Error ? e.message : String(e));
                  } finally {
                    setBusyId(null);
                  }
                }}
              >
                Cancel
              </Button>
            </div>
          );
        },
      },
    ],
    [busyId, reload]
  );

  const submitCreate = async () => {
    if (!planRevisionId.trim()) {
      setError('Plan revision id is required');
      return;
    }
    const override: Record<string, string> = {};
    if (chatModel.trim()) override.chatModel = chatModel.trim();
    if (Object.keys(override).length === 0) {
      setError('Provide at least one override field');
      return;
    }
    setCreating(true);
    setError(null);
    try {
      await createConfigRollout({
        target: { planRevisionId: planRevisionId.trim() },
        override,
        canaryFraction: canaryFraction / 100,
      });
      setPlanRevisionId('');
      setChatModel('');
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setCreating(false);
    }
  };

  if (loading && rollouts.length === 0) return <Spinner label="Loading config rollouts…" />;

  return (
    <>
      <PageHeader
        title="Config rollouts"
        description="Stage managed-config overrides across a plan’s subscribers — canary first, then full promotion."
        action={
          <div className="flex flex-wrap gap-2">
            <AdminHelpButton guideId="config-rollouts" />
            <button
              type="button"
              className="rounded-lg border border-slate-200 px-3 py-1.5 text-sm text-slate-700 hover:bg-slate-50"
              onClick={reload}
            >
              Refresh
            </button>
          </div>
        }
      />

      <AdminGuidePanel guideId="config-rollouts" defaultOpen />

      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}

      <Card className="mb-6" title="Start rollout">
        <div className="grid gap-4 sm:grid-cols-2">
          <label className="text-sm">
            <span className="font-medium text-slate-700">Plan revision id</span>
            <input
              className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2"
              value={planRevisionId}
              onChange={(e) => setPlanRevisionId(e.target.value)}
              placeholder="rev_pro_1"
            />
          </label>
          <label className="text-sm">
            <span className="font-medium text-slate-700">Chat model override</span>
            <input
              className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2"
              value={chatModel}
              onChange={(e) => setChatModel(e.target.value)}
              placeholder="gpt-5-nano"
            />
          </label>
          <label className="text-sm sm:col-span-2">
            <span className="font-medium text-slate-700">First canary slice (% of cohort)</span>
            <p className="mt-0.5 text-xs text-slate-500">
              Share of target users who receive the override on the first Advance. At least one user
              always gets the canary. Users are picked in stable alphabetical order by user ID.
            </p>
            <div className="mt-2 flex items-center gap-2">
              <input
                type="range"
                min={5}
                max={50}
                value={canaryFraction}
                onChange={(e) => setCanaryFraction(Number(e.target.value))}
                className="w-48"
              />
              <span className="tabular-nums">{canaryFraction}%</span>
            </div>
          </label>
        </div>
        <div className="mt-4">
          <Button disabled={creating} onClick={submitCreate}>
            {creating ? 'Creating…' : 'Create draft rollout'}
          </Button>
          <p className="mt-2 text-xs text-slate-500">
            Creates a draft job. Click Advance to apply the canary slice, then Promote all when
            validated. See the admin guide above for the full workflow.
          </p>
        </div>
      </Card>

      <Card title="Rollout jobs">
        <AdminTable
          data={rollouts}
          columns={columns}
          searchPlaceholder="Filter jobs…"
          hint="Deterministic user order — same cohort gets the same canary slice on each advance."
        />
      </Card>
    </>
  );
}
