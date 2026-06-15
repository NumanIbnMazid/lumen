import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';

export function PlanUsagePanel() {
  const {
    status,
    loading,
    refresh,
    entitlement,
    usable,
    warnMinutes,
    warnCredits,
    minutesPct,
    creditsPct,
  } = useCloudEntitlements();

  if (loading && !entitlement) {
    return (
      <section className="glass rounded-2xl p-5">
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Loading plan…
        </p>
      </section>
    );
  }

  if (!status.managedMode) {
    return (
      <section className="glass rounded-2xl p-5 flex flex-col gap-3">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Plan & usage
        </h3>
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Sign in under Cloud & sync and configure <code>LUMEN_API_URL</code> to use managed
          transcription and AI. Local recording works without a plan.
        </p>
      </section>
    );
  }

  if (!entitlement) {
    return (
      <section className="glass rounded-2xl p-5 flex flex-col gap-3">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Plan & usage
        </h3>
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          No entitlement snapshot yet. Refresh after sign-in.
        </p>
        <button
          type="button"
          className="lumen-interactive-hover self-start rounded-lg px-3 py-2 text-sm"
          style={{
            color: 'var(--lumen-text-primary)',
            border: '1px solid var(--lumen-glass-border)',
          }}
          onClick={() => refresh()}
        >
          Refresh plan
        </button>
      </section>
    );
  }

  const blocked = !usable || entitlement.minutesRemaining <= 0;

  return (
    <section className="glass rounded-2xl p-5 flex flex-col gap-4">
      <div className="flex items-baseline justify-between gap-3">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Plan & usage
        </h3>
        <span className="lumen-pill lumen-pill-neutral text-[11px]">{entitlement.planSlug}</span>
      </div>

      {blocked && (
        <p
          className="rounded-lg px-3 py-2 text-sm"
          style={{
            backgroundColor: 'var(--lumen-status-warn-bg)',
            color: 'var(--lumen-status-warn-text)',
            border: '1px solid var(--lumen-status-warn-border)',
          }}
        >
          Cloud transcription is paused — reconnect or upgrade to continue live captions and AI.
        </p>
      )}

      <UsageBar
        label="Transcription minutes"
        used={entitlement.minutesUsed}
        total={entitlement.includedMinutes}
        remaining={entitlement.minutesRemaining}
        pct={minutesPct}
        warn={warnMinutes}
      />
      <UsageBar
        label="AI credits"
        used={entitlement.aiCreditsUsed}
        total={entitlement.aiCredits}
        remaining={entitlement.aiCreditsRemaining}
        pct={creditsPct}
        warn={warnCredits}
      />

      <button
        type="button"
        className="lumen-interactive-hover self-start rounded-lg px-3 py-2 text-sm"
        style={{
          color: 'var(--lumen-text-primary)',
          border: '1px solid var(--lumen-glass-border)',
        }}
        onClick={() => refresh()}
      >
        Refresh
      </button>
    </section>
  );
}

function UsageBar(props: {
  label: string;
  used: number;
  total: number;
  remaining: number;
  pct: number;
  warn: boolean;
}) {
  const width = Math.min(100, Math.round(props.pct * 100));
  return (
    <div className="flex flex-col gap-1">
      <div
        className="flex justify-between text-xs"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        <span>{props.label}</span>
        <span>
          {props.used} / {props.total} ({props.remaining} left)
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
