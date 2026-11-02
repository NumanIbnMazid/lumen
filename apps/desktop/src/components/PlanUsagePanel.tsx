import type { EntitlementSnapshot } from '@lumen/shared-contracts';
import {
  type PlanRefreshStatus,
  formatPlanRefreshTime,
  useCloudEntitlements,
} from '../hooks/useCloudEntitlements.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  formatPeriodEnd,
  formatPlanName,
  formatPlanStatus,
  planFeatureSummary,
  planStatusPillClass,
} from '../lib/planDisplay.js';

type PlanUsagePanelProps = {
  /** Compact card for sidebar; full card for settings / account. */
  variant?: 'full' | 'compact';
};

export function PlanUsagePanel({ variant = 'full' }: PlanUsagePanelProps) {
  const {
    status,
    loading,
    refreshStatus,
    refresh,
    entitlement,
    usable,
    warnMinutes,
    warnCredits,
    minutesPct,
    creditsPct,
  } = useCloudEntitlements();

  const openAccountPortal = () => {
    const url = status.accountPortalUrl;
    if (!url) return;
    void invokeWithFeedback<void>('open_external_url', { url });
  };

  if (loading && !entitlement) {
    return (
      <section className={variant === 'compact' ? '' : 'glass rounded-2xl p-5'}>
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Loading plan…
        </p>
      </section>
    );
  }

  if (!status.managedMode && !status.apiBase) return null;

  if (!status.managedMode) {
    if (variant === 'compact') return null;
    return (
      <section className="glass rounded-2xl p-5 flex flex-col gap-3">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Plan &amp; usage
        </h3>
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Sign in under Storage &amp; backup to see your Lumen plan and usage. Local recording works
          without a subscription.
        </p>
      </section>
    );
  }

  if (!entitlement) {
    if (variant === 'compact') {
      return (
        <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
          No plan loaded yet.
        </p>
      );
    }
    return (
      <section className="glass rounded-2xl p-5 flex flex-col gap-3">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Plan &amp; usage
        </h3>
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          No plan snapshot yet. Refresh after sign-in.
        </p>
        <PanelActions
          refreshStatus={refreshStatus}
          onRefresh={() => refresh()}
          onManage={openAccountPortal}
          portalUrl={status.accountPortalUrl}
        />
      </section>
    );
  }

  if (variant === 'compact') {
    return (
      <CompactPlanSummary
        entitlement={entitlement}
        usable={usable}
        onManage={openAccountPortal}
        portalUrl={status.accountPortalUrl}
      />
    );
  }

  return (
    <FullPlanPanel
      entitlement={entitlement}
      usable={usable}
      warnMinutes={warnMinutes}
      warnCredits={warnCredits}
      minutesPct={minutesPct}
      creditsPct={creditsPct}
      refreshStatus={refreshStatus}
      onRefresh={() => refresh()}
      onManage={openAccountPortal}
      portalUrl={status.accountPortalUrl}
    />
  );
}

function CompactPlanSummary(props: {
  entitlement: EntitlementSnapshot;
  usable: boolean;
  onManage: () => void;
  portalUrl: string | null;
}) {
  const { entitlement, usable } = props;
  return (
    <div className="space-y-2 border-t pt-3" style={{ borderColor: 'var(--lumen-popover-border)' }}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
          Plan
        </span>
        <span className={planStatusPillClass(entitlement.status)}>
          {formatPlanName(entitlement.planSlug)}
        </span>
      </div>
      <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
        <span className="lumen-tabular-nums">{entitlement.minutesRemaining.toLocaleString()}</span>{' '}
        min ·{' '}
        <span className="lumen-tabular-nums">
          {entitlement.aiCreditsRemaining.toLocaleString()}
        </span>{' '}
        AI credits left
      </p>
      {!usable ? (
        <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
          Cloud transcription unavailable — check your plan.
        </p>
      ) : null}
      {props.portalUrl ? (
        <button
          type="button"
          role="menuitem"
          className="flex w-full items-center gap-2 px-0 py-1 text-left text-xs font-medium lumen-interactive-hover"
          style={{ color: 'var(--lumen-text-tertiary)' }}
          onClick={props.onManage}
        >
          Manage plan &amp; billing
        </button>
      ) : null}
    </div>
  );
}

function FullPlanPanel(props: {
  entitlement: EntitlementSnapshot;
  usable: boolean;
  warnMinutes: boolean;
  warnCredits: boolean;
  minutesPct: number;
  creditsPct: number;
  refreshStatus: PlanRefreshStatus;
  onRefresh: () => void;
  onManage: () => void;
  portalUrl: string | null;
}) {
  const { entitlement, usable, refreshStatus } = props;
  const features = planFeatureSummary(entitlement.features);
  const blocked = !usable || entitlement.minutesRemaining <= 0;
  const noPlan = entitlement.planSlug === 'none' || entitlement.status === 'canceled';
  const isRunning = refreshStatus.phase === 'running';
  const isSuccess = refreshStatus.phase === 'success';

  return (
    <section
      className={`glass rounded-2xl p-5 flex flex-col gap-4 transition-shadow duration-500 ${
        isSuccess ? 'lumen-plan-refresh-flash' : ''
      }`}
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Plan &amp; usage
          </h3>
          <p className="mt-1 text-lg font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            {formatPlanName(entitlement.planSlug)}
          </p>
        </div>
        <span className={planStatusPillClass(entitlement.status)}>
          {formatPlanStatus(entitlement.status)}
        </span>
      </div>

      <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-xs">
        <PlanDetail label="Period ends" value={formatPeriodEnd(entitlement.periodEnd)} />
        <PlanDetail label="Concurrent sessions" value={String(entitlement.concurrencyLimit)} />
        {entitlement.planRevisionId !== 'none' ? (
          <PlanDetail label="Revision" value={entitlement.planRevisionId} mono />
        ) : null}
        <PlanDetail label="Offline grace" value={formatPeriodEnd(entitlement.expiresAt)} />
      </dl>

      {features.length > 0 ? (
        <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Includes: {features.join(' · ')}
        </p>
      ) : null}

      {noPlan ? (
        <p
          className="rounded-lg px-3 py-2 text-sm"
          style={{
            backgroundColor: 'var(--lumen-status-info-bg)',
            color: 'var(--lumen-status-info-text)',
            border: '1px solid var(--lumen-status-info-border)',
          }}
        >
          No active subscription on this account. Choose a plan on the web to unlock managed
          transcription and AI.
        </p>
      ) : null}

      {blocked && !noPlan ? (
        <p
          className="rounded-lg px-3 py-2 text-sm"
          style={{
            backgroundColor: 'var(--lumen-status-warn-bg)',
            color: 'var(--lumen-status-warn-text)',
            border: '1px solid var(--lumen-status-warn-border)',
          }}
        >
          Cloud transcription is paused — you may be out of quota or offline too long. Refresh or
          manage billing to continue.
        </p>
      ) : null}

      <div className="relative rounded-xl">
        {isRunning ? (
          <div
            className="lumen-plan-usage-sync-overlay absolute inset-0 z-10 flex items-center justify-center rounded-xl"
            aria-hidden
          >
            <span className="lumen-spinner h-5 w-5 border-2" />
          </div>
        ) : null}
        <div
          className={`flex flex-col gap-3 transition-opacity duration-300 ${
            isRunning ? 'opacity-45 pointer-events-none' : 'opacity-100'
          } ${isSuccess ? 'lumen-plan-usage-updated' : ''}`}
        >
          <UsageBar
            label="Transcription minutes"
            used={entitlement.minutesUsed}
            total={entitlement.includedMinutes}
            remaining={entitlement.minutesRemaining}
            pct={props.minutesPct}
            warn={props.warnMinutes}
            emphasize={isSuccess}
          />
          <UsageBar
            label="AI credits"
            used={entitlement.aiCreditsUsed}
            total={entitlement.aiCredits}
            remaining={entitlement.aiCreditsRemaining}
            pct={props.creditsPct}
            warn={props.warnCredits}
            emphasize={isSuccess}
          />
        </div>
      </div>

      <PlanRefreshFeedback status={refreshStatus} />

      <PanelActions
        refreshStatus={refreshStatus}
        onRefresh={props.onRefresh}
        onManage={props.onManage}
        portalUrl={props.portalUrl}
      />
    </section>
  );
}

function PlanDetail(props: { label: string; value: string; mono?: boolean }) {
  return (
    <>
      <dt style={{ color: 'var(--lumen-text-muted)' }}>{props.label}</dt>
      <dd
        className={props.mono ? 'font-mono text-[11px] truncate' : ''}
        style={{ color: 'var(--lumen-text-primary)' }}
        title={props.value}
      >
        {props.value}
      </dd>
    </>
  );
}

function PlanRefreshFeedback({ status }: { status: PlanRefreshStatus }) {
  if (status.phase === 'idle' && !status.message) return null;

  const tone =
    status.phase === 'running'
      ? 'info'
      : status.phase === 'success'
        ? 'success'
        : status.phase === 'error'
          ? 'warn'
          : 'neutral';

  const bg =
    tone === 'success'
      ? 'var(--lumen-status-success-bg)'
      : tone === 'warn'
        ? 'var(--lumen-status-warn-bg)'
        : tone === 'info'
          ? 'var(--lumen-status-info-bg)'
          : 'var(--lumen-input-fill)';
  const text =
    tone === 'success'
      ? 'var(--lumen-status-success-text)'
      : tone === 'warn'
        ? 'var(--lumen-status-warn-text)'
        : tone === 'info'
          ? 'var(--lumen-status-info-text)'
          : 'var(--lumen-text-secondary)';
  const border =
    tone === 'success'
      ? 'var(--lumen-status-success-border)'
      : tone === 'warn'
        ? 'var(--lumen-status-warn-border)'
        : tone === 'info'
          ? 'var(--lumen-status-info-border)'
          : 'var(--lumen-glass-border)';

  const timeHint =
    status.finishedAt && status.phase === 'success'
      ? ` · ${formatPlanRefreshTime(status.finishedAt)}`
      : '';

  return (
    <output
      aria-live="polite"
      className={`rounded-lg px-3 py-2 text-xs leading-relaxed lumen-plan-refresh-banner block ${
        status.phase === 'running' ? 'lumen-plan-refresh-banner-active' : ''
      }`}
      style={{
        backgroundColor: bg,
        color: text,
        border: `1px solid ${border}`,
      }}
    >
      {status.phase === 'running' ? (
        <span className="inline-flex items-center gap-2">
          <span className="lumen-spinner h-3 w-3 border-2 shrink-0" aria-hidden />
          {status.message}
        </span>
      ) : (
        <>
          {status.phase === 'success' ? '✓ ' : status.phase === 'error' ? '⚠ ' : null}
          {status.message}
          {timeHint}
        </>
      )}
    </output>
  );
}

function PanelActions(props: {
  refreshStatus: PlanRefreshStatus;
  onRefresh: () => void;
  onManage: () => void;
  portalUrl: string | null;
}) {
  const { refreshStatus: rs } = props;
  const running = rs.phase === 'running';
  const success = rs.phase === 'success';
  const error = rs.phase === 'error';

  let label = 'Refresh plan';
  if (running) label = 'Syncing…';
  else if (success) label = 'Synced';
  else if (error) label = 'Retry refresh';

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={`lumen-interactive-hover inline-flex min-w-[9.5rem] items-center justify-center gap-2 rounded-lg px-3 py-2 text-sm transition-all duration-300 ${
            success ? 'lumen-plan-refresh-btn-ok' : error ? 'lumen-plan-refresh-btn-err' : ''
          } ${running ? 'lumen-plan-refresh-btn-busy' : ''}`}
          style={{
            color: 'var(--lumen-text-primary)',
            border: '1px solid var(--lumen-glass-border)',
          }}
          disabled={running}
          aria-busy={running}
          onClick={() => props.onRefresh()}
        >
          {running ? (
            <span className="lumen-spinner h-3.5 w-3.5 border-2 shrink-0" aria-hidden />
          ) : success ? (
            <span aria-hidden className="text-sm leading-none">
              ✓
            </span>
          ) : null}
          {label}
        </button>
        {props.portalUrl ? (
          <button
            type="button"
            className="lumen-interactive-hover rounded-lg px-3 py-2 text-sm font-medium"
            style={{
              color: 'var(--lumen-text-primary)',
              border: '1px solid var(--lumen-glass-border)',
            }}
            onClick={props.onManage}
          >
            Manage plan &amp; billing
          </button>
        ) : null}
      </div>
      {rs.finishedAt && success ? (
        <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
          Last synced {formatPlanRefreshTime(rs.finishedAt)}
        </p>
      ) : null}
    </div>
  );
}

function UsageBar(props: {
  label: string;
  used: number;
  total: number;
  remaining: number;
  pct: number;
  warn: boolean;
  emphasize?: boolean;
}) {
  const width = Math.min(100, Math.round(props.pct * 100));
  return (
    <div className="flex flex-col gap-1">
      <div
        className="flex justify-between text-xs"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        <span>{props.label}</span>
        <span
          className={
            props.emphasize
              ? 'lumen-plan-usage-stat-emphasis font-medium tabular-nums'
              : 'tabular-nums'
          }
        >
          {props.used.toLocaleString()} / {props.total.toLocaleString()} (
          {props.remaining.toLocaleString()} left)
        </span>
      </div>
      <div
        className="h-2 rounded-full overflow-hidden"
        style={{ backgroundColor: 'var(--lumen-input-fill)' }}
      >
        <div
          className="h-full rounded-full transition-all"
          style={{
            width: `${width}%`,
            backgroundColor: props.warn
              ? 'var(--lumen-status-warn-text)'
              : 'var(--lumen-accent-via)',
          }}
        />
      </div>
    </div>
  );
}
