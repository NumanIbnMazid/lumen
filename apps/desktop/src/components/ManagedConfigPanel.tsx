import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';

function labelForAccuracy(value: string): string {
  if (value === 'standard') return 'Standard';
  if (value === 'enhanced') return 'Enhanced';
  return value;
}

function labelForLatency(value: string): string {
  if (value === 'speed') return 'Speed';
  if (value === 'balanced') return 'Balanced';
  if (value === 'accuracy') return 'Accuracy';
  return value;
}

export function ManagedConfigPanel() {
  const { status, loading, refresh } = useCloudEntitlements();
  const cloudConfigured = Boolean(status.apiBase);

  if (!cloudConfigured) {
    return null;
  }

  if (!status.managedMode) {
    return (
      <section className="glass rounded-2xl p-5 flex flex-col gap-2">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Managed transcription & AI
        </h3>
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Sign in under Cloud & sync to use live captions, recaps, and the AI Assistant with your
          Lumen plan. No API keys are required — your subscription covers vendor access.
        </p>
      </section>
    );
  }

  const config = status.config;
  if (loading && !config) {
    return (
      <section className="glass rounded-2xl p-5">
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Loading managed settings…
        </p>
      </section>
    );
  }

  if (!config) {
    return (
      <section className="glass rounded-2xl p-5 flex flex-col gap-3">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Managed transcription & AI
        </h3>
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Managed settings are not cached yet. Refresh after sign-in.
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
          Refresh
        </button>
      </section>
    );
  }

  return (
    <section className="glass rounded-2xl p-5 flex flex-col gap-4">
      <div>
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Managed transcription & AI
        </h3>
        <p
          className="mt-1 text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Your plan includes vendor access — API keys stay on Lumen&apos;s servers. Settings below
          are applied automatically from your subscription.
        </p>
      </div>

      <dl className="grid gap-3 text-sm">
        <ManagedRow
          label="Speechmatics region"
          value={config.region.value}
          locked={config.region.locked}
        />
        <ManagedRow
          label="Live caption quality"
          value={labelForAccuracy(config.liveAccuracy.value)}
          locked={config.liveAccuracy.locked}
        />
        <ManagedRow
          label="Batch transcription quality"
          value={labelForAccuracy(config.batchAccuracy.value)}
          locked={config.batchAccuracy.locked}
        />
        <ManagedRow
          label="Live transcript mode"
          value={labelForLatency(config.transcriptLatency.value)}
          locked={config.transcriptLatency.locked}
        />
        <ManagedRow label="Recap model" value={config.recapModel} locked />
        <ManagedRow label="AI Assistant model" value={config.chatModel} locked />
        <ManagedRow label="Max speakers" value={String(config.maxSpeakers)} locked />
        <ManagedRow
          label="Speaker match strictness"
          value={config.speakerThreshold.toFixed(2)}
          locked
        />
        <ManagedRow
          label="Automatic batch after stop"
          value={config.postMeetingBatchEnabled ? 'Enabled' : 'Off'}
          locked
        />
      </dl>
    </section>
  );
}

function ManagedRow(props: { label: string; value: string; locked: boolean }) {
  return (
    <div className="flex flex-col gap-0.5 sm:flex-row sm:items-baseline sm:justify-between sm:gap-4">
      <dt style={{ color: 'var(--lumen-text-secondary)' }}>{props.label}</dt>
      <dd className="flex items-center gap-2 sm:text-right">
        <span style={{ color: 'var(--lumen-text-primary)' }}>{props.value}</span>
        {props.locked ? (
          <span className="lumen-pill lumen-pill-neutral text-[10px]">Plan managed</span>
        ) : null}
      </dd>
    </div>
  );
}
