import { useCloudSyncActivityPoll } from '../hooks/useCloudSyncActivityPoll.js';

export function CloudSyncActivityIndicator() {
  const { syncing, pendingPush } = useCloudSyncActivityPoll();
  const show = syncing || pendingPush > 0;

  if (!show) return null;

  return (
    <div
      className="pointer-events-none absolute right-3 top-3 z-20 flex items-center gap-2 rounded-full border px-2.5 py-1 text-[11px] font-medium glass"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        color: 'var(--lumen-text-secondary)',
      }}
      title={
        syncing
          ? 'Cloud library sync in progress'
          : `${pendingPush} change group(s) still in the local upload queue (Sync now or when online)`
      }
      aria-live="polite"
    >
      {syncing ? (
        <>
          <span className="lumen-spinner !h-3 !w-3 !border-2" aria-hidden />
          <span>Syncing</span>
        </>
      ) : (
        <>
          <span
            className="h-2 w-2 shrink-0 rounded-full"
            style={{ backgroundColor: 'var(--lumen-status-warn-text)' }}
            aria-hidden
          />
          <span>To upload</span>
        </>
      )}
    </div>
  );
}
