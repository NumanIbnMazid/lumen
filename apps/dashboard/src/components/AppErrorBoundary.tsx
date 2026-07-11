import { Component, type ErrorInfo, type ReactNode } from 'react';
import { type SafeErrorView, renderErrorToView } from '../lib/error-view.js';
import { Button } from './ui/Button.js';

interface Props {
  children: ReactNode;
}
interface State {
  view: SafeErrorView | null;
}

// A short, URL-safe correlation id minted client-side when a render crashes, so
// the user has something concrete to quote in a report even before any network
// send exists. Falls back to a timestamp-free random-ish token if crypto is
// unavailable (old webviews) — uniqueness matters more than cryptographic quality.
function mintCorrelationId(): string {
  const uuid = globalThis.crypto?.randomUUID?.();
  return `dash_${(uuid ?? Math.random().toString(36).slice(2)).replace(/-/g, '').slice(0, 12)}`;
}

/**
 * App-wide React error boundary (LUM-0060). Catches any render/lifecycle error
 * below it and shows a SAFE fallback — a stable code + a correlation id, never a
 * stack trace — instead of a white screen. Wrap the whole app so a single bad
 * page can't take the console down.
 */
export class AppErrorBoundary extends Component<Props, State> {
  override state: State = { view: null };

  static getDerivedStateFromError(err: unknown): State {
    return { view: renderErrorToView(err, mintCorrelationId()) };
  }

  override componentDidCatch(_err: unknown, _info: ErrorInfo): void {
    // Structured breadcrumb for investigation — code + correlation id only, no
    // stack/PII (LUM-0060). The full detail path (GlitchTip) is a later slice.
    const { view } = this.state;
    console.error('[lumen-dashboard] render error', {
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
      <div className="flex min-h-screen items-center justify-center bg-slate-50 p-6">
        <div className="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-sm">
          <h1 className="text-lg font-semibold text-slate-900">{view.title}</h1>
          <p className="mt-2 text-sm text-slate-600">{view.userMessage}</p>
          <dl className="mt-4 space-y-1 rounded-lg bg-slate-50 px-4 py-3 text-left text-xs text-slate-500">
            <div className="flex justify-between gap-4">
              <dt>Code</dt>
              <dd className="font-mono text-slate-700">{view.code}</dd>
            </div>
            {view.correlationId ? (
              <div className="flex justify-between gap-4">
                <dt>Reference</dt>
                <dd className="font-mono text-slate-700">{view.correlationId}</dd>
              </div>
            ) : null}
          </dl>
          <div className="mt-5 flex justify-center">
            <Button variant="primary" onClick={this.handleReload}>
              Reload
            </Button>
          </div>
        </div>
      </div>
    );
  }
}
