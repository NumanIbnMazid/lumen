import { shouldOfferCloudSyncRoute } from '../lib/userFacingError.js';

/**
 * Inline notice when cloud live captions stop because plan minutes / credits ran out.
 *
 * LUM-0236: `onGoToCloudSync`, when supplied, offers the "Go to Storage & backup"
 * route for the sign-in precondition — see `PulsePlanNotice`'s doc comment,
 * which explains the mechanism this shares.
 */
export function LiveCaptionsQuotaBanner({
  message,
  reason,
  compact,
  onGoToCloudSync,
}: {
  message: string;
  reason?: string | null;
  compact?: boolean;
  onGoToCloudSync?: () => void;
}) {
  const offerCloudSyncRoute = onGoToCloudSync != null && shouldOfferCloudSyncRoute(reason, message);
  const needsSetup = reason === 'no_live_transcription_key';
  return (
    <output
      className={`block ${compact ? 'rounded-lg px-3 py-2 text-xs' : 'rounded-xl px-4 py-3 text-sm'}`}
      style={{
        background: 'var(--lumen-status-warn-bg)',
        border: '1px solid var(--lumen-status-warn-border)',
        color: 'var(--lumen-status-warn-text)',
      }}
    >
      <p className={compact ? 'font-semibold' : 'text-sm font-semibold'}>
        {needsSetup ? 'Live captions off' : 'Live captions paused'}
      </p>
      <p
        className={compact ? 'mt-1 text-[11px] leading-relaxed' : 'mt-1 text-xs leading-relaxed'}
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        {message}
      </p>
      {offerCloudSyncRoute ? (
        <button
          type="button"
          onClick={onGoToCloudSync}
          className={
            compact
              ? 'lumen-interactive-hover mt-1 block rounded-md px-2 py-1 text-[11px] font-medium'
              : 'lumen-interactive-hover mt-1 block rounded-md px-2 py-1 text-xs font-medium'
          }
          style={{
            color: 'var(--lumen-text-primary)',
            border: '1px solid var(--lumen-glass-border)',
          }}
        >
          Go to Storage & backup
        </button>
      ) : null}
      <p
        className={compact ? 'mt-1 text-[11px] leading-relaxed' : 'mt-1.5 text-xs leading-relaxed'}
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        Audio is still recording. Existing transcript text remains below.
      </p>
    </output>
  );
}
