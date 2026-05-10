import { error as logToFile } from '@tauri-apps/plugin-log';
import { Component, type ErrorInfo, type ReactNode } from 'react';

import { recordClientError } from '../lib/clientErrorBuffer.js';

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
      return (
        <div
          className="flex min-h-screen flex-col items-center justify-center gap-4 px-8 py-12"
          style={{
            background: 'var(--lumen-bg, #0f0f12)',
            color: 'var(--lumen-text-primary, #f4f4f5)',
          }}
        >
          <p className="text-lg font-semibold text-rose-300">Something went wrong</p>
          <pre className="max-h-48 max-w-xl overflow-auto whitespace-pre-wrap rounded-xl bg-black/40 p-4 text-xs text-rose-100/90">
            {this.state.error.message}
          </pre>
          <p className="max-w-md text-center text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Details were written to the app log. Use Settings → Help → Report a problem to copy
            diagnostics.
          </p>
          <button
            type="button"
            className="rounded-xl bg-white/10 px-4 py-2 text-sm hover:bg-white/15"
            onClick={() => this.setState({ error: null })}
          >
            Try again
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
