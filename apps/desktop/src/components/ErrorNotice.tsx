import { useState } from 'react';
import type { UserFacingError } from '../lib/userFacingError.js';

/** Inline recovery keeps the failed action and its one safe report together. */
export function ErrorNotice({
  error,
  title,
  onRetry,
  retryLabel = 'Try again',
  busy = false,
}: {
  error: UserFacingError;
  title?: string;
  onRetry?: (() => void) | undefined;
  retryLabel?: string;
  busy?: boolean;
}) {
  const [copyStatus, setCopyStatus] = useState<'idle' | 'copied' | 'failed'>('idle');
  async function copy() {
    try {
      await navigator.clipboard.writeText(error.copyReportText);
      setCopyStatus('copied');
    } catch {
      setCopyStatus('failed');
    }
  }
  return (
    <div
      role="alert"
      className="space-y-2 rounded-xl border px-4 py-3 text-sm"
      style={{
        color: 'var(--lumen-status-warn-text)',
        background: 'var(--lumen-status-warn-bg)',
        borderColor: 'var(--lumen-status-warn-border)',
      }}
    >
      <p className="font-medium">{title ?? error.title}</p>
      <p className="text-xs">Action: {error.action}</p>
      <p>{error.userMessage}</p>
      <details>
        <summary className="cursor-pointer text-xs">Details</summary>
        <pre className="mt-2 max-h-48 overflow-auto whitespace-pre-wrap break-words text-xs">
          {error.copyReportText}
        </pre>
      </details>
      <div className="flex flex-wrap gap-2">
        {onRetry && (
          <button
            type="button"
            className="lumen-interactive-hover rounded-lg border px-3 py-1.5 disabled:opacity-50"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
            disabled={busy}
            onClick={onRetry}
          >
            {retryLabel}
          </button>
        )}
        <button
          type="button"
          className="lumen-interactive-hover rounded-lg border px-3 py-1.5"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
          onClick={() => void copy()}
        >
          {copyStatus === 'copied' ? 'Copied' : 'Copy details'}
        </button>
      </div>
      {copyStatus === 'failed' && (
        <output className="block">
          Could not copy details. Try Copy details again or select the text under Details.
        </output>
      )}
    </div>
  );
}
