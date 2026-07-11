import { Component, type ErrorInfo, type ReactNode } from 'react';
import {
  type SafeErrorView,
  buildDashboardReport,
  renderErrorToView,
  submitProblemReport,
} from '../lib/error-view.js';
import { Button } from './ui/Button.js';

interface Props {
  children: ReactNode;
}

type ReportPhase = 'idle' | 'preview' | 'sending' | 'sent' | 'failed';

interface State {
  view: SafeErrorView | null;
  phase: ReportPhase;
  note: string;
  /** Captured once when the report opens, so the previewed payload == what's sent. */
  reportAt: number | null;
  sentId: string | null;
}

// A short, URL-safe correlation id minted client-side when a render crashes, so
// the user has something concrete to quote in a report even before any network
// send exists. Falls back to a timestamp-free random-ish token if crypto is
// unavailable (old webviews) — uniqueness matters more than cryptographic quality.
function mintCorrelationId(): string {
  const uuid = globalThis.crypto?.randomUUID?.();
  return `dash_${(uuid ?? Math.random().toString(36).slice(2)).replace(/-/g, '').slice(0, 12)}`;
}

function currentPlatform(): string {
  return globalThis.navigator?.platform || 'unknown';
}

/**
 * App-wide React error boundary (LUM-0060). Catches any render/lifecycle error
 * below it and shows a SAFE fallback — a stable code + a correlation id, never a
 * stack trace — instead of a white screen. Includes a "report a problem" flow
 * that shows the user the EXACT redacted payload before it POSTs to /report.
 */
export class AppErrorBoundary extends Component<Props, State> {
  override state: State = { view: null, phase: 'idle', note: '', reportAt: null, sentId: null };

  static getDerivedStateFromError(err: unknown): Partial<State> {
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

  private openReport = (): void => {
    this.setState({ phase: 'preview', reportAt: Date.now() });
  };

  private sendReport = async (): Promise<void> => {
    const { view, note, reportAt } = this.state;
    if (!view) return;
    const report = buildDashboardReport(view, {
      userNote: note,
      platform: currentPlatform(),
      now: reportAt ?? Date.now(),
    });
    if (!report) {
      this.setState({ phase: 'failed' });
      return;
    }
    this.setState({ phase: 'sending' });
    const result = await submitProblemReport(report);
    this.setState(
      result.ok
        ? { phase: 'sent', sentId: result.correlationId }
        : { phase: 'failed', sentId: report.correlationId }
    );
  };

  private renderReport(view: SafeErrorView): ReactNode {
    const { phase, note, reportAt } = this.state;

    if (phase === 'sent') {
      return (
        <p className="mt-5 rounded-lg bg-emerald-50 px-4 py-3 text-sm text-emerald-800">
          Report sent. Reference <span className="font-mono">{this.state.sentId}</span> — quote it
          if you contact support.
        </p>
      );
    }

    if (phase === 'idle') {
      return (
        <div className="mt-5 flex justify-center gap-2">
          <Button variant="primary" onClick={this.handleReload}>
            Reload
          </Button>
          <Button variant="secondary" onClick={this.openReport}>
            Report a problem
          </Button>
        </div>
      );
    }

    // preview | sending | failed — show the EXACT payload that will be sent.
    const preview = buildDashboardReport(view, {
      userNote: note,
      platform: currentPlatform(),
      now: reportAt ?? 0,
    });
    const sending = phase === 'sending';
    return (
      <div className="mt-5 space-y-3 text-left">
        <label className="block text-xs font-medium text-slate-600" htmlFor="report-note">
          Add a note (optional)
        </label>
        <textarea
          id="report-note"
          value={note}
          maxLength={1000}
          onChange={(e) => this.setState({ note: e.target.value })}
          placeholder="What were you doing when this happened?"
          className="h-20 w-full resize-none rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400"
        />
        <details className="rounded-lg bg-slate-50 px-3 py-2">
          <summary className="cursor-pointer text-xs text-slate-500">
            Exactly what gets sent (no transcript, name, or audio)
          </summary>
          <pre className="mt-2 max-h-40 overflow-auto whitespace-pre-wrap break-words text-[11px] text-slate-600">
            {JSON.stringify(preview, null, 2)}
          </pre>
        </details>
        {phase === 'failed' ? (
          <p className="text-xs text-rose-700">
            Couldn't send. Quote reference <span className="font-mono">{view.correlationId}</span>{' '}
            to support.
          </p>
        ) : null}
        <div className="flex justify-center gap-2">
          <Button variant="secondary" onClick={this.handleReload}>
            Reload
          </Button>
          <Button variant="primary" onClick={this.sendReport} disabled={sending}>
            {sending ? 'Sending…' : phase === 'failed' ? 'Try again' : 'Send report'}
          </Button>
        </div>
      </div>
    );
  }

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
          {this.renderReport(view)}
        </div>
      </div>
    );
  }
}
