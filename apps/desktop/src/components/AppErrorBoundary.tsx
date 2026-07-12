import { error as logToFile } from '@tauri-apps/plugin-log';
import { Component, type ErrorInfo, type ReactNode } from 'react';

import { recordClientError } from '../lib/clientErrorBuffer.js';
import { describeUnknownError, redactSensitive } from '../lib/userFacingError.js';

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

/**
 * Last-resort UI shell error boundary; logs to disk via plugin-log for bug reports.
 */
export class AppErrorBoundary extends Component<Props, State> {
  override state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    const msg = redactSensitive(
      `React render error: ${error.message}\n${info.componentStack ?? ''}`
    );
    recordClientError(msg);
    void logToFile(msg).catch(() => {});
  }

  override render(): ReactNode {
    if (this.state.error) {
      const { title, userMessage, copyReportText } = describeUnknownError(this.state.error);
      return (
        <div
          className="flex min-h-screen flex-col items-center justify-center gap-4 px-8 py-12"
          style={{
            background: 'var(--lumen-bg-deep)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          <p className="text-lg font-semibold" style={{ color: 'var(--lumen-status-live-text)' }}>
            {title}
          </p>
          <pre
            className="max-h-48 max-w-xl overflow-auto whitespace-pre-wrap rounded-xl p-4 text-sm"
            style={{
              backgroundColor: 'var(--lumen-status-live-bg)',
              color: 'var(--lumen-status-live-text)',
              border: '1px solid var(--lumen-status-live-border)',
            }}
          >
            {userMessage}
          </pre>
          <p className="max-w-md text-center text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            A short report was written to the local log. Copy details below if you contact support.
          </p>
          <div className="flex flex-wrap items-center justify-center gap-3">
            <button
              type="button"
              className="lumen-interactive-hover rounded-xl px-4 py-2 text-sm"
              style={{
                color: 'var(--lumen-text-primary)',
                backgroundColor: 'var(--lumen-hover-surface)',
                border: '1px solid var(--lumen-glass-border)',
              }}
              onClick={() => void navigator.clipboard.writeText(copyReportText)}
            >
              Copy details
            </button>
            <button
              type="button"
              className="rounded-xl px-4 py-2 text-sm font-medium"
              style={{
                color: '#ffffff',
                backgroundImage:
                  'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via))',
                boxShadow: '0 0 0 1px var(--lumen-input-border-focus)',
              }}
              onClick={() => this.setState({ error: null })}
            >
              Try again
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
