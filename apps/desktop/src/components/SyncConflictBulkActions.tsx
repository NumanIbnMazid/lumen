type Props = {
  sessionCount: number;
  conflictCount: number;
  busy: 'local' | 'remote' | null;
  disabled?: boolean;
  onResolveAll: (resolution: 'keep_local' | 'keep_remote') => void;
};

/** Shown when multiple sessions need conflict resolution — applies one choice to all. */
export function SyncConflictBulkActions({
  sessionCount,
  conflictCount,
  busy,
  disabled,
  onResolveAll,
}: Props) {
  if (sessionCount < 2 && conflictCount < 2) return null;

  const sessionLabel = sessionCount === 1 ? '1 session' : `${sessionCount} sessions`;

  return (
    <div
      className="rounded-xl border px-3.5 py-3 space-y-2.5"
      style={{
        borderColor: 'var(--lumen-popover-border)',
        backgroundColor: 'var(--lumen-input-fill)',
      }}
    >
      <div>
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          Resolve all
        </p>
        <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
          Apply the same choice to {sessionLabel}
          {conflictCount > sessionCount ? ` (${conflictCount} conflicts)` : ''}.
        </p>
      </div>
      <div className="flex flex-col gap-2 sm:flex-row">
        <button
          type="button"
          disabled={disabled || busy !== null}
          onClick={() => onResolveAll('keep_local')}
          className="flex-1 rounded-lg px-3 py-2.5 text-sm font-semibold text-white disabled:opacity-60"
          style={{
            background:
              'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
          }}
        >
          {busy === 'local' ? 'Applying…' : 'Keep all on this device'}
        </button>
        <button
          type="button"
          disabled={disabled || busy !== null}
          onClick={() => onResolveAll('keep_remote')}
          className="flex-1 rounded-lg border px-3 py-2.5 text-sm font-medium lumen-interactive-hover disabled:opacity-60"
          style={{
            borderColor: 'var(--lumen-popover-border)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          {busy === 'remote' ? 'Applying…' : 'Keep all on other devices'}
        </button>
      </div>
    </div>
  );
}
