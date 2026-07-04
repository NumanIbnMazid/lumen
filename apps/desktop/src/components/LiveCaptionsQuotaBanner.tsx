/**
 * Inline notice when cloud live captions stop because plan minutes / credits ran out.
 */

export function LiveCaptionsQuotaBanner({
  message,
  compact,
}: {
  message: string;
  compact?: boolean;
}) {
  return (
    <output
      className={`block ${compact ? 'rounded-lg px-3 py-2 text-xs' : 'rounded-xl px-4 py-3 text-sm'}`}
      style={{
        background: 'var(--lumen-status-warn-bg)',
        border: '1px solid var(--lumen-status-warn-border)',
        color: 'var(--lumen-status-warn-text)',
      }}
    >
      <p className={compact ? 'font-semibold' : 'text-sm font-semibold'}>Live captions paused</p>
      <p
        className={compact ? 'mt-1 text-[11px] leading-relaxed' : 'mt-1 text-xs leading-relaxed'}
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        {message}
      </p>
      <p
        className={compact ? 'mt-1 text-[11px] leading-relaxed' : 'mt-1.5 text-xs leading-relaxed'}
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        Audio is still recording. Existing transcript text remains below.
      </p>
    </output>
  );
}
