import { buildAdminMarginRows } from '@lumen/pricing-presentation';
import { ApiHealthCard } from '../components/ApiHealthCard.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { StatCard } from '../components/ui/StatCard.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { formatWhen } from '../lib/format.js';

export function OverviewPage() {
  const { data, loading, runMonitor, runningMonitor } = useAdminData();
  if (loading && !data) return <Spinner label="Loading dashboard…" />;
  if (!data) return null;

  const marginRows = buildAdminMarginRows(data.plans, data.rateCards);
  const thinPlans = marginRows.filter((r) => r.health === 'thin' || r.health === 'loss');

  return (
    <>
      <PageHeader
        title="Overview"
        description="Control-plane health, subscribers, and plan economics at a glance."
      />
      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard
          label="Plan revisions"
          value={data.overview.plans.total}
          hint={`${data.overview.plans.public} public on landing`}
        />
        <StatCard
          label="Active subscribers"
          value={data.overview.subscribers.active}
          hint={`${data.overview.subscribers.trialing} trialing · ${data.overview.subscribers.total} total`}
          tone="success"
        />
        <StatCard
          label="Pricing alerts"
          value={data.overview.pricing.pendingAlerts}
          hint={data.overview.pricing.pendingAlerts > 0 ? 'Needs review' : 'All clear'}
          tone={data.overview.pricing.pendingAlerts > 0 ? 'warn' : 'default'}
        />
        <StatCard label="Rate cards" value={data.overview.rateCards} hint="Vendor COGS catalogue" />
      </div>

      <div className="mt-6 grid gap-6 lg:grid-cols-2">
        <ApiHealthCard />
        <Card
          title="Vendor pricing monitor"
          description="Automated drift detection against vendor reference prices."
          action={
            <Button variant="secondary" onClick={runMonitor} disabled={runningMonitor}>
              {runningMonitor ? 'Running…' : 'Run now'}
            </Button>
          }
        >
          <dl className="grid gap-3 text-sm sm:grid-cols-2">
            <div>
              <dt className="text-slate-500">Last run</dt>
              <dd className="font-medium text-slate-900">{formatWhen(data.monitor.lastRunAt)}</dd>
            </div>
            <div>
              <dt className="text-slate-500">Schedule</dt>
              <dd className="font-medium text-slate-900">
                every {Math.round(data.monitor.intervalMs / 3_600_000)}h
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">Reference</dt>
              <dd className="font-mono text-xs text-slate-700">{data.monitor.referenceSource}</dd>
            </div>
            <div>
              <dt className="text-slate-500">Cards checked</dt>
              <dd className="font-medium text-slate-900">{data.monitor.cardsChecked}</dd>
            </div>
          </dl>
        </Card>

        <Card title="Plan margin health" description="Full-utilization gross margin per revision.">
          {thinPlans.length === 0 ? (
            <p className="text-sm text-emerald-700">
              All plans show healthy margins at full utilization.
            </p>
          ) : (
            <ul className="space-y-2">
              {thinPlans.map((row) => (
                <li
                  key={row.revisionId}
                  className="flex items-center justify-between rounded-lg border border-slate-100 px-3 py-2 text-sm"
                >
                  <span className="font-medium text-slate-900">{row.name}</span>
                  <Badge tone={row.health === 'loss' ? 'danger' : 'warn'}>{row.health}</Badge>
                  <span className="text-slate-600">{row.grossMarginLabel}</span>
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>

      <Card
        className="mt-6"
        title="Recent subscribers"
        description="Latest accounts with cloud subscriptions or trials."
      >
        <ul className="divide-y divide-slate-100">
          {data.users.slice(0, 5).map((u) => (
            <li key={u.userId} className="flex items-center justify-between py-3 text-sm">
              <div>
                <p className="font-medium text-slate-900">{u.userId}</p>
                <p className="text-slate-500">{u.plan?.displayName ?? 'No plan'}</p>
              </div>
              <Badge tone={u.subscription?.status === 'active' ? 'success' : 'neutral'}>
                {u.subscription?.status ?? 'trial'}
              </Badge>
            </li>
          ))}
        </ul>
      </Card>
    </>
  );
}
