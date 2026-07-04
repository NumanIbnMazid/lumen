import { API_BASE } from '../../lib/admin-api.js';
import { formatWhen } from '../../lib/format.js';
import { Button } from '../ui/Button.js';

export function TopBar({
  lastRefresh,
  onRefresh,
  refreshing,
}: {
  lastRefresh: number | null;
  onRefresh: () => void;
  refreshing: boolean;
}) {
  return (
    <header className="z-10 shrink-0 border-b border-slate-200 bg-white/90 backdrop-blur-sm">
      <div className="flex items-center justify-between gap-4 px-6 py-3">
        <div className="text-xs text-slate-500">
          API{' '}
          <code className="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-slate-700">
            {API_BASE}
          </code>
          {lastRefresh ? <span className="ml-3">Updated {formatWhen(lastRefresh)}</span> : null}
        </div>
        <Button variant="secondary" onClick={onRefresh} disabled={refreshing}>
          {refreshing ? 'Refreshing…' : 'Refresh'}
        </Button>
      </div>
    </header>
  );
}
