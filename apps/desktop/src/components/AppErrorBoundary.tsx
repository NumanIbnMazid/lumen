import { error as logToFile } from '@tauri-apps/plugin-log';
import { Component, type ErrorInfo, type ReactNode } from 'react';

import { recordClientError } from '../lib/clientErrorBuffer.js';
import { describeUnknownError } from '../lib/userFacingError.js';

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
    const msg = `React render error: ${error.message}\n${info.componentStack ?? ''}`;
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
            background: 'var(--lumen-bg, #0f0f12)',
            color: 'var(--lumen-text-primary, #f4f4f5)',
          }}
        >
          <p className="text-lg font-semibold text-rose-300">{title}</p>
          <pre className="max-h-48 max-w-xl overflow-auto whitespace-pre-wrap rounded-xl bg-black/40 p-4 text-sm text-rose-100/90">
            {userMessage}
          </pre>
          <p className="max-w-md text-center text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            A short report was written to the local log. Copy details below if you contact support.
          </p>
          <div className="flex flex-wrap items-center justify-center gap-3">
            <button
              type="button"
              className="rounded-xl bg-white/10 px-4 py-2 text-sm hover:bg-white/15"
              onClick={() => void navigator.clipboard.writeText(copyReportText)}
            >
              Copy details
            </button>
            <button
              type="button"
              className="rounded-xl bg-indigo-500/90 px-4 py-2 text-sm text-white hover:bg-indigo-500"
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
