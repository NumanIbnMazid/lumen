import { Component, type ErrorInfo, type ReactNode } from 'react';
import { type SafeErrorView, renderErrorToView } from '../lib/error-view.js';

interface Props {
  children: ReactNode;
}
interface State {
  view: SafeErrorView | null;
}

// A short, URL-safe correlation id minted client-side when a render crashes, so
// the visitor has something concrete to quote in a report even before any network
// send exists. Falls back to a random-ish token if crypto is unavailable.
function mintCorrelationId(): string {
  const uuid = globalThis.crypto?.randomUUID?.();
  return `land_${(uuid ?? Math.random().toString(36).slice(2)).replace(/-/g, '').slice(0, 12)}`;
}

/**
 * App-wide React error boundary (LUM-0060). Catches any render/lifecycle error
 * below it and shows a SAFE fallback — a stable code + a correlation id, never a
 * stack trace — instead of white-screening the marketing site.
 */
export class AppErrorBoundary extends Component<Props, State> {
  override state: State = { view: null };

  static getDerivedStateFromError(err: unknown): State {
    return { view: renderErrorToView(err, mintCorrelationId()) };
  }

  override componentDidCatch(_err: unknown, _info: ErrorInfo): void {
    const { view } = this.state;
    console.error('[lumen-landing] render error', {
      code: view?.code,
      correlationId: view?.correlationId,
    });
  }

  private handleReload = (): void => {
    globalThis.location?.reload();
  };

  override render(): ReactNode {
    const { view } = this.state;
    if (!view) return this.props.children;
    return (
      <div className="flex min-h-screen items-center justify-center bg-gray-50 p-6">
        <div className="w-full max-w-md rounded-2xl border border-gray-200 bg-white p-6 text-center shadow-sm">
          <h1 className="text-lg font-semibold text-gray-900">{view.title}</h1>
          <p className="mt-2 text-sm text-gray-600">{view.userMessage}</p>
          <dl className="mt-4 space-y-1 rounded-lg bg-gray-50 px-4 py-3 text-left text-xs text-gray-500">
            <div className="flex justify-between gap-4">
              <dt>Code</dt>
              <dd className="font-mono text-gray-700">{view.code}</dd>
            </div>
            {view.correlationId ? (
              <div className="flex justify-between gap-4">
                <dt>Reference</dt>
                <dd className="font-mono text-gray-700">{view.correlationId}</dd>
              </div>
            ) : null}
          </dl>
          <div className="mt-5 flex justify-center">
            <button
              type="button"
              onClick={this.handleReload}
              className="inline-flex cursor-pointer items-center justify-center rounded-lg bg-gray-900 px-4 py-2 text-sm font-semibold text-white transition hover:bg-gray-700"
            >
              Reload
            </button>
          </div>
        </div>
      </div>
    );
  }
}
