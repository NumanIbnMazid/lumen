import type { ColumnDef } from '@tanstack/react-table';
import { useMemo, useState } from 'react';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { UsageBar } from '../components/ui/DataTable.js';
import { DetailDrawer, DetailGrid, DetailSection } from '../components/ui/DetailDrawer.js';
import { EmptyState } from '../components/ui/Feedback.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { useAdminData } from '../hooks/useAdminData.js';
import type { AdminUserRow } from '../lib/admin-api.js';
import { setUserStatus } from '../lib/admin-api.js';
import { formatWhen } from '../lib/format.js';

type UserAction = 'suspend' | 'delete' | 'reactivate';

export function UsersPage() {
  const { data, loading, reload } = useAdminData();
  const [selected, setSelected] = useState<AdminUserRow | null>(null);
  const [pendingAction, setPendingAction] = useState<UserAction | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const columns = useMemo<ColumnDef<AdminUserRow>[]>(
    () => [
      {
        accessorKey: 'userId',
        header: sortableHeader('User'),
        cell: ({ row }) => (
          <span className="font-medium text-slate-900">{row.original.userId}</span>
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
        accessorFn: (row) => row.subscription?.status ?? 'trial',
        header: sortableHeader('Status'),
        cell: ({ row }) => {
          const status = row.original.subscription?.status ?? 'trial';
          return (
            <Badge
              tone={status === 'active' ? 'success' : status === 'past_due' ? 'danger' : 'neutral'}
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
        id: 'periodEnd',
        accessorFn: (row) => row.subscription?.currentPeriodEnd ?? 0,
        header: sortableHeader('Period end'),
        cell: ({ row }) =>
          row.original.subscription ? formatWhen(row.original.subscription.currentPeriodEnd) : '—',
      },
    ],
    []
  );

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
  const includedMinutes = u?.plan?.includedMinutes ?? u?.trial?.minutes ?? 0;
  const includedCredits = u?.plan?.aiCredits ?? u?.trial?.aiCredits ?? 0;

  return (
    <>
      <PageHeader
        title="Users"
        description="Click a row to review usage, subscription details, and manage account status."
      />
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
              {u.subscription?.status !== 'active' && u.subscription?.status !== 'trialing' ? (
                <Button variant="secondary" onClick={() => setPendingAction('reactivate')}>
                  Reactivate
                </Button>
              ) : null}
              <Button variant="secondary" onClick={() => setPendingAction('suspend')}>
                Suspend
              </Button>
              <Button variant="danger" onClick={() => setPendingAction('delete')}>
                Delete
              </Button>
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
                  {
                    label: 'Status',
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
    </>
  );
}
