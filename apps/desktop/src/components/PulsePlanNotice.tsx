import { shouldOfferCloudSyncRoute } from '../lib/userFacingError.js';

/**
 * Pulse's always-visible refusal banner (LUM-0174): "Errors during a
 * recording are never a detail" — unlike the collapsed-by-default `Details`
 * disclosure the rest of the recording chrome lives behind.
 *
 * LUM-0236: offers a "Go to Storage & backup" route when `reason`/`message`
 * identify the sign-in precondition — see `shouldOfferCloudSyncRoute`'s doc
 * comment for how that is decided, and `src/lib/crossWindowEvents.ts` for why
 * Pulse needs `onGoToCloudSync` as a callback rather than an in-place route.
 */
export function PulsePlanNotice({
  message,
  reason,
  onDismiss,
  onGoToCloudSync,
}: {
  message: string;
  reason?: string | null;
  onDismiss: () => void;
  onGoToCloudSync: () => void;
}) {
  const offerCloudSyncRoute = shouldOfferCloudSyncRoute(reason, message);
  return (
    <div className="px-5 py-3">
      <div
        className="flex items-start gap-2 rounded-lg px-3 py-2 text-xs"
        style={{
          background: 'var(--lumen-status-warn-bg)',
          border: '1px solid var(--lumen-status-warn-border)',
          color: 'var(--lumen-status-warn-text)',
        }}
      >
        <div className="flex-1 leading-relaxed">
          <span>{message}</span>
          {offerCloudSyncRoute ? (
            <button
              type="button"
              onClick={onGoToCloudSync}
              className="lumen-interactive-hover mt-1.5 block rounded-md px-2 py-1 text-xs font-medium"
              style={{
                color: 'var(--lumen-text-primary)',
                border: '1px solid var(--lumen-glass-border)',
              }}
            >
              Go to Storage & backup
            </button>
          ) : null}
        </div>
        <button
          type="button"
          onClick={onDismiss}
          className="shrink-0 opacity-70 hover:opacity-100 transition-opacity lumen-interactive-hover rounded-md"
          aria-label="Dismiss plan notice"
        >
          ✕
        </button>
      </div>
    </div>
  );
}
