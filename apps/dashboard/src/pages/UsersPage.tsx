import type { UsageAdjustmentDirection } from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useCallback, useMemo, useState } from 'react';
import { Link } from 'react-router-dom';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { UsageBar } from '../components/ui/DataTable.js';
import { DetailDrawer, DetailGrid, DetailSection } from '../components/ui/DetailDrawer.js';
import { EmptyState } from '../components/ui/Feedback.js';
import { FormField, Input, Select } from '../components/ui/FormField.js';
import { Modal } from '../components/ui/Modal.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { EffectiveConfigPreview } from '../components/users/EffectiveConfigPreview.js';
import {
  BulkUserConfigModal,
  UserConfigOverrideModal,
} from '../components/users/UserConfigOverrideModal.js';
import { useAdminData } from '../hooks/useAdminData.js';
import type { AdminUserRow } from '../lib/admin-api.js';
import { adjustUserUsage, setUserByokEnabled, setUserStatus } from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';

type UserAction = 'suspend' | 'delete' | 'reactivate';

const ADJUSTMENT_COPY: Record<
  UsageAdjustmentDirection,
  { title: string; description: string; minutesHint: string; creditsHint: string; submit: string }
> = {
  bonus: {
    title: 'Grant bonus usage',
    description:
      'Adds extra included minutes and/or AI credits for this billing period. Does not change recorded usage.',
    minutesHint: 'Bonus minutes to add to the plan allowance (max 10,000 per adjustment).',
    creditsHint: 'Bonus AI credits to add to the plan allowance (max 10,000 per adjustment).',
    submit: 'Grant bonus',
  },
  usage_reduction: {
    title: 'Reduce recorded usage',
    description:
      'Lowers minutes used and/or AI credits used for this billing period. Cannot reduce below zero.',
    minutesHint: 'Minutes to subtract from recorded usage (cannot exceed current effective usage).',
    creditsHint: 'Credits to subtract from recorded usage (cannot exceed current effective usage).',
    submit: 'Reduce usage',
  },
};

function parseOptionalCount(raw: string): number {
  const trimmed = raw.trim();
  if (!trimmed) return 0;
  const n = Number.parseInt(trimmed, 10);
  return Number.isFinite(n) && n >= 0 ? n : Number.NaN;
}

export function UsersPage() {
  const { data, loading, reload } = useAdminData();
  const [selected, setSelected] = useState<AdminUserRow | null>(null);
  const [pendingAction, setPendingAction] = useState<UserAction | null>(null);
  const [adjustOpen, setAdjustOpen] = useState(false);
  const [adjustDirection, setAdjustDirection] = useState<UsageAdjustmentDirection>('bonus');
  const [adjustMinutes, setAdjustMinutes] = useState('');
  const [adjustCredits, setAdjustCredits] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [configOpen, setConfigOpen] = useState(false);
  const [bulkConfigOpen, setBulkConfigOpen] = useState(false);
  const [checkedUserIds, setCheckedUserIds] = useState<Set<string>>(() => new Set());

  const toggleUserChecked = useCallback((userId: string, checked: boolean) => {
    setCheckedUserIds((prev) => {
      const next = new Set(prev);
      if (checked) next.add(userId);
      else next.delete(userId);
      return next;
    });
  }, []);

  const columns = useMemo<ColumnDef<AdminUserRow>[]>(
    () => [
      {
        id: 'select',
        header: () => null,
        cell: ({ row }) => (
          <input
            type="checkbox"
            className="h-4 w-4"
            checked={checkedUserIds.has(row.original.userId)}
            aria-label={`Select ${row.original.email ?? row.original.userId}`}
            onClick={(e) => e.stopPropagation()}
            onChange={(e) => toggleUserChecked(row.original.userId, e.target.checked)}
          />
        ),
      },
      {
        accessorKey: 'userId',
        header: sortableHeader('User'),
        cell: ({ row }) => (
          <span className="flex flex-col">
            <span className="font-medium text-slate-900">
              {row.original.email ?? row.original.userId}
            </span>
            {row.original.email ? (
              <span className="font-mono text-[11px] text-slate-500">{row.original.userId}</span>
            ) : null}
          </span>
        ),
      },
      {
        id: 'plan',
        accessorFn: (row) => row.plan?.displayName ?? '',
        header: sortableHeader('Plan'),
        cell: ({ row }) => row.original.plan?.displayName ?? '—',
      },
      {
        id: 'status',
        accessorFn: (row) => `${row.status}:${row.subscription?.status ?? 'none'}`,
        header: sortableHeader('Account'),
        cell: ({ row }) => {
          const status = row.original.status;
          return (
            <Badge
              tone={status === 'active' ? 'success' : status === 'deleted' ? 'danger' : 'neutral'}
            >
              {status}
            </Badge>
          );
        },
      },
      {
        id: 'minutes',
        accessorFn: (row) => row.usage.minutesUsed,
        header: sortableHeader('Minutes used'),
        cell: ({ row }) => row.original.usage.minutesUsed.toLocaleString(),
      },
      {
        id: 'credits',
        accessorFn: (row) => row.usage.aiCreditsUsed,
        header: sortableHeader('AI credits used'),
        cell: ({ row }) => row.original.usage.aiCreditsUsed.toLocaleString(),
      },
      {
        id: 'periodEnd',
        accessorFn: (row) => row.subscription?.currentPeriodEnd ?? 0,
        header: sortableHeader('Period end'),
        cell: ({ row }) =>
          row.original.subscription ? formatWhen(row.original.subscription.currentPeriodEnd) : '—',
      },
    ],
    [checkedUserIds, toggleUserChecked]
  );

  const toggleByok = async () => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      const next = !selected.byokEnabled;
      await setUserByokEnabled(selected.userId, next);
      await reload();
      // Reflect the change in the open drawer without waiting for a re-select.
      setSelected({ ...selected, byokEnabled: next });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const runAction = async (action: UserAction) => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      const status =
        action === 'delete' ? 'deleted' : action === 'suspend' ? 'suspended' : 'active';
      await setUserStatus(selected.userId, status);
      await reload();
      setPendingAction(null);
      setSelected(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const openAdjustModal = (direction: UsageAdjustmentDirection) => {
    setAdjustDirection(direction);
    setAdjustMinutes('');
    setAdjustCredits('');
    setAdjustOpen(true);
  };

  const submitAdjustment = async () => {
    if (!selected) return;
    const minutes = parseOptionalCount(adjustMinutes);
    const aiCredits = parseOptionalCount(adjustCredits);
    if (Number.isNaN(minutes) || Number.isNaN(aiCredits)) {
      setError('Enter whole numbers zero or greater.');
      return;
    }
    if (minutes === 0 && aiCredits === 0) {
      setError('Enter at least one minutes or AI credits amount.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const response = await adjustUserUsage(selected.userId, {
        direction: adjustDirection,
        ...(minutes > 0 ? { minutes } : {}),
        ...(aiCredits > 0 ? { aiCredits } : {}),
      });
      setSelected((current) =>
        current?.userId === selected.userId
          ? {
              ...current,
              usage: response.usage,
              usageAdjustments: response.usageAdjustments,
            }
          : current
      );
      await reload();
      setAdjustOpen(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const actionCopy: Record<UserAction, { title: string; description: string; label: string }> = {
    suspend: {
      title: 'Suspend user?',
      description: 'Blocks managed cloud features until reactivated.',
      label: 'Suspend',
    },
    delete: {
      title: 'Delete user account?',
      description: 'Marks the account as deleted in the control plane.',
      label: 'Delete',
    },
    reactivate: {
      title: 'Reactivate user?',
      description: 'Restores active status for this account.',
      label: 'Reactivate',
    },
  };

  if (loading && !data) return <Spinner label="Loading users…" />;
  if (!data) return null;

  const u = selected;
  const baseMinutes = u?.plan?.includedMinutes ?? u?.trial?.minutes ?? 0;
  const baseCredits = u?.plan?.aiCredits ?? u?.trial?.aiCredits ?? 0;
  const bonusMinutes = u?.usageAdjustments?.bonusMinutes ?? 0;
  const bonusCredits = u?.usageAdjustments?.bonusAiCredits ?? 0;
  const includedMinutes = baseMinutes + bonusMinutes;
  const includedCredits = baseCredits + bonusCredits;
  const adjustCopy = ADJUSTMENT_COPY[adjustDirection];

  return (
    <>
      <PageHeader
        title="Users"
        description="Click a row to review usage, subscription details, and manage account status."
        action={
          <div className="flex flex-wrap gap-2">
            <Button variant="secondary" onClick={() => setBulkConfigOpen(true)}>
              Bulk config override
              {checkedUserIds.size > 0 ? ` (${checkedUserIds.size} selected)` : ''}
            </Button>
            {checkedUserIds.size > 0 ? (
              <Button variant="secondary" onClick={() => setCheckedUserIds(new Set())}>
                Clear selection
              </Button>
            ) : null}
            <Button variant="secondary" onClick={() => void reload()} disabled={loading}>
              {loading ? 'Refreshing…' : 'Refresh usage'}
            </Button>
          </div>
        }
      />
      <p className="-mt-4 mb-6 text-sm text-slate-500">
        Bulk override applies immediately to the target user group. For staged canary promotion, use{' '}
        <Link to="/config-rollouts" className="font-medium text-indigo-700 underline">
          Config rollouts
        </Link>
        .
      </p>
      {error ? (
        <p className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-2 text-sm text-rose-800">
          {error}
        </p>
      ) : null}
      <Card>
        {data.users.length === 0 ? (
          <EmptyState
            title="No users yet"
            description="Subscribers and trial users appear here once Paddle webhooks or trial claims land in the control plane."
          />
        ) : (
          <AdminTable
            data={data.users}
            columns={columns}
            searchPlaceholder="Search by user id or plan…"
            onRowClick={setSelected}
            emptyTitle="No matching users"
          />
        )}
      </Card>

      <DetailDrawer
        open={!!u}
        title="User account"
        {...(u ? { subtitle: u.userId } : {})}
        onClose={() => setSelected(null)}
        footer={
          u ? (
            <>
              <Button variant="secondary" onClick={() => setConfigOpen(true)}>
                Config override
              </Button>
              <Button variant="secondary" disabled={busy} onClick={() => void toggleByok()}>
                {u.byokEnabled ? 'Disable own-key mode' : 'Enable own-key mode'}
              </Button>
              <Button variant="secondary" onClick={() => openAdjustModal('bonus')}>
                Grant bonus
              </Button>
              <Button variant="secondary" onClick={() => openAdjustModal('usage_reduction')}>
                Reduce usage
              </Button>
              <Link
                to={`/transactions?userId=${encodeURIComponent(u.userId)}`}
                className="inline-flex items-center rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
              >
                View payments
              </Link>
              {u.status !== 'active' ? (
                <Button variant="secondary" onClick={() => setPendingAction('reactivate')}>
                  Reactivate
                </Button>
              ) : null}
              {u.status === 'active' ? (
                <Button variant="secondary" onClick={() => setPendingAction('suspend')}>
                  Suspend
                </Button>
              ) : null}
              {u.status !== 'deleted' ? (
                <Button variant="danger" onClick={() => setPendingAction('delete')}>
                  Delete
                </Button>
              ) : null}
            </>
          ) : null
        }
      >
        {u ? (
          <>
            <DetailSection title="Subscription">
              <DetailGrid
                items={[
                  { label: 'Plan', value: u.plan?.displayName ?? 'Trial / none' },
                  { label: 'Email', value: u.email ?? '—' },
                  { label: 'Account status', value: u.status },
                  {
                    label: 'Vendor access',
                    value: u.byokEnabled ? 'Own-key (BYOK) enabled' : 'Managed',
                  },
                  {
                    label: 'Subscription status',
                    value: u.subscription?.status ?? 'trial',
                  },
                  {
                    label: 'Paddle subscription',
                    value: u.subscription?.paddleSubscriptionId ?? '—',
                  },
                  {
                    label: 'Period end',
                    value: u.subscription ? formatWhen(u.subscription.currentPeriodEnd) : '—',
                  },
                  {
                    label: 'Active sessions',
                    value: String(u.activeSessions),
                  },
                ]}
              />
            </DetailSection>
            <DetailSection title="Effective managed config">
              <EffectiveConfigPreview userId={u.userId} />
            </DetailSection>
            <DetailSection title="Usage this period">
              <div className="space-y-4">
                <UsageBar
                  label="Minutes"
                  used={u.usage.minutesUsed}
                  included={includedMinutes}
                  unit="min"
                />
                <UsageBar
                  label="AI credits"
                  used={u.usage.aiCreditsUsed}
                  included={includedCredits}
                  unit="cr"
                />
                {bonusMinutes > 0 || bonusCredits > 0 ? (
                  <p className="text-xs text-slate-500">
                    Includes admin bonus: {bonusMinutes.toLocaleString()} min,{' '}
                    {bonusCredits.toLocaleString()} credits
                  </p>
                ) : null}
                {(u.usageAdjustments?.reducedMinutes ?? 0) > 0 ||
                (u.usageAdjustments?.reducedAiCredits ?? 0) > 0 ? (
                  <p className="text-xs text-slate-500">
                    Admin usage reductions applied:{' '}
                    {(u.usageAdjustments?.reducedMinutes ?? 0).toLocaleString()} min,{' '}
                    {(u.usageAdjustments?.reducedAiCredits ?? 0).toLocaleString()} credits
                  </p>
                ) : null}
              </div>
            </DetailSection>
            {u.trial ? (
              <DetailSection title="Trial">
                <DetailGrid
                  items={[
                    { label: 'Claimed', value: formatWhen(u.trial.claimedAt) },
                    { label: 'Trial minutes', value: u.trial.minutes.toLocaleString() },
                    { label: 'Trial credits', value: u.trial.aiCredits.toLocaleString() },
                  ]}
                />
              </DetailSection>
            ) : null}
          </>
        ) : null}
      </DetailDrawer>

      <Modal
        open={adjustOpen}
        title={adjustCopy.title}
        description={adjustCopy.description}
        onClose={() => setAdjustOpen(false)}
        footer={
          <>
            <Button variant="secondary" onClick={() => setAdjustOpen(false)} disabled={busy}>
              Cancel
            </Button>
            <Button onClick={() => void submitAdjustment()} disabled={busy}>
              {busy ? 'Saving…' : adjustCopy.submit}
            </Button>
          </>
        }
      >
        <div className="space-y-4">
          <FormField label="Adjustment type">
            <Select
              value={adjustDirection}
              onChange={(e) => setAdjustDirection(e.target.value as UsageAdjustmentDirection)}
            >
              <option value="bonus">Grant bonus allowance</option>
              <option value="usage_reduction">Reduce recorded usage</option>
            </Select>
          </FormField>
          <FormField label="Minutes" hint={adjustCopy.minutesHint}>
            <Input
              inputMode="numeric"
              placeholder="0"
              value={adjustMinutes}
              onChange={(e) => setAdjustMinutes(e.target.value)}
            />
          </FormField>
          <FormField label="AI credits" hint={adjustCopy.creditsHint}>
            <Input
              inputMode="numeric"
              placeholder="0"
              value={adjustCredits}
              onChange={(e) => setAdjustCredits(e.target.value)}
            />
          </FormField>
        </div>
      </Modal>

      {pendingAction ? (
        <ConfirmDialog
          open
          title={actionCopy[pendingAction].title}
          description={actionCopy[pendingAction].description}
          confirmLabel={actionCopy[pendingAction].label}
          busy={busy}
          onCancel={() => setPendingAction(null)}
          onConfirm={() => void runAction(pendingAction)}
        />
      ) : null}

      <UserConfigOverrideModal
        open={configOpen}
        userId={u?.userId ?? null}
        rateCards={data.rateCards}
        {...(u?.email !== undefined && u?.email !== null ? { email: u.email } : {})}
        onClose={() => setConfigOpen(false)}
        onSaved={() => void reload()}
      />

      <BulkUserConfigModal
        open={bulkConfigOpen}
        plans={data.plans}
        rateCards={data.rateCards}
        {...(checkedUserIds.size > 0 ? { initialUserIds: [...checkedUserIds] } : {})}
        onClose={() => setBulkConfigOpen(false)}
        onSaved={() => {
          setCheckedUserIds(new Set());
          void reload();
        }}
      />
    </>
  );
}
