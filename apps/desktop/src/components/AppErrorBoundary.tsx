import { Component, type ReactNode } from 'react';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import { type UserFacingError, describeUnknownError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';

interface Props {
  children: ReactNode;
}
interface State {
  error: UserFacingError | null;
}

/** Last-resort shell with a stable, shareable report and an in-place retry. */
export class AppErrorBoundary extends Component<Props, State> {
  override state: State = { error: null };

  static getDerivedStateFromError(error: unknown): State {
    return { error: describeUnknownError(error, { command: 'render_app' }) };
  }

  override componentDidCatch(): void {
    reportAppError(this.state.error);
  }

  override render(): ReactNode {
    if (this.state.error) {
      return (
        <div
          className="flex min-h-screen items-center justify-center px-8 py-12"
          style={{ background: 'var(--lumen-bg-deep)', color: 'var(--lumen-text-primary)' }}
        >
          <div className="w-full max-w-xl">
            <ErrorNotice
              key={this.state.error.reference}
              error={this.state.error}
              title="Lumen could not display this screen"
              onRetry={() => this.setState({ error: null })}
            />
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
